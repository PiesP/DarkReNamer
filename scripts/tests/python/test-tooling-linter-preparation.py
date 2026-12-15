#!/usr/bin/env python3
"""Offline tests for the pinned tooling linter preparation command."""

import hashlib
import importlib.util
import io
import os
import stat
import sys
import tarfile
import tempfile
import unittest
import zipfile
from pathlib import Path
from unittest import mock

SCRIPT = Path(__file__).resolve().parents[2] / "prepare-tooling-linter.py"
SPEC = importlib.util.spec_from_file_location("prepare_tooling_linter", SCRIPT)
if SPEC is None or SPEC.loader is None:
    raise RuntimeError("Could not load linter preparation command")
preparation = importlib.util.module_from_spec(SPEC)
with mock.patch.object(sys, "dont_write_bytecode", True):
    SPEC.loader.exec_module(preparation)


def ruff_fixture() -> bytes:
    content = b"synthetic binary"
    data = io.BytesIO()
    with tarfile.open(fileobj=data, mode="w:gz") as package:
        member = tarfile.TarInfo("ruff-x86_64-unknown-linux-gnu/ruff")
        member.size = len(content)
        package.addfile(member, io.BytesIO(content))
    return data.getvalue()


def module_fixture(**extra: bytes) -> bytes:
    data = io.BytesIO()
    with zipfile.ZipFile(data, mode="w") as package:
        package.writestr("PSScriptAnalyzer.psd1", b"synthetic manifest")
        package.writestr("PSScriptAnalyzer.psm1", b"synthetic module")
        package.writestr("PSv7/Microsoft.Windows.PowerShell.ScriptAnalyzer.dll", b"synthetic assembly")
        for name, content in extra.items():
            package.writestr(name, content)
    return data.getvalue()


class PreparationTests(unittest.TestCase):
    def setUp(self) -> None:
        temporary = self.enterContext(tempfile.TemporaryDirectory())
        self.root = Path(temporary).resolve()
        self.archive = self.root / "asset"
        self.output = self.root / "staged tools"
        self.enterContext(mock.patch.object(preparation, "require_supported_host"))
        self.download = self.enterContext(
            mock.patch.object(preparation, "urlopen", side_effect=AssertionError("Unexpected network access"))
        )

    def pin_fixture(self, tool: str, data: bytes) -> None:
        release = preparation.RELEASES[tool]._replace(
            sha256=hashlib.sha256(data).hexdigest(), size=len(data)
        )
        self.enterContext(mock.patch.dict(preparation.RELEASES, {tool: release}))

    def test_stages_only_ruff_from_verified_local_bytes(self) -> None:
        data = ruff_fixture()
        self.pin_fixture("ruff", data)
        self.archive.write_bytes(data)
        path = preparation.prepare("ruff", self.output, self.archive)
        self.assertEqual(path, self.output / "ruff")
        self.assertEqual(path.read_bytes(), b"synthetic binary")
        self.assertEqual(list(self.output.iterdir()), [path])
        if os.name == "posix":
            self.assertEqual(stat.S_IMODE(self.output.stat().st_mode), 0o700)
            self.assertEqual(stat.S_IMODE(path.stat().st_mode), 0o700)
        self.download.assert_not_called()

    def test_stages_module_manifest_and_nested_files_from_verified_local_bytes(self) -> None:
        data = module_fixture(**{"Settings/core-6.1.0-windows.json": b"synthetic profile"})
        self.pin_fixture("psscriptanalyzer", data)
        self.archive.write_bytes(data)
        path = preparation.prepare("psscriptanalyzer", self.output, self.archive)
        self.assertEqual(path, self.output / "PSScriptAnalyzer" / "PSScriptAnalyzer.psd1")
        self.assertEqual(path.read_bytes(), b"synthetic manifest")
        self.assertEqual(
            (path.parent / "Settings/core-6.1.0-windows.json").read_bytes(), b"synthetic profile"
        )
        self.assertEqual(self.archive.read_bytes(), data)
        self.download.assert_not_called()

    def test_download_uses_only_the_selected_pin(self) -> None:
        data = ruff_fixture()
        self.pin_fixture("ruff", data)
        self.download.side_effect = None
        self.download.return_value = io.BytesIO(data)
        path = preparation.prepare("ruff", self.output, None)
        self.assertEqual(path.read_bytes(), b"synthetic binary")
        self.download.assert_called_once_with(preparation.RELEASES["ruff"].url, timeout=60)

    def test_rejects_missing_corrupt_and_incomplete_bytes_before_extraction(self) -> None:
        data = ruff_fixture()
        self.pin_fixture("ruff", data)
        with mock.patch.object(preparation, "stage_ruff") as extract:
            with self.assertRaises(FileNotFoundError):
                preparation.prepare("ruff", self.output, self.archive)
            self.assertFalse(self.output.exists())
            for damaged in (bytes([data[0] ^ 1]) + data[1:], data[:-1], data + b"x"):
                with self.subTest(size=len(damaged)):
                    self.archive.write_bytes(damaged)
                    with self.assertRaisesRegex(ValueError, "SHA-256 mismatch"):
                        preparation.prepare("ruff", self.output, self.archive)
                    self.assertFalse(self.output.exists())
            extract.assert_not_called()
        self.download.assert_not_called()

    def test_requires_new_destination(self) -> None:
        self.output.mkdir()
        sentinel = self.output / "existing"
        sentinel.write_bytes(b"keep")
        with self.assertRaises(FileExistsError):
            preparation.prepare("psscriptanalyzer", self.output, None)
        self.assertEqual(sentinel.read_bytes(), b"keep")
        self.download.assert_not_called()

    def test_rejects_module_without_manifest_and_cleans_owned_output(self) -> None:
        data = io.BytesIO()
        with zipfile.ZipFile(data, mode="w") as package:
            package.writestr("PSScriptAnalyzer.psm1", b"synthetic module")
        self.pin_fixture("psscriptanalyzer", data.getvalue())
        self.archive.write_bytes(data.getvalue())
        with self.assertRaisesRegex(ValueError, "missing required module files"):
            preparation.prepare("psscriptanalyzer", self.output, self.archive)
        self.assertFalse(self.output.exists())

    def test_rejects_nonportable_member_and_cleans_partial_output(self) -> None:
        data = module_fixture(**{"Settings/profile.json:stream": b"invalid name"})
        self.pin_fixture("psscriptanalyzer", data)
        self.archive.write_bytes(data)
        with self.assertRaisesRegex(ValueError, "Unexpected PSScriptAnalyzer archive entry"):
            preparation.prepare("psscriptanalyzer", self.output, self.archive)
        self.assertFalse(self.output.exists())


class HostTests(unittest.TestCase):
    def test_rejects_cross_platform_and_arm64_requests(self) -> None:
        for tool, system, machine in (
            ("ruff", "win32", "AMD64"),
            ("psscriptanalyzer", "linux", "x86_64"),
            ("ruff", "linux", "aarch64"),
            ("psscriptanalyzer", "win32", "ARM64"),
        ):
            with (
                self.subTest(tool=tool, platform=system, machine=machine),
                mock.patch.object(sys, "platform", system),
                mock.patch.object(preparation.platform, "machine", return_value=machine),
                self.assertRaisesRegex(ValueError, "preparation requires"),
            ):
                preparation.require_supported_host(tool)


if __name__ == "__main__":
    unittest.main()
