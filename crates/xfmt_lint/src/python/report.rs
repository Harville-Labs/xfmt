use crate::{Finding, Rule};

use super::{
    Analysis,
    names::{BindingKind, ScopeKind, Use},
};

const EXPORT: &str = "is listed in `__all__` but not defined here. Remove it or fix the spelling.";
const UNDEFINED: &str = "is not defined. Import it, define it, or fix the spelling.";
const UNUSED_VARIABLE: &str = "is assigned but never used. Delete it, or use it if you meant to.";
const UNUSED_ANNOTATION: &str = "is annotated but never assigned or used. Delete it.";
const REDEFINED: &str =
    "is defined twice, and the first one is never used. Delete one, or rename it.";

impl Analysis<'_> {
    pub(super) fn report_names(&mut self) {
        let mut found = Vec::new();
        let mut unused_imports = Vec::new();
        for (binding, scope) in self.names.unused() {
            let index = binding.token as usize;
            let name = self.text(index);
            let is_private = name.starts_with('_');
            let is_local = scope.kind == ScopeKind::Function && !scope.shows_locals;
            let finding = match binding.kind {
                BindingKind::Import | BindingKind::Submodule
                    if !self.is_package_init && scope.kind != ScopeKind::Class =>
                {
                    unused_imports.push(binding.leader);
                    Some((
                        Rule::UnusedImport,
                        format!(
                            "`{name}` is imported but never used. Delete the import. To re-export it, list it in `__all__`."
                        ),
                    ))
                }
                BindingKind::Assignment | BindingKind::Resource if is_local && !is_private => {
                    Some((Rule::UnusedVariable, format!("`{name}` {UNUSED_VARIABLE}")))
                }
                BindingKind::Annotation if is_local && !is_private => Some((
                    Rule::UnusedVariable,
                    format!("`{name}` {UNUSED_ANNOTATION}"),
                )),
                _ => None,
            };
            if let Some((rule, message)) = finding {
                let offset = self.tokens[index].start();
                found.push(Finding::new(rule, offset, message));
            }
        }
        for binding in &self.names.bindings {
            let index = binding.token as usize;
            let name = self.text(index);
            if binding.is_redefined && !name.starts_with('_') {
                let offset = self.tokens[index].start();
                let message = format!("`{name}` {REDEFINED}");
                found.push(Finding::new(Rule::Redefinition, offset, message));
            }
        }
        self.undefined(&mut found);
        let first = self.findings.len();
        self.findings.append(&mut found);
        if !unused_imports.is_empty() {
            let tokens = self.names.tokens_of_groups(&unused_imports);
            self.fix_unused_imports(first, tokens);
        }
    }

    fn undefined(&self, found: &mut Vec<Finding>) {
        if self.has_star_import {
            return;
        }
        for reference in &self.names.references {
            if reference.is_defined || reference.is_guarded || reference.code.is_python_builtin() {
                continue;
            }
            let offset = reference.offset as usize;
            let (rule, problem) = match reference.usage {
                Use::Possible => continue,
                Use::Export if self.has_open_exports || self.is_package_init => continue,
                Use::Export => (Rule::UndefinedExport, EXPORT),
                _ if self.hides_names => continue,
                _ => (Rule::UndefinedName, UNDEFINED),
            };
            let name = name_at(self.source, offset);
            found.push(Finding::new(rule, offset, format!("`{name}` {problem}")));
        }
    }
}

fn name_at(source: &[u8], offset: usize) -> &str {
    let rest = source[offset..].trim_ascii_start();
    let rest = match rest {
        [b'"' | b'\'', rest @ ..] => rest,
        _ => rest,
    };
    let length = rest
        .iter()
        .take_while(|byte| byte.is_ascii_alphanumeric() || **byte == b'_' || **byte >= 0x80)
        .count();
    std::str::from_utf8(&rest[..length]).unwrap_or_default()
}
