use std::env;

/// The branch or commit that a pull request goes into, as GitHub Actions and GitLab CI name it.
pub(crate) fn base_from_environment() -> Option<String> {
    let read = |name| env::var(name).ok().filter(|value| !value.is_empty());
    let branch = |name| read(name).map(|branch| format!("origin/{branch}"));
    read("CI_MERGE_REQUEST_DIFF_BASE_SHA").or_else(|| branch("GITHUB_BASE_REF"))
}
