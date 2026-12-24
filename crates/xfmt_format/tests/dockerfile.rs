#![allow(clippy::unwrap_used)]

mod common;

use std::time::Instant;

use common::{file_formats, format_file};

#[track_caller]
fn formats(source: &str, expected: &str) {
    file_formats("Dockerfile", source, expected);
}

#[track_caller]
fn stays(source: &str) {
    formats(source, source);
}

#[test]
fn instructions_are_in_uppercase_with_one_space_after_them() {
    formats(
        "from  --platform=$A   golang:1  as  build\n  copy a   b  /c/  \nexpose  80   81",
        "FROM --platform=$A golang:1 AS build\nCOPY a b /c/\nEXPOSE 80 81\n",
    );
    formats(
        "onbuild   run  a  b\nhealthcheck  --interval=5s   cmd  a\nhealthcheck none\n",
        "ONBUILD RUN a  b\nHEALTHCHECK --interval=5s CMD a\nHEALTHCHECK NONE\n",
    );
}

#[test]
fn spaces_that_could_mean_something_stay() {
    stays("RUN echo   a  \"b   c\"\nWORKDIR /a   b\nENV A b   c\nENV D=1   E=\"f   g\"\n");
    stays("COPY \"a   b\" /c\n");
}

#[test]
fn a_list_takes_one_form_and_a_broken_one_stays() {
    formats(
        "CMD [ \"a\" ,\"b \\\" , c\",\"d\" ]\nRUN [\"a\",\"b\"]\nCOPY [\"a b\",\"/c\"]\nENTRYPOINT [ ]\n",
        "CMD [\"a\", \"b \\\" , c\", \"d\"]\nRUN [\"a\", \"b\"]\nCOPY [\"a b\", \"/c\"]\nENTRYPOINT []\n",
    );
    stays("CMD [ 'a' ,\"b\"]\nCMD [ \"a\",]\nCMD [ \"\\x\" ]\n");
}

#[test]
fn continued_lines_are_one_level_deep_and_deeper_ones_go_in_by_whole_levels() {
    formats(
        "RUN a \\\n && b \\\n      c \\\n         d \\\n && e\n",
        "RUN a \\\n    && b \\\n        c \\\n            d \\\n    && e\n",
    );
    formats(
        "RUN a \\\n  && b\\\n\t--c   \\\n  && d\n",
        "RUN a \\\n    && b \\\n        --c \\\n    && d\n",
    );
    formats(
        "RUN a \\\n&& b \\\n  c\n",
        "RUN a \\\n    && b \\\n        c\n",
    );
    formats(
        "RUN a; \\\n\t\\\n\tif b; then \\\n\t\tc; \\\n\tfi\n",
        "RUN a; \\\n    \\\n    if b; then \\\n        c; \\\n    fi\n",
    );
    formats(
        "ENV A=1 \\\n B=2\nCMD [\"a\", \\\n     \"b  c\"]\n",
        "ENV A=1 \\\n    B=2\nCMD [\"a\", \\\n    \"b  c\"]\n",
    );
}

#[test]
fn a_continued_line_inside_quotes_or_a_word_keeps_its_spaces() {
    stays("RUN sh -c ' \\\n  a   \\\n' \\\n    && b\n");
    stays("RUN ab\\\ncd\n");
    stays("ENV A b \\\n  c\n");
    formats(
        "RUN a=\"$( \\\n  b \"c \\\n d\" \\\n  )\"\n",
        "RUN a=\"$( \\\n    b \"c \\\n d\" \\\n    )\"\n",
    );
}

#[test]
fn a_command_for_another_shell_keeps_its_lines() {
    stays("FROM a\nSHELL [\"powershell\", \"-c\"]\nRUN a \\\n  b\n");
    stays("FROM mcr.microsoft.com/windows/servercore:1\nRUN a \\\n  b\n");
    formats(
        "FROM a\nSHELL [\"/bin/bash\", \"-c\"]\nRUN a \\\n  b\n",
        "FROM a\nSHELL [\"/bin/bash\", \"-c\"]\nRUN a \\\n    b\n",
    );
    formats(
        "# escape=`\nFROM a\nRUN b `\n  c\\\n",
        "# escape=`\nFROM a\nRUN b `\n  c\\\n",
    );
}

#[test]
fn a_heredoc_keeps_its_text() {
    formats(
        "run  <<EOF   cat  >  /a\n  from   b  \nEOF\ncopy  <<-\"A\"   <<B /c/\n\tx\n\tA\ny\nB\nfrom d",
        "RUN <<EOF   cat  >  /a\n  from   b  \nEOF\nCOPY <<-\"A\"   <<B /c/\n\tx\n\tA\ny\nB\nFROM d\n",
    );
    formats("RUN a <<< b\nfrom c\n", "RUN a <<< b\nFROM c\n");
}

#[test]
fn comments_and_blank_lines_keep_their_place() {
    formats(
        "\n\n  # a  \n\n\n\n\nFROM b\nRUN c \\\n\n# d\n  e \\\n  # f\n",
        "# a\n\n\nFROM b\nRUN c \\\n    # d\n    e\n# f\n",
    );
    formats("", "");
}

#[test]
fn a_comment_never_becomes_a_setting_of_the_build() {
    stays("\n# escape=`\nFROM a\n");
    formats("   # escape=`\nFROM a\n", " # escape=`\nFROM a\n");
    stays("# syntax=docker/dockerfile:1\n# escape=`\n\nFROM a\n");
}

#[test]
fn a_file_that_is_not_understood_is_refused() {
    for source in [
        "FROMM a\n",
        "RUN\\\na\n",
        "...\n",
        "RUN <<EOF\na\n",
        "é\n",
        "\\\n",
    ] {
        assert!(format_file("Dockerfile", source).is_err(), "{source:?}");
    }
    let problem = format_file("Dockerfile", "{{ if a }}\nFROM b\n").unwrap_err();
    assert!(problem.is_intended());
}

#[test]
fn every_name_of_a_dockerfile_is_known() {
    for name in [
        "Dockerfile",
        "Containerfile",
        "Dockerfile.dev",
        "Containerfile.prod",
        "api.Dockerfile",
        "api.dockerfile",
    ] {
        file_formats(name, "from a\n", "FROM a\n");
    }
    for name in ["Dockerfile.dockerignore", "Dockerfile.j2", "Dockerfiles"] {
        assert!(xfmt_syntax::for_path(name.as_ref()).is_none(), "{name}");
    }
    let (_, syntax) = xfmt_syntax::for_path("Dockerfile.py".as_ref()).unwrap();
    assert_eq!(syntax.name, "Python");
}

#[test]
fn hostile_input_takes_linear_time_and_bounded_stack() {
    let many = 50_000;
    let sources = [
        format!("RUN {}", "a \\\n".repeat(many)),
        format!("RUN {}", "$(".repeat(many)),
        format!("RUN {}", "\"$(".repeat(many)),
        format!("RUN a \\\n{}b\n", "# c\n".repeat(many)),
        format!("RUN {}", "<<A ".repeat(many)),
        format!("RUN {}\n{}", "<<A ".repeat(many), "A\n".repeat(many)),
        format!("CMD [{}\"a\"]", "\"a\" , ".repeat(many)),
        format!("COPY {}", "a  ".repeat(many)),
        format!("ENV {}", "a=\" ".repeat(many)),
        "run a\n".repeat(many),
        "\n# a\n".repeat(many),
        format!("FROM a\n{}", "--".repeat(many)),
        format!("RUN {}", "--a ".repeat(many)),
    ];
    for source in sources {
        let start = Instant::now();
        let _ = format_file("Dockerfile", &source);
        let shown = &source[..12];
        assert!(start.elapsed().as_secs() < 5, "{shown} took too long");
    }
}
