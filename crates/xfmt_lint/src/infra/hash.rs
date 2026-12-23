//! Finds actions and images that a hash doesn't fix, for projects that ask for one.

const COMMIT_LENGTH: usize = 40;
const DIGEST_LENGTH: usize = 64;

pub(super) const ACTION: &str = "Name the action by its full commit hash, with the version in a comment: `owner/action@<40 digits>  # v1.2.3`. Whoever owns the action can move a tag.";
pub(super) const IMAGE: &str = "Add the digest of the image, such as `debian:13@sha256:<64 digits>`. Whoever owns the image can move a tag.";

/// Whether an action comes from another repository, and something other than a commit names it.
pub(super) fn lacks_commit(action: &[u8]) -> bool {
    let is_local = action.is_empty() || action.starts_with(b".") || action.contains(&b'$');
    let version = memchr::memchr(b'@', action).map_or(&b""[..], |at| &action[at + 1..]);
    !is_local && !is_hash(version, COMMIT_LENGTH)
}

/// Whether an image comes from a registry, and nothing says which build of it.
pub(super) fn lacks_digest(image: &[u8]) -> bool {
    let is_local = image.is_empty()
        || image == b"scratch"
        || image.starts_with(b"localhost")
        || image.contains(&b'$');
    let digest = memchr::memmem::find(image, b"@sha256:").map(|at| &image[at + 8..]);
    !is_local && !digest.is_some_and(|digest| is_hash(digest, DIGEST_LENGTH))
}

fn is_hash(text: &[u8], length: usize) -> bool {
    text.len() == length && text.iter().all(u8::is_ascii_hexdigit)
}
