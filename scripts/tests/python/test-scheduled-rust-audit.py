#!/usr/bin/env python3
"""Synthetic scheduled Rust audit behavior and workflow policy checks."""

import importlib.util
import hashlib
from contextlib import redirect_stderr, redirect_stdout
from io import BytesIO, StringIO
import json
import os
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile
import unittest
from unittest import mock

from tooling_test_paths import REPOSITORY_ROOT


SCAN = REPOSITORY_ROOT / "scripts" / "run-scheduled-rust-audit.py"
SPEC = importlib.util.spec_from_file_location("scheduled_rust_audit", SCAN)
assert SPEC is not None and SPEC.loader is not None
AUDIT = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(AUDIT)
BUILD_SPEC = importlib.util.spec_from_file_location(
    "build_patched_cargo_audit", REPOSITORY_ROOT / "scripts/build-patched-cargo-audit.py"
)
assert BUILD_SPEC is not None and BUILD_SPEC.loader is not None
BUILDER = importlib.util.module_from_spec(BUILD_SPEC)
BUILD_SPEC.loader.exec_module(BUILDER)

# cargo-deny 0.22.3 producers: src/cargo-deny/main.rs (log),
# src/diag/grapher.rs (diagnostic), and src/cargo-deny/stats.rs (summary).
LOGGER = {"type": "log", "fields": {
    "timestamp": "2026-10-05T00:00:00Z", "level": "WARN", "message": "ordinary warning",
}}
NONERROR = {"type": "diagnostic", "fields": {"severity": "warning", "message": "ordinary diagnostic"}}
SUMMARY = {"type": "summary", "fields": {
    check: {"errors": 0, "warnings": 1, "notes": 0, "helps": 0}
    for check in ("advisories", "bans", "licenses", "sources")
}}
MALFORMED = (
    "not-json",
    '{"type":"diagnostic",',
    "[]", "null", '"text"', "0", "true", "{}", "NaN", "Infinity",
    '{"type":"unknown","fields":{}}',
    '{"type":"diagnostic","fields":[]}',
    '{"type":"diagnostic","fields":{}}',
    '{"type":"diagnostic","fields":{"severity":null,"message":"bad"}}',
    '{"type":"diagnostic","fields":{"severity":[],"message":"bad"}}',
    '{"type":"diagnostic","fields":{"severity":"ERROR","message":"bad"}}',
    '{"type":"diagnostic","fields":{"severity":"warning","message":1}}',
    '{"type":"diagnostic","fields":{"severity":"warning"}}',
    '{"type":"diagnostic","fields":{"severity":"error","message":"bad","code":[]}}',
    '{"type":"log","fields":[]}',
    '{"type":"log","fields":{}}',
    '{"type":"log","fields":{"level":"invalid","timestamp":"now","message":"bad"}}',
    '{"type":"log","fields":{"level":"INFO","timestamp":null,"message":"bad"}}',
    '{"type":"summary","fields":[]}',
    '{"type":"summary","fields":{"unknown":{}}}',
    '{"type":"summary","fields":{"bans":{}}}',
    '{"type":"summary","fields":{"bans":{"errors":true,"warnings":0,"notes":0,"helps":0}}}',
    '{"type":"summary","fields":{"bans":{"errors":-1,"warnings":0,"notes":0,"helps":0}}}',
    '{"type":"summary","fields":{"bans":{"errors":4294967296,"warnings":0,"notes":0,"helps":0}}}',
    '{"type":"summary","fields":{"bans":{"errors":0.0,"warnings":0,"notes":0,"helps":0}}}',
    '{"type":"summary","fields":{"bans":{"errors":0,"errors":1,"warnings":0,"notes":0,"helps":0}}}',
    '{"type":"summary","fields":{"bans":{"errors":1,"errors":0,"warnings":0,"notes":0,"helps":0}}}',
    '{"type":"summary","fields":{"bans":{"errors":0,"warnings":0,"notes":0,"helps":NaN}}}',
    '{"type":"summary","fields":{"bans":{"errors":0,"warnings":0,"notes":0,"helps":0,"extra":0}}}',
)

MOCK_SCANNER = r'''#!/usr/bin/env python3
import json
import os
from pathlib import Path
import sys

name = Path(sys.argv[0]).name
arguments = sys.argv[1:]
with open(os.environ["MOCK_CALLS"], "a", encoding="utf-8") as calls:
    calls.write(json.dumps({"name": name, "arguments": arguments}) + "\n")
if arguments == ["--version"]:
    expected = "cargo-audit 0.23.0" if name == "cargo-audit" else "cargo-deny 0.22.3"
    print("wrong version" if os.environ.get("MOCK_VERSION") == name else expected)
elif name == "cargo-audit":
    mode = os.environ.get("MOCK_AUDIT", "clean")
    sys.stderr.write(os.environ.get("MOCK_AUDIT_STDERR", ""))
    if "MOCK_AUDIT_STDOUT" in os.environ:
        sys.stdout.write(os.environ["MOCK_AUDIT_STDOUT"])
        sys.exit(int(os.environ.get("MOCK_AUDIT_EXIT", "0")))
    if mode == "unavailable":
        print("advisory network unavailable", file=sys.stderr)
        sys.exit(1)
    if mode == "malformed":
        print("{}")
    else:
        count = 1 if mode == "finding" else 0
        entries = [{}] if mode in ("finding", "inconsistent") else []
        warnings = {"unmaintained": [{}]} if mode == "warning" else {}
        print(json.dumps({"vulnerabilities": {"found": bool(count), "count": count, "list": entries}, "warnings": warnings}))
        if count or warnings:
            sys.exit(1)
elif arguments == ["fetch", "db"]:
    if os.environ.get("MOCK_DENY_FETCH") == "unavailable":
        print("database refresh failed", file=sys.stderr)
        sys.exit(1)
elif arguments == ["--format", "json", "--locked", "check"]:
    if "MOCK_DENY_STDOUT" in os.environ or "MOCK_DENY_STDERR" in os.environ:
        sys.stdout.write(os.environ.get("MOCK_DENY_STDOUT", ""))
        sys.stderr.write(os.environ.get("MOCK_DENY_STDERR", ""))
        sys.exit(int(os.environ.get("MOCK_DENY_EXIT", "0")))
    mode = os.environ.get("MOCK_DENY", "clean")
    if mode in ("policy", "hidden-policy"):
        print(json.dumps({"type": "diagnostic", "fields": {"severity": "error", "message": "policy violation"}}))
        if mode == "policy":
            sys.exit(1)
    if mode == "unavailable":
        print("scanner failure", file=sys.stderr)
        sys.exit(1)
    if mode == "index-failure":
        print(json.dumps({"type": "diagnostic", "fields": {"severity": "error", "code": "index-failure", "message": "registry unavailable"}}))
        sys.exit(1)
    print(json.dumps({"type": "summary", "fields": {
        check: {"errors": 0, "warnings": 0, "notes": 0, "helps": 0}
        for check in ("advisories", "bans", "licenses", "sources")
    }}))
else:
    raise SystemExit("unexpected scanner command")
'''


class DenyResultTests(unittest.TestCase):
    def result(self, stdout: str = "", stderr: str = "", returncode: int = 0) -> str:
        return AUDIT.deny_result(subprocess.CompletedProcess([], returncode, stdout, stderr))

    def test_supported_records_with_complete_summary_are_clean(self) -> None:
        records = [LOGGER]
        records.append({"type": "diagnostic", "fields": {
            **NONERROR["fields"], "code": "license-not-encountered", "graphs": [],
            "labels": [{"message": "label", "span": "MIT", "line": 1, "column": 1}],
            "notes": ["ordinary note"],
        }})
        records.extend({"type": "diagnostic", "fields": {"severity": severity, "message": "message"}}
                       for severity in ("warning", "note", "help"))
        records.extend({"type": "log", "fields": {**LOGGER["fields"], "level": level}}
                       for level in ("WARN", "INFO", "DEBUG", "TRACE"))
        for output in (*(json.dumps(record) for record in records),
                       "\n".join(json.dumps(record) for record in records)):
            for stream in ("stdout", "stderr"):
                with self.subTest(output=output, stream=stream):
                    self.assertEqual(self.result(**{stream: output + "\n" + json.dumps(SUMMARY)}), "clean")

    def test_missing_and_partial_completion_are_failures(self) -> None:
        partial = [{"type": "summary", "fields": {}}]
        partial.extend({"type": "summary", "fields": {
            key: value for key, value in SUMMARY["fields"].items() if key != missing
        }} for missing in SUMMARY["fields"])
        for output in ("", "\n \t\n", json.dumps(LOGGER), json.dumps(NONERROR),
                       *(json.dumps(item) for item in partial)):
            for stream in ("stdout", "stderr"):
                with self.subTest(output=output, stream=stream):
                    result = self.result(**{stream: output})
                    self.assertIn("output-validation failure", result)
                    self.assertIn("completion summary", result)

    def test_duplicate_and_conflicting_summaries_are_ambiguous(self) -> None:
        conflict = {"type": "summary", "fields": {
            **SUMMARY["fields"], "advisories": {"errors": 1, "warnings": 0, "notes": 0, "helps": 0},
        }}
        for second in (SUMMARY, conflict):
            for stdout, stderr in (
                (json.dumps(SUMMARY) + "\n" + json.dumps(second), ""),
                ("", json.dumps(SUMMARY) + "\n" + json.dumps(second)),
                (json.dumps(SUMMARY), json.dumps(second)),
            ):
                with self.subTest(second=second, stdout=stdout):
                    self.assertIn("ambiguous", self.result(stdout, stderr))

    def test_completion_need_not_be_last_across_captured_streams(self) -> None:
        summary = json.dumps(SUMMARY)
        for stdout, stderr in ((summary + "\n" + json.dumps(LOGGER), json.dumps(NONERROR)),
                               (json.dumps(NONERROR), summary + "\n" + json.dumps(LOGGER))):
            self.assertEqual(self.result(stdout, stderr), "clean")

    def test_index_failures_are_fatal_independently_of_severity(self) -> None:
        for code in ("index-failure", "index-cache-load-failure",
                     "a:index-failure", "a:index-cache-load-failure"):
            for severity in ("warning", "error", "note", "help", "bug"):
                diagnostic = json.dumps({"type": "diagnostic", "fields": {
                    "severity": severity, "message": "registry unavailable", "code": code,
                }})
                for returncode in (0, 1):
                    for stream in ("stdout", "stderr"):
                        with self.subTest(code=code, severity=severity, returncode=returncode, stream=stream):
                            self.assertIn("cargo-deny index errors", self.result(
                                returncode=returncode, **{stream: diagnostic + "\n" + json.dumps(SUMMARY)}
                            ))

    def test_missing_and_invalid_counters_in_each_check_are_failures(self) -> None:
        for check in SUMMARY["fields"]:
            for counter in ("errors", "warnings", "notes", "helps"):
                for value in (None, True, -1, 0.0, 4294967296):
                    item = json.loads(json.dumps(SUMMARY))
                    if value is None:
                        del item["fields"][check][counter]
                    else:
                        item["fields"][check][counter] = value
                    for stream in ("stdout", "stderr"):
                        with self.subTest(check=check, counter=counter, value=value, stream=stream):
                            self.assertIn("malformed cargo-deny output", self.result(**{stream: json.dumps(item)}))

    def test_invalid_records_are_failures_in_either_stream_and_mixtures(self) -> None:
        valid = json.dumps(LOGGER) + "\n" + json.dumps(NONERROR)
        for output in MALFORMED:
            for stream in ("stdout", "stderr"):
                for mixed in (False, True):
                    with self.subTest(output=output, stream=stream, mixed=mixed):
                        result = self.result(**{stream: f"{valid}\n{output}\n{valid}" if mixed else output})
                        self.assertIn("tool or output-validation failure", result)
                        self.assertIn("malformed cargo-deny output", result)
                        self.assertIn(stream + " line ", result)
                        self.assertLess(len(result), 240)

    def test_malformed_output_takes_precedence_over_diagnostics(self) -> None:
        for code in ("policy", "index-failure"):
            diagnostic = json.dumps({"type": "diagnostic", "fields": {
                "severity": "error", "message": "failure", "code": code,
            }})
            for stdout, stderr in ((diagnostic, "not-json"), ("not-json", diagnostic)):
                with self.subTest(code=code, stdout=stdout):
                    self.assertIn("output-validation failure", self.result(stdout, stderr))

    def test_policy_index_and_nonzero_failures_are_preserved(self) -> None:
        for code in ("policy", "index-failure", "a:index-cache-load-failure"):
            for returncode in (0, 1):
                with self.subTest(code=code, returncode=returncode):
                    output = json.dumps({"type": "diagnostic", "fields": {
                        "severity": "error", "message": "failure", "code": code,
                    }})
                    expected = "index errors" if "index-" in code else "policy violations"
                    self.assertIn(expected, self.result(stderr=output, returncode=returncode))
        for output in ("", json.dumps(LOGGER), json.dumps(NONERROR)):
            self.assertIn("cargo-deny exited without policy diagnostics", self.result(output, returncode=1))

    def test_bug_logs_and_summary_errors_cannot_report_clean(self) -> None:
        records = (
            {"type": "diagnostic", "fields": {"severity": "bug", "message": "internal failure"}},
            {"type": "log", "fields": {**LOGGER["fields"], "level": "ERROR"}},
            {"type": "summary", "fields": {"bans": {"errors": 1, "warnings": 0, "notes": 0, "helps": 0}}},
        )
        for record in records:
            for stream in ("stdout", "stderr"):
                with self.subTest(record=record, stream=stream):
                    result = self.result(**{stream: json.dumps(record)})
                    self.assertIn("tool or advisory-data failure", result)
                    self.assertNotIn("policy violations", result)


class AuditResultTests(unittest.TestCase):
    def result(self, stderr: str = "", count: int = 0, returncode: int = 0) -> str:
        report = {"vulnerabilities": {"count": count, "found": bool(count), "list": [{}] * count}, "warnings": {}}
        return AUDIT.audit_result(subprocess.CompletedProcess([], returncode, json.dumps(report), stderr))

    def test_pinned_index_error_prefixes_reject_clean_reports(self) -> None:
        # cargo-audit 0.23.0 auditor.rs status_warn!/status_err! producers.
        for message in (
            "warning: couldn't update crates.io index: registry unavailable",
            "warning: couldn't open crates.io index: cache unavailable",
            "error: couldn't check if the package is yanked: not found: No such crate in crates.io index: slab",
        ):
            for returncode in (0, 1):
                with self.subTest(message=message, returncode=returncode):
                    self.assertIn("cargo-audit registry-index errors", self.result(message, returncode=returncode))

    def test_benign_progress_and_unrelated_diagnostics_remain_clean(self) -> None:
        for message in ("", "    Fetching advisory database\n      Loaded advisories\n",
                        "note: an error label is ordinary progress\n",
                        "warning: a lock is busy, waiting for it to become available\n",
                        "example: error: couldn't check if the package is yanked: quoted text\n"):
            with self.subTest(message=message):
                self.assertEqual(self.result(message), "clean")

    def test_findings_and_index_failure_are_both_retained(self) -> None:
        result = self.result("warning: couldn't open crates.io index: unavailable", count=1)
        self.assertIn("findings (1 vulnerabilities", result)
        self.assertIn("registry-index data unavailable", result)

    def test_ambiguous_json_fields_fail_at_every_depth_regardless_of_order(self) -> None:
        clean = '"vulnerabilities":{"count":0,"found":false,"list":[]}'
        for first, second in (('{"unmaintained":[{}]}', '{}'), ('{}', '{"unmaintained":[{}]}')):
            with self.subTest(first=first):
                raw = '{' + clean + ',"warnings":' + first + ',"warnings":' + second + '}'
                result = AUDIT.audit_result(subprocess.CompletedProcess([], 0, raw, ""))
                self.assertIn("malformed cargo-audit report", result)
        for first, second in (("1", "0"), ("0", "1")):
            with self.subTest(first=first):
                raw = ('{"vulnerabilities":{"count":' + first + ',"count":' + second +
                       ',"found":false,"list":[]},"warnings":{}}')
                result = AUDIT.audit_result(subprocess.CompletedProcess([], 0, raw, ""))
                self.assertIn("malformed cargo-audit report", result)
        for first, second in (('[{}]', '[]'), ('[]', '[{}]')):
            with self.subTest(first=first):
                raw = ('{' + clean + ',"warnings":{"unmaintained":' + first +
                       ',"unmaintained":' + second + '}}')
                result = AUDIT.audit_result(subprocess.CompletedProcess([], 0, raw, ""))
                self.assertIn("malformed cargo-audit report", result)

    def test_non_json_constants_fail_even_outside_verdict_fields(self) -> None:
        for constant in ("NaN", "Infinity", "-Infinity"):
            with self.subTest(constant=constant):
                raw = ('{"vulnerabilities":{"count":0,"found":false,"list":[]},'
                       '"warnings":{},"metadata":{"ignored":' + constant + '}}')
                result = AUDIT.audit_result(subprocess.CompletedProcess([], 0, raw, ""))
                self.assertIn("malformed cargo-audit report", result)

    def test_report_fields_remain_case_sensitive(self) -> None:
        raw = ('{"vulnerabilities":{"count":0,"found":false,"list":[]},'
               '"warnings":{},"Warnings":{}}')
        self.assertEqual(AUDIT.audit_result(subprocess.CompletedProcess([], 0, raw, "")), "clean")


class ScannerPinMetadataTests(unittest.TestCase):
    def test_patched_source_build_uses_reviewed_lock_and_locked_cargo(self) -> None:
        with tempfile.TemporaryDirectory(prefix="darkrenamer-patched-audit-build-") as directory:
            root = Path(directory)
            (root / "config").mkdir()
            lock = root / "config/cargo-audit-0.23.0-patched.lock"
            lock.write_bytes((REPOSITORY_ROOT / "config/cargo-audit-0.23.0-patched.lock").read_bytes())
            archive = root / "source.crate"
            with tarfile.open(archive, "w:gz") as package:
                for name, contents in {
                    "cargo-audit-0.23.0/Cargo.toml": b'[package]\nname = "cargo-audit"\nversion = "0.23.0"\n',
                    "cargo-audit-0.23.0/Cargo.lock": b"unpatched upstream lock",
                }.items():
                    item = tarfile.TarInfo(name)
                    item.size = len(contents)
                    package.addfile(item, BytesIO(contents))
            record = json.loads(AUDIT.SCANNER_RECORD.read_text(encoding="utf-8"))
            record["tools"][0]["source"]["sha256"] = hashlib.sha256(archive.read_bytes()).hexdigest()
            (root / "config/release-tool-integrity.json").write_text(json.dumps(record), encoding="utf-8")
            observed = []

            def fake_run(arguments, **kwargs):
                observed.append(arguments)
                if arguments[0] == "cargo":
                    self.assertIn("--locked", arguments)
                    self.assertEqual((root / "work/source/cargo-audit-0.23.0/Cargo.lock").read_bytes(), lock.read_bytes())
                    binary = root / "work/target/release" / ("cargo-audit.exe" if os.name == "nt" else "cargo-audit")
                    binary.parent.mkdir(parents=True)
                    binary.write_bytes(b"fixture binary")
                    return subprocess.CompletedProcess(arguments, 0, "", "")
                return subprocess.CompletedProcess(arguments, 0, "cargo-audit 0.23.0\n", "")

            with mock.patch.object(BUILDER, "ROOT", root), mock.patch.object(BUILDER, "RECORD", root / "config/release-tool-integrity.json"), mock.patch.object(BUILDER.subprocess, "run", side_effect=fake_run):
                BUILDER.build(root / "bin", root / "work", archive, False)
            self.assertEqual(len(observed), 2)
            self.assertEqual((root / "bin" / ("cargo-audit.exe" if os.name == "nt" else "cargo-audit")).read_bytes(), b"fixture binary")

    def test_patched_source_requires_both_reviewed_digests_before_build(self) -> None:
        with tempfile.TemporaryDirectory(prefix="darkrenamer-patched-audit-") as directory:
            root = Path(directory)
            (root / "config").mkdir()
            lock = root / "config/cargo-audit-0.23.0-patched.lock"
            lock.write_bytes((REPOSITORY_ROOT / "config/cargo-audit-0.23.0-patched.lock").read_bytes())
            archive = root / "source.crate"
            archive.write_bytes(b"fixture source")
            record = json.loads(AUDIT.SCANNER_RECORD.read_text(encoding="utf-8"))
            record["tools"][0]["source"]["sha256"] = hashlib.sha256(archive.read_bytes()).hexdigest()
            (root / "config/release-tool-integrity.json").write_text(json.dumps(record), encoding="utf-8")
            with mock.patch.object(BUILDER, "ROOT", root), mock.patch.object(BUILDER, "RECORD", root / "config/release-tool-integrity.json"):
                BUILDER.build(root / "bin", root / "valid", archive, True)
                archive.write_bytes(b"tampered source")
                with self.assertRaisesRegex(ValueError, "source archive"):
                    BUILDER.build(root / "bin", root / "tampered-source", archive, True)
                lock.write_bytes(lock.read_bytes() + b"\n")
                with self.assertRaisesRegex(ValueError, "patched lockfile"):
                    BUILDER.build(root / "bin", root / "tampered-lock", archive, True)

    def test_patched_source_rejects_old_h2_even_with_matching_lock_digest(self) -> None:
        with tempfile.TemporaryDirectory(prefix="darkrenamer-patched-audit-h2-") as directory:
            root = Path(directory)
            (root / "config").mkdir()
            lock = root / "config/cargo-audit-0.23.0-patched.lock"
            original = (REPOSITORY_ROOT / "config/cargo-audit-0.23.0-patched.lock").read_text(encoding="utf-8")
            selected = 'name = "h2"\nversion = "0.4.20"'
            self.assertIn(selected, original)
            lock.write_text(original.replace(selected, 'name = "h2"\nversion = "0.4.16"'), encoding="utf-8")
            record = json.loads(AUDIT.SCANNER_RECORD.read_text(encoding="utf-8"))
            record["tools"][0]["lock"]["sha256"] = hashlib.sha256(lock.read_bytes()).hexdigest()
            metadata = root / "config/release-tool-integrity.json"
            metadata.write_text(json.dumps(record), encoding="utf-8")
            with mock.patch.object(BUILDER, "ROOT", root), mock.patch.object(BUILDER, "RECORD", metadata):
                with self.assertRaisesRegex(ValueError, "Unsupported cargo-audit TLS lockfile closure"):
                    BUILDER.reviewed_source()

    def test_reviewed_record_selects_versions_for_workflow_and_runner(self) -> None:
        pins = AUDIT.scanner_pins()
        self.assertEqual(pins, {"cargo-audit": "0.23.0", "cargo-deny": "0.22.3"})
        with tempfile.TemporaryDirectory(prefix="darkrenamer-scanner-pins-") as directory:
            output = Path(directory) / "github-output"
            with mock.patch.dict(os.environ, {"GITHUB_OUTPUT": str(output)}):
                self.assertEqual(AUDIT.main(["--emit-pins"]), 0)
            self.assertEqual(output.read_text(encoding="utf-8"), "audit-version=0.23.0\ndeny-version=0.22.3\n")

    def test_invalid_metadata_stops_before_scanner_execution(self) -> None:
        original = AUDIT.SCANNER_RECORD.read_text(encoding="utf-8")
        invalid_lock_digest = json.loads(original)
        rust_version_field = f'"version": {json.dumps(invalid_lock_digest["rust"]["version"])},'
        audit_tool = next(tool for tool in invalid_lock_digest["tools"] if tool["id"] == "cargo-audit")
        audit_tool["lock"]["sha256"] = "0" * 64
        cases = {
            "duplicate": original.replace('"schemaVersion": 1,', '"schemaVersion": 1, "schemaVersion": 1,'),
            "case-ambiguous": original.replace('"schemaVersion": 1,', '"schemaVersion": 1, "SchemaVersion": 1,'),
            "missing": original.replace('"id": "cargo-audit",', '"id": "missing-audit",'),
            "version": original.replace('"version": "0.23.0",', '"version": "0.23.0\nversion-injection",'),
            "url": original.replace('https://static.crates.io/crates/cargo-audit/', 'https://example.invalid/crates/cargo-audit/'),
            "digest": original.replace(
                f'"sha256": "{audit_tool["source"]["sha256"]}"', '"sha256": ""'
            ),
            "lock digest": json.dumps(invalid_lock_digest),
            "schema": original.replace('"schemaVersion": 1,', '"schemaVersion": 2,'),
            "boolean-schema": original.replace('"schemaVersion": 1,', '"schemaVersion": true,'),
            "nan": original.replace(rust_version_field, '"version": NaN,'),
            "infinity": original.replace(rust_version_field, '"version": Infinity,'),
        }
        for label, content in cases.items():
            with self.subTest(label=label), tempfile.TemporaryDirectory(prefix="darkrenamer-bad-scanner-pins-") as directory:
                self.assertNotEqual(content, original)
                root = Path(directory)
                record = root / "pins.json"
                record.write_text(content, encoding="utf-8")
                load_pins = AUDIT.scanner_pins
                with mock.patch.object(AUDIT, "scanner_pins", side_effect=lambda: load_pins(record)), mock.patch.object(AUDIT, "command") as command:
                    output = root / "github-output"
                    with mock.patch.dict(os.environ, {"GITHUB_OUTPUT": str(output)}), redirect_stderr(StringIO()):
                        self.assertEqual(AUDIT.main(["--emit-pins"]), 1)
                    self.assertFalse(output.exists())
                    summary = root / "summary.md"
                    with mock.patch.dict(os.environ, {"GITHUB_STEP_SUMMARY": str(summary), "GITHUB_SHA": "a" * 40, "RUNNER_TEMP": str(root)}):
                        self.assertEqual(AUDIT.main([]), 1)
                    self.assertIn("invalid scanner metadata", summary.read_text(encoding="utf-8"))
                    command.assert_not_called()

    def test_new_selected_version_requires_separate_parser_review(self) -> None:
        original = AUDIT.SCANNER_RECORD.read_text(encoding="utf-8")
        changed = original.replace('"version": "0.23.0",', '"version": "0.23.1",').replace(
            'cargo-audit-0.23.0', 'cargo-audit-0.23.1'
        )
        with tempfile.TemporaryDirectory(prefix="darkrenamer-unreviewed-scanner-") as directory:
            root = Path(directory)
            record = root / "pins.json"
            record.write_text(changed, encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "unreviewed cargo-audit report compatibility"):
                AUDIT.scanner_pins(record)
            load_pins = AUDIT.scanner_pins
            with mock.patch.object(AUDIT, "scanner_pins", side_effect=lambda: load_pins(record)), mock.patch.object(AUDIT, "command") as command:
                output = root / "github-output"
                with mock.patch.dict(os.environ, {"GITHUB_OUTPUT": str(output)}), redirect_stderr(StringIO()):
                    self.assertEqual(AUDIT.main(["--emit-pins"]), 1)
                self.assertFalse(output.exists())
                summary = root / "summary.md"
                with mock.patch.dict(os.environ, {"GITHUB_STEP_SUMMARY": str(summary), "GITHUB_SHA": "a" * 40, "RUNNER_TEMP": str(root)}):
                    self.assertEqual(AUDIT.main([]), 1)
                self.assertIn("unreviewed cargo-audit report compatibility", summary.read_text(encoding="utf-8"))
                command.assert_not_called()


class ScannerLockAuditTests(unittest.TestCase):
    def test_scanner_only_uses_reviewed_bytes_and_the_strict_report_parser(self) -> None:
        executable = (REPOSITORY_ROOT / "reviewed-cargo-audit").resolve()
        lock = REPOSITORY_ROOT / "config/cargo-audit-0.23.0-patched.lock"
        for mode in ("clean", "warning", "unavailable", "malformed"):
            with self.subTest(mode=mode):
                paths = []
                report = {"vulnerabilities": {"count": 0, "list": []}, "warnings": {}}
                if mode == "warning":
                    report["warnings"] = {"unsound": [{}]}
                raw = "invalid" if mode == "malformed" else json.dumps(report)
                diagnostic = "warning: couldn't update crates.io index: offline\n" if mode == "unavailable" else ""

                def scanner(arguments: list[str], **options) -> subprocess.CompletedProcess[str]:
                    self.assertEqual(arguments[0], str(executable))
                    self.assertEqual(options["env"]["CARGO_TERM_COLOR"], "never")
                    if arguments[1:] == ["--version"]:
                        return subprocess.CompletedProcess(arguments, 0, "cargo-audit 0.23.0\n", "")
                    db, snapshot = Path(arguments[3]), Path(arguments[7])
                    self.assertEqual(arguments[1:3], ["audit", "--db"])
                    self.assertEqual(arguments[4:7], ["--deny", "warnings", "--file"])
                    self.assertEqual(arguments[8:], ["--format", "json"])
                    self.assertEqual(db.parent, snapshot.parent)
                    self.assertEqual(options["cwd"], snapshot.parent)
                    self.assertEqual((snapshot.parent / ".cargo/audit.toml").read_bytes(), b"")
                    self.assertFalse(db.exists())
                    self.assertNotEqual(snapshot, REPOSITORY_ROOT / "Cargo.lock")
                    self.assertEqual(snapshot.read_bytes(), lock.read_bytes())
                    paths.append(snapshot)
                    return subprocess.CompletedProcess(arguments, 0, raw, diagnostic)

                out, err = StringIO(), StringIO()
                with (
                    mock.patch.dict(os.environ, {"CARGO_TERM_COLOR": "always"}),
                    mock.patch.object(AUDIT.subprocess, "run", side_effect=scanner),
                    redirect_stdout(out),
                    redirect_stderr(err),
                ):
                    self.assertEqual(AUDIT.main(["--audit-scanner-lock", str(executable)]), int(mode != "clean"))
                self.assertEqual(len(paths), 1)
                self.assertFalse(paths[0].exists())
                self.assertEqual(out.getvalue(), raw)
                self.assertIn(diagnostic, err.getvalue())
                self.assertIn("cargo-audit build dependencies:", err.getvalue())

    def test_rejects_unverified_scanner_or_mixed_product_arguments(self) -> None:
        args = ["--audit-scanner-lock", str(REPOSITORY_ROOT / "tool")]
        with mock.patch.object(AUDIT, "command") as command, redirect_stderr(StringIO()):
            for extra in (["--emit-pins"], ["--cargo-audit", "tool"], ["--cargo-deny", "tool"]):
                with self.assertRaises(SystemExit):
                    AUDIT.main([*args, *extra])
            self.assertEqual(AUDIT.main(["--audit-scanner-lock", "relative"]), 1)
            with mock.patch.object(AUDIT, "SCANNER_RECORD", REPOSITORY_ROOT / "Cargo.lock"):
                self.assertEqual(AUDIT.main(args), 1)
            command.assert_not_called()
            command.return_value = subprocess.CompletedProcess([], 0, "cargo-audit 0.0.0\n", "")
            self.assertEqual(AUDIT.main(args), 1)
            command.assert_called_once_with([args[1], "--version"])


class VerifiedToolPathsTests(unittest.TestCase):
    def run_fixture(self, mode: str = "clean", *, paths: str = "absolute") -> tuple[int, str, list[list[str]]]:
        with tempfile.TemporaryDirectory(prefix="darkrenamer-verified-audit-test-") as directory:
            root = Path(directory)
            summary = root / "summary.md"
            tools = root / "verified-release-tools" / "tools"
            calls: list[list[str]] = []

            def scanner(arguments: list[str]) -> subprocess.CompletedProcess[str]:
                calls.append(arguments)
                binary = Path(arguments[0]).stem
                self.assertEqual(Path(arguments[0]).parent, tools)
                self.assertTrue(arguments[0].endswith(".exe"))
                if arguments[1:] == ["--version"]:
                    if binary == "cargo-deny" and mode == "missing":
                        return subprocess.CompletedProcess(arguments, 127, "", "missing executable")
                    version = "0.23.0" if binary == "cargo-audit" else "0.22.3"
                    if binary == "cargo-deny" and mode == "version":
                        version = "wrong"
                    return subprocess.CompletedProcess(arguments, 0, f"{binary} {version}\n", "")
                if binary == "cargo-audit":
                    report = {"vulnerabilities": {"count": 0, "list": []}, "warnings": {}}
                    return subprocess.CompletedProcess(arguments, 0, json.dumps(report), "")
                if arguments[1:] == ["fetch", "db"]:
                    return subprocess.CompletedProcess(arguments, int(mode == "refresh"), "", "refresh diagnostic")
                output = json.dumps(SUMMARY)
                if mode == "empty":
                    output = ""
                elif mode == "partial":
                    output = json.dumps({"type": "summary", "fields": {"advisories": SUMMARY["fields"]["advisories"]}})
                elif mode == "duplicate":
                    output += "\n" + output
                elif mode == "index":
                    output += "\n" + json.dumps({"type": "diagnostic", "fields": {
                        "severity": "warning", "message": "index unavailable", "code": "index-failure",
                    }})
                elif mode == "malformed":
                    output = "not-json"
                else:
                    output += "\n" + json.dumps(LOGGER) + "\n" + json.dumps(NONERROR)
                diagnostic = {"type": "log", "fields": {
                    "timestamp": "2026-10-18T00:00:00Z", "level": "WARN", "message": "retained diagnostic",
                }}
                return subprocess.CompletedProcess(arguments, int(mode == "exit"), output, json.dumps(diagnostic) + "\n")

            arguments = ["--cargo-audit", str(tools / "cargo-audit.exe"),
                         "--cargo-deny", str(tools / "cargo-deny.exe")]
            if paths == "relative":
                arguments[1] = "cargo-audit.exe"
            elif paths == "incomplete":
                arguments = arguments[:2]
            environment = {"GITHUB_STEP_SUMMARY": str(summary), "GITHUB_SHA": "b" * 40,
                           "RUNNER_TEMP": str(root), "SECURITY_TOOLS_ROOT": str(root / "unused-decoy")}
            stdout, stderr = StringIO(), StringIO()
            with mock.patch.dict(os.environ, environment), mock.patch.object(AUDIT, "command", side_effect=scanner), redirect_stdout(stdout), redirect_stderr(stderr):
                result = AUDIT.main(arguments)
            if paths == "absolute" and mode not in ("refresh", "missing", "version"):
                self.assertIn("retained diagnostic", stderr.getvalue())
            self.assertEqual(list(root.glob("darkrenamer-rust-audit-*")), [])
            return result, summary.read_text(encoding="utf-8"), calls

    def test_verified_exe_layout_uses_explicit_paths_and_shared_clean_verdict(self) -> None:
        result, summary, calls = self.run_fixture()
        self.assertEqual(result, 0)
        self.assertIn("Result: clean", summary)
        self.assertEqual([call[1:] for call in calls if Path(call[0]).stem == "cargo-deny"], [
            ["--version"], ["fetch", "db"], ["--format", "json", "--locked", "check"],
        ])
        self.assertIn("Source: `" + "b" * 40 + "`", summary)

    def test_verified_exe_layout_rejects_incomplete_data_and_tool_failures(self) -> None:
        for mode in ("empty", "partial", "duplicate", "index", "malformed", "refresh", "exit", "missing", "version"):
            with self.subTest(mode=mode):
                result, summary, _ = self.run_fixture(mode)
                self.assertEqual(result, 1)
                self.assertIn("failed or incomplete", summary)
                self.assertNotIn("Result: clean", summary)

    def test_changed_reviewed_version_rejects_old_verified_executable(self) -> None:
        with mock.patch.object(AUDIT, "scanner_pins", return_value={"cargo-audit": "0.23.1", "cargo-deny": "0.22.3"}):
            result, summary, calls = self.run_fixture("version")
        self.assertEqual(result, 1)
        self.assertIn("cargo-audit version mismatch", summary)
        self.assertEqual(len(calls), 1)
        self.assertEqual(calls[0][1:], ["--version"])

    def test_explicit_paths_cannot_fall_back_to_ambient_binaries(self) -> None:
        for paths in ("relative", "incomplete"):
            with self.subTest(paths=paths):
                result, summary, calls = self.run_fixture(paths=paths)
                self.assertEqual(result, 1)
                self.assertEqual(calls, [])
                self.assertIn("tool failure", summary)

    def test_isolated_cli_rejects_missing_verified_exe_on_actual_host(self) -> None:
        with tempfile.TemporaryDirectory(prefix="darkrenamer-missing-exe-test-") as directory:
            root = Path(directory)
            summary = root / "summary.md"
            environment = os.environ.copy()
            environment.update({"GITHUB_STEP_SUMMARY": str(summary), "GITHUB_SHA": "c" * 40,
                                "RUNNER_TEMP": str(root), "PATH": str(root)})
            result = subprocess.run(
                [sys.executable, "-I", str(SCAN),
                 "--cargo-audit", str(root / "missing-cargo-audit.exe"),
                 "--cargo-deny", str(root / "missing-cargo-deny.exe")],
                cwd=REPOSITORY_ROOT, env=environment, capture_output=True, text=True, check=False,
            )
            self.assertEqual(result.returncode, 1, result.stderr)
            self.assertIn("cargo-audit version mismatch or validation error", summary.read_text(encoding="utf-8"))
            self.assertIn("failed or incomplete", summary.read_text(encoding="utf-8"))
            self.assertEqual(list(root.glob("darkrenamer-rust-audit-*")), [])


@unittest.skipIf(os.name == "nt", "POSIX executable fixtures; Windows runs verified-path and shared-verdict controls")
class ScheduledRustAuditTests(unittest.TestCase):
    def run_fixture(self, **modes: str) -> tuple[subprocess.CompletedProcess[str], str, list[dict]]:
        with tempfile.TemporaryDirectory(prefix="darkrenamer-scheduled-audit-test-") as directory:
            root = Path(directory)
            bin_dir = root / "tools" / "bin"
            bin_dir.mkdir(parents=True)
            missing = modes.pop("MOCK_MISSING", None)
            for name in ("cargo-audit", "cargo-deny"):
                if name == missing:
                    continue
                path = bin_dir / name
                path.write_text(MOCK_SCANNER, encoding="utf-8")
                path.chmod(0o755)
            summary = root / "summary.md"
            calls = root / "calls.jsonl"
            environment = os.environ.copy()
            environment.update({
                "SECURITY_TOOLS_ROOT": str(root / "tools"),
                "RUNNER_TEMP": str(root),
                "GITHUB_STEP_SUMMARY": str(summary),
                "GITHUB_SHA": "a" * 40,
                "MOCK_CALLS": str(calls),
                **modes,
            })
            result = subprocess.run(
                [sys.executable, str(SCAN)],
                cwd=REPOSITORY_ROOT,
                env=environment,
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(list(root.glob("darkrenamer-rust-audit-*")), [])
            return result, summary.read_text(encoding="utf-8"), [
                json.loads(line) for line in calls.read_text(encoding="utf-8").splitlines()
            ]

    def test_clean_scan_uses_fresh_database_and_refreshes_deny(self) -> None:
        first, first_summary, first_calls = self.run_fixture()
        second, second_summary, second_calls = self.run_fixture()
        for result, summary, calls in ((first, first_summary, first_calls), (second, second_summary, second_calls)):
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn("- cargo-audit: clean", summary)
            self.assertIn("- cargo-deny: clean", summary)
            self.assertIn("Result: clean", summary)
            self.assertEqual([call["arguments"] for call in calls if call["name"] == "cargo-deny"], [
                ["--version"], ["fetch", "db"], ["--format", "json", "--locked", "check"],
            ])
        audit_arguments = [
            next(call["arguments"] for call in calls if call["name"] == "cargo-audit" and "audit" in call["arguments"])
            for calls in (first_calls, second_calls)
        ]
        for arguments in audit_arguments:
            self.assertEqual(arguments[:2], ["audit", "--db"])
            self.assertEqual(arguments[3:], ["--deny", "warnings", "--file", "Cargo.lock", "--format", "json"])
        self.assertNotEqual(audit_arguments[0][2], audit_arguments[1][2])

    def test_ambiguous_audit_stdout_fails_production_entrypoint(self) -> None:
        raw = ('{"vulnerabilities":{"count":0,"found":false,"list":[]},'
               '"warnings":{"unmaintained":[{}]},"warnings":{}}')
        result, summary, calls = self.run_fixture(MOCK_AUDIT_STDOUT=raw)
        self.assertEqual(result.returncode, 1)
        self.assertIn("cargo-audit: tool or advisory-data failure", summary)
        self.assertIn("malformed cargo-audit report", summary)
        self.assertIn("Result: failed or incomplete", summary)
        self.assertIn(["--format", "json", "--locked", "check"], [
            call["arguments"] for call in calls if call["name"] == "cargo-deny"
        ])

    def test_wrong_cached_tool_version_stops_before_scanning(self) -> None:
        for mode in ("MOCK_VERSION", "MOCK_MISSING"):
            with self.subTest(mode=mode):
                result, summary, calls = self.run_fixture(**{mode: "cargo-deny"})
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("tool failure (cargo-deny version mismatch", summary)
                self.assertNotIn("Result: clean", summary)
                expected = [["--version"], ["--version"]] if mode == "MOCK_VERSION" else [["--version"]]
                self.assertEqual([call["arguments"] for call in calls], expected)

    def test_findings_and_unavailable_data_never_report_clean(self) -> None:
        for mode, environment, expected in (
            ("advisory", {"MOCK_AUDIT": "finding"}, "cargo-audit: findings"),
            ("warning", {"MOCK_AUDIT": "warning"}, "cargo-audit: findings"),
            ("malformed", {"MOCK_AUDIT": "malformed"}, "malformed cargo-audit report"),
            ("inconsistent", {"MOCK_AUDIT": "inconsistent"}, "malformed cargo-audit report"),
            ("audit network", {"MOCK_AUDIT": "unavailable"}, "advisory-data failure"),
            ("refresh network", {"MOCK_DENY_FETCH": "unavailable"}, "database refresh failed"),
            ("deny policy", {"MOCK_DENY": "policy"}, "cargo-deny: policy violations"),
            ("hidden policy", {"MOCK_DENY": "hidden-policy"}, "cargo-deny: policy violations"),
            ("deny failure", {"MOCK_DENY": "unavailable"}, "tool or output-validation failure"),
            ("deny index", {"MOCK_DENY": "index-failure"}, "cargo-deny index errors"),
        ):
            with self.subTest(mode=mode):
                result, summary, calls = self.run_fixture(**environment)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(expected, summary)
                self.assertIn("Result: failed or incomplete", summary)
                if mode == "refresh network":
                    self.assertNotIn(["--format", "json", "--locked", "check"], [
                        call["arguments"] for call in calls
                    ])

    def test_malformed_deny_output_never_reports_clean(self) -> None:
        valid = json.dumps(LOGGER) + "\n" + json.dumps(NONERROR) + "\n" + json.dumps(SUMMARY)
        for output in ("not-json", '{"type":"diagnostic","fields":[]}',
                       '{"type":"diagnostic","fields":{"message":"missing severity"}}', "[]"):
            for stream in ("STDOUT", "STDERR"):
                for mixed in (False, True):
                    with self.subTest(output=output, stream=stream, mixed=mixed):
                        other = "STDERR" if stream == "STDOUT" else "STDOUT"
                        result, summary, _ = self.run_fixture(**{
                            "MOCK_DENY_" + stream: f"{valid}\n{output}\n{valid}" if mixed else output,
                            "MOCK_DENY_" + other: valid if mixed else "",
                        })
                        self.assertNotEqual(result.returncode, 0)
                        self.assertIn("cargo-deny: tool or output-validation failure", summary)
                        self.assertIn("malformed cargo-deny output", summary)
                        self.assertIn("Result: failed or incomplete", summary)
                        self.assertNotIn("Result: clean", summary)
                        self.assertNotIn(output, summary)

    def test_supported_complete_deny_output_reports_clean_and_retains_warnings(self) -> None:
        for stream in ("STDOUT", "STDERR"):
            output = json.dumps(LOGGER) + "\n" + json.dumps(NONERROR) + "\n" + json.dumps(SUMMARY)
            with self.subTest(stream=stream):
                result, summary, _ = self.run_fixture(**{"MOCK_DENY_" + stream: output})
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertIn("cargo-deny: clean", summary)
                self.assertIn("Result: clean", summary)
                self.assertIn("ordinary diagnostic", result.stdout + result.stderr)
                self.assertNotIn("ordinary diagnostic", summary)

    def test_exit_zero_deny_data_and_completion_failures_retain_diagnostics(self) -> None:
        cases = ["", " \n\t", json.dumps(LOGGER), json.dumps(NONERROR),
                 json.dumps({"type": "summary", "fields": {}}),
                 json.dumps(SUMMARY) + "\n" + json.dumps(SUMMARY)]
        cases.extend(json.dumps({"type": "summary", "fields": {
            key: value for key, value in SUMMARY["fields"].items() if key != missing
        }}) for missing in SUMMARY["fields"])
        for code in ("index-failure", "a:index-cache-load-failure"):
            for severity in ("warning", "error"):
                cases.append(json.dumps({"type": "diagnostic", "fields": {
                    "severity": severity, "code": code, "message": "registry unavailable",
                }}) + "\n" + json.dumps(SUMMARY))
        for output in cases:
            for stream in ("STDOUT", "STDERR"):
                with self.subTest(output=output, stream=stream):
                    result, summary, _ = self.run_fixture(**{"MOCK_DENY_" + stream: output})
                    self.assertNotEqual(result.returncode, 0)
                    self.assertIn("Result: failed or incomplete", summary)
                    self.assertNotIn("Result: clean", summary)
                    self.assertNotIn("registry unavailable", summary)
                    self.assertIn(output, result.stdout + result.stderr)

    def test_exit_zero_audit_index_failures_retain_diagnostics(self) -> None:
        for message in ("warning: couldn't update crates.io index: registry unavailable\n",
                        "warning: couldn't open crates.io index: cache unavailable\n",
                        "error: couldn't check if the package is yanked: registry unavailable\n"):
            with self.subTest(message=message):
                result, summary, _ = self.run_fixture(MOCK_AUDIT_STDERR=message)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("cargo-audit registry-index errors", summary)
                self.assertIn("Result: failed or incomplete", summary)
                self.assertIn(message, result.stderr)
                self.assertNotIn(message.strip(), summary)

    def test_nonzero_well_formed_deny_output_remains_failure(self) -> None:
        result, summary, _ = self.run_fixture(MOCK_DENY_STDERR=json.dumps(LOGGER), MOCK_DENY_EXIT="1")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("cargo-deny exited without policy diagnostics", summary)
        self.assertNotIn("Result: clean", summary)

    def test_bug_and_summary_errors_are_tool_failures(self) -> None:
        for record in (
            {"type": "diagnostic", "fields": {"severity": "bug", "message": "internal failure"}},
            {"type": "summary", "fields": {"licenses": {"errors": 2, "warnings": 0, "notes": 0, "helps": 0}}},
        ):
            with self.subTest(record=record):
                result, summary, _ = self.run_fixture(MOCK_DENY_STDERR=json.dumps(record))
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("cargo-deny: tool or advisory-data failure", summary)
                self.assertNotIn("Result: clean", summary)

    def test_workflow_limits_events_and_caches_only_pinned_tools(self) -> None:
        workflow = (REPOSITORY_ROOT / ".github/workflows/security.yaml").read_text(encoding="utf-8")
        job = workflow.split("  rust-dependency-audit:\n", 1)[1].split("  codeql:\n", 1)[0]
        ci = (REPOSITORY_ROOT / ".github/workflows/ci.yaml").read_text(encoding="utf-8")
        release = (REPOSITORY_ROOT / ".github/workflows/release.yaml").read_text(encoding="utf-8")
        self.assertIn('    - cron: "23 2 * * 1"', workflow)
        self.assertIn("  workflow_dispatch:\n", workflow)
        self.assertIn("github.event_name == 'schedule' || github.event_name == 'workflow_dispatch'", job)
        self.assertIn("    timeout-minutes: 30", job)
        self.assertIn("    permissions:\n      contents: read\n", job)
        self.assertIn("persist-credentials: false", job)
        self.assertIn("python-version-file: .python-version", job)
        self.assertIn("DARKRENAMER_PYTHON: ${{ steps.python.outputs.python-path }}", job)
        self.assertIn('"$DARKRENAMER_PYTHON" -I scripts/check-python-runtime.py --exact', job)
        self.assertIn('"$DARKRENAMER_PYTHON" -I scripts/run-scheduled-rust-audit.py --emit-pins', job)
        self.assertIn("path: ${{ runner.temp }}/darkrenamer-security-tools", job)
        cache_identity = "darkrenamer-security-tools-${{ runner.os }}-${{ runner.arch }}-rust-${{ hashFiles('rust-toolchain.toml') }}-audit-${{ hashFiles('config/release-tool-integrity.json', 'config/cargo-audit-0.23.0-patched.lock', 'scripts/build-patched-cargo-audit.py') }}-deny-${{ steps.scanner-pins.outputs.deny-version }}"
        self.assertIn(cache_identity, job)
        self.assertIn(cache_identity, ci)
        self.assertNotIn("restore-keys:", job)
        self.assertIn("if: steps.security-tools-cache.outputs.cache-hit != 'true'", job)
        source_build = '"$DARKRENAMER_PYTHON" -I scripts/build-patched-cargo-audit.py --destination "$SECURITY_TOOLS_ROOT/bin" --work "$RUNNER_TEMP/darkrenamer-cargo-audit-build"'
        self.assertIn(source_build, job)
        self.assertIn(source_build, ci)
        self.assertNotIn('cargo install --locked --root "$SECURITY_TOOLS_ROOT" cargo-audit', job)
        self.assertNotIn('cargo install --locked --root "$SECURITY_TOOLS_ROOT" cargo-audit', ci)
        self.assertIn('cargo install --locked --root "$SECURITY_TOOLS_ROOT" cargo-deny --version "$DENY_VERSION"', job)
        self.assertIn('DENY_VERSION: ${{ steps.scanner-pins.outputs.deny-version }}', job)
        scan_step = job.split("      - name: Refresh and audit Rust dependencies\n", 1)[1].split(
            "\n      - name:", 1
        )[0]
        self.assertIn('"$DARKRENAMER_PYTHON" -I scripts/run-scheduled-rust-audit.py', scan_step)
        self.assertNotIn("        if:", scan_step)
        self.assertEqual(job.count("uses: actions/cache@"), 1)
        self.assertIn("if: failure() && steps.audit.outcome == 'skipped'", job)
        self.assertNotIn("deep-success", job)
        self.assertIn("name: pr-gate/security", ci)
        ci_security = ci.split("  security:\n", 1)[1].split("  windows:\n", 1)[0]
        self.assertIn("python-version-file: .python-version", ci_security)
        self.assertIn("DARKRENAMER_PYTHON: ${{ steps.python.outputs.python-path }}", ci_security)
        self.assertIn('"$DARKRENAMER_PYTHON" -I scripts/run-scheduled-rust-audit.py --emit-pins', ci_security)
        self.assertIn('"$DARKRENAMER_PYTHON" -I scripts/run-scheduled-rust-audit.py', ci_security)
        self.assertIn('SECURITY_TOOLS_ROOT: ${{ runner.temp }}/darkrenamer-security-tools', ci_security)
        self.assertNotIn('continue-on-error', ci_security)
        self.assertNotIn('"$SECURITY_TOOLS_ROOT/bin/cargo-audit" audit', ci_security)
        self.assertNotIn('"$SECURITY_TOOLS_ROOT/bin/cargo-deny" check', ci_security)
        self.assertIn('python-version-file: .python-version', release)
        self.assertIn('& $env:DARKRENAMER_PYTHON -I ./scripts/run-scheduled-rust-audit.py', release)
        self.assertIn("--cargo-audit (Join-Path $tools 'cargo-audit.exe')", release)
        self.assertIn("--cargo-deny (Join-Path $tools 'cargo-deny.exe')", release)
        self.assertIn("verified-release-tools/tools", release)
        self.assertIn('scripts/check-python-runtime.py --exact', release)
        self.assertIn('if ($LASTEXITCODE -ne 0)', release)
        self.assertNotIn("continue-on-error", release)
        self.assertNotIn("cargo audit --deny warnings", release)
        self.assertNotIn("cargo deny check", release)
        self.assertIn("language: [rust, python, actions]", workflow)


if __name__ == "__main__":
    unittest.main()
