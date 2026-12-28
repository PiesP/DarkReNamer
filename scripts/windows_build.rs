//! Host-only Cargo xwin build phases for source-built Windows VM bundles.
#![forbid(unsafe_code)]

use std::env;
use std::ffi::{OsStr, OsString};
use std::fs;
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
    Library(Profile),
    Backend,
}

impl TestBuild {
    fn parse(selector: &OsStr) -> Result<Self, String> {
        match selector.to_str() {
            Some("workspace") => Ok(Self::Workspace),
            Some("focused-debug") => Ok(Self::Library(Profile::Debug)),
            Some("focused-release" | "runtime-model" | "refresh-profile") => {
                Ok(Self::Library(Profile::Release))
            }
            Some("virtual-execution") => Ok(Self::Backend),
            _ => Err("Unknown Windows build test selector.".into()),
        }
    }

    fn profile(self) -> Profile {
        match self {
            Self::Workspace => Profile::Debug,
            Self::Library(profile) => profile,
            Self::Backend => Profile::Release,
        }
    }

    fn args(self) -> Vec<&'static str> {
        let mut args = vec!["xwin", "test"];
        if matches!(self.profile(), Profile::Release) {
            args.push("--release");
        }
        match self {
            Self::Workspace => args.extend(["--workspace", "--all-targets"]),
            Self::Library(_) => args.extend(["-p", "darknamer-app", "--lib"]),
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
    value.len() == 40
        && value
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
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

fn run(args: &[OsString]) -> Result<(), String> {
    let [phase, repo, rest @ ..] = args else {
        return Err("Missing Windows build phase or repository.".into());
    };
    let repo = Path::new(repo);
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
