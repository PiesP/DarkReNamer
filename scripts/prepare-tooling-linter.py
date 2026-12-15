#!/usr/bin/env python3
"""Stage one reviewed tooling linter in a fresh directory."""

import argparse
import hashlib
import io
import platform
import re
import shutil
import stat
import sys
import tarfile
import zipfile
from http.client import HTTPException
from pathlib import Path
from typing import NamedTuple
from urllib.request import urlopen


class Release(NamedTuple):
    url: str
    sha256: str
    size: int


# Reviewed versioned GitHub release assets. Update the URL, digest, and size together.
RELEASES = {
    "ruff": Release(
        "https://github.com/astral-sh/ruff/releases/download/0.17.7/ruff-x86_64-unknown-linux-gnu.tar.gz",
        "1dedddb9cf7cf14b1e15192a5b8fc916a0fcab9517ada3a1a861f9cbcdd3a3cf",
        10_328_585,
    ),
    "psscriptanalyzer": Release(
        "https://github.com/PowerShell/PSScriptAnalyzer/releases/download/1.25.0/PSScriptAnalyzer.1.25.0.nupkg",
        "14e634c828eb98efb9f40b2918ba90f139ed5eccdf663a2a747736d996995d60",
        14_658_674,
    ),
}


def require_supported_host(tool: str) -> None:
    machine = platform.machine().lower()
    if tool == "ruff":
        if sys.platform != "linux" or machine != "x86_64" or platform.libc_ver()[0] != "glibc":
            raise ValueError("Ruff preparation requires a Linux x86-64 glibc host")
    elif sys.platform != "win32" or machine != "amd64":
        raise ValueError("PSScriptAnalyzer preparation requires a Windows x64 host")


def verified_bytes(release: Release, archive: Path | None) -> bytes:
    source = archive.open("rb") if archive is not None else urlopen(release.url, timeout=60)
    with source:
        data = source.read(release.size + 1)
    if len(data) != release.size or hashlib.sha256(data).hexdigest() != release.sha256:
        raise ValueError("Archive size or SHA-256 mismatch")
    return data


def stage_ruff(data: bytes, destination: Path) -> Path:
    output = destination / "ruff"
    with tarfile.open(fileobj=io.BytesIO(data), mode="r:gz") as package:
        expected = "ruff-x86_64-unknown-linux-gnu/ruff"
        matches = [member for member in package if member.name == expected]
        if len(matches) != 1 or not matches[0].isfile():
            raise ValueError(f"Expected exactly one regular {expected} file")
        with package.extractfile(matches[0]) as source, output.open("xb") as target:
            shutil.copyfileobj(source, target)
    output.chmod(0o700)
    return output


def stage_psscriptanalyzer(data: bytes, destination: Path) -> Path:
    module = destination / "PSScriptAnalyzer"
    reserved_stem = r"CON|PRN|AUX|NUL|COM[1-9]|LPT[1-9]"
    with zipfile.ZipFile(io.BytesIO(data)) as package:
        required = {
            "PSScriptAnalyzer.psd1",
            "PSScriptAnalyzer.psm1",
            "PSv7/Microsoft.Windows.PowerShell.ScriptAnalyzer.dll",
        }
        if not required.issubset(package.namelist()):
            raise ValueError("PSScriptAnalyzer archive is missing required module files")
        for member in package.infolist():
            parts = member.orig_filename.split("/")
            # The reviewed nupkg has only regular files with portable names.
            if (
                any(
                    not re.fullmatch(r"[A-Za-z0-9_.\[\]-]+", part)
                    or part.endswith(".")
                    or re.fullmatch(reserved_stem, part.split(".")[0], re.IGNORECASE)
                    for part in parts
                )
                or stat.S_IFMT(member.external_attr >> 16) not in (0, stat.S_IFREG)
            ):
                raise ValueError(f"Unexpected PSScriptAnalyzer archive entry: {member.orig_filename!r}")
            output = module.joinpath(*parts)
            output.parent.mkdir(parents=True, exist_ok=True)
            with package.open(member) as source, output.open("xb") as target:
                shutil.copyfileobj(source, target)
    return module / "PSScriptAnalyzer.psd1"


def prepare(tool: str, destination: Path, archive: Path | None) -> Path:
    require_supported_host(tool)
    destination = destination.parent.resolve(strict=True) / destination.name
    if "\n" in str(destination) or "\r" in str(destination):
        raise ValueError("Destination must fit on a single output line")
    destination.mkdir(mode=0o700)
    try:
        data = verified_bytes(RELEASES[tool], archive)
        if tool == "ruff":
            return stage_ruff(data, destination)
        return stage_psscriptanalyzer(data, destination)
    except BaseException:
        shutil.rmtree(destination)
        raise


def main() -> int:
    if sys.version_info < (3, 11) or not sys.flags.isolated:
        print("Use Python 3.11 or newer with -I", file=sys.stderr)
        return 1
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--tool", choices=RELEASES, required=True)
    parser.add_argument("--destination", type=Path, required=True)
    parser.add_argument("--archive", type=Path, help="Use a local copy of the reviewed archive")
    args = parser.parse_args()
    try:
        output = prepare(args.tool, args.destination, args.archive)
    except (OSError, ValueError, HTTPException, tarfile.TarError, zipfile.BadZipFile) as error:
        print(f"Linter preparation failed: {error}", file=sys.stderr)
        return 1
    print(output)
    return 0


if __name__ == "__main__":
    sys.exit(main())
