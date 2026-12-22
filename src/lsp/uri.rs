use std::path::{Path, PathBuf};

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};

const FILE_SCHEME: &str = "file://";
const ENCODED: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'/')
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

pub(crate) fn to_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix(FILE_SCHEME)?;
    let path = rest.strip_prefix("localhost").unwrap_or(rest);
    let path = percent_decode_str(path).decode_utf8().ok()?;
    path.starts_with('/').then(|| PathBuf::from(path.as_ref()))
}

pub(crate) fn from_path(path: &Path) -> Option<String> {
    let encoded = utf8_percent_encode(path.to_str()?, ENCODED);
    Some(format!("{FILE_SCHEME}{encoded}"))
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{from_path, to_path};

    #[test]
    fn any_path_survives_the_way_to_a_uri_and_back() {
        for path in ["/a/b.py", "/a b/[id]/+page.svelte", "/é/100%/#1?.ts"] {
            let uri = from_path(Path::new(path)).unwrap();
            assert_eq!(to_path(&uri).unwrap(), Path::new(path), "{uri}");
        }
    }

    #[test]
    fn brackets_need_no_encoding_and_other_schemes_have_no_path() {
        assert_eq!(
            to_path("file:///a/[id].ts").unwrap(),
            Path::new("/a/[id].ts")
        );
        assert_eq!(to_path("untitled:Untitled-1"), None);
        assert_eq!(to_path("file://server/a.ts"), None);
    }
}
