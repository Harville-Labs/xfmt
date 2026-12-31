use crate::support::{assert_silent, lint};

const RULE: &str = "comment";

fn comments(path: &str, source: &str) -> Vec<usize> {
    let found = lint(path, source).into_iter();
    found
        .filter(|(rule, _)| *rule == RULE)
        .map(|(_, line)| line)
        .collect()
}

#[test]
fn scripts_of_gitlab_ci_hold_comments() {
    let job = "test:\n  before_script:\n    - |\n      # one\n      make a\n  script:\n    - make b\n    - |-\n      make c # two\n      echo '# text'\n  after_script:\n    - |\n      # three\n      make d\n";
    for path in [".gitlab-ci.yml", "ci/build.gitlab-ci.yml", "ci/build.yml"] {
        assert_eq!(comments(path, job), [4, 9, 13], "{path}");
    }
}

#[test]
fn gitlab_ci_also_takes_a_script_as_one_text_or_through_an_anchor() {
    let job = "test:\n  script: |\n    # one\n    make a\n";
    assert_eq!(comments(".gitlab-ci.yml", job), [3]);
    let shared = ".setup: &setup\n  - &first |\n    # one\n    make a\n";
    assert_eq!(comments(".gitlab/ci/setup.yml", shared), [3]);
}

#[test]
fn commands_of_a_manifest_hold_comments() {
    let list = "command:\n  - /bin/sh\n  - -ec\n  - |\n    # one\n    make a\n";
    assert_eq!(comments("pod.yaml", list), [5]);
    let split = "command: [\"/bin/bash\", \"-c\"]\nargs:\n  - |\n    # one\n    make a\n";
    assert_eq!(comments("pod.yaml", split), [4]);
    let listed = "command:\n  - sh\n  - -c\nargs:\n  - |\n    # one\n    make a\n";
    assert_eq!(comments("pod.yaml", listed), [6]);
    let python = "command:\n  - python3\n  - -c\n  - |\n    # one\n    print('# text')\n";
    assert_eq!(comments("pod.yaml", python), [5]);
}

#[test]
fn files_inside_a_config_map_hold_comments() {
    let map = "data:\n  run.sh: |\n    #!/bin/sh\n    # one\n    make a\n  start: |\n    #!/usr/bin/env python3\n    # two\n    print(1)\n  b.yaml: |\n    a: 1 # three\n    b: \"# text\"\n  c.toml: |\n    # four\n    a = 1\n";
    assert_eq!(comments("map.yaml", map), [4, 8, 11, 14]);
}

#[test]
fn text_that_only_looks_like_a_comment_is_left_alone() {
    assert_silent(
        "a.yaml",
        RULE,
        &[
            "description: |\n  # A heading\n  Text\n",
            "data:\n  notes: |\n    # A heading\n",
            "data:\n  README.md: |\n    # A heading\n",
            "items:\n  - |\n    # A heading\n",
            "command:\n  - echo\n  - |\n    # A heading\n",
            "command: [sh, -c]\nargs:\n  - run\n  - |\n    # A heading\n",
            "data:\n  a.sh: |\n    echo \"$#\" '# text'\n",
            "data:\n  a.sh: |\n    # Copyright 2026 A\n    make a\n",
            "data:\n  a.yaml: |\n    # yaml-language-server: $schema=a.json\n    a: 1\n",
        ],
    );
}
