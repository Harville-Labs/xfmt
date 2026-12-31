use crate::support::lint;

const GITHUB: &str = ".github/workflows/ci.yml";
const GITLAB: &str = ".gitlab-ci.yml";

fn step(rest: &str) -> String {
    format!("on: push\njobs:\n  a:\n    runs-on: ubuntu-latest\n    steps:\n{rest}")
}

#[test]
fn a_github_step_follows_the_rules_of_shell_scripts() {
    let steps = step("      - run: |\n          cd app\n          cp $dir/a b\n");
    assert_eq!(lint(GITHUB, &steps), [("unquoted-variable", 8)]);
    let line = step("      - run: rm -rf \"$dir/\"\n");
    assert_eq!(lint(GITHUB, &line), [("unsafe-delete", 6)]);
}

#[test]
fn a_github_step_for_another_program_is_left_alone() {
    let run = "        run: |\n          cp $dir/a b\n";
    for program in ["pwsh", "python", "cmd"] {
        let before = step(&format!("      - shell: {program}\n{run}"));
        assert_eq!(lint(GITHUB, &before), [], "{program}");
        let after = step(&format!("      - name: a\n{run}        shell: {program}\n"));
        assert_eq!(lint(GITHUB, &after), [], "{program}");
        let default = step(&format!("      - name: a\n{run}"));
        let default = format!("defaults:\n  run:\n    shell: {program}\n{default}");
        assert_eq!(lint(GITHUB, &default), [], "{program}");
    }
    let bash = step(&format!("      - shell: bash -e {{0}}\n{run}"));
    assert_eq!(lint(GITHUB, &bash), [("unquoted-variable", 8)]);
}

#[test]
fn only_the_step_for_another_program_is_left_alone() {
    let steps = step(
        "      - run: cp $a/b c\n      - run: cp $a/b c\n        shell: pwsh\n      - run: cp $a/b c\n",
    );
    assert_eq!(
        lint(GITHUB, &steps),
        [("unquoted-variable", 6), ("unquoted-variable", 9)]
    );
}

#[test]
fn powershell_is_known_by_its_text() {
    let steps = step("      - run: |\n          cp $env:HOME/a b\n");
    assert_eq!(lint(GITHUB, &steps), []);
    let job = "a:\n  script:\n    - Copy-Item a b\n    - cp $dir/a b\n";
    assert_eq!(lint(GITLAB, job), []);
}

#[test]
fn an_expression_is_not_shell() {
    let steps = step(
        "      - run: |\n          cp ${{ inputs.a }}/a b\n          case $x in\n            ${{ inputs.a }}) a ;;\n            ${{ inputs.b }}) b ;;\n          esac\n",
    );
    assert_eq!(lint(GITHUB, &steps), []);
    let job = "a:\n  script:\n    - cp $[[ inputs.a ]]/a b\n";
    assert_eq!(lint(GITLAB, job), []);
}

#[test]
fn a_gitlab_job_follows_the_rules_of_shell_scripts() {
    let job = "a:\n  before_script:\n    - cp $dir/a b\n  script:\n    - npm test || true\n    - |\n      echo a\n      cp $dir/a b\n    - 'cp $dir/a b'\n  after_script: rm -rf \"$dir/\"\n";
    let found = [
        ("unquoted-variable", 3),
        ("ignored-failure", 5),
        ("unquoted-variable", 8),
        ("unquoted-variable", 9),
        ("unsafe-delete", 10),
    ];
    assert_eq!(lint(GITLAB, job), found);
    assert_eq!(lint("ci/build.yml", job), found);
}

#[test]
fn the_items_of_a_gitlab_script_are_one_script() {
    let job = "a:\n  script:\n    - dir=build\n    # comes first\n    - cp $dir/a b\n";
    assert_eq!(lint(GITLAB, job), [("comment", 4)]);
    let jobs = "a:\n  script:\n    - dir=build\nb:\n  script:\n    - cp $dir/a b\n";
    assert_eq!(lint(GITLAB, jobs), [("unquoted-variable", 6)]);
}

#[test]
fn a_command_that_yaml_folds_is_one_line() {
    let job = "a:\n  script:\n    - npm test\n      || true\n    - >\n      cp a\n      $dir/b\n";
    assert_eq!(
        lint(GITLAB, job),
        [("ignored-failure", 4), ("unquoted-variable", 7)]
    );
}

#[test]
fn what_another_place_holds_does_not_hide_the_rest_of_a_script() {
    let job = ".c: &c echo\na:\n  script:\n    - !reference [.b, script]\n    - *c\n    - \"echo \\\"a\\\"\"\n    - cp $dir/a b\n";
    assert_eq!(lint(GITLAB, job), [("unquoted-variable", 7)]);
}

#[test]
fn only_the_script_steps_of_a_gitlab_run_are_shell() {
    let job = "a:\n  run:\n    - name: one\n      script: cp $dir/a b\n    - name: two\n      func: ./$dir/two\n      inputs:\n        text: cp $dir/a b\n        list:\n          - cp $dir/a b\n    - name: three\n      step: gitlab.com/a/b@v1\n      env:\n        A: npm test || true\n    - name: four\n      script: |\n        # why\n        npm test || true\n";
    let found = [
        ("unquoted-variable", 4),
        ("comment", 17),
        ("ignored-failure", 18),
    ];
    assert_eq!(lint(GITLAB, job), found);
    assert_eq!(lint("ci/build.yml", job), found);
}

#[test]
fn the_command_of_a_gitlab_function_is_not_a_script() {
    let function = "spec: {}\n---\nexec:\n  command:\n    - tool\n    - |\n      # A heading\n      cp $dir/a b\n";
    assert_eq!(lint("func.yml", function), []);
}

#[test]
fn a_script_key_elsewhere_is_left_alone() {
    let values = "name: a\nscript:\n  - cp $dir/a b\n";
    assert_eq!(lint("values.yaml", values), []);
}
