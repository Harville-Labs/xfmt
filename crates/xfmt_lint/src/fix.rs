use crate::{
    Finding, Rule,
    text::{Kept, Text},
};

/// Replaces the bytes from `start` to `end`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edit {
    pub start: usize,
    pub end: usize,
    pub text: String,
}

impl Edit {
    pub(crate) fn delete(start: usize, end: usize) -> Self {
        Self::replace(start, end, "")
    }

    pub(crate) fn replace(start: usize, end: usize, text: impl Into<String>) -> Self {
        Self {
            start,
            end,
            text: text.into(),
        }
    }
}

/// Edits that solve a finding without changing what the code does. They apply together or not at all.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fix {
    pub edits: Vec<Edit>,
}

impl Fix {
    /// Returns a fix, or `None` without edits. Deletions that overlap become one.
    pub(crate) fn new(mut edits: Vec<Edit>) -> Option<Self> {
        edits.sort_by_key(|edit| edit.start);
        edits.dedup_by(|next, last| {
            let overlaps = next.start < last.end && next.text.is_empty() && last.text.is_empty();
            if overlaps {
                last.end = last.end.max(next.end);
            }
            overlaps
        });
        (!edits.is_empty()).then_some(Self { edits })
    }

    pub(crate) fn shift(&mut self, distance: usize) {
        for edit in &mut self.edits {
            edit.start += distance;
            edit.end += distance;
        }
    }
}

/// Drops the edits in code that a comment asks to leave as it is written.
pub(crate) fn keep_marked_code(text: &Text, findings: &mut [Finding]) {
    if findings.iter().all(|finding| finding.fix.is_none()) {
        return;
    }
    let kept = Kept::read(text);
    let is_kept = |edit: &Edit| kept.overlaps(&(edit.start..edit.end));
    for finding in findings {
        let Some(fix) = &mut finding.fix else {
            continue;
        };
        if finding.rule == Rule::UnusedImport {
            fix.edits.retain(|edit| !is_kept(edit));
        } else if fix.edits.iter().any(is_kept) {
            fix.edits.clear();
        }
        if fix.edits.is_empty() {
            finding.fix = None;
        }
    }
}

/// Applies every fix that overlaps no other one, or returns `None` if there is nothing to fix. The
/// rest wait for the next round.
pub fn apply(source: &[u8], findings: &[Finding]) -> Option<Vec<u8>> {
    let removes_imports = |finding: &Finding| finding.rule == Rule::UnusedImport;
    let waits_to_sort = findings
        .iter()
        .any(|finding| removes_imports(finding) && finding.fix.is_some());
    let mut edits = Vec::new();
    for (id, finding) in findings.iter().enumerate() {
        if waits_to_sort && finding.rule == Rule::UnsortedImports {
            continue;
        }
        let fix = finding.fix.iter();
        edits.extend(fix.flat_map(|fix| &fix.edits).map(|edit| (edit, id)));
    }
    if edits.is_empty() {
        return None;
    }
    edits.sort_by_key(|(edit, id)| (edit.start, edit.end, *id));
    let mut is_rejected = vec![false; findings.len()];
    let mut last_end = 0;
    let mut last_id = usize::MAX;
    for &(edit, id) in &edits {
        if is_rejected[id] {
            continue;
        }
        if edit.start < last_end && id != last_id {
            is_rejected[id] = true;
            continue;
        }
        (last_end, last_id) = (edit.end.max(last_end), id);
    }
    let mut fixed = Vec::with_capacity(source.len());
    let mut copied = 0;
    for (edit, _) in edits.iter().filter(|(_, id)| !is_rejected[*id]) {
        fixed.extend_from_slice(&source[copied..edit.start]);
        fixed.extend_from_slice(edit.text.as_bytes());
        copied = edit.end;
    }
    fixed.extend_from_slice(&source[copied..]);
    Some(fixed)
}

#[cfg(test)]
mod tests {
    use super::{Edit, Fix, apply};
    use crate::{Finding, Rule};

    fn finding(rule: Rule, edits: &[(usize, usize, &str)]) -> Finding {
        let edits = edits
            .iter()
            .map(|&(start, end, text)| Edit::replace(start, end, text));
        Finding {
            rule,
            offset: 0,
            message: String::new(),
            fix: Fix::new(edits.collect()),
        }
    }

    fn fixed(findings: &[Finding]) -> Option<String> {
        apply(b"abcdef", findings).map(|text| String::from_utf8(text).unwrap())
    }

    #[test]
    fn fixes_that_overlap_never_both_apply() {
        let first = finding(Rule::PreferConst, &[(0, 3, "x")]);
        let second = finding(Rule::NegatedOperator, &[(2, 4, "y"), (5, 6, "z")]);
        assert_eq!(fixed(&[first, second]).unwrap(), "xdef");
    }

    #[test]
    fn deletions_of_one_fix_can_overlap() {
        let one = finding(Rule::UnusedImport, &[(0, 3, ""), (2, 4, "")]);
        assert_eq!(fixed(&[one]).unwrap(), "ef");
    }

    #[test]
    fn imports_are_sorted_after_unused_ones_are_gone() {
        let unused = finding(Rule::UnusedImport, &[(0, 1, "")]);
        let unsorted = finding(Rule::UnsortedImports, &[(3, 5, "ed")]);
        assert_eq!(fixed(&[unused, unsorted.clone()]).unwrap(), "bcdef");
        assert_eq!(fixed(&[unsorted]).unwrap(), "abcedf");
    }

    #[test]
    fn findings_without_a_fix_change_nothing() {
        assert_eq!(fixed(&[finding(Rule::Comment, &[])]), None);
    }
}
