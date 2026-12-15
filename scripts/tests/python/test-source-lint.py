#!/usr/bin/env python3
"""Run the native linter against the tracked tooling sources on this host."""

import os
import subprocess
import sys
import tempfile
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parents[2]
ROOT = SCRIPTS.parent


def prepare(tool: str, scratch: Path) -> Path:
    if os.environ.get("GITHUB_ACTIONS") == "true":
        preparer = Path(os.environ["DARKRENAMER_LINT_PREPARER"])
    else:
        preparer = SCRIPTS / "prepare-tooling-linter.py"
    command = [
        sys.executable,
        "-I",
        str(preparer),
        "--tool",
        tool,
        "--destination",
        str(scratch / "tool"),
    ]
    if archive := os.environ.get("DARKRENAMER_LINT_ARCHIVE"):
        command.extend(["--archive", archive])
    return Path(subprocess.check_output(command, text=True).strip())


def check(command: list[str], files: list[str], expected_error: str = "") -> None:
    result = subprocess.run(
        [*command, *files],
        cwd=ROOT,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
    )
    if expected_error:
        if result.returncode == 1 and expected_error in result.stdout:
            print(f"Rejected lint control at {expected_error.rstrip()}")
            return
        raise RuntimeError(f"Missing {expected_error} rejection: {result.stdout}")
    print(result.stdout, end="")
    if result.returncode:
        raise SystemExit(result.returncode)


def main() -> None:
    windows = sys.platform == "win32"
    patterns = ["scripts/*.ps1", "scripts/*.psm1"] if windows else ["scripts/*.py"]
    paths = subprocess.check_output(
        ["git", "ls-files", "-z", "--", *patterns], cwd=ROOT
    )
    files = [os.fsdecode(path) for path in paths.split(b"\0") if path]
    if not files:
        raise RuntimeError("No tracked tooling sources found")
    with tempfile.TemporaryDirectory(prefix="darkrenamer-lint-") as directory:
        scratch = Path(directory)
        if windows:
            manifest = prepare("psscriptanalyzer", scratch)
            command = [
                "pwsh",
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-File",
                str(SCRIPTS / "tests/support/lint-powershell.ps1"),
                str(manifest),
            ]
            bad = scratch / "invalid.ps1"
            bad.write_text("Write-Output 1 " + chr(96) + "  \n", encoding="utf-8")
            check(command, [str(bad)], "invalid.ps1:1: PSMisleadingBacktick ")
        else:
            ruff = prepare("ruff", scratch)
            command = [
                str(ruff),
                "check",
                "--isolated",
                "--no-cache",
                "--ignore-noqa",
                "--target-version",
                "py311",
                "--select",
                "F821,F822,F823",
                "--output-format",
                "concise",
            ]
            bad = scratch / "invalid.py"
            bad.write_text("print(unknown_name)  # noqa\n", encoding="utf-8")
            check(command, [str(bad)], "invalid.py:1:7: F821 ")
        check(command, files)
        print(
            f"Lint passed for {len(files)} tracked files matching {', '.join(patterns)}"
        )


if __name__ == "__main__":
    main()
