#!/usr/bin/env python3
"""Update or check the explicit dependency-closed tooling module manifest."""

from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
import re
import sys


PYTHON_INVENTORY = (
    ("tooling-loader", "scripts/tooling_bootstrap.py", "tooling-loader.py", "python", "darkrenamer_tooling.loader", ("package-root",)),
    ("package-root", "scripts/darkrenamer_tooling/__init__.py", "tooling-package-root.py", "python-package", "darkrenamer_tooling", ()),
    ("package-campaign", "scripts/darkrenamer_tooling/campaign/__init__.py", "tooling-package-campaign.py", "python-package", "darkrenamer_tooling.campaign", ("package-root",)),
    ("campaign-planning", "scripts/darkrenamer_tooling/campaign/planning.py", "tooling-campaign-planning.py", "python", "darkrenamer_tooling.campaign.planning", ("package-root", "package-campaign", "package-contracts", "contracts-binding", "package-evidence", "evidence-archive")),
    ("campaign-recovery", "scripts/darkrenamer_tooling/campaign/recovery.py", "tooling-campaign-recovery.py", "python", "darkrenamer_tooling.campaign.recovery", ("package-root", "package-campaign", "campaign-planning", "package-contracts", "contracts-binding", "contracts-platform", "contracts-state", "package-evidence", "evidence-archive", "evidence-png", "evidence-recovery")),
    ("campaign-verifier", "scripts/darkrenamer_tooling/campaign/verifier.py", "tooling-campaign-verifier.py", "python", "darkrenamer_tooling.campaign.verifier", ("package-root", "package-campaign", "campaign-planning", "campaign-recovery", "package-contracts", "contracts-binding", "contracts-menu-layout", "contracts-platform", "contracts-state", "contracts-tooling", "package-evidence", "evidence-archive", "evidence-png")),
    ("campaign-runner", "scripts/darkrenamer_tooling/campaign/runner.py", "tooling-campaign-runner.py", "python", "darkrenamer_tooling.campaign.runner", ("tooling-loader", "package-root", "package-campaign", "campaign-planning", "campaign-verifier", "package-contracts", "contracts-binding", "contracts-tooling", "package-evidence", "evidence-archive", "package-vm", "vm-launcher", "vm-connection")),
    ("package-formats", "scripts/darkrenamer_tooling/formats/__init__.py", "tooling-package-formats.py", "python-package", "darkrenamer_tooling.formats", ("package-root",)),
    ("formats-png", "scripts/darkrenamer_tooling/formats/png.py", "tooling-formats-png.py", "python", "darkrenamer_tooling.formats.png", ("package-root", "package-formats")),
    ("vm-connection", "scripts/darkrenamer_tooling/vm/connection.py", "tooling-vm-connection.py", "python", "darkrenamer_tooling.vm.connection", ("package-root", "package-vm", "vm-host-tools")),
    ("package-vm", "scripts/darkrenamer_tooling/vm/__init__.py", "tooling-package-vm.py", "python-package", "darkrenamer_tooling.vm", ("package-root",)),
    ("vm-host-tools", "scripts/darkrenamer_tooling/vm/host_tools.py", "tooling-vm-host-tools.py", "python", "darkrenamer_tooling.vm.host_tools", ("package-root", "package-vm")),
    ("vm-launcher", "scripts/darkrenamer_tooling/vm/launcher.py", "tooling-vm-launcher.py", "python", "darkrenamer_tooling.vm.launcher", ("tooling-loader", "package-root", "package-vm", "vm-host-tools", "package-contracts", "contracts-platform", "contracts-tooling", "package-evidence", "evidence-errors", "powershell-controller-entry")),
    ("vm-gui", "scripts/darkrenamer_tooling/vm/gui.py", "tooling-vm-gui.py", "python", "darkrenamer_tooling.vm.gui", ("tooling-loader", "package-root", "package-vm", "vm-launcher", "vm-host-tools", "package-contracts", "contracts-tooling", "contracts-gui", "contracts-owned-cleanup", "package-evidence", "evidence-errors", "vm-connection", "package-formats", "formats-png")),
    ("package-contracts", "scripts/darkrenamer_tooling/contracts/__init__.py", "tooling-package-contracts.py", "python-package", "darkrenamer_tooling.contracts", ("package-root",)),
    ("contracts-binding", "scripts/darkrenamer_tooling/contracts/binding.py", "tooling-contracts-binding.py", "python", "darkrenamer_tooling.contracts.binding", ("package-root", "package-contracts", "package-evidence", "evidence-archive")),
    ("contracts-gui", "scripts/darkrenamer_tooling/contracts/gui.py", "tooling-contracts-gui.py", "python", "darkrenamer_tooling.contracts.gui", ("package-root", "package-contracts")),
    ("contracts-menu-layout", "scripts/darkrenamer_tooling/contracts/menu_layout.py", "tooling-contracts-menu-layout.py", "python", "darkrenamer_tooling.contracts.menu_layout", ("package-root", "package-contracts", "contracts-platform", "contracts-state", "package-evidence", "evidence-archive")),
    ("contracts-platform", "scripts/darkrenamer_tooling/contracts/platform.py", "tooling-contracts-platform.py", "python", "darkrenamer_tooling.contracts.platform", ("package-root", "package-contracts", "package-campaign", "campaign-planning", "contracts-state", "package-evidence", "evidence-archive")),
    ("contracts-owned-cleanup", "scripts/darkrenamer_tooling/contracts/owned_cleanup.py", "tooling-contracts-owned-cleanup.py", "python", "darkrenamer_tooling.contracts.owned_cleanup", ("package-root", "package-contracts", "contracts-platform", "package-campaign", "campaign-planning", "package-evidence", "evidence-archive")),
    ("contracts-retained-disposition", "scripts/darkrenamer_tooling/contracts/retained_disposition.py", "tooling-contracts-retained-disposition.py", "python", "darkrenamer_tooling.contracts.retained_disposition", ("tooling-loader", "package-root", "package-contracts", "package-evidence", "evidence-errors")),
    ("contracts-state", "scripts/darkrenamer_tooling/contracts/state.py", "tooling-contracts-state.py", "python", "darkrenamer_tooling.contracts.state", ("package-root", "package-contracts", "package-evidence", "evidence-archive")),
    ("contracts-authority", "scripts/darkrenamer_tooling/contracts/authority.py", "tooling-contracts-authority.py", "python", "darkrenamer_tooling.contracts.authority", ("tooling-loader", "package-root", "package-contracts")),
    ("contracts-tooling", "scripts/darkrenamer_tooling/contracts/tooling.py", "tooling-contracts-tooling.py", "python", "darkrenamer_tooling.contracts.tooling", ("package-root", "package-contracts", "package-evidence", "evidence-errors")),
    ("package-evidence", "scripts/darkrenamer_tooling/evidence/__init__.py", "tooling-package-evidence.py", "python-package", "darkrenamer_tooling.evidence", ("package-root",)),
    ("evidence-archive", "scripts/darkrenamer_tooling/evidence/archive.py", "tooling-evidence-archive.py", "python", "darkrenamer_tooling.evidence.archive", ("package-root", "package-evidence", "evidence-errors")),
    ("evidence-journal", "scripts/darkrenamer_tooling/evidence/journal.py", "tooling-evidence-journal.py", "python", "darkrenamer_tooling.evidence.journal", ("package-root", "package-evidence")),
    ("evidence-png", "scripts/darkrenamer_tooling/evidence/png.py", "tooling-evidence-png.py", "python", "darkrenamer_tooling.evidence.png", ("package-root", "package-evidence", "evidence-errors", "package-formats", "formats-png")),
    ("evidence-recovery", "scripts/darkrenamer_tooling/evidence/recovery.py", "tooling-evidence-recovery.py", "python", "darkrenamer_tooling.evidence.recovery", ("package-root", "package-evidence", "evidence-archive", "evidence-journal", "package-contracts", "contracts-state")),
    ("evidence-errors", "scripts/darkrenamer_tooling/evidence/errors.py", "tooling-evidence-errors.py", "python", "darkrenamer_tooling.evidence.errors", ("package-root", "package-evidence")),
    ("evidence-import-trace", "scripts/darkrenamer_tooling/evidence/import_trace.py", "tooling-evidence-import-trace.py", "python", "darkrenamer_tooling.evidence.import_trace", ("package-root", "package-evidence", "evidence-errors")),
    ("evidence-gui", "scripts/darkrenamer_tooling/evidence/gui.py", "tooling-evidence-gui.py", "python", "darkrenamer_tooling.evidence.gui", ("tooling-loader", "package-root", "package-evidence", "evidence-errors", "evidence-import-trace", "evidence-png", "contracts-platform", "contracts-tooling", "contracts-gui", "contracts-owned-cleanup")),
    ("evidence-cli", "scripts/darkrenamer_tooling/evidence/cli.py", "tooling-evidence-cli.py", "python", "darkrenamer_tooling.evidence.cli", ("tooling-loader", "package-root", "package-evidence", "evidence-archive", "package-campaign", "campaign-verifier", "package-contracts", "contracts-binding", "contracts-tooling")),
)

GUEST_PRIVATE_ROLES = (
    "powershell-guest-contracts", "powershell-guest-process", "powershell-guest-native",
    "powershell-guest-platform", "powershell-guest-uia", "powershell-guest-state",
    "powershell-guest-scenario", "powershell-guest-runtime",
)
UI_PRIVATE_ROLES = (
    "powershell-ui-bootstrap", "powershell-ui-appearance", "powershell-ui-native",
    "powershell-ui-menu", "powershell-ui-current-dpi", "powershell-ui-input",
    "powershell-ui-application", "powershell-ui-fixtures",
    "powershell-ui-context-scenarios", "powershell-ui-regression",
)
RECOVERY_PRIVATE_ROLES = (
    "powershell-recovery-bootstrap", "powershell-recovery-journal",
    "powershell-recovery-evidence", "powershell-recovery-process",
    "powershell-recovery-native", "powershell-recovery-worker",
    "powershell-recovery-scenarios",
)
CONTROLLER_PRIVATE_ROLES = (
    "powershell-controller-contracts", "powershell-controller-transport",
    "powershell-controller-poll", "powershell-controller-rescue",
    "powershell-controller-owned-root-guard",
    "powershell-controller-retained-disposition",
)


def powershell_entry(role: str, filename: str, dependencies: tuple[str, ...] = ()):
    return (
        role,
        "scripts/" + filename if role == "powershell-loader" else
        "scripts/modules/powershell/" + filename,
        "tooling-loader.ps1" if role == "powershell-loader" else filename,
        "powershell",
        None,
        dependencies,
    )


POWERSHELL_INVENTORY = (
    powershell_entry("powershell-loader", "tooling-bootstrap.ps1"),
    powershell_entry("powershell-guest-contracts", "guest-contracts.ps1"),
    powershell_entry("powershell-guest-process", "guest-process.ps1"),
    powershell_entry("powershell-guest-native", "guest-native.ps1"),
    powershell_entry("powershell-guest-platform", "guest-platform.ps1"),
    powershell_entry("powershell-guest-uia", "guest-uia.ps1"),
    powershell_entry("powershell-guest-state", "guest-state.ps1"),
    powershell_entry("powershell-guest-scenario", "guest-scenario.ps1"),
    powershell_entry("powershell-guest-runtime", "guest-runtime.ps1"),
    powershell_entry("powershell-guest-entry", "guest-entry.psm1",
                     ("powershell-loader", *GUEST_PRIVATE_ROLES)),
    powershell_entry("powershell-ui-bootstrap", "ui-bootstrap.ps1"),
    powershell_entry("powershell-ui-appearance", "ui-appearance.ps1"),
    powershell_entry("powershell-ui-native", "ui-native.ps1"),
    powershell_entry("powershell-ui-menu", "ui-menu.ps1"),
    powershell_entry("powershell-ui-input", "ui-input.ps1"),
    powershell_entry("powershell-ui-application", "ui-application.ps1"),
    powershell_entry("powershell-ui-fixtures", "ui-fixtures.ps1"),
    powershell_entry("powershell-ui-context-scenarios", "ui-context-scenarios.ps1"),
    powershell_entry("powershell-ui-regression", "ui-regression.ps1"),
    powershell_entry("powershell-ui-current-dpi", "ui-current-dpi.ps1"),
    powershell_entry("powershell-ui-entry", "ui-entry.psm1",
                     ("powershell-loader", *UI_PRIVATE_ROLES, *GUEST_PRIVATE_ROLES)),
    powershell_entry("powershell-recovery-bootstrap", "recovery-bootstrap.ps1"),
    powershell_entry("powershell-recovery-journal", "recovery-journal.ps1"),
    powershell_entry("powershell-recovery-evidence", "recovery-evidence.ps1"),
    powershell_entry("powershell-recovery-process", "recovery-process.ps1"),
    powershell_entry("powershell-recovery-native", "recovery-native.ps1"),
    powershell_entry("powershell-recovery-worker", "recovery-worker.ps1"),
    powershell_entry("powershell-recovery-scenarios", "recovery-scenarios.ps1"),
    powershell_entry("powershell-recovery-entry", "recovery-entry.psm1",
                     ("powershell-loader", *RECOVERY_PRIVATE_ROLES, *GUEST_PRIVATE_ROLES)),
    powershell_entry("powershell-controller-contracts", "controller-contracts.ps1"),
    powershell_entry("powershell-controller-transport", "controller-transport.ps1"),
    powershell_entry("powershell-controller-poll", "controller-poll.ps1"),
    powershell_entry("powershell-controller-rescue", "controller-rescue.ps1"),
    powershell_entry("powershell-controller-owned-root-guard", "controller-owned-root-guard.ps1"),
    powershell_entry("powershell-controller-retained-disposition", "controller-retained-disposition.ps1"),
    powershell_entry("powershell-controller-entry", "controller-entry.psm1", (
        "powershell-loader", *CONTROLLER_PRIVATE_ROLES, "powershell-guest-entry",
        "powershell-ui-entry", "powershell-recovery-entry",
    )),
)

TOOLING_INVENTORY = PYTHON_INVENTORY + POWERSHELL_INVENTORY

PUBLIC_BOOTSTRAPS = (
    ("scripts/test-windows-vm.py",
     "Build the current checkout's Windows tests and execute them in a Hyper-V VM.",
     "vm-launcher", "str(error)"),
    ("scripts/run-gui-regression.py",
     "Run the four fixed GUI cells or an opt-in source-bound visual diagnostic.",
     "vm-gui", "str(error)"),
    ("scripts/run-vm-automated-campaign.py",
     "Run and package a selected fixed VM campaign through the common VM CLI.",
     "campaign-runner", "str(error)"),
    ("scripts/validate-gui-regression-evidence.py",
     "Validate source-bound raw GUI regression runs and direct references.",
     "evidence-gui", "str(error)"),
    ("scripts/validate-vm-automated-evidence.py",
     "Verify private campaign bytes with trusted source and authenticated gate facts.",
     "evidence-cli", '"VM-automated evidence verification failed closed."'),
    ("scripts/validate-vm-automated-authority.py",
     "Check GitHub metadata bindings after authenticated downloads and gh verification.",
     "contracts-authority", "str(error)"),
    ("scripts/validate-retained-root-proof.py",
     "Verify the immutable issue 236 target and a current read-only root collection.",
     "contracts-retained-disposition", "str(error)"),
)
# Only these fixed command and definition sets can enter a generated wrapper.
POWERSHELL_BOOTSTRAPS = {
    "scripts/run-windows-vm-tests.ps1": ("controller", "Invoke-DrWindowsVmController", CONTROLLER_PRIVATE_ROLES),
    "scripts/collect-retained-root-proof.ps1": ("controller", "Invoke-DrMaintainedRootProofCollection", CONTROLLER_PRIVATE_ROLES),
    "scripts/windows-vm-guest.ps1": ("guest", "Invoke-DrWindowsVmGuest", GUEST_PRIVATE_ROLES),
    "scripts/windows-vm-acceptance.ps1": ("ui", "Invoke-DrWindowsVmAcceptance", GUEST_PRIVATE_ROLES + UI_PRIVATE_ROLES),
    "scripts/windows-vm-recovery-acceptance.ps1": ("recovery", "Invoke-DrWindowsVmRecoveryAcceptance", GUEST_PRIVATE_ROLES + RECOVERY_PRIVATE_ROLES),
}
PIN_PATTERN = re.compile(
    r'^(TOOLING_(?:MANIFEST|LOADER)_SHA256 = )(?:(?:"[0-9a-f]{64}")|(?:"0" \* 64))$',
    re.MULTILINE,
)
POWERSHELL_PIN_PATTERN = re.compile(
    r"^(\$(?:ToolingManifestSha256|ToolingLoaderSha256) = )'[0-9a-f]{64}'$",
    re.MULTILINE,
)


def digest(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def manifest_bytes(root: Path) -> bytes:
    modules = []
    for role, source, bundle, kind, module, dependencies in TOOLING_INVENTORY:
        data = (root / source).read_bytes()
        modules.append({
            "role": role,
            "source": source,
            "bundle": bundle,
            "kind": kind,
            "module": module,
            "sha256": digest(data),
            "dependencies": list(dependencies),
        })
    return (json.dumps({"schema_version": 1, "modules": modules}, indent=2) + "\n").encode()


def replace_pins(
    text: str, pattern: re.Pattern[str], replacements: dict[str, str], label: str
) -> str:
    names = [match.group(1).split(" =", 1)[0] for match in pattern.finditer(text)]
    if sorted(names) != sorted(replacements):
        raise ValueError(f"{label} must contain each generated tooling pin exactly once.")

    def replace(match: re.Match[str]) -> str:
        name = match.group(1).split(" =", 1)[0]
        return match.group(1) + replacements[name]

    return pattern.sub(replace, text)


def updated_bootstrap(data: bytes, *, manifest_sha256: str, loader_sha256: str) -> bytes:
    changed = replace_pins(data.decode("utf-8"), PIN_PATTERN, {
        "TOOLING_MANIFEST_SHA256": f'"{manifest_sha256}"',
        "TOOLING_LOADER_SHA256": f'"{loader_sha256}"',
    }, "Python bootstrap")
    return changed.encode()


def generated_bootstrap(template: str, *, description: str, role: str,
                        error_expression: str, manifest_sha256: str,
                        loader_sha256: str) -> bytes:
    replacements = {
        "@DESCRIPTION@": description,
        "@ROLE@": role,
        "@ERROR@": error_expression,
    }
    for placeholder, value in replacements.items():
        if template.count(placeholder) != 1:
            raise ValueError(f"Public CLI template must contain {placeholder} exactly once.")
        template = template.replace(placeholder, value)
    return updated_bootstrap(template.encode(), manifest_sha256=manifest_sha256,
                             loader_sha256=loader_sha256)


def updated_powershell_bootstrap(
    data: bytes, *, manifest_sha256: str, loader_sha256: str
) -> bytes:
    changed = replace_pins(data.decode("utf-8-sig"), POWERSHELL_PIN_PATTERN, {
        "$ToolingManifestSha256": f"'{manifest_sha256}'",
        "$ToolingLoaderSha256": f"'{loader_sha256}'",
    }, "PowerShell bootstrap")
    prefix = b"\xef\xbb\xbf" if data.startswith(b"\xef\xbb\xbf") else b""
    return prefix + changed.encode("utf-8")


def generated_powershell_bootstrap(
    root: Path, relative: str, *, manifest_sha256: str, loader_sha256: str
) -> bytes:
    template = (root / (relative + ".in")).read_bytes()
    text = template.decode("utf-8-sig")
    kind, command, roles = POWERSHELL_BOOTSTRAPS[relative]
    body = "controller" if kind == "controller" else "observer"
    fragments = [
        ("@BOOTSTRAP_HELPERS@", "bootstrap-helpers"),
        ("@ENTRY_BODY@", body + "-body"),
    ]
    if body == "observer":
        fragments.append(("@VERIFIED_TOOLING_INITIALIZER@", "verified-tooling-initializer"))
    for marker, fragment in fragments:
        if text.count(marker) != 1:
            raise ValueError(f"{relative} must contain {marker} exactly once.")
        contents = (root / "scripts" / f"powershell-{fragment}.ps1.in").read_text(encoding="utf-8")
        text = text.replace(marker, contents.rstrip("\n") if marker == "@ENTRY_BODY@" else contents)
    for marker, value, expected in (
        ("@COMMAND@", command, 1),
        ("@KIND@", kind, 0 if kind == "controller" else 3),
        ("@DEFINITIONS@", "\n".join(f"    '{role}'" for role in roles), 1),
    ):
        if text.count(marker) != expected:
            raise ValueError(f"Unexpected {marker} count for {relative}.")
        text = text.replace(marker, value)
    if re.search(r"@[A-Z_]+@", text):
        raise ValueError(f"Unexpected template marker in {relative}.")
    prefix = b"\xef\xbb\xbf" if template.startswith(b"\xef\xbb\xbf") else b""
    return updated_powershell_bootstrap(
        prefix + text.encode("utf-8"), manifest_sha256=manifest_sha256,
        loader_sha256=loader_sha256,
    )


def unregistered_modules(root: Path) -> list[str]:
    registered = {source for _role, source, _bundle, _kind, _module, _deps in TOOLING_INVENTORY}
    actual = {
        path.relative_to(root).as_posix()
        for path in (root / "scripts" / "darkrenamer_tooling").rglob("*.py")
    }
    powershell_root = root / "scripts" / "modules" / "powershell"
    for pattern in ("*.ps1", "*.psm1"):
        actual.update(path.relative_to(root).as_posix()
                      for path in powershell_root.rglob(pattern))
    return sorted(actual - registered)


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args(argv)
    root = Path(__file__).resolve().parent.parent
    missing = [source for _role, source, _bundle, _kind, _module, _deps in TOOLING_INVENTORY
               if not (root / source).is_file()]
    extras = unregistered_modules(root)
    if missing or extras:
        for path in missing:
            print("Missing registered tooling module: " + path, file=sys.stderr)
        for path in extras:
            print("Unregistered tooling package module: " + path, file=sys.stderr)
        return 1
    manifest = manifest_bytes(root)
    manifest_sha256 = digest(manifest)
    loader_sha256 = digest((root / "scripts" / "tooling_bootstrap.py").read_bytes())
    expected = {root / "config" / "tooling-bundle.json": manifest}
    template = (root / "scripts" / "public-cli-template.py.in").read_text(encoding="utf-8")
    for relative, description, role, error_expression in PUBLIC_BOOTSTRAPS:
        path = root / relative
        expected[path] = generated_bootstrap(
            template, description=description, role=role,
            error_expression=error_expression, manifest_sha256=manifest_sha256,
            loader_sha256=loader_sha256,
        )
    powershell_loader_sha256 = digest((root / "scripts" / "tooling-bootstrap.ps1").read_bytes())
    for relative in POWERSHELL_BOOTSTRAPS:
        path = root / relative
        expected[path] = generated_powershell_bootstrap(
            root, relative, manifest_sha256=manifest_sha256,
            loader_sha256=powershell_loader_sha256,
        )
    stale = [path for path, data in expected.items() if not path.is_file() or path.read_bytes() != data]
    if args.check:
        for path in stale:
            print("Stale tooling bundle generated file: " + path.relative_to(root).as_posix(),
                  file=sys.stderr)
        return 1 if stale else 0
    for path in stale:
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(expected[path])
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
