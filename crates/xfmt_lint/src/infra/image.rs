use std::path::Path;

use memchr::memmem;

use crate::{Finding, Rule, place::Place};

use super::lines::{Line, lines};

pub(super) const MOVING: &str = "This image changes without a change here, so a build that works today can break tomorrow. Name a version, such as `:1.4.2`, or a digest.";

/// Images on Docker Hub whose names need no owner.
const OFFICIAL: &[&[u8]] = &[
    b"alpine",
    b"busybox",
    b"caddy",
    b"debian",
    b"eclipse-temurin",
    b"elasticsearch",
    b"elixir",
    b"fedora",
    b"gcc",
    b"golang",
    b"gradle",
    b"haproxy",
    b"httpd",
    b"mariadb",
    b"maven",
    b"memcached",
    b"mongo",
    b"mysql",
    b"nginx",
    b"node",
    b"php",
    b"postgres",
    b"python",
    b"rabbitmq",
    b"redis",
    b"registry",
    b"ruby",
    b"rust",
    b"swift",
    b"traefik",
    b"ubuntu",
];

/// Whether the image comes from a registry, and nothing says which version of it.
pub(super) fn is_moving(image: &[u8]) -> bool {
    let is_whole = image.iter().all(|byte| {
        byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-' | b'/' | b':')
    });
    if !is_whole {
        return false;
    }
    let slash = memchr::memrchr(b'/', image);
    let name = slash.map_or(0, |slash| slash + 1);
    let colon = memchr::memchr(b':', &image[name..]).map(|colon| name + colon);
    let without_tag = &image[..colon.unwrap_or(image.len())];
    let without_registry = without_tag
        .strip_prefix(b"docker.io/library/")
        .unwrap_or(without_tag);
    let is_official = OFFICIAL.contains(&without_registry);
    let host = slash.map_or(&b""[..], |_| {
        image.split(|&byte| byte == b'/').next().unwrap_or_default()
    });
    let is_local = host.starts_with(b"localhost") || host == b"kind.local";
    let is_published = is_official || (!host.is_empty() && !is_local);
    is_published && colon.map_or(is_official, |colon| &image[colon + 1..] == b"latest")
}

/// Checks the images of a Kubernetes manifest.
pub(super) fn check_manifest(path: &Path, source: &[u8], findings: &mut Vec<Finding>) {
    if memmem::find(source, b":latest").is_none()
        || memmem::find(source, b"apiVersion:").is_none()
        || Place::of(path).holds_test_code
    {
        return;
    }
    for (start, line) in lines(source) {
        let Some(line) = Line::read(start, line) else {
            continue;
        };
        let image = line.plain();
        let owner = image.split(|&byte| byte == b'/').next().unwrap_or_default();
        let may_be_local = owner.len() < image.len() && !owner.contains(&b'.');
        if line.key == b"image" && !may_be_local && is_moving(image) {
            findings.push(Finding::new(
                Rule::UnpinnedVersion,
                line.value_offset,
                MOVING,
            ));
        }
    }
}
