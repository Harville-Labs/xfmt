use std::time::{Duration, Instant};

use crate::support::{assert_fires, assert_silent, findings};

#[test]
fn a_module_without_a_version_is_reported() {
    let module = |lines: &str| format!("module \"a\" {{\n  {lines}\n}}\n");
    for lines in [
        "source = \"terraform-aws-modules/vpc/aws\"",
        "source = \"terraform-aws-modules/iam/aws//modules/role\"",
        "source = \"registry.example.com/a/b/c\"",
        "source = \"github.com/a/b\"",
        "source = \"git::https://a.b/c.git?ref=main\"",
        "source = \"git@github.com:a/b.git//c\"",
    ] {
        assert_fires("main.tf", "unpinned-version", &[&module(lines)]);
        assert_silent("examples/main.tf", "unpinned-version", &[&module(lines)]);
    }
    for lines in [
        "source = \"terraform-aws-modules/vpc/aws\"\n  version = \"~> 5.0\"",
        "source = \"github.com/a/b?ref=v1.2.0\"",
        "source = \"git::ssh://git@a.b/c.git?ref=0123456&depth=1\"",
        "source = \"./modules/a/b\"",
        "source = \"../a/b\"",
        "source = var.a",
        "source = \"https://a.b/c.zip\"",
    ] {
        assert_silent("main.tf", "unpinned-version", &[&module(lines)]);
    }
}

#[test]
fn a_secret_in_a_setting_is_reported() {
    assert_fires(
        "main.tf",
        "secret",
        &[
            "resource \"a\" \"b\" {\n  master_password = \"hunter22\"\n}\n",
            "variable \"db_password\" {\n  default = \"hunter22\"\n}\n",
            "provider \"a\" {\n  api_key = \"0123abcdef\"\n}\n",
        ],
    );
    assert_silent(
        "main.tf",
        "secret",
        &[
            "resource \"a\" \"b\" {\n  password = var.password\n  api_key = \"${var.key}\"\n}\n",
            "resource \"a\" \"b\" {\n  client_secret = \"fastly-api-key\"\n  api_key = \"<YOUR_KEY>\"\n}\n",
            "variable \"db_password\" {\n  description = \"hunter22\"\n  default = \"\"\n}\n",
            "resource \"a\" \"b\" {\n  password_length = \"16 or more\"\n}\n",
        ],
    );
    assert_silent(
        "tests/main.tf",
        "secret",
        &["resource \"a\" \"b\" {\n  password = \"hunter22\"\n}\n"],
    );
}

#[test]
fn broken_terraform_is_read_in_linear_time() {
    let started = Instant::now();
    for part in [
        "a {\n",
        "a = [\n",
        "a = \"${",
        "module \"a\" {\n  source = \"a/b/c\"\n}\n",
        "locals {\n  a = [for b in c : b.d]\n}\n",
        "a = b_c.d.e\n",
    ] {
        findings("main.tf", &part.repeat(5_000));
    }
    assert!(started.elapsed() < Duration::from_secs(20));
}
