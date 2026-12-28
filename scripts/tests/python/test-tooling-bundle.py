#!/usr/bin/env python3
"""End-to-end checks for public CLI pins and staged module closures."""

from __future__ import annotations

import hashlib
import json
import os
from pathlib import Path
from tooling_test_paths import REPOSITORY_ROOT
import runpy
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

import tooling_bootstrap
from darkrenamer_tooling.contracts import tooling
from darkrenamer_tooling.evidence.errors import EvidenceError


REPOSITORY = REPOSITORY_ROOT
MANIFEST = REPOSITORY / "config" / "tooling-bundle.json"
ENTRYPOINTS = {
    "test-windows-vm.py": "vm-launcher",
    "run-gui-regression.py": "vm-gui",
    "run-vm-automated-campaign.py": "campaign-runner",
    "validate-gui-regression-evidence.py": "evidence-gui",
    "validate-vm-automated-evidence.py": "evidence-cli",
    "validate-vm-automated-authority.py": "contracts-authority",
    "validate-retained-root-proof.py": "contracts-retained-disposition",
}


class ToolingBundleTests(unittest.TestCase):
    def verified(self, role: str):
        data = MANIFEST.read_bytes()
        return tooling_bootstrap.verify_tooling(
            root=REPOSITORY,
            manifest_location="config/tooling-bundle.json",
            expected_manifest_sha256=hashlib.sha256(data).hexdigest(),
            mode="checkout",
            required_roles=(role,),
        )

    def stage(self, root: Path, name: str, role: str) -> Path:
        tooling.stage_verified_tooling(self.verified(role), root)
        entrypoint = root / name
        shutil.copyfile(REPOSITORY / "scripts" / name, entrypoint)
        return entrypoint

    def staged_record(self, root: Path) -> dict[str, object]:
        self.stage(root, "test-windows-vm.py", "vm-launcher")
        return json.loads((root / tooling.RECORD_NAME).read_bytes())

    def write_record(self, root: Path, record: dict[str, object]) -> None:
        (root / tooling.RECORD_NAME).write_text(
            json.dumps(record, sort_keys=True, separators=(",", ":")) + "\n",
            encoding="utf-8",
        )

    def test_every_public_cli_runs_from_its_flat_verified_bundle(self) -> None:
        for name, role in ENTRYPOINTS.items():
            with self.subTest(name=name), tempfile.TemporaryDirectory() as directory:
                root = Path(directory)
                entrypoint = self.stage(root, name, role)
                bundled = subprocess.run(
                    [sys.executable, str(entrypoint), "--help"],
                    check=True, capture_output=True,
                )
                checkout = subprocess.run(
                    [sys.executable, str(REPOSITORY / "scripts" / name), "--help"],
                    check=True, capture_output=True,
                )
                self.assertEqual(bundled.stdout, checkout.stdout)
                self.assertEqual(bundled.stderr, checkout.stderr)
                self.assertIn("tooling-bundle.json", tooling.staged_tooling_files(root))
                self.assertIn("tooling-loader.py", tooling.staged_tooling_files(root))

    def test_owned_cleanup_verifier_loads_from_its_verified_closure(self) -> None:
        verified = self.verified("contracts-owned-cleanup")
        roles = {entry.role for entry in verified.entries}
        self.assertIn("campaign-planning", roles)
        self.assertNotIn("vm-launcher", roles)
        code = """
import hashlib
from pathlib import Path
import sys
sys.path.insert(0, sys.argv[1])
import tooling_bootstrap
root = Path(sys.argv[1]).parent
manifest = root / 'config/tooling-bundle.json'
verified = tooling_bootstrap.verify_tooling(
    root=root, manifest_location='config/tooling-bundle.json',
    expected_manifest_sha256=hashlib.sha256(manifest.read_bytes()).hexdigest(),
    mode='checkout', required_roles=('contracts-owned-cleanup',),
)
with verified.importer() as imports:
    module = imports.import_role('contracts-owned-cleanup')
    assert callable(module.verify_preserved_owned_cleanup)
"""
        subprocess.run([sys.executable, "-I", "-c", code, str(REPOSITORY / "scripts")],
                       check=True, capture_output=True)

    def test_campaign_closure_loads_shared_helpers_without_diagnostic_gui(self) -> None:
        verified = self.verified("campaign-runner")
        roles = {entry.role for entry in verified.entries}
        self.assertIn("vm-connection", roles)
        self.assertIn("formats-png", roles)
        self.assertNotIn("vm-gui", roles)
        code = """
import hashlib
from pathlib import Path
import sys
sys.path.insert(0, sys.argv[1])
import tooling_bootstrap
root = Path(sys.argv[1]).parent
manifest = root / 'config/tooling-bundle.json'
verified = tooling_bootstrap.verify_tooling(
    root=root, manifest_location='config/tooling-bundle.json',
    expected_manifest_sha256=hashlib.sha256(manifest.read_bytes()).hexdigest(),
    mode='checkout', required_roles=('campaign-runner',),
)
with verified.importer() as imports:
    campaign = imports.import_role('campaign-runner')
    assert campaign.vm_connection.__name__ == 'darkrenamer_tooling.vm.connection'
    assert 'darkrenamer_tooling.vm.gui' not in sys.modules
"""
        subprocess.run([sys.executable, "-I", "-c", code, str(REPOSITORY / "scripts")],
                       check=True, capture_output=True)
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            self.stage(root, "run-vm-automated-campaign.py", "campaign-runner")
            self.assertTrue((root / "tooling-vm-connection.py").is_file())
            self.assertFalse((root / "tooling-vm-gui.py").exists())

    def test_public_cli_rejects_tampered_manifest_and_loader_before_import(self) -> None:
        for target in ("tooling-bundle.json", "tooling-loader.py"):
            with self.subTest(target=target), tempfile.TemporaryDirectory() as directory:
                root = Path(directory)
                entrypoint = self.stage(root, "test-windows-vm.py", "vm-launcher")
                with (root / target).open("ab") as stream:
                    stream.write(b"\n# tampered\n")
                completed = subprocess.run(
                    [sys.executable, str(entrypoint), "--help"], capture_output=True
                )
                self.assertEqual(completed.returncode, 1)
                self.assertNotIn(b"usage:", completed.stdout)

    def test_staged_reader_rejects_malformed_and_oversized_records(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            self.staged_record(root)
            (root / tooling.RECORD_NAME).write_bytes(b"{not-json")
            with self.assertRaisesRegex(EvidenceError, "malformed"):
                tooling.staged_tooling_files(root)

        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            self.staged_record(root)
            with mock.patch.object(tooling, "MAX_MANIFEST_BYTES", 32):
                with self.assertRaisesRegex(EvidenceError, "exceeds its bound"):
                    tooling.staged_tooling_files(root)

    def test_staged_reader_rejects_corrupt_and_oversized_modules(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            record = self.staged_record(root)
            name = record["modules"][0]["file"]
            with (root / name).open("ab") as stream:
                stream.write(b"tampered")
            with self.assertRaisesRegex(EvidenceError, "differs from its record"):
                tooling.staged_tooling_files(root)

        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            record = self.staged_record(root)
            row = record["modules"][0]
            row["size"] = 8
            row["sha256"] = hashlib.sha256((root / row["file"]).read_bytes()[:8]).hexdigest()
            record["modules"] = [row]
            self.write_record(root, record)
            with mock.patch.object(tooling, "MAX_MODULE_BYTES", 8):
                with self.assertRaisesRegex(EvidenceError, "exceeds its bound"):
                    tooling.staged_tooling_files(root)

    def test_staged_reader_rejects_nonportable_flat_names(self) -> None:
        unsafe = (
            "folder\\module.py",
            "module.py:stream",
            "CON.py",
            "..",
            "module.py.",
            "MODULE~1.PY",
        )
        for name in unsafe:
            with self.subTest(name=name), tempfile.TemporaryDirectory() as directory:
                root = Path(directory)
                record = self.staged_record(root)
                record["modules"][0]["file"] = name
                self.write_record(root, record)
                with self.assertRaisesRegex(EvidenceError, "filename"):
                    tooling.staged_tooling_files(root)

    def test_staged_reader_rejects_linked_modules(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            record = self.staged_record(root)
            name = record["modules"][0]["file"]
            path = root / name
            path.unlink()
            path.symlink_to(tooling.MANIFEST_NAME)
            with self.assertRaisesRegex(EvidenceError, "safely read|ordinary file"):
                tooling.staged_tooling_files(root)

    def test_public_clis_isolate_adjacent_and_pythonpath_imports(self) -> None:
        for location in ("adjacent", "pythonpath"):
            for name, role in ENTRYPOINTS.items():
                with self.subTest(location=location, command=name), tempfile.TemporaryDirectory() as directory:
                    root = Path(directory)
                    bundle = root / "bundle"
                    bundle.mkdir()
                    entrypoint = self.stage(bundle, name, role)
                    shadow = bundle if location == "adjacent" else root / "shadow"
                    shadow.mkdir(exist_ok=True)
                    marker = root / "unexpected-import"
                    for module in ("hashlib", "dataclasses", "subprocess", "argparse"):
                        (shadow / (module + ".py")).write_text(
                            f"open({str(marker)!r}, 'w').write('executed')\n"
                            "raise RuntimeError('unregistered import executed')\n"
                        )
                    environment = dict(os.environ, PYTHONPATH=str(shadow))
                    completed = subprocess.run(
                        [sys.executable, str(entrypoint), "--help"],
                        cwd=shadow, env=environment, capture_output=True,
                    )
                    self.assertEqual(completed.returncode, 0, completed.stderr.decode())
                    self.assertIn(b"usage:", completed.stdout)
                    self.assertFalse(marker.exists(), "Unregistered Python code executed.")

    def test_isolated_invocations_ignore_python_startup_hooks(self) -> None:
        for name, role in ENTRYPOINTS.items():
            with self.subTest(command=name), tempfile.TemporaryDirectory() as directory:
                root = Path(directory)
                bundle = root / "bundle"
                bundle.mkdir()
                entrypoint = self.stage(bundle, name, role)
                shadow = root / "startup"
                shadow.mkdir()
                marker = root / "unexpected-startup"
                (shadow / "sitecustomize.py").write_text(
                    f"open({str(marker)!r}, 'w').write('executed')\n"
                )
                completed = subprocess.run(
                    [sys.executable, "-I", str(entrypoint), "--help"],
                    env=dict(os.environ, PYTHONPATH=str(shadow)), capture_output=True,
                )
                self.assertEqual(completed.returncode, 0, completed.stderr.decode())
                self.assertFalse(marker.exists(), "Python startup hook executed.")

    def test_vm_launcher_stages_the_complete_powershell_runtime(self) -> None:
        verified = self.verified("vm-launcher")
        powershell = {row["role"] for row in json.loads(MANIFEST.read_bytes())["modules"]
                      if row["kind"] == "powershell"}
        self.assertIn("powershell-controller-entry", powershell)
        self.assertTrue(powershell.issubset({entry.role for entry in verified.entries}))
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            tooling.stage_verified_tooling(verified, root)
            staged = set(tooling.staged_tooling_files(root))
            for entry in verified.entries:
                if entry.role in powershell:
                    self.assertIn(entry.bundle, staged)
                    self.assertEqual((root / entry.bundle).read_bytes(), verified.bytes_for_role(entry.role))

    def test_generator_requires_complete_registered_powershell_tree(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            shutil.copytree(REPOSITORY / "scripts", root / "scripts",
                            ignore=shutil.ignore_patterns("__pycache__"))
            shutil.copytree(REPOSITORY / "config", root / "config")
            powershell = root / "scripts/modules/powershell"
            extra = powershell / "undeclared.ps1"
            extra.write_text("throw 'Unregistered module must never execute.'")
            command = [sys.executable, str(root / "scripts/update-tooling-bundle.py"), "--check"]
            result = subprocess.run(command, capture_output=True)
            self.assertEqual(result.returncode, 1)
            self.assertIn(b"Unregistered tooling package module: scripts/modules/powershell/undeclared.ps1", result.stderr)
            shutil.rmtree(powershell)
            result = subprocess.run(command, capture_output=True)
            self.assertEqual(result.returncode, 1)
            self.assertIn(b"Missing registered tooling module: scripts/modules/powershell/guest-contracts.ps1", result.stderr)

    def test_generated_manifest_and_pins_are_current(self) -> None:
        subprocess.run(
            [sys.executable, str(REPOSITORY / "scripts" / "update-tooling-bundle.py"), "--check"],
            cwd=REPOSITORY, check=True,
        )

    def test_generator_detects_and_repairs_stale_public_cli_body(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            shutil.copytree(REPOSITORY / "scripts", root / "scripts",
                            ignore=shutil.ignore_patterns("__pycache__"))
            shutil.copytree(REPOSITORY / "config", root / "config")
            wrapper = root / "scripts/run-gui-regression.py"
            original = wrapper.read_bytes()
            wrapper.write_bytes(original.replace(
                b"while total <= 1024 * 1024:", b"while total <= 1024 * 1024 + 1:"))
            command = [sys.executable, str(root / "scripts/update-tooling-bundle.py")]
            stale = subprocess.run([*command, "--check"], capture_output=True)
            self.assertEqual(stale.returncode, 1)
            self.assertIn(b"Stale tooling bundle generated file: scripts/run-gui-regression.py",
                          stale.stderr)
            self.assertNotEqual(wrapper.read_bytes(), original)
            subprocess.run(command, check=True, capture_output=True)
            self.assertEqual(wrapper.read_bytes(), original)
            subprocess.run([*command, "--check"], check=True, capture_output=True)

    def test_generator_repairs_stale_powershell_bodies_without_check_writes(self) -> None:
        wrappers = (
            "run-windows-vm-tests.ps1", "collect-retained-root-proof.ps1", "windows-vm-guest.ps1",
            "windows-vm-acceptance.ps1", "windows-vm-recovery-acceptance.ps1",
        )
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            shutil.copytree(REPOSITORY / "scripts", root / "scripts",
                            ignore=shutil.ignore_patterns("__pycache__"))
            shutil.copytree(REPOSITORY / "config", root / "config")
            originals = {name: (root / "scripts" / name).read_bytes() for name in wrappers}
            for name in wrappers:
                wrapper = root / "scripts" / name
                changed = originals[name].replace(
                    b"Tooling manifest hash mismatch.", b"Tooling manifest hash changed.", 1)
                self.assertNotEqual(changed, originals[name])
                wrapper.write_bytes(changed)
            command = [sys.executable, str(root / "scripts/update-tooling-bundle.py")]
            stale = subprocess.run([*command, "--check"], capture_output=True)
            self.assertEqual(stale.returncode, 1)
            for name in wrappers:
                self.assertIn(f"scripts/{name}".encode(), stale.stderr)
                self.assertNotEqual((root / "scripts" / name).read_bytes(), originals[name],
                                    "--check must not repair a stale body")
            subprocess.run(command, check=True, capture_output=True)
            self.assertEqual({name: (root / "scripts" / name).read_bytes() for name in wrappers},
                             originals)
            subprocess.run([*command, "--check"], check=True, capture_output=True)
            subprocess.run(command, check=True, capture_output=True)
            self.assertEqual({name: (root / "scripts" / name).read_bytes() for name in wrappers},
                             originals)

            body = root / "scripts/powershell-controller-body.ps1.in"
            template = body.read_bytes()
            for marker in (b"", b"@COMMAND@@COMMAND@", b"@COMMAND@@VERIFIED_TOOLING_INITIALIZER@"):
                with self.subTest(marker=marker):
                    body.write_bytes(template.replace(b"@COMMAND@", marker))
                    invalid = subprocess.run([*command, "--check"], capture_output=True)
                    self.assertNotEqual(invalid.returncode, 0)
                    self.assertIn(b"Unexpected", invalid.stderr)

    def test_generator_requires_each_pin_once_and_preserves_encoding(self) -> None:
        generator = runpy.run_path(str(REPOSITORY / "scripts/update-tooling-bundle.py"))
        for function, names, quote, prefixes in (
            ("updated_bootstrap", ("TOOLING_MANIFEST_SHA256", "TOOLING_LOADER_SHA256"), '"', (b"",)),
            ("updated_powershell_bootstrap", ("$ToolingManifestSha256", "$ToolingLoaderSha256"), "'",
             (b"", b"\xef\xbb\xbf")),
        ):
            transform = generator[function]
            lines = [f"{name} = {quote}{'0' * 64}{quote}\n" for name in names]
            for prefix in prefixes:
                with self.subTest(function=function, prefix=prefix):
                    original = prefix + "".join(lines).encode()
                    changed = transform(original, manifest_sha256="1" * 64, loader_sha256="2" * 64)
                    expected = prefix + "".join(
                        f"{name} = {quote}{digit * 64}{quote}\n"
                        for name, digit in zip(names, ("1", "2"))
                    ).encode()
                    self.assertEqual(changed, expected)
                    for invalid in (lines[:1], lines[1:], lines[:1] * 2, lines[1:] * 2, lines + lines[:1]):
                        with self.subTest(invalid=invalid), self.assertRaisesRegex(ValueError, "each.*exactly once"):
                            transform(prefix + "".join(invalid).encode(),
                                      manifest_sha256="1" * 64, loader_sha256="2" * 64)


if __name__ == "__main__":
    unittest.main()
