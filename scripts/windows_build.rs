//! Host-only Cargo xwin build phases for source-built Windows VM bundles.
#![forbid(unsafe_code)]

use std::env;
use std::ffi::{OsStr, OsString};
use std::fmt::{self, Write as _};
use std::fs;
use std::io::{self, Read as _, Write as _};
use std::path::Path;
use std::process::{self, Command, Stdio};

const TARGET: &str = "x86_64-pc-windows-msvc";
const DEFAULT_RC: &str = "/usr/bin/llvm-rc-19";
const APPLICATION_ARGS: &[&str] = &[
    "xwin",
    "build",
    "--release",
    "--locked",
    "--target",
    TARGET,
    "--package",
    "darknamer-app",
    "--bin",
    "DarkReNamer",
];
const METADATA_ARGS: &[&str] = &["metadata", "--no-deps", "--format-version=1", "--locked"];

#[derive(Clone, Copy)]
enum Profile {
    Debug,
    Release,
}

impl Profile {
    fn name(self) -> &'static str {
        match self {
            Self::Debug => "debug",
            Self::Release => "release",
        }
    }
}

#[derive(Clone, Copy)]
enum TestBuild {
    Workspace,
    Focused(Profile),
    RuntimeModel,
    RefreshProfile,
    Backend,
}

impl TestBuild {
    fn parse(selector: &OsStr) -> Result<Self, String> {
        match selector.to_str() {
            Some("workspace") => Ok(Self::Workspace),
            Some("focused-debug") => Ok(Self::Focused(Profile::Debug)),
            Some("focused-release") => Ok(Self::Focused(Profile::Release)),
            Some("runtime-model") => Ok(Self::RuntimeModel),
            Some("refresh-profile") => Ok(Self::RefreshProfile),
            Some("virtual-execution") => Ok(Self::Backend),
            _ => Err("Unknown Windows build test selector.".into()),
        }
    }

    fn profile(self) -> Profile {
        match self {
            Self::Workspace => Profile::Debug,
            Self::Focused(profile) => profile,
            Self::RuntimeModel | Self::RefreshProfile | Self::Backend => Profile::Release,
        }
    }

    fn args(self) -> Vec<&'static str> {
        let mut args = vec!["xwin", "test"];
        if matches!(self.profile(), Profile::Release) {
            args.push("--release");
        }
        match self {
            Self::Workspace => args.extend(["--workspace", "--all-targets"]),
            Self::Focused(_) | Self::RuntimeModel | Self::RefreshProfile => {
                args.extend(["-p", "darknamer-app", "--lib"])
            }
            Self::Backend => {
                args.extend(["-p", "darknamer-app", "--test", "rename_windows_backend"])
            }
        }
        args.extend([
            "--all-features",
            "--locked",
            "--target",
            TARGET,
            "--no-run",
            "--message-format=json",
        ]);
        args
    }
}

fn valid_sha(value: &str) -> bool {
    value.len() == 40 && lowercase_hex(value)
}

fn git(repo: &Path, args: &[&str]) -> Result<String, String> {
    let output = Command::new("git")
        .args(args)
        .current_dir(repo)
        .stdin(Stdio::inherit())
        .stderr(Stdio::inherit())
        .output()
        .map_err(|error| format!("Could not run git {}: {error}", args.join(" ")))?;
    if !output.status.success() {
        return Err(format!(
            "git {} failed with {}.",
            args.join(" "),
            output.status
        ));
    }
    String::from_utf8(output.stdout).map_err(|_| "Git output is not UTF-8.".into())
}

fn clean(repo: &Path) -> Result<bool, String> {
    Ok(git(repo, &["status", "--porcelain"])?.trim().is_empty())
}

fn source(repo: &Path, test: TestBuild) -> Result<(), String> {
    if !clean(repo)? {
        return Err("Commit or preserve checkout changes before VM verification; results must bind a clean source SHA.".into());
    }
    let head = git(repo, &["rev-parse", "HEAD"])?;
    let sha = head.trim();
    if !valid_sha(sha) {
        return Err("Source-built checkout HEAD is invalid.".into());
    }
    println!("{sha}\n{}", test.profile().name());
    Ok(())
}

fn check_source(repo: &Path, phase: &str, expected: &OsStr) -> Result<(), String> {
    let expected = expected
        .to_str()
        .filter(|sha| valid_sha(sha))
        .ok_or("Invalid expected source SHA for Windows build.")?;
    let unchanged = git(repo, &["rev-parse", "HEAD"])?.trim() == expected;
    // Bundle creation has always collected final status even after a HEAD change.
    let is_clean = (unchanged || phase == "check-bundle") && clean(repo)?;
    if unchanged && is_clean {
        return Ok(());
    }
    Err(match phase {
        "check-build" => "Checkout changed during the build; refusing to label the bundle with a stale source SHA.",
        "check-bundle" => "Checkout changed during source-built bundle creation; refusing a stale source SHA.",
        _ => "Checkout or measurement script changed during private symbol measurement.",
    }.into())
}

fn target_directory(path: &Path, fresh: bool) -> Result<(), String> {
    let is_private_name = path
        .file_name()
        .and_then(OsStr::to_str)
        .is_some_and(|name| {
            name.starts_with(".cargo-target-") && name.len() > ".cargo-target-".len()
        });
    if !path.is_absolute() || !is_private_name {
        return Err("Cargo target directory must be an absolute private build directory.".into());
    }
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| format!("Could not inspect private Cargo target directory: {error}"))?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return Err("Cargo target directory must not be a reparse point.".into());
        }
    }
    if !metadata.is_dir() {
        return Err("Cargo target directory must be an ordinary directory.".into());
    }
    if fresh
        && fs::read_dir(path)
            .map_err(|error| format!("Could not read private Cargo target directory: {error}"))?
            .next()
            .is_some()
    {
        return Err("Cargo test target directory must be fresh and empty.".into());
    }
    Ok(())
}

fn cargo_command(repo: &Path, target: &Path, args: &[&str], rc: Option<OsString>) -> Command {
    let mut command = Command::new("cargo");
    command
        .args(args)
        .current_dir(repo)
        .env("RC", rc.unwrap_or_else(|| DEFAULT_RC.into()))
        .env("CARGO_TARGET_DIR", target);
    command
}

fn cargo(repo: &Path, target: &Path, args: &[&str]) -> Result<(), String> {
    let mut command = cargo_command(repo, target, args, env::var_os("RC"));
    // On WSL the launcher continues to own the exact Cargo PID, including
    // signal delivery and the original exit status.
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        Err(format!(
            "Could not run cargo {}: {}",
            args.join(" "),
            command.exec()
        ))
    }
    #[cfg(not(unix))]
    {
        let status = command
            .status()
            .map_err(|error| format!("Could not run cargo {}: {error}", args.join(" ")))?;
        process::exit(status.code().unwrap_or(1))
    }
}

fn lowercase_hex(value: &str) -> bool {
    value
        .bytes()
        .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

fn digest(value: &str) -> bool {
    value.len() == 64 && lowercase_hex(value)
}

fn executable_leaf(value: &str) -> bool {
    (5..=160).contains(&value.len())
        && value.as_bytes()[0].is_ascii_alphanumeric()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"_.-".contains(&byte))
        && value[value.len() - 4..].eq_ignore_ascii_case(".exe")
}

fn diagnostic_token(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"_:-".contains(&byte))
}

fn decimal(value: &str) -> Result<u32, String> {
    value
        .parse::<u32>()
        .ok()
        .filter(|parsed| parsed.to_string() == value)
        .ok_or_else(|| "Noncanonical integer in Windows build receipt.".into())
}

// Free text travels as hexadecimal UTF-16BE. The JSON format escapes every
// non-ASCII code unit, including supplementary pairs and lone surrogates.
struct ReceiptText<'a>(&'a str);

impl<'a> ReceiptText<'a> {
    fn parse(value: &'a str) -> Result<Self, String> {
        if value.len().is_multiple_of(4) && lowercase_hex(value) {
            Ok(Self(value))
        } else {
            Err("Invalid encoded text in Windows build receipt.".into())
        }
    }
}

impl fmt::Display for ReceiptText<'_> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str("\"")?;
        for start in (0..self.0.len()).step_by(4) {
            let unit = u16::from_str_radix(&self.0[start..start + 4], 16).unwrap();
            match unit {
                8 => out.write_str("\\b")?,
                9 => out.write_str("\\t")?,
                10 => out.write_str("\\n")?,
                12 => out.write_str("\\f")?,
                13 => out.write_str("\\r")?,
                34 => out.write_str("\\\"")?,
                92 => out.write_str("\\\\")?,
                0x20..=0x7e => out.write_char(char::from(u8::try_from(unit).unwrap()))?,
                _ => write!(out, "\\u{unit:04x}")?,
            }
        }
        out.write_str("\"")
    }
}

fn receipt_fields<const N: usize>(line: &str) -> Result<[&str; N], String> {
    line.split('\t')
        .collect::<Vec<_>>()
        .try_into()
        .map_err(|_| "Unexpected field count in Windows build receipt row.".into())
}

fn manifest_diagnostic(out: &mut String, build: TestBuild, fields: &[&str]) -> Result<(), String> {
    if fields.iter().any(|value| !diagnostic_token(value)) {
        return Err("Invalid Windows build diagnostic field.".into());
    }
    let profile = build.profile().name();
    match (build, fields) {
        (TestBuild::Workspace, []) => return Ok(()),
        (TestBuild::RuntimeModel, [name, scope]) => write!(
            out,
            r#",
  "diagnostic": {{
    "kind": "runtime-model-baseline",
    "test_profile": "{profile}",
    "test_name": "{name}",
    "scope": "{scope}",
    "schema_version": 1,
    "records": 183"#
        )
        .unwrap(),
        (TestBuild::RefreshProfile, [name, version, first, second]) => {
            let version = decimal(version)?;
            write!(
                out,
                r#",
  "diagnostic": {{
    "kind": "profile-refresh-stages",
    "test_profile": "{profile}",
    "test_name": "{name}",
    "record_schema_version": {version},
    "orders": [
      "{first}",
      "{second}"
    ]"#
            )
            .unwrap();
        }
        (TestBuild::Focused(_), [kind @ ("icon" | "refresh"), filter, cases @ ..])
            if matches!(cases.len(), 1 | 4) =>
        {
            write!(
                out,
                r#",
  "diagnostic": {{
    "kind": "focused-{kind}-tests",
    "test_profile": "{profile}",
    "test_filter": "{filter}","#
            )
            .unwrap();
            if let [case] = cases {
                write!(out, "\n    \"test_name\": \"{filter}{case}\"").unwrap();
            } else {
                out.push_str("\n    \"test_names\": [");
                for (index, case) in cases.iter().enumerate() {
                    if index > 0 {
                        out.push(',');
                    }
                    write!(out, "\n      \"{filter}{case}\"").unwrap();
                }
                out.push_str("\n    ]");
            }
        }
        (TestBuild::Backend, [name, count, iteration]) => {
            let count = decimal(count)?;
            let iteration = decimal(iteration)?;
            if !matches!(count, 100 | 1000 | 10000) || iteration > 5 {
                return Err("Invalid Windows build virtual execution selection.".into());
            }
            write!(
                out,
                r#",
  "diagnostic": {{
    "kind": "virtual-execution",
    "test_profile": "{profile}",
    "test_name": "{name}",
    "count": {count},
    "iteration": {iteration},
    "media": "virtual",
    "evidence_class": "virtual-execution",
    "scope": "vm-durable",
    "variant": "baseline",
    "topology": "same-parent""#
            )
            .unwrap();
        }
        _ => return Err("Unexpected Windows build diagnostic selection.".into()),
    }
    out.push_str("\n  }");
    Ok(())
}

fn manifest_json(build: TestBuild, fields: &[&str], rows: &str) -> Result<String, String> {
    let [source, lock, application, runner, options @ ..] = fields else {
        return Err("Missing Windows build manifest identity.".into());
    };
    if !valid_sha(source)
        || ![lock, application, runner]
            .into_iter()
            .all(|value| digest(value))
    {
        return Err("Invalid Windows build manifest identity.".into());
    }
    let mut out = format!(
        r#"{{
  "schema_version": 1,
  "source_sha": "{source}",
  "source_state": "clean",
  "target": "{TARGET}",
  "cargo_lock_sha256": "{lock}",
  "test_binaries": ["#
    );
    let mut previous = "";
    for line in rows.split('\n') {
        let [name, file, sha] = receipt_fields(line)?;
        if !executable_leaf(file) || !digest(sha) || file <= previous {
            return Err("Invalid or unordered Windows build test binary.".into());
        }
        let name = ReceiptText::parse(name)?;
        if !previous.is_empty() {
            out.push(',');
        }
        write!(
            out,
            r#"
    {{
      "name": {name},
      "file": "{file}",
      "sha256": "{sha}"
    }}"#
        )
        .unwrap();
        previous = file;
    }
    write!(
        out,
        r#"
  ],
  "application": {{
    "file": "DarkReNamer.exe",
    "sha256": "{application}"
  }},
  "runner": {{
    "file": "windows-vm-guest.ps1",
    "sha256": "{runner}"
  }}"#
    )
    .unwrap();
    manifest_diagnostic(&mut out, build, options)?;
    out.push_str("\n}");
    Ok(out)
}

fn guid(value: &str) -> bool {
    value.len() == 36
        && value.bytes().enumerate().all(|(index, byte)| {
            if matches!(index, 8 | 13 | 18 | 23) {
                byte == b'-'
            } else {
                byte.is_ascii_hexdigit()
            }
        })
}

fn symbols_json(build: TestBuild, fields: &[&str], rows: &str) -> Result<String, String> {
    let [source, lock, toolchain, script, manifest] = fields else {
        return Err("Unexpected Windows build symbols identity fields.".into());
    };
    if !valid_sha(source)
        || ![lock, toolchain, script, manifest]
            .into_iter()
            .all(|value| digest(value))
    {
        return Err("Invalid Windows build symbols identity.".into());
    }
    let profile = build.profile().name();
    let mut out = format!(
        r#"{{
  "schema_version": 1,
  "source_sha": "{source}",
  "source_state": "clean",
  "build_kind": "cargo-xwin-source-built",
  "target": "{TARGET}",
  "application_profile": "release",
  "test_profile": "{profile}",
  "cargo_lock_sha256": "{lock}",
  "rust_toolchain_sha256": "{toolchain}",
  "measurement_script_sha256": "{script}",
  "bundle_manifest_sha256": "{manifest}",
  "binaries": ["#
    );
    let mut previous = "";
    for line in rows.split('\n') {
        let [role, exe, pdb, measurement, exe_sha, pdb_sha, identity, age] = receipt_fields(line)?;
        let valid_role = if previous.is_empty() {
            role == "application"
        } else {
            role > previous && role.strip_prefix("test:").is_some_and(executable_leaf)
        };
        if !valid_role
            || [exe, pdb, measurement].contains(&"")
            || !digest(exe_sha)
            || !digest(pdb_sha)
            || !guid(identity)
        {
            return Err("Invalid or unordered Windows build symbol identity.".into());
        }
        let exe = ReceiptText::parse(exe)?;
        let pdb = ReceiptText::parse(pdb)?;
        let measurement = ReceiptText::parse(measurement)?;
        let age = decimal(age)?;
        if !previous.is_empty() {
            out.push(',');
        }
        write!(
            out,
            r#"
    {{
      "role": "{role}",
      "exe": {exe},
      "pdb": {pdb},
      "measurement": {measurement},
      "executable_sha256": "{exe_sha}",
      "pdb_sha256": "{pdb_sha}",
      "codeview_guid": "{identity}",
      "codeview_age": {age}
    }}"#
        )
        .unwrap();
        previous = role;
    }
    if previous == "application" {
        return Err("Windows build symbols receipt has no test binaries.".into());
    }
    out.push_str("\n  ]\n}\n");
    Ok(out)
}

fn receipt(phase: &str, selector: &OsStr, fields: &[OsString]) -> Result<(), String> {
    let build = TestBuild::parse(selector)?;
    let fields: Vec<_> = fields
        .iter()
        .map(|value| {
            value
                .to_str()
                .ok_or("Windows build receipt fields must be UTF-8.")
        })
        .collect::<Result<_, _>>()?;
    // All inputs are generated by the authenticated host. Limit even a
    // malformed invocation before expanding escaped UTF-16 in the receipt.
    const MAX_RECEIPT_INPUT: u64 = 16 * 1024 * 1024;
    let mut rows = String::new();
    io::stdin()
        .take(MAX_RECEIPT_INPUT + 1)
        .read_to_string(&mut rows)
        .map_err(|error| format!("Could not read Windows build receipt rows: {error}"))?;
    if rows.len() as u64 > MAX_RECEIPT_INPUT {
        return Err("Windows build receipt exceeds its input limit.".into());
    }
    let json = if phase == "bundle-manifest" {
        manifest_json(build, &fields, &rows)?
    } else {
        symbols_json(build, &fields, &rows)?
    };
    io::stdout()
        .write_all(json.as_bytes())
        .map_err(|error| format!("Could not write Windows build receipt: {error}"))
}

fn run(args: &[OsString]) -> Result<(), String> {
    let [phase, subject, rest @ ..] = args else {
        return Err("Missing Windows build phase or repository.".into());
    };
    if let Some(phase @ ("bundle-manifest" | "private-symbols")) = phase.to_str() {
        return receipt(phase, subject, rest);
    }
    let repo = Path::new(subject);
    match (phase.to_str(), rest) {
        (Some("source"), [selector]) => source(repo, TestBuild::parse(selector)?),
        (Some(phase @ ("check-build" | "check-bundle" | "check-symbols")), [sha]) => {
            check_source(repo, phase, sha)
        }
        (Some("test"), [target, selector]) => {
            let test = TestBuild::parse(selector)?;
            let target = Path::new(target);
            target_directory(target, true)?;
            cargo(repo, target, &test.args())
        }
        (Some(phase @ ("application" | "metadata")), [target]) => {
            let target = Path::new(target);
            target_directory(target, false)?;
            let args = if phase == "application" {
                APPLICATION_ARGS
            } else {
                METADATA_ARGS
            };
            cargo(repo, target, args)
        }
        _ => Err("Unexpected Windows build phase or arguments.".into()),
    }
}

fn main() {
    let args: Vec<_> = env::args_os().skip(1).collect();
    if let Err(error) = run(&args) {
        eprintln!("{error}");
        process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pins_windows_test_commands_and_receipt_profiles() {
        let suffix = [
            "--all-features",
            "--locked",
            "--target",
            "x86_64-pc-windows-msvc",
            "--no-run",
            "--message-format=json",
        ];
        for (mode, profile, options) in [
            ("workspace", "debug", &["--workspace", "--all-targets"][..]),
            (
                "focused-debug",
                "debug",
                &["-p", "darknamer-app", "--lib"][..],
            ),
            (
                "focused-release",
                "release",
                &["--release", "-p", "darknamer-app", "--lib"][..],
            ),
            (
                "runtime-model",
                "release",
                &["--release", "-p", "darknamer-app", "--lib"][..],
            ),
            (
                "refresh-profile",
                "release",
                &["--release", "-p", "darknamer-app", "--lib"][..],
            ),
            (
                "virtual-execution",
                "release",
                &[
                    "--release",
                    "-p",
                    "darknamer-app",
                    "--test",
                    "rename_windows_backend",
                ][..],
            ),
        ] {
            let build = TestBuild::parse(OsStr::new(mode)).unwrap();
            assert_eq!(build.profile().name(), profile, "{mode}");
            assert_eq!(
                build.args(),
                [&["xwin", "test"], options, &suffix].concat(),
                "{mode}"
            );
        }
        for mode in [
            "",
            "release",
            "other",
            "focused-debug --workspace",
            "--target-dir=/tmp",
        ] {
            assert!(TestBuild::parse(OsStr::new(mode)).is_err(), "{mode}");
        }
    }

    #[test]
    fn pins_application_metadata_and_cargo_environment() {
        assert_eq!(
            APPLICATION_ARGS,
            [
                "xwin",
                "build",
                "--release",
                "--locked",
                "--target",
                "x86_64-pc-windows-msvc",
                "--package",
                "darknamer-app",
                "--bin",
                "DarkReNamer"
            ]
        );
        assert_eq!(
            METADATA_ARGS,
            ["metadata", "--no-deps", "--format-version=1", "--locked"]
        );
        let repo = Path::new("source repo");
        let target = Path::new("private target");
        for (rc, expected) in [
            (None, "/usr/bin/llvm-rc-19"),
            (Some("".into()), ""),
            (Some("custom rc".into()), "custom rc"),
        ] {
            let command = cargo_command(repo, target, METADATA_ARGS, rc);
            assert_eq!(command.get_program(), "cargo");
            assert_eq!(command.get_current_dir(), Some(repo));
            let env: Vec<_> = command.get_envs().collect();
            assert_eq!(env.len(), 2);
            assert!(env.contains(&(OsStr::new("CARGO_TARGET_DIR"), Some(target.as_os_str()))));
            assert!(env.contains(&(OsStr::new("RC"), Some(OsStr::new(expected)))));
        }
    }

    #[test]
    fn rejects_unpinned_paths_and_revisions() {
        assert!(target_directory(Path::new(".cargo-target-relative"), true).is_err());
        assert!(target_directory(&std::env::current_dir().unwrap(), true).is_err());
        assert!(valid_sha(&"a".repeat(40)));
        for sha in [
            "A".repeat(40),
            "a".repeat(64),
            "g".repeat(40),
            "a".repeat(39),
        ] {
            assert!(!valid_sha(&sha));
        }
    }
}
