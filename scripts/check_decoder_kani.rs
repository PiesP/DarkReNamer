#![forbid(unsafe_code)]

use std::env;
use std::fs;
use std::io::{self, BufRead, BufReader, Write};
use std::path::Path;
use std::process::{self, Command, ExitStatus, Stdio};

const VERSION: &[u8] = b"Kani Rust Verifier 0.69.0 (cargo plugin)\nCBMC 6.11.0";
const HARNESS: &str =
    "rename::file_journal::decoder_verification::decoder_take_preserves_extent_and_cursor";
const COVER_SUMMARY: &[u8] = b" ** 4 of 4 cover properties satisfied";

fn main() {
    match check() {
        Ok(code) => process::exit(code),
        Err(error) => {
            eprintln!("{error}");
            process::exit(1);
        }
    }
}

fn check() -> io::Result<i32> {
    if !cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        return Err(io::Error::other(
            "This proof is pinned to an x86_64 Linux host.",
        ));
    }
    let mut args = env::args_os().skip(1);
    let (Some(root), None) = (args.next(), args.next()) else {
        return Err(io::Error::other(
            "Usage: check_decoder_kani <repository-root>",
        ));
    };
    let root = Path::new(&root);
    let cargo = || {
        let mut command = Command::new("cargo");
        command.current_dir(root);
        command
    };

    let mut version = cargo()
        .args(["kani", "--version"])
        .stdin(Stdio::inherit())
        .stderr(Stdio::inherit())
        .output()
        .map_err(|error| {
            io::Error::other(format!("Could not run cargo kani --version: {error}"))
        })?;
    if !version.status.success() {
        return Ok(exit_code(version.status));
    }
    while version.stdout.last() == Some(&b'\n') {
        version.stdout.pop();
    }
    if version.stdout != VERSION {
        let mut stderr = io::stderr().lock();
        writeln!(
            stderr,
            "Expected Kani 0.69.0 with its bundled CBMC 6.11.0. Found:"
        )?;
        stderr.write_all(&version.stdout)?;
        writeln!(stderr)?;
        return Ok(1);
    }

    // The Kani Cargo plugin does not accept --locked. Cache the locked
    // dependencies first, run offline, and compare the exact lockfile bytes.
    let fetched = cargo()
        .args(["fetch", "--locked", "--target", "x86_64-unknown-linux-gnu"])
        .status()
        .map_err(|error| io::Error::other(format!("Could not run cargo fetch: {error}")))?;
    if !fetched.success() {
        return Ok(exit_code(fetched));
    }
    let lockfile = root.join("Cargo.lock");
    let before = fs::read(&lockfile)
        .map_err(|error| io::Error::other(format!("Could not read Cargo.lock: {error}")))?;
    let mut proof = cargo()
        .env("CARGO_NET_OFFLINE", "true")
        .args([
            "kani",
            "-p",
            "darknamer-app",
            "--lib",
            "--exact",
            "--harness",
            HARNESS,
            "--output-format",
            "terse",
        ])
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|error| io::Error::other(format!("Could not run the Kani proof: {error}")))?;
    let stdout = proof
        .stdout
        .take()
        .ok_or_else(|| io::Error::other("Kani stdout was not piped."))?;
    let covered = relay_proof(BufReader::new(stdout), io::stdout().lock());
    let status = proof.wait()?;
    let covered = covered?;
    if !status.success() {
        return Ok(exit_code(status));
    }

    let after = fs::read(lockfile).map_err(|error| {
        io::Error::other(format!(
            "Could not confirm Cargo.lock remained unchanged: {error}"
        ))
    })?;
    if before != after {
        return Err(io::Error::other("Kani changed Cargo.lock."));
    }
    if !covered {
        return Err(io::Error::other(
            "The decoder proof must reach all four cover properties.",
        ));
    }
    Ok(0)
}

fn relay_proof(mut source: impl BufRead, mut output: impl Write) -> io::Result<bool> {
    let mut covered = false;
    let mut line = Vec::new();
    while source.read_until(b'\n', &mut line)? != 0 {
        output.write_all(&line)?;
        covered |= line.strip_suffix(b"\n").unwrap_or(&line) == COVER_SUMMARY;
        line.clear();
    }
    output.flush()?;
    Ok(covered)
}

fn exit_code(status: ExitStatus) -> i32 {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            return 128 + signal;
        }
    }
    status.code().unwrap_or(1)
}

#[cfg(test)]
mod tests {
    use super::{COVER_SUMMARY, relay_proof};

    #[test]
    fn only_a_complete_cover_line_qualifies_and_output_is_preserved() -> std::io::Result<()> {
        for (before, after, expected) in [
            ("", "", true),
            ("diagnostics\n", "\nmore output\n", true),
            ("prefix", "\n", false),
            ("", " (partial)\n", false),
            ("", "\r\n", false),
        ] {
            let input = [before.as_bytes(), COVER_SUMMARY, after.as_bytes()].concat();
            let mut output = Vec::new();
            assert_eq!(relay_proof(input.as_slice(), &mut output)?, expected);
            assert_eq!(output, input);
        }
        Ok(())
    }
}
