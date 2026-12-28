//! Only ordinary modifications to the reviewed documents may skip full CI.
//! Compile this file from the protected base, outside the proposed checkout.
#![forbid(unsafe_code)]

use std::process::{Command, Stdio};

const ALLOWED: &[&[u8]] = &[
    b"README.ko.md",
    b"README.ja.md",
    b"docs/USER-GUIDE.md",
    b"docs/USER-GUIDE.ko.md",
    b"docs/history/WINDOWS-ACCEPTANCE.md",
];

fn sha(value: &[u8]) -> bool {
    value.len() == 40 && value.iter().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
}

fn allowed_raw_diff(raw: &[u8]) -> bool {
    let Some(body) = raw.strip_suffix(&[0]) else {
        return false;
    };
    let mut fields = body.split(|byte| *byte == 0);
    let mut seen = [false; ALLOWED.len()];
    while let Some(header) = fields.next() {
        let mut parts = header.split(|byte| *byte == b' ');
        if parts.next() != Some(b":100644")
            || parts.next() != Some(b"100644")
            || !parts.next().is_some_and(sha)
            || !parts.next().is_some_and(sha)
            || parts.next() != Some(b"M")
            || parts.next().is_some()
        {
            return false;
        }
        let Some(path) = fields.next() else {
            return false;
        };
        let Some(index) = ALLOWED.iter().position(|p| *p == path) else {
            return false;
        };
        if seen[index] {
            return false;
        }
        seen[index] = true;
    }
    seen.contains(&true)
}

fn git(args: &[&str]) -> Option<Vec<u8>> {
    let result = Command::new("timeout")
        .args(["--kill-after=2s", "30s", "git"])
        .args(args)
        .stderr(Stdio::null())
        .output()
        .ok()?;
    result.status.success().then_some(result.stdout)
}

fn docs_only(base: &str, head: &str) -> bool {
    sha(base.as_bytes())
        && sha(head.as_bytes())
        && base != head
        && git(&["rev-parse", "HEAD"]).is_some_and(|v| v.trim_ascii() == head.as_bytes())
        && git(&["merge-base", "--is-ancestor", base, head]).is_some()
        && git(&[
            "diff",
            "--raw",
            "-z",
            "--no-renames",
            "--no-ext-diff",
            "--no-textconv",
            "--abbrev=40",
            base,
            head,
            "--",
        ])
        .is_some_and(|raw| allowed_raw_diff(&raw))
}

fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let result = match args.as_slice() {
        [base, head] => base
            .to_str()
            .zip(head.to_str())
            .is_some_and(|(a, b)| docs_only(a, b)),
        _ => false,
    };
    print!("{result}");
}

#[test]
fn only_distinct_regular_modifications_are_admitted() {
    let header = format!(":100644 100644 {} {} M\0", "0".repeat(40), "1".repeat(40));
    let record = format!("{header}docs/USER-GUIDE.md\0");
    assert!(allowed_raw_diff(record.as_bytes()));
    assert!(allowed_raw_diff(
        format!("{record}{header}README.ja.md\0").as_bytes()
    ));
    for path in [
        "README.md",
        "DEVELOPMENT.md",
        "DISTRIBUTION.md",
        "SAFETY.md",
        "config/tracked-documents.txt",
        "docs/other.md",
        "docs/space name.md",
        "docs/유니코드.md",
        "docs/new\nline.md",
        "-option.md",
    ] {
        assert!(
            !allowed_raw_diff(format!("{header}{path}\0").as_bytes()),
            "{path:?}"
        );
    }
    for invalid in [
        String::new(),
        header.clone(),
        record.trim_end_matches('\0').to_owned(),
        format!("{record}extra\0"),
        record.repeat(2),
        record.replacen("100644", "100755", 1),
        record.replace(" M", " A"),
        record.replace(" M", " R100"),
        record.replace(&"0".repeat(40), &"z".repeat(40)),
        record.replace(&"1".repeat(40), &"A".repeat(40)),
        record.replace(" M", " M extra"),
        record.replace(" M", "  M"),
    ] {
        assert!(!allowed_raw_diff(invalid.as_bytes()), "{invalid:?}");
    }
}
