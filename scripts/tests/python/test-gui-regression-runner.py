"""Offline contract tests for the tracked GUI regression runner."""

import hashlib
import json
from copy import deepcopy
from pathlib import Path
import tempfile
import unittest
from contextlib import contextmanager
from types import SimpleNamespace
from unittest import mock

from darkrenamer_tooling.vm import gui as runner
from darkrenamer_tooling.evidence import png as evidence
from darkrenamer_tooling.formats import png as codec
from gui_regression_fixture import (
    Fixture as EvidenceFixture, SCRIPT as EVIDENCE_SCRIPT,
    SOURCE as EVIDENCE_SOURCE, TREE as EVIDENCE_TREE,
    first_clear_product_tree,
)
from png_fixture import png_bytes


class GuiRegressionRunnerTests(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        self.root = Path(self.temporary.name)

    @staticmethod
    def write_json(path, value):
        path.write_text(json.dumps(value) + "\n")

    def write_png(self, name, value):
        path = self.root / name
        path.write_bytes(value)
        return path

    def test_first_clear_cleanup_requires_real_before_and_after_text_scale(self):
        snapshot = {"registry_key_existed": True, "registry_value_existed": True,
                    "registry_value_kind": "DWord", "registry_value": 100,
                    "ui_settings_raw_factor": 1.0, "ui_settings_percent": 100}
        observations = {"environment": None, "scenario": {"environment": {
            "text_scale_factor_percent": 100}}, "text_scale_restoration": {
                "schema_version": 1, "baseline": deepcopy(snapshot),
                "final": deepcopy(snapshot), "snapshot_equal": True}}
        self.assertTrue(runner.first_clear_text_scale_restored(observations))
        for mutation in ("missing", "final", "registry", "ui", "inconsistent-pair",
                         "malformed-factor", "nonfinite-factor", "malformed"):
            changed = deepcopy(observations)
            if mutation == "missing":
                changed.pop("text_scale_restoration")
            elif mutation == "final":
                changed["text_scale_restoration"]["final"] = None
            elif mutation == "registry":
                changed["text_scale_restoration"]["final"]["registry_value_kind"] = "QWord"
            elif mutation == "ui":
                changed["text_scale_restoration"]["final"]["ui_settings_percent"] = 101
            elif mutation == "inconsistent-pair":
                for key in ("baseline", "final"):
                    changed["text_scale_restoration"][key]["ui_settings_raw_factor"] = 1.5
            elif mutation == "malformed-factor":
                changed["text_scale_restoration"]["final"]["ui_settings_raw_factor"] = "1.0"
            elif mutation == "nonfinite-factor":
                changed["text_scale_restoration"]["final"]["ui_settings_raw_factor"] = float("nan")
            else:
                changed["text_scale_restoration"]["final"]["registry_value"] = "100"
            with self.subTest(mutation=mutation):
                self.assertFalse(runner.first_clear_text_scale_restored(changed))

    def test_failed_first_clear_cleanup_summary_uses_post_cleanup_proof(self):
        snapshot = {"registry_key_existed": True, "registry_value_existed": True,
                    "registry_value_kind": "DWord", "registry_value": 100,
                    "ui_settings_raw_factor": 1.0, "ui_settings_percent": 100}
        for name, final, expected in (("restored", deepcopy(snapshot), True),
                                      ("missing-final", None, False)):
            with self.subTest(name=name):
                run_root = self.root / name
                run_root.mkdir()
                self.write_json(run_root / "input-manifest.json", {"run_id": name})
                proof = {"schema_version": 1, "baseline": deepcopy(snapshot),
                         "final": final, "snapshot_equal": final is not None}

                def controller(*_args, **kwargs):
                    output = kwargs["output"]
                    self.write_json(output / "acceptance-observations.json", {
                        "environment": None,
                        "scenario": {"environment": {"text_scale_factor_percent": 100}},
                        "text_scale_restoration": proof})
                    self.write_json(output / "acceptance-result.json", {
                        "guest_cleanup": True, "process_cleanup": True})
                    self.write_json(output / "transport.json", {"guest_cleanup": True})
                    return SimpleNamespace(returncode=1), None

                native = SimpleNamespace(run_managed_controller=controller)
                with mock.patch.object(runner, "runtime_args", return_value=[]), \
                     mock.patch.object(runner, "collection_document", return_value={}), \
                     mock.patch.object(runner, "validate_failed_first_clear"):
                    with self.assertRaisesRegex(ValueError, "transport failed"):
                        runner.execute_run(self.root, self.root, run_root,
                                           {"run_id": name, "mode": runner.FIRST_CLEAR_MODE,
                                            "text_scale_percent": 100}, {}, native)
                cleanup = json.loads((run_root / "output/cleanup.json").read_text())
                self.assertEqual(cleanup["text_scale_restore"], expected)
                self.assertEqual(cleanup["status"], "passed" if expected else "failed")

    def test_first_clear_uses_current_prepared_bundle_and_strict_staged_v1_profile(self):
        repo = Path(__file__).resolve().parents[3]
        source_sha = runner.subprocess.check_output(["git", "rev-parse", "HEAD"],
                                                     cwd=repo, text=True).strip()
        # Hosted checkout is depth 1. Both Git replies come from frozen d37
        # product entries, independent of later legitimate product edits.
        historical_query = ["git", "ls-tree", "-rz", "--full-tree",
                            runner.FIRST_CLEAR_PRODUCT_REFERENCE_SHA]
        current_query = ["git", "ls-tree", "-rz", "--full-tree", source_sha]
        frozen_tree = first_clear_product_tree()
        real_check_output = runner.subprocess.check_output
        def offline_tree(command, **kwargs):
            if command == historical_query or command == current_query:
                return frozen_tree
            return real_check_output(command, **kwargs)
        with mock.patch.object(runner.subprocess, "check_output", side_effect=offline_tree):
            product = runner.first_clear_product_inputs(repo, source_sha)
        altered_tree = frozen_tree.replace(b"100644 blob", b"100755 blob", 1)
        self.assertNotEqual(altered_tree, frozen_tree)
        for changed_query in (current_query, historical_query):
            with self.subTest(changed_query=changed_query[-1]), \
                 mock.patch.object(runner.subprocess, "check_output",
                                   side_effect=lambda command, **kwargs:
                                   altered_tree if command == changed_query else
                                   frozen_tree if command in (historical_query, current_query) else
                                   real_check_output(command, **kwargs)):
                with self.assertRaisesRegex(ValueError, "product/build inputs differ"):
                    runner.first_clear_product_inputs(repo, source_sha)
        self.assertEqual(product["reference_source_sha"],
                         "d37f73cbb1e93dbc4334b6a92b0bdfbf4a8ddda2")
        self.assertEqual(product["entries_count"], 109)
        self.assertEqual(product["entries_sha256"],
                         "ddec9417f39e08db6ede551ce7cd63b79673a82e03be16e49b5061dac6ba5c78")
        profile_source = repo / "config/vm-automated-v1.json"
        profile_hash = runner.digest(profile_source)
        application_hash = "a" * 64
        run_root = self.root / runner.FIRST_CLEAR_RUN_ID
        (run_root / "inputs").mkdir(parents=True)
        (run_root / "inputs" / runner.V1_PROFILE_FILE).write_bytes(profile_source.read_bytes())
        inputs = {"bundle_manifest": {"sha256": "b" * 64},
                  "artifacts": {"application": {"sha256": application_hash}},
                  "source_sha": source_sha, "source_tree": "c" * 40,
                  "v1_acceptance_profile": {"file": "inputs/vm-automated-v1.json",
                                             "sha256": profile_hash,
                                             "bytes": profile_source.stat().st_size}}
        run = runner.first_clear_run()
        with mock.patch.object(runner, "run_input_artifacts", return_value=({}, inputs)), \
             mock.patch.object(runner, "first_clear_product_inputs", return_value=product):
            manifest = runner.input_manifest(repo, self.root / "bundle", run_root, run,
                                             "d" * 64, {}, {},
                                             prepared_application_sha256=application_hash)
        self.write_json(run_root / "input-manifest.json", manifest)
        self.assertEqual(manifest["request"]["first_clear_observation_plan"], runner.FIRST_CLEAR_PLAN)
        self.assertEqual(manifest["acceptance_profile_sha256"], profile_hash)
        self.assertEqual(manifest["command"][-2:], ["--acceptance-profile-id", runner.V1_PROFILE_ID])
        with mock.patch.object(runner.host_tools, "require_pwsh74", return_value="/usr/bin/pwsh"):
            command = runner.controller_command(repo, self.root / "bundle", run_root, run,
                                                {"ssh_host": "prepared", "expected_vm_id": "0" * 36},
                                                {"expectedGuestSid": "sid"})
        self.assertEqual(command[command.index("-AcceptanceProfileId") + 1], runner.V1_PROFILE_ID)
        (run_root / "inputs" / runner.V1_PROFILE_FILE).write_bytes(b"changed")
        with mock.patch.object(runner.host_tools, "require_pwsh74", return_value="/usr/bin/pwsh"), \
             self.assertRaisesRegex(ValueError, "strict V1 profile"):
            runner.controller_command(repo, self.root / "bundle", run_root, run,
                                      {"ssh_host": "prepared", "expected_vm_id": "0" * 36},
                                      {"expectedGuestSid": "sid"})

    def test_performance_sample_is_one_opt_in_bounded_run(self):
        run = runner.performance_run()
        self.assertEqual(run["mode"], "performance-sample")
        self.assertEqual(len(runner.RUNS), 4)
        inputs = {"bundle_manifest": {}, "artifacts": {}, "source_sha": "a" * 40,
                  "source_tree": "b" * 40}
        with mock.patch.object(runner, "run_input_artifacts", return_value=({}, inputs)):
            manifest = runner.input_manifest(self.root, self.root / "bundle", self.root / "run",
                                             run, "c" * 64, {}, {})
        self.assertEqual(manifest["request"]["performance_plan"], runner.PERFORMANCE_PLAN)
        self.assertEqual(run["run_id"], runner.PERFORMANCE_RUN_ID + "-hidden-visible")
        self.assertEqual(manifest["command"][-2:], ["--performance-column-order", "hidden-visible"])
        self.assertEqual(manifest["command"].count("--diagnostic"), 1)
        self.assertEqual(manifest["command"][manifest["command"].index("--diagnostic") + 1],
                         "performance-sample")
        with mock.patch.object(runner.host_tools, "require_pwsh74", return_value="/usr/bin/pwsh"):
            command = runner.controller_command(
                self.root, self.root / "bundle", self.root / "run", run,
                {"ssh_host": "fixture-vm", "expected_vm_id": "fixture-id"},
                {"expectedGuestSid": "S-1-5-21-1-2-3-4"},
            )
        self.assertEqual(command[command.index("-AcceptanceMode") + 1], "performance-sample")
        self.assertEqual(command[command.index("-TestTimeoutSeconds") + 1], "600")
        self.assertNotIn("-AcceptanceProfileId", command)

    def test_performance_column_order_is_bound_to_manifest(self):
        visible = runner.performance_run("visible-hidden")
        self.assertEqual(visible["run_id"], runner.PERFORMANCE_RUN_ID + "-visible-hidden")
        inputs = {"bundle_manifest": {}, "artifacts": {}, "source_sha": "a" * 40,
                  "source_tree": "b" * 40}
        with mock.patch.object(runner, "run_input_artifacts", return_value=({}, inputs)):
            manifest = runner.input_manifest(self.root, self.root / "bundle", self.root / "run",
                                             visible, "c" * 64, {}, {})
        self.assertEqual(manifest["request"]["performance_plan"]["long_path_order"], "visible-hidden")
        self.assertEqual(manifest["command"][-2:], ["--performance-column-order", "visible-hidden"])
        with self.assertRaises(ValueError):
            runner.performance_run("unknown")

    def test_owned_performance_uses_separate_ids_exact_profile_and_deadlines(self):
        profile = (Path(__file__).parents[3] / 'config' / runner.V2_PROFILE_FILE).read_bytes()
        self.assertEqual(hashlib.sha256(profile).hexdigest(),
                         runner.OWNED_PERFORMANCE_PROFILE_SHA256)
        (self.root / 'config').mkdir()
        (self.root / 'config' / runner.V2_PROFILE_FILE).write_bytes(profile)
        for order in runner.PERFORMANCE_ORDERS:
            run = runner.performance_run(order, owned=True)
            run_root = self.root / order
            (run_root / 'inputs').mkdir(parents=True)
            (run_root / 'inputs' / runner.V2_PROFILE_FILE).write_bytes(profile)
            inputs = {'bundle_manifest': {}, 'artifacts': {}, 'source_sha': 'a' * 40,
                      'source_tree': 'b' * 40,
                      'acceptance_profile': {'file': f'inputs/{runner.V2_PROFILE_FILE}',
                                             'bytes': len(profile),
                                             'sha256': runner.OWNED_PERFORMANCE_PROFILE_SHA256}}
            with mock.patch.object(runner, 'run_input_artifacts', return_value=({}, inputs)):
                manifest = runner.input_manifest(self.root, self.root / 'bundle', run_root,
                                                 run, 'c' * 64, {}, {})
            self.assertEqual(manifest['command'][-2:],
                             ['--acceptance-profile-id', runner.V2_PROFILE_ID])
            self.assertEqual(manifest['request']['performance_plan']['long_path_order'], order)
            self.write_json(run_root / 'input-manifest.json', manifest)
            with mock.patch.object(runner.host_tools, 'require_pwsh74',
                                   return_value='/usr/bin/pwsh'):
                command = runner.controller_command(self.root, self.root / 'bundle',
                    run_root, run, {'ssh_host': 'fixture-vm', 'expected_vm_id': 'fixture-id'},
                    {'expectedGuestSid': 'S-1-5-21-1-2-3-4'})
            self.assertEqual(command[command.index('-TestTimeoutSeconds') + 1], '600')
            self.assertEqual(command[command.index('-SuiteTimeoutSeconds') + 1], '1200')
            self.assertEqual(command[command.index('-AcceptanceProfileSha256') + 1],
                             runner.OWNED_PERFORMANCE_PROFILE_SHA256)
            self.assertEqual(command[command.index('-AcceptanceProfileId') + 1],
                             runner.V2_PROFILE_ID)
            self.assertNotEqual(run['run_id'], runner.performance_run(order)['run_id'])

    def test_prepared_performance_manifest_records_copied_exe_and_bundle_hashes(self):
        pin = "a" * 64
        inputs = {"bundle_manifest": {"sha256": "b" * 64},
                  "artifacts": {"application": {"sha256": pin}},
                  "source_sha": "c" * 40, "source_tree": "d" * 40}
        with mock.patch.object(runner, "run_input_artifacts", return_value=({}, inputs)):
            manifest = runner.input_manifest(self.root, self.root / "prepared", self.root / "run",
                                             runner.performance_run(), "e" * 64, {}, {},
                                             prepared_application_sha256=pin)
        self.assertEqual(manifest["prepared_bundle"], {
            "origin": "external-prepared-source-built-bundle",
            "bundle_manifest_sha256": "b" * 64, "application_sha256": pin})
        self.assertEqual(manifest["command"][-4:], ["--prepared-bundle-root",
            "<external-prepared-bundle-root>", "--expected-prepared-application-sha256", pin])
        with mock.patch.object(runner, "run_input_artifacts", return_value=({}, inputs)):
            with self.assertRaisesRegex(ValueError, "restricted to pinned performance runs"):
                runner.input_manifest(self.root, self.root, self.root,
                                      runner.appearance_pair_run(1366, 768, 96), "e" * 64, {}, {},
                                      prepared_application_sha256=pin)

    def test_appearance_pair_selects_one_bounded_run_and_explicit_v1_profile(self):
        pair = runner.appearance_pair_run(1366, 768, 96)
        self.assertEqual(pair["mode"], "appearance-pair")
        self.assertEqual(pair["run_id"], runner.APPEARANCE_PAIR_ID)
        self.assertEqual(len(runner.RUNS), 4)
        with mock.patch.object(runner.host_tools, "require_pwsh74", return_value="/usr/bin/pwsh"):
            command = runner.controller_command(
                self.root, self.root / "bundle", self.root / "pair", pair,
                {"ssh_host": "fixture-vm", "expected_vm_id": "fixture-id"},
                {"expectedGuestSid": "S-1-5-21-1-2-3-4"},
            )
        self.assertEqual(command[command.index("-AcceptanceMode") + 1], "appearance-pair")
        self.assertEqual(command[command.index("-AcceptanceProfileId") + 1],
                         "vm-automated-v1-win11-ntfs")
        self.assertEqual(command[command.index("-TestTimeoutSeconds") + 1], "600")

    def test_appearance_pair_v2_pins_profile_hash_in_controller_command(self):
        run_root = self.root / "pair"
        (run_root / "inputs").mkdir(parents=True)
        profile = b'{"schema":"darkrenamer-vm-automated-profile-v2"}\n'
        (run_root / "inputs" / runner.V2_PROFILE_FILE).write_bytes(profile)
        profile_hash = hashlib.sha256(profile).hexdigest()
        self.write_json(run_root / "input-manifest.json", {
            "acceptance_profile_id": runner.V2_PROFILE_ID,
            "acceptance_profile_sha256": profile_hash,
            "acceptance_profile": {"sha256": profile_hash},
        })
        pair = {**runner.appearance_pair_run(1366, 768, 96),
                "acceptance_profile_id": runner.V2_PROFILE_ID,
                "acceptance_profile_sha256": profile_hash}
        with mock.patch.object(runner.host_tools, "require_pwsh74", return_value="/usr/bin/pwsh"):
            command = runner.controller_command(
                self.root, self.root / "bundle", run_root, pair,
                {"ssh_host": "fixture-vm", "expected_vm_id": "fixture-id"},
                {"expectedGuestSid": "S-1-5-21-1-2-3-4"},
            )
        self.assertEqual(command[command.index("-AcceptanceProfileId") + 1], runner.V2_PROFILE_ID)
        self.assertEqual(command[command.index("-AcceptanceProfileSha256") + 1], profile_hash)
        (run_root / "inputs" / runner.V2_PROFILE_FILE).write_bytes(profile + b" ")
        with mock.patch.object(runner.host_tools, "require_pwsh74", return_value="/usr/bin/pwsh"):
            with self.assertRaisesRegex(ValueError, "immutable staged manifest"):
                runner.controller_command(
                    self.root, self.root / "bundle", run_root, pair,
                    {"ssh_host": "fixture-vm", "expected_vm_id": "fixture-id"},
                    {"expectedGuestSid": "S-1-5-21-1-2-3-4"},
                )

    def test_fixed_gui_v2_uses_distinct_ids_and_requires_frozen_profile(self):
        self.assertEqual([run["run_id"] for run in runner.V2_RUNS],
                         [f"{run['run_id']}-owned-v2" for run in runner.RUNS])
        self.assertEqual([run["mode"] for run in runner.V2_RUNS],
                         [run["mode"] for run in runner.RUNS])
        with self.assertRaisesRegex(ValueError, "V2 acceptance profile must be an ordinary file"):
            runner.main(self.root, ["--connection-profile", str(self.root / "missing.json"),
                                    "--output-root", str(self.root / "unused"),
                                    "--acceptance-profile-id", runner.V2_PROFILE_ID])

    def test_fixed_gui_v2_stages_and_rechecks_profile_before_controller(self):
        profile = b'{"schema":"darkrenamer-vm-automated-profile-v2"}\n'
        profile_hash = hashlib.sha256(profile).hexdigest()
        run_root = self.root / "fixed"
        (run_root / "inputs").mkdir(parents=True)
        (run_root / "inputs" / runner.V2_PROFILE_FILE).write_bytes(profile)
        (self.root / "config").mkdir()
        (self.root / "config" / runner.V2_PROFILE_FILE).write_bytes(profile)
        run = {**runner.V2_RUNS[0], "acceptance_profile_id": runner.V2_PROFILE_ID,
               "acceptance_profile_sha256": profile_hash}
        inputs = {"bundle_manifest": {}, "artifacts": {}, "source_sha": "a" * 40,
                  "source_tree": "b" * 40,
                  "acceptance_profile": {"file": f"inputs/{runner.V2_PROFILE_FILE}",
                                         "bytes": len(profile), "sha256": profile_hash}}
        with mock.patch.object(runner, "run_input_artifacts", return_value=({}, inputs)):
            manifest = runner.input_manifest(self.root, self.root / "bundle", run_root,
                                             run, "c" * 64, {}, {})
        self.assertEqual(manifest["command"][-2:], ["--acceptance-profile-id", runner.V2_PROFILE_ID])
        self.assertEqual(manifest["acceptance_profile_sha256"], profile_hash)
        self.write_json(run_root / "input-manifest.json", manifest)
        with mock.patch.object(runner.host_tools, "require_pwsh74", return_value="/usr/bin/pwsh"):
            command = runner.controller_command(
                self.root, self.root / "bundle", run_root, run,
                {"ssh_host": "fixture-vm", "expected_vm_id": "fixture-id"},
                {"expectedGuestSid": "S-1-5-21-1-2-3-4"})
        self.assertEqual(command[command.index("-AcceptanceProfileId") + 1], runner.V2_PROFILE_ID)
        self.assertEqual(command[command.index("-AcceptanceProfileSha256") + 1], profile_hash)
        self.assertNotIn("-TestTimeoutSeconds", command)
        (self.root / "config" / runner.V2_PROFILE_FILE).write_bytes(profile + b" ")
        with mock.patch.object(runner.host_tools, "require_pwsh74", return_value="/usr/bin/pwsh"):
            with self.assertRaisesRegex(ValueError, "changed after its immutable staging"):
                runner.controller_command(
                    self.root, self.root / "bundle", run_root, run,
                    {"ssh_host": "fixture-vm", "expected_vm_id": "fixture-id"},
                    {"expectedGuestSid": "S-1-5-21-1-2-3-4"})
        (self.root / "config" / runner.V2_PROFILE_FILE).write_bytes(profile)
        (run_root / "inputs" / runner.V2_PROFILE_FILE).write_bytes(profile + b" ")
        with mock.patch.object(runner.host_tools, "require_pwsh74", return_value="/usr/bin/pwsh"):
            with self.assertRaisesRegex(ValueError, "immutable staged manifest"):
                runner.controller_command(
                    self.root, self.root / "bundle", run_root, run,
                    {"ssh_host": "fixture-vm", "expected_vm_id": "fixture-id"},
                    {"expectedGuestSid": "S-1-5-21-1-2-3-4"})

    def test_gui_apply_requires_fixed_case_owned_profile_and_prepared_bundle(self):
        base = ["--output-root", str(self.root / "gui-apply-output"),
                "--connection-profile", str(self.root / "missing.json"),
                "--diagnostic", runner.GUI_APPLY_MODE]
        with self.assertRaisesRegex(ValueError, "explicit owned V2"):
            runner.main(self.root, base)
        selected = base + ["--gui-apply-case", "success-1000"]
        with self.assertRaisesRegex(ValueError, "explicit owned V2"):
            runner.main(self.root, selected)
        selected += ["--acceptance-profile-id", runner.V2_PROFILE_ID]
        with self.assertRaisesRegex(ValueError, "exactly one fixed case"):
            runner.main(self.root, base + ["--acceptance-profile-id", runner.V2_PROFILE_ID])
        with self.assertRaisesRegex(ValueError, "requires a prepared bundle"):
            runner.main(self.root, selected)
        held = selected + ["--prepared-bundle-root", str(self.root / "unused-bundle"),
                           "--expected-prepared-application-sha256", "0" * 64]
        with self.assertRaisesRegex(ValueError, "retained original roots have an accepted"):
            runner.main(self.root, held)
        for case in runner.GUI_APPLY_CASES:
            run = runner.gui_apply_run(case)
            self.assertEqual(run["run_id"], runner.GUI_APPLY_RUN_PREFIX + case)
            self.assertEqual(run["acceptance_profile_id"], runner.V2_PROFILE_ID)
        with self.assertRaises(ValueError):
            runner.gui_apply_run("success-500")
        self.assertFalse((self.root / "gui-apply-output").exists())

    def test_runtime_baseline_requires_fixed_prepared_owned_plan_before_vm(self):
        base = ["--output-root", str(self.root / "runtime-output"),
                "--connection-profile", str(self.root / "missing.json"),
                "--diagnostic", runner.RUNTIME_BASELINE_MODE]
        with self.assertRaisesRegex(ValueError, "explicit owned V2"):
            runner.main(self.root, base)
        selected = base + ["--acceptance-profile-id", runner.V2_PROFILE_ID]
        with self.assertRaisesRegex(ValueError, "requires a prepared bundle"):
            runner.main(self.root, selected)
        prepared = selected + ["--prepared-bundle-root", str(self.root / "bundle"),
                               "--expected-prepared-application-sha256", "a" * 64]
        for extra, message in ((["--desktop-width", "1280"], "desktop overrides"),
                               (["--desktop-dpi", "144"], "desktop overrides"),
                               (["--configuration-set", "focused"], "configuration set"),
                               (["--performance-column-order", "hidden-visible"], "Long-path order"),
                               (["--icon-endpoint-method", runner.ICON_BASELINE_METHOD], "Icon endpoint")):
            with self.subTest(extra=extra), self.assertRaisesRegex(ValueError, message):
                runner.main(self.root, prepared + extra)
        self.assertFalse((self.root / "runtime-output").exists())
        run = runner.runtime_baseline_run()
        inputs = {"bundle_manifest": {"sha256": "b" * 64},
                  "artifacts": {"application": {"sha256": "a" * 64}},
                  "acceptance_profile": {"sha256": runner.OWNED_PERFORMANCE_PROFILE_SHA256},
                  "source_sha": "c" * 40, "source_tree": "d" * 40}
        with mock.patch.object(runner, "run_input_artifacts", return_value=({}, inputs)):
            manifest = runner.input_manifest(self.root, self.root, self.root, run, "f" * 64,
                                              {}, {}, prepared_application_sha256="a" * 64)
        self.assertEqual(manifest["request"]["runtime_baseline_plan"], runner.RUNTIME_BASELINE_PLAN)
        self.assertNotIn("performance_plan", manifest["request"])
        self.assertNotIn("endpoint_method", manifest["request"])
        self.assertEqual(manifest["run_id"], runner.RUNTIME_BASELINE_RUN_ID)
        self.assertEqual(manifest["command"][-2:], ["--acceptance-profile-id", runner.V2_PROFILE_ID])
        with mock.patch.object(runner, "run_input_artifacts", return_value=({}, inputs)):
            with self.assertRaisesRegex(ValueError, "requires a pinned prepared executable"):
                runner.input_manifest(self.root, self.root, self.root, run, "f" * 64, {}, {})

    def test_icon_settlement_has_new_method_prepared_pin_and_v2_profile(self):
        run = {**runner.icon_settlement_run(), "acceptance_profile_sha256": "e" * 64}
        pin = "a" * 64
        inputs = {"bundle_manifest": {"sha256": "b" * 64},
                  "artifacts": {"application": {"sha256": pin}},
                  "acceptance_profile": {"sha256": "e" * 64},
                  "source_sha": "c" * 40, "source_tree": "d" * 40}
        with mock.patch.object(runner, "run_input_artifacts", return_value=({}, inputs)):
            manifest = runner.input_manifest(self.root, self.root, self.root, run, "f" * 64,
                                             {}, {}, prepared_application_sha256=pin)
        self.assertEqual(manifest["request"]["endpoint_method"], "async-status-v1")
        self.assertEqual(manifest["request"]["settlement_plan"], runner.ICON_SETTLEMENT_PLAN)
        self.assertEqual(manifest["run_id"], runner.ICON_SETTLEMENT_RUN_ID)
        self.assertEqual(manifest["acceptance_profile_id"], runner.V2_PROFILE_ID)
        self.assertEqual(manifest["command"][-2:], ["--acceptance-profile-id", runner.V2_PROFILE_ID])
        self.assertEqual(manifest["prepared_bundle"]["application_sha256"], pin)
        with mock.patch.object(runner, "run_input_artifacts", return_value=({}, inputs)):
            with self.assertRaisesRegex(ValueError, "requires a pinned prepared executable"):
                runner.input_manifest(self.root, self.root, self.root, run, "f" * 64, {}, {})

    def test_icon_settlement_rejects_unpinned_or_v1_selection_before_output(self):
        base = ["--output-root", str(self.root / "icon-output"),
                "--connection-profile", str(self.root / "missing.json"),
                "--diagnostic", "icon-settlement"]
        with self.assertRaisesRegex(ValueError, "explicit V2"):
            runner.main(self.root, base)
        with self.assertRaisesRegex(ValueError, "requires a prepared bundle"):
            runner.main(self.root, base + ["--acceptance-profile-id", runner.V2_PROFILE_ID])
        self.assertFalse((self.root / "icon-output").exists())

    def test_synchronous_icon_baseline_requires_explicit_frozen_identity(self):
        run = {**runner.icon_settlement_run(runner.ICON_BASELINE_METHOD),
               "acceptance_profile_sha256": "e" * 64,
               "expected_run_source_sha": "c" * 40}
        pin = "a" * 64
        inputs = {"bundle_manifest": {"sha256": "b" * 64},
                  "artifacts": {"application": {"sha256": pin}},
                  "acceptance_profile": {"sha256": "e" * 64},
                  "source_sha": "c" * 40, "source_tree": "d" * 40}
        with mock.patch.object(runner, "run_input_artifacts", return_value=({}, inputs)):
            manifest = runner.input_manifest(self.root, self.root, self.root, run, "f" * 64,
                                             {}, {}, prepared_application_sha256=pin)
        self.assertEqual(manifest["run_id"], runner.ICON_BASELINE_RUN_ID)
        self.assertEqual(manifest["request"]["endpoint_method"], runner.ICON_BASELINE_METHOD)
        self.assertEqual(manifest["request"]["baseline_product_source_sha"],
                         runner.ICON_BASELINE_PRODUCT_SOURCE_SHA)
        self.assertEqual(manifest["command"][-6:], [
            "--icon-endpoint-method", runner.ICON_BASELINE_METHOD,
            "--baseline-product-source-sha", runner.ICON_BASELINE_PRODUCT_SOURCE_SHA,
            "--expected-run-source-sha", "c" * 40])
        with mock.patch.object(runner, "run_input_artifacts", return_value=({}, inputs)):
            with self.assertRaisesRegex(ValueError, "exact frozen run source"):
                runner.input_manifest(self.root, self.root, self.root,
                                      {**run, "expected_run_source_sha": "d" * 40}, "f" * 64,
                                      {}, {}, prepared_application_sha256=pin)
        base = ["--output-root", str(self.root / "baseline-output"),
                "--connection-profile", str(self.root / "missing.json"),
                "--diagnostic", runner.ICON_SETTLEMENT_MODE,
                "--acceptance-profile-id", runner.V2_PROFILE_ID,
                "--icon-endpoint-method", runner.ICON_BASELINE_METHOD]
        for options in ([],
                        ["--baseline-product-source-sha", "d" * 40,
                         "--expected-run-source-sha", "c" * 40],
                        ["--baseline-product-source-sha", runner.ICON_BASELINE_PRODUCT_SOURCE_SHA]):
            with self.assertRaisesRegex(ValueError, "original product reference and exact frozen run source"):
                runner.main(self.root, base + options)
        self.assertFalse((self.root / "baseline-output").exists())

        config = self.root / "config"
        config.mkdir()
        (config / runner.V2_PROFILE_FILE).write_bytes(
            (Path(__file__).parents[3] / "config" / runner.V2_PROFILE_FILE).read_bytes())
        complete = base + ["--baseline-product-source-sha", runner.ICON_BASELINE_PRODUCT_SOURCE_SHA,
                           "--expected-run-source-sha", "c" * 40,
                           "--prepared-bundle-root", str(self.root / "prepared"),
                           "--expected-prepared-application-sha256", "a" * 64]
        for checkout_sha, bundle_sha in (("d" * 40, "c" * 40),
                                         ("c" * 40, "d" * 40)):
            with mock.patch.object(runner, "validate_prepared_bundle",
                                   return_value={"source_sha": bundle_sha}), \
                 mock.patch.object(runner, "checked_new_root",
                                   return_value=self.root / "baseline-output"), \
                 mock.patch.object(runner, "source_identity",
                                   return_value=(checkout_sha, "e" * 40)), \
                 self.assertRaisesRegex(ValueError, "exact run source differs"):
                runner.main(self.root, complete)
        self.assertFalse((self.root / "baseline-output").exists())

    def test_focused_manifest_command_replays_without_desktop_overrides(self):
        inputs = {"bundle_manifest": {}, "artifacts": {}, "source_sha": "a" * 40,
                  "source_tree": "b" * 40}
        with mock.patch.object(runner, "run_input_artifacts", return_value=({}, inputs)):
            manifest = runner.input_manifest(self.root, self.root / "bundle", self.root / "run",
                                             runner.FOCUSED_PAIR_RUNS[0], "c" * 64, {}, {})
        command = manifest["command"]
        self.assertEqual(command[command.index("--configuration-set") + 1], "focused")
        self.assertNotIn("--desktop-width", command)
        self.assertNotIn("--desktop-height", command)
        self.assertNotIn("--desktop-dpi", command)

    def test_focused_pair_configurations_reuse_one_bounded_run_shape(self):
        runs = runner.FOCUSED_PAIR_RUNS
        self.assertEqual(len(runs), 5)
        self.assertEqual(len({row["run_id"] for row in runs}), 5)
        self.assertEqual([(row["dpi"], row["text_scale_percent"], row["high_contrast"])
                          for row in runs],
                         [(96, 100, False), (144, 100, False), (192, 100, False),
                          (96, 150, False), (96, 100, True)])
        self.assertTrue(all((row["width"], row["height"]) == (1920, 1080) for row in runs))
        self.assertEqual(runs[-1]["appearance"], "system")
        with mock.patch.object(runner.host_tools, "require_pwsh74", return_value="/usr/bin/pwsh"):
            command = runner.controller_command(
                self.root, self.root / "bundle", self.root / "forced", runs[-1],
                {"ssh_host": "fixture-vm", "expected_vm_id": "fixture-id"},
                {"expectedGuestSid": "S-1-5-21-1-2-3-4"},
            )
        self.assertIn("-AcceptanceHighContrast", command)
        self.assertEqual(command[command.index("-AcceptanceAppearance") + 1], "system")
        self.assertEqual(command[command.index("-AcceptanceTextScalePercent") + 1], "100")

    def test_focused_pair_manifest_records_replayable_set_selection(self):
        run = runner.FOCUSED_PAIR_RUNS[0]
        inputs = {"source_sha": "a" * 40, "source_tree": "b" * 40,
                  "bundle_manifest": {"sha256": "c" * 64}, "artifacts": {}}
        with mock.patch.object(runner, "run_input_artifacts", return_value=({}, inputs)):
            manifest = runner.input_manifest(
                self.root, self.root, self.root, run, "d" * 64, {}, {},
            )
        self.assertEqual(manifest["command"].count("--configuration-set"), 1)
        self.assertEqual(manifest["command"][-2:], ["--configuration-set", "focused"])
        self.assertNotIn("--desktop-width", manifest["command"])
        self.assertNotIn("--desktop-height", manifest["command"])
        self.assertNotIn("--desktop-dpi", manifest["command"])

    def test_consumer_policies_preserve_formats_alpha_and_axis_limits(self):
        grayscale = png_bytes(1, 1, 0, b"\0\x12")
        self.assertEqual(evidence.decode_png(grayscale, "gray"), (1, 1, b"\x12\x12\x12\xff"))
        with self.assertRaisesRegex(ValueError, "fixed raster contract"):
            runner.decode_png(self.write_png("gray.png", grayscale))
        transparent = png_bytes(2, 1, 6, b"\0\x12\x34\x56\xff\x12\x34\x56\x00")
        self.assertEqual(runner.decode_png(self.write_png("alpha.png", transparent))[2][-1], 0)
        with self.assertRaisesRegex(evidence.EvidenceError, "non-opaque"):
            evidence.decode_png(transparent, "alpha")
        wide = png_bytes(8193, 1, 0, b"\0" + b"\x12" * 8193)
        self.assertEqual(evidence.decode_png(wide, "wide")[:2], (8193, 1))
        wide_rgb = png_bytes(8193, 1, 2, b"\0" + b"\x12" * (8193 * 3))
        with mock.patch.object(codec.zlib, "decompressobj") as inflate:
            with self.assertRaisesRegex(ValueError, "fixed raster contract"):
                runner.decode_png(self.write_png("wide.png", wide_rgb))
            inflate.assert_not_called()

    def test_four_runs_are_fixed_and_ordered_for_reference_resolution(self):
        self.assertEqual(
            [(row["mode"], row["width"], row["height"], row["dpi"], row["text_scale_percent"])
             for row in runner.RUNS],
            [
                ("full-context", 800, 600, 96, 100),
                ("standard", 800, 600, 96, 100),
                ("text-scale", 800, 600, 96, 150),
                ("tooltip", 1366, 768, 144, 100),
            ],
        )

    def test_apply_entry_accepts_only_observed_public_entry_variants(self):
        rail = {"input": "visible-command-rail", "menu_entry": None}
        file_element = {
            "automation_id": "menu", "name": "파일(F)", "control_type": "ControlType.MenuItem",
            "enabled": True, "keyboard_focusable": True, "offscreen": False,
            "native_handle": 0,
            "bounds": {"x": 10.0, "y": 20.0, "width": 100.0, "height": 30.0},
        }
        apply_element = {**file_element, "name": "변경 적용"}
        target = {"x": 60, "y": 35, "hit_window": 101, "root_window": 202}
        menu = {
            "input": "physical-mouse-file-menu-public-apply",
            "menu_entry": {
                "file": file_element, "file_target": target,
                "apply": apply_element, "apply_target": dict(target),
            },
        }
        for entry in (rail, menu):
            self.assertTrue(runner.valid_apply_entry(entry), entry)

        invalid = [
            {"input": "visible-command-rail", "menu_entry": {}},
            {"input": "physical-mouse-file-menu-public-apply", "menu_entry": None},
            {"input": "physical-mouse", "menu_entry": "public-apply"},
            {"input": "keyboard-ctrl-s-with-visible-listview-infotip", "menu_entry": None},
            {**rail, "extra": True},
            {**menu, "menu_entry": {**menu["menu_entry"], "extra": True}},
            {**menu, "menu_entry": {**menu["menu_entry"], "file_target": {
                **target, "x": 111,
            }}},
            {**menu, "menu_entry": {**menu["menu_entry"], "apply": {
                **apply_element, "enabled": False,
            }}},
            {**menu, "menu_entry": {**menu["menu_entry"], "apply_target": {
                **target, "hit_window": True,
            }}},
        ]
        for entry in invalid:
            self.assertFalse(runner.valid_apply_entry(entry), entry)

    def test_visible_control_accepts_finite_uia_double_bounds_only_inside_work_area(self):
        work_area = {"left": 0, "top": 0, "right": 800, "bottom": 552}

        def tree(bounds):
            return [{
                "automation_id": "1101", "enabled": True, "offscreen": False,
                "bounds": bounds,
            }]

        integral = {"x": 203.0, "y": 411.0, "width": 478.0, "height": 41.0}
        fractional = {"x": 203.25, "y": 410.5, "width": 478.5, "height": 41.25}
        self.assertTrue(runner.visible_control(tree(integral), "1101", work_area))
        self.assertTrue(runner.visible_control(tree(fractional), "1101", work_area))
        for invalid in (
            {**integral, "x": True},
            {**integral, "width": float("inf")},
            {**integral, "height": float("nan")},
            {**integral, "width": 0.0},
            {**integral, "x": -0.25},
            {**integral, "y": 540.0, "height": 12.25},
        ):
            self.assertFalse(
                runner.visible_control(tree(invalid), "1101", work_area),
                invalid,
            )

    def test_reference_pins_input_and_final_result_with_one_fixed_scope(self):
        run_root = self.root / runner.RUNS[0]["run_id"]
        (run_root / "output").mkdir(parents=True)
        self.write_json(run_root / "input-manifest.json", {
            "run_id": runner.RUNS[0]["run_id"],
            "request": {"mode": "full-context"},
        })
        self.write_json(run_root / "output" / "run-result.json", {"status": "review_required"})
        reference = runner.reference_for(run_root)
        self.assertEqual(reference["scope"], ["full-context-semantics-v1"])
        self.assertEqual(reference["input_manifest_sha256"], runner.digest(run_root / "input-manifest.json"))
        self.assertEqual(reference["result_sha256"], runner.digest(run_root / "output" / "run-result.json"))

    def test_finalize_uses_acyclic_input_raw_cleanup_collection_result_order(self):
        run_root = self.root / "run"
        output = run_root / "output"
        output.mkdir(parents=True)
        manifest = {
            "schema_version": 1,
            "run_id": "run",
            "source_sha": "a" * 40,
            "host_preflight": {"system": "linux", "release": "test", "architecture": "x86_64"},
            "request": {"mode": "standard"},
            "artifacts": {
                key: {"sha256": character * 64}
                for key, character in (("application", "b"), ("runner", "c"), ("observer", "d"))
            },
        }
        self.write_json(run_root / "input-manifest.json", manifest)
        input_hash = runner.digest(run_root / "input-manifest.json")
        observations = {
            "environment": {
                "hwnd_dpi": 96, "text_scale_factor_percent": 100,
                "physical_screen": {"left": 0, "top": 0, "right": 800, "bottom": 600, "width": 800, "height": 600},
                "work_area": {"left": 0, "top": 0, "right": 800, "bottom": 552, "width": 800, "height": 552},
            },
        }
        self.write_json(output / "acceptance-observations.json", observations)
        self.write_json(output / "acceptance-result.json", {
            "status": "review_required",
            "assertions": {
                "overall": "passed",
                "scenario": {
                    "appearance": "light",
                    "semantic_assertions": {
                        name: True for name in runner.MODE_SEMANTICS["standard"]
                    },
                },
            },
            "guest_cleanup": True,
            "acceptance_observations": observations,
            "observations": {
                "file": "acceptance-observations.json",
                "sha256": runner.digest(output / "acceptance-observations.json"),
            },
        })
        self.write_json(output / "platform-preflight.json", {
            "guest_platform": {"system": "windows", "os_version": "10.0", "build": "1", "architecture": "x86_64"},
        })
        self.write_json(output / "cleanup.json", {
            "input_manifest_sha256": input_hash,
            "status": "passed",
        })
        self.write_json(output / "transport.json", {
            "observer_process": {"state": "exited", "exit_code": 0},
        })
        with mock.patch.object(
            runner, "project_raw_semantics",
            return_value={name: True for name in runner.MODE_SEMANTICS["standard"]},
        ):
            runner.finalize_run(run_root)
        collection = json.loads((run_root / "collection.json").read_text())
        paths = {row["relative_path"] for row in collection["files"]}
        self.assertIn("cleanup.json", paths)
        self.assertNotIn("run-result.json", paths)
        result = json.loads((output / "run-result.json").read_text())
        self.assertEqual(result["input_manifest_sha256"], input_hash)
        self.assertEqual(result["collection_sha256"], runner.digest(run_root / "collection.json"))
        self.assertEqual(result["cleanup_sha256"], runner.digest(output / "cleanup.json"))
        self.assertEqual(result["actual"]["appearance"], "light")

    def test_pair_collection_requires_all_69_original_captures(self):
        run_root = self.root / runner.APPEARANCE_PAIR_ID
        output = run_root / "output"
        output.mkdir(parents=True)
        for index in range(69):
            (output / f"capture-{index:02}.png").write_bytes(b"original-fixture")
        self.assertEqual(len(runner.collection_document(run_root, "a" * 64, runner.APPEARANCE_PAIR_ID)["files"]), 69)
        (output / "capture-65.png").unlink()
        with self.assertRaisesRegex(ValueError, "exactly 69 original PNGs"):
            runner.collection_document(run_root, "a" * 64, runner.APPEARANCE_PAIR_ID)

    def test_focused_forced_colors_requires_three_additional_captures(self):
        run_id = runner.FOCUSED_PAIR_RUNS[-1]["run_id"]
        run_root = self.root / run_id
        output = run_root / "output"
        output.mkdir(parents=True)
        for index in range(72):
            (output / f"capture-{index:02}.png").write_bytes(b"original-fixture")
        self.assertEqual(len(runner.collection_document(run_root, "a" * 64, run_id)["files"]), 72)
        (output / "capture-68.png").unlink()
        with self.assertRaisesRegex(ValueError, "exactly 72 original PNGs"):
            runner.collection_document(run_root, "a" * 64, run_id)

    def test_collection_rejects_symlinked_output(self):
        run_root = self.root / "symlink"
        output = run_root / "output"
        output.mkdir(parents=True)
        outside = self.root / "outside"
        outside.write_text("outside")
        (output / "link").symlink_to(outside)
        with self.assertRaisesRegex(ValueError, "symlinks"):
            runner.collection_document(run_root, "a" * 64, "symlink")

    def test_semantic_projection_requires_exact_true_raw_mode_fields(self):
        expected = runner.MODE_SEMANTICS["standard"]
        raw = {
            "overall": "passed",
            "scenario": {"semantic_assertions": {name: True for name in expected}},
        }
        self.assertEqual(
            runner.semantic_assertions(raw, "standard", raw["scenario"]["semantic_assertions"]),
            {"overall": "passed", "semantics": {name: True for name in sorted(expected)}},
        )
        raw["scenario"]["semantic_assertions"][next(iter(expected))] = False
        with self.assertRaisesRegex(ValueError, "incomplete or failed"):
            runner.semantic_assertions(raw, "standard", raw["scenario"]["semantic_assertions"])

    def test_materialized_inputs_are_run_relative_and_byte_bound(self):
        source = self.root / "source"
        source.mkdir()
        files = {}
        for name in (
            "bundle.json", "DarkReNamer.exe", "windows-vm-guest.ps1",
            "windows-vm-acceptance.ps1", "run-gui-regression.py",
            "run-windows-vm-tests.ps1", "Cargo.lock", "test-windows-vm.py",
        ):
            path = source / name
            path.write_bytes(name.encode())
            files[name] = path
        run_root = self.root / "run-inputs"
        run_root.mkdir()
        rows = runner.materialize_inputs(run_root, files)
        self.assertEqual(set(rows), set(files))
        for name, row in rows.items():
            self.assertEqual(row["file"], f"inputs/{name}")
            self.assertEqual(row["sha256"], hashlib.sha256(name.encode()).hexdigest())
            self.assertEqual((run_root / row["file"]).read_bytes(), name.encode())

    def test_runtime_inputs_preserve_and_verify_complete_native_bundle(self):
        repo = self.root / "repo"
        bundle = self.root / "bundle"
        (repo / "scripts").mkdir(parents=True)
        bundle.mkdir()
        for relative in (
            "scripts/windows-vm-acceptance.ps1", "scripts/run-gui-regression.py",
            "scripts/run-windows-vm-tests.ps1", "scripts/test-windows-vm.py", "Cargo.lock",
        ):
            path = repo / relative
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(relative.encode())
        for name in ("DarkReNamer.exe", "windows-vm-guest.ps1", "darkrenamer-core-tests.exe"):
            (bundle / name).write_bytes(name.encode())
        source = "a" * 40
        manifest = {
            "schema_version": 1,
            "source_sha": source,
            "source_state": "clean",
            "cargo_lock_sha256": runner.digest(repo / "Cargo.lock"),
            "application": runner.artifact(bundle / "DarkReNamer.exe"),
            "runner": runner.artifact(bundle / "windows-vm-guest.ps1"),
            "test_binaries": [runner.artifact(bundle / "darkrenamer-core-tests.exe")],
        }
        self.write_json(bundle / "bundle.json", manifest)

        with mock.patch.object(runner, "source_identity", return_value=(source, "b" * 40)), \
                mock.patch.object(runner, "staged_tooling_files", return_value=[]):
            run_root = self.root / "complete"
            run_root.mkdir()
            runner.run_input_artifacts(repo, bundle, run_root)
            copied = run_root / "inputs" / "darkrenamer-core-tests.exe"
            self.assertEqual(copied.read_bytes(), b"darkrenamer-core-tests.exe")

            (bundle / "darkrenamer-core-tests.exe").unlink()
            missing_root = self.root / "missing"
            missing_root.mkdir()
            with self.assertRaisesRegex(ValueError, "ordinary file"):
                runner.run_input_artifacts(repo, bundle, missing_root)

            (bundle / "darkrenamer-core-tests.exe").write_bytes(b"tampered")
            tampered_root = self.root / "tampered"
            tampered_root.mkdir()
            with self.assertRaisesRegex(ValueError, "hash differs"):
                runner.run_input_artifacts(repo, bundle, tampered_root)

    def test_prepared_performance_bundle_rejects_wrong_source_exe_and_incomplete_inputs(self):
        repo = self.root / "repo"
        bundle = self.root / "prepared"
        (repo / "scripts").mkdir(parents=True)
        bundle.mkdir()
        (repo / "Cargo.lock").write_bytes(b"locked")
        (repo / "scripts" / "windows-vm-guest.ps1").write_bytes(b"native runner")
        (bundle / "DarkReNamer.exe").write_bytes(b"frozen production exe")
        (bundle / "windows-vm-guest.ps1").write_bytes(b"native runner")
        (bundle / "darkrenamer-core-tests.exe").write_bytes(b"native test")
        (bundle / "tooling-bundle.json").write_bytes(b"{}")
        (bundle / "tooling-loader.py").write_bytes(b"module")
        reference = lambda name: {"file": name, "sha256": runner.digest(bundle / name),
                                  "size": (bundle / name).stat().st_size}
        record = {"schema_version": 1, "manifest": reference("tooling-bundle.json"),
                  "modules": [{"role": "vm-launcher", **reference("tooling-loader.py")}]}
        for role in ("powershell-controller-entry", "powershell-ui-entry", "powershell-guest-entry"):
            filename = role + ".psm1"
            (bundle / filename).write_bytes(b"module")
            record["modules"].append({"role": role, **reference(filename)})
        self.write_json(bundle / "tooling-record.json", record)
        source = "a" * 40
        manifest = {"schema_version": 1, "source_sha": source, "source_state": "clean",
                    "target": runner.launcher.TARGET,
                    "cargo_lock_sha256": runner.digest(repo / "Cargo.lock"),
                    "application": runner.artifact(bundle / "DarkReNamer.exe"),
                    "runner": runner.artifact(bundle / "windows-vm-guest.ps1"),
                    "test_binaries": [runner.artifact(bundle / "darkrenamer-core-tests.exe")]}
        self.write_json(bundle / "bundle.json", manifest)
        trusted = {"manifest": record["manifest"], "modules": record["modules"]}
        pin = manifest["application"]["sha256"]
        with mock.patch.object(runner, "source_identity", return_value=(source, "b" * 40)), \
                mock.patch.object(runner, "trusted_tooling_inventory", return_value=trusted):
            self.assertEqual(runner.validate_prepared_bundle(repo, bundle, pin), manifest)
            incomplete_record = {**record, "modules": record["modules"][:1]}
            self.write_json(bundle / "tooling-record.json", incomplete_record)
            with self.assertRaisesRegex(ValueError, "native GUI execution closure"):
                runner.validate_prepared_bundle(repo, bundle, pin)
            self.write_json(bundle / "tooling-record.json", record)
            with self.assertRaisesRegex(ValueError, "application pin"):
                runner.validate_prepared_bundle(repo, bundle, "f" * 64)
            (bundle / "DarkReNamer.exe").write_bytes(b"tampered")
            with self.assertRaisesRegex(ValueError, "Application hash differs"):
                runner.validate_prepared_bundle(repo, bundle, pin)
            (bundle / "DarkReNamer.exe").write_bytes(b"frozen production exe")
            (bundle / "tooling-loader.py").write_bytes(b"tampered")
            with self.assertRaisesRegex(ValueError, "Staged tooling member .* differs"):
                runner.validate_prepared_bundle(repo, bundle, pin)
            (bundle / "tooling-loader.py").write_bytes(b"module")
            manifest["source_sha"] = "c" * 40
            self.write_json(bundle / "bundle.json", manifest)
            with self.assertRaisesRegex(ValueError, "source differ"):
                runner.validate_prepared_bundle(repo, bundle, pin)
            manifest["source_sha"] = source
            self.write_json(bundle / "bundle.json", manifest)
            (bundle / "darkrenamer-core-tests.exe").unlink()
            with self.assertRaisesRegex(ValueError, "ordinary file"):
                runner.validate_prepared_bundle(repo, bundle, pin)

    def test_prepared_bundle_options_are_performance_only_and_paired(self):
        base = ["--output-root", str(self.root / "output"),
                "--connection-profile", str(self.root / "missing.json")]
        with self.assertRaisesRegex(ValueError, "require the performance diagnostic together"):
            runner.main(self.root, base + ["--prepared-bundle-root", str(self.root)])
        with self.assertRaisesRegex(ValueError, "require the performance diagnostic together"):
            runner.main(self.root, base + ["--prepared-bundle-root", str(self.root),
                                          "--expected-prepared-application-sha256", "a" * 64])

    def test_invalid_prepared_bundle_stops_before_guest_or_build(self):
        repo = self.root / "repo"
        repo.mkdir()
        bundle = self.root / "prepared"
        bundle.mkdir()
        args = ["--output-root", str(self.root / "attempt"),
                "--connection-profile", str(self.root / "missing-profile.json"),
                "--diagnostic", "performance-sample", "--prepared-bundle-root", str(bundle),
                "--expected-prepared-application-sha256", "a" * 64]
        with mock.patch.object(runner, "validate_prepared_bundle", side_effect=ValueError("bad prepared bundle")), \
                mock.patch.object(runner, "guest_preflight") as guest, \
                mock.patch.object(runner.launcher, "build_bundle") as build:
            with self.assertRaisesRegex(ValueError, "bad prepared bundle"):
                runner.main(repo, args)
            guest.assert_not_called()
            build.assert_not_called()
        self.assertFalse((self.root / "attempt").exists())

    def test_controller_streams_are_captured_outside_empty_output_then_collected(self):
        run_root = self.root / "stream-run"
        output = run_root / "output"
        run_root.mkdir()
        self.write_json(run_root / "input-manifest.json", {"run_id": "stream-run"})

        @contextmanager
        def desktop(_arguments, evidence_root):
            self.assertEqual(evidence_root, run_root)
            yield {"expectedGuestSid": "S-1-5-21-1-2-3-4", "leaseId": "a" * 32}

        native_runner = runner.launcher

        def controller(*_arguments, **keywords):
            self.assertEqual(list(output.iterdir()), [])
            keywords["stdout"].write("controller stdout\n")
            keywords["stderr"].write("controller stderr\n")
            observations = {
                "environment": {"text_scale_factor_percent": 100},
            }
            self.write_json(output / "acceptance-observations.json", observations)
            self.write_json(output / "acceptance-result.json", {
                "status": "review_required", "guest_cleanup": True,
                "acceptance_observations": observations,
                "observations": {
                    "file": "acceptance-observations.json",
                    "sha256": runner.digest(output / "acceptance-observations.json"),
                },
            })
            self.write_json(output / "transport.json", {
                "status": "collected", "guest_cleanup": True,
                "observer_process": {"state": "exited", "exit_code": 0},
            })
            return SimpleNamespace(poll=lambda: 0, wait=lambda timeout: 0)

        with mock.patch.object(runner, "controller_command", return_value=["controller"]), \
                mock.patch.object(runner.subprocess, "Popen", side_effect=controller), \
                mock.patch.object(runner.launcher, "managed_desktop", side_effect=desktop), \
                mock.patch.object(runner, "finalize_run"):
            runner.execute_run(
                self.root, self.root, run_root,
                {"run_id": "stream-run", "mode": "full-context", "text_scale_percent": 100,
                 "dpi": 96, "width": 800, "height": 600},
                {"ssh_host": "fixture", "desktop_helper": "C:\\fixture.ps1"}, native_runner,
            )
        self.assertEqual((output / "controller.stdout.txt").read_text(), "controller stdout\n")
        self.assertEqual((output / "controller.stderr.txt").read_text(), "controller stderr\n")
        cleanup = json.loads((output / "cleanup.json").read_text())
        self.assertTrue(cleanup["desktop_restore"])
        self.assertEqual(cleanup["controller_exit_code"], 0)

    def test_cleanup_summary_requires_all_resource_results_independent_of_controller_exit(self):
        cases = (
            ("all-clean", True, True, True, 0, "passed"),
            ("fixture-failed", False, True, True, 0, "failed"),
            ("process-failed", True, False, True, 0, "failed"),
            ("process-unreported", True, None, True, 0, "failed"),
            ("guest-failed", True, True, False, 0, "failed"),
            ("transport-missing", True, True, None, 0, "failed"),
            ("operation-failed-resources-clean", True, True, True, 1, "passed"),
        )
        for name, fixture, process, guest, exit_code, expected_status in cases:
            with self.subTest(name=name):
                run_root = self.root / name
                run_root.mkdir()
                output = run_root / "output"
                self.write_json(run_root / "input-manifest.json", {"run_id": name})

                @contextmanager
                def desktop(_arguments, evidence_root):
                    self.assertEqual(evidence_root, run_root)
                    yield {"expectedGuestSid": "S-1-5-21-1-2-3-4", "leaseId": "a" * 32}

                def controller(*_arguments, **_keywords):
                    self.write_json(output / "acceptance-observations.json", {
                        "environment": {"text_scale_factor_percent": 100},
                    })
                    self.write_json(output / "acceptance-result.json", {
                        "guest_cleanup": fixture, "process_cleanup": process,
                    })
                    if guest is not None:
                        self.write_json(output / "transport.json", {"guest_cleanup": guest})
                    return SimpleNamespace(poll=lambda: exit_code, wait=lambda timeout: exit_code)

                with mock.patch.object(runner, "controller_command", return_value=["controller"]), \
                        mock.patch.object(runner.subprocess, "Popen", side_effect=controller), \
                mock.patch.object(runner.launcher, "managed_desktop", side_effect=desktop), \
                        mock.patch.object(runner, "finalize_run") as finalize:
                    arguments = (
                        self.root, self.root, run_root,
                        {"run_id": name, "mode": "full-context", "text_scale_percent": 100,
                         "dpi": 96, "width": 800, "height": 600},
                        {"ssh_host": "fixture", "desktop_helper": "C:\\fixture.ps1"},
                        runner.launcher,
                    )
                    if exit_code or guest is None:
                        with self.assertRaisesRegex(ValueError, "transport failed|summary is incomplete"):
                            runner.execute_run(*arguments)
                        finalize.assert_not_called()
                    else:
                        runner.execute_run(*arguments)
                        finalize.assert_called_once_with(run_root)
                cleanup = json.loads((output / "cleanup.json").read_text())
                self.assertEqual(cleanup["status"], expected_status)
                self.assertEqual(cleanup["controller_exit_code"], exit_code)
                self.assertEqual(cleanup["fixture"], fixture)
                self.assertEqual(cleanup["process"], process is True)
                self.assertEqual(cleanup["guest"], guest is True)
                self.assertTrue(cleanup["desktop_restore"])
                self.assertTrue(cleanup["text_scale_restore"])

    def test_gui_failure_handshake_closes_desktop_before_signal_and_reaps_exact_child(self):
        for variant in ("v1", "v2", "wrong-nonce", "wrong-profile", "changed-original", "stop-failed"):
            with self.subTest(variant=variant):
                run_root = self.root / variant
                run_root.mkdir()
                output = run_root / "output"
                self.write_json(run_root / "input-manifest.json", {"run_id": variant})
                run = {"run_id": variant, "mode": "performance-sample", "text_scale_percent": 100,
                       "dpi": 96, "width": 1366, "height": 768}
                v2 = variant in {"v2", "wrong-profile"}
                if v2:
                    run.update(acceptance_profile_id=runner.V2_PROFILE_ID,
                               acceptance_profile_sha256="c" * 64)
                events = []

                @contextmanager
                def desktop(_args, evidence_root, *, capture_closure=False):
                    self.assertEqual(evidence_root, run_root)
                    self.assertEqual(capture_closure, v2)
                    if capture_closure:
                        self.write_json(run_root / 'desktop-start-response.json',
                                        {'status': 'ready', 'leaseId': 'a' * 32})
                    events.append("start")
                    try:
                        yield {"expectedGuestSid": "S-1-5-21-1-2-3-4", "leaseId": "a" * 32}
                    finally:
                        self.write_json(run_root / "desktop-lease.json", {
                            "mode": "managed-rdp", "lease_id": "a" * 32,
                            "stop_status": "failed" if variant == "stop-failed" else "stopped",
                            "cleanup_observed": variant != "stop-failed",
                        })
                        if capture_closure:
                            self.write_json(run_root / 'desktop-stop-response.json',
                                {'status': 'stopped', 'lifecycleStatus': 'closed',
                                 'leaseId': 'a' * 32})
                        events.append("closed")
                        if variant == "stop-failed":
                            raise RuntimeError("fixture desktop stop failed")

                def spawn(_command, **keywords):
                    issued = json.loads(keywords["env"]["DR_VM_OWNED_CLEANUP_HANDSHAKE"])
                    self.assertEqual(issued, {"nonce": "b" * 32, "lease_id": "a" * 32,
                                              "sid": "S-1-5-21-1-2-3-4"})
                    self.assertEqual(keywords["cwd"], self.root)
                    raw_cleanup = {"unexpected_runner_tasks_after_delete": None,
                                   "unexpected_runner_processes_after_delete": None}
                    if v2:
                        raw_cleanup.update(profile_id=runner.V2_PROFILE_ID, profile_sha256="c" * 64)
                    original = {"guest_cleanup": False, "raw_cleanup": raw_cleanup}
                    self.write_json(output / "original-transport.json", original)
                    self.write_json(output / "transport.json", original)
                    self.write_json(output / "acceptance-result.json", {
                        "status": "failed", "guest_cleanup": True, "process_cleanup": True,
                    })
                    self.write_json(output / "acceptance-observations.json", {
                        "environment": {"text_scale_factor_percent": 100},
                    })
                    receipt = {
                        "schema_version": 3 if v2 else 1,
                        "kind": "owned_cleanup_strict_failure_preservation",
                        "nonce": "d" * 32 if variant == "wrong-nonce" else "b" * 32,
                        "desktop_lease_id": "a" * 32,
                        "original_transport": {"file": "original-transport.json",
                            "sha256": runner.digest(output / "original-transport.json")},
                    }
                    if v2:
                        receipt.update(profile_id=runner.V2_PROFILE_ID,
                                       profile_sha256="d" * 64 if variant == "wrong-profile" else "c" * 64)
                    self.write_json(output / "owned-cleanup-strict-failure-preservation.json", receipt)
                    if variant == "changed-original":
                        self.write_json(output / "original-transport.json", {**original, "changed": True})
                    events.append("receipt")
                    process = mock.Mock()
                    process.poll.return_value = None
                    def reap(timeout):
                        events.append("reaped")
                        if variant in {"v1", "v2"}:
                            self.assertTrue((output / "owned-cleanup-desktop-closed.json").is_file())
                        return 1
                    process.wait.side_effect = reap
                    return process

                with mock.patch.object(runner, "controller_command", return_value=["controller"]), \
                        mock.patch.object(runner.launcher, "managed_desktop", side_effect=desktop), \
                        mock.patch.object(runner.subprocess, "Popen", side_effect=spawn), \
                        mock.patch.object(runner.launcher.uuid, "uuid4", return_value=mock.Mock(hex="b" * 32)), \
                        mock.patch.dict("os.environ", {"DR_VM_OWNED_CLEANUP_HANDSHAKE": "stale"}), \
                        mock.patch.object(runner, "finalize_run") as finalize:
                    with self.assertRaises((ValueError, RuntimeError)):
                        runner.execute_run(self.root, self.root, run_root, run,
                            {"ssh_host": "fixture", "desktop_helper": "C:\\fixture.ps1"}, runner.launcher)
                    finalize.assert_not_called()
                self.assertEqual(events, ["start", "receipt", "closed", "reaped"])
                signal_path = output / "owned-cleanup-desktop-closed.json"
                self.assertEqual(signal_path.exists(), variant in {"v1", "v2"})
                if signal_path.exists():
                    signal = json.loads(signal_path.read_text())
                    self.assertEqual(signal["preservation_sha256"], runner.digest(
                        output / "owned-cleanup-strict-failure-preservation.json"))
                    self.assertEqual(signal["desktop_lease_sha256"], runner.digest(run_root / "desktop-lease.json"))
                self.assertEqual(json.loads((output / "acceptance-result.json").read_text())["status"], "failed")
                self.assertEqual(json.loads((output / "cleanup.json").read_text())["status"], "failed")
                self.assertTrue((output / "controller.stdout.txt").is_file())
                self.assertTrue((output / "controller.stderr.txt").is_file())

    def test_partial_controller_json_retains_failed_cleanup_without_rewriting_raw(self):
        for name in ("acceptance-result.json", "acceptance-observations.json", "transport.json"):
            for raw in (b'{"partial":', b'[]'):
                for exit_code in (0, 1):
                    with self.subTest(name=name, raw=raw, exit_code=exit_code):
                        run_root = self.root / f"partial-{name}-{len(raw)}-{exit_code}"
                        run_root.mkdir()
                        output = run_root / "output"
                        self.write_json(run_root / "input-manifest.json", {"run_id": run_root.name})

                        @contextmanager
                        def desktop(_args, _evidence_root):
                            yield {"expectedGuestSid": "S-1-5-21-1-2-3-4", "leaseId": "a" * 32}

                        def spawn(*_args, **_keywords):
                            self.write_json(output / "acceptance-result.json", {
                                "guest_cleanup": True, "process_cleanup": True,
                            })
                            self.write_json(output / "acceptance-observations.json", {
                                "environment": {"text_scale_factor_percent": 100},
                            })
                            self.write_json(output / "transport.json", {"guest_cleanup": True})
                            (output / name).write_bytes(raw)
                            return SimpleNamespace(poll=lambda: exit_code, wait=lambda timeout: exit_code)

                        with mock.patch.object(runner, "controller_command", return_value=["controller"]), \
                                mock.patch.object(runner.launcher, "managed_desktop", side_effect=desktop), \
                                mock.patch.object(runner.subprocess, "Popen", side_effect=spawn), \
                                mock.patch.object(runner, "finalize_run") as finalize:
                            with self.assertRaisesRegex(ValueError, "transport failed|summary is incomplete"):
                                runner.execute_run(self.root, self.root, run_root,
                                    {"run_id": run_root.name, "mode": "performance-sample",
                                     "text_scale_percent": 100, "dpi": 96, "width": 1366, "height": 768},
                                    {"ssh_host": "fixture", "desktop_helper": "C:\\fixture.ps1"}, runner.launcher)
                            finalize.assert_not_called()
                        self.assertEqual((output / name).read_bytes(), raw)
                        cleanup = json.loads((output / "cleanup.json").read_text())
                        self.assertEqual(cleanup["status"], "failed")
                        self.assertEqual(cleanup["controller_exit_code"], exit_code)
                        errors = json.loads((output / "cleanup-errors.json").read_text())
                        self.assertEqual(errors["errors"], [{"file": name,
                            "error_type": "JSONDecodeError" if raw.startswith(b'{') else "ValueError"}])
                        self.assertTrue((output / "controller.stdout.txt").is_file())
                        self.assertTrue((output / "controller.stderr.txt").is_file())

    def test_failed_text_rescue_reports_only_verified_restoration(self):
        for verified in (True, False):
            root = self.root / str(verified)
            root.mkdir()
            output = root / "output"
            manifest = {"run_id": root.name}
            self.write_json(root / "input-manifest.json", manifest)

            def fail(*args, **kwargs):
                self.write_json(output / "acceptance-result.json", {
                    "guest_cleanup": True, "process_cleanup": True, "text_scale": None})
                self.write_json(output / "acceptance-observations.json", {})
                self.write_json(output / "transport.json", {"guest_cleanup": False})
                self.write_json(output / "text-scale-rescue-result.json", {"status": "passed"})
                return SimpleNamespace(returncode=1), None

            run = {**runner.V2_RUNS[2], "run_id": root.name, "acceptance_profile_id": runner.V2_PROFILE_ID,
                   "acceptance_profile_sha256": "b" * 64}
            with mock.patch.object(runner, "verify_preserved_owned_cleanup",
                                   side_effect=None if verified else ValueError("bad proof")) as verify:
                with self.assertRaisesRegex(ValueError, "transport failed"):
                    runner.execute_run(self.root, self.root, root, run,
                        {"ssh_host": "fixture", "desktop_helper": r"C:\fixture.ps1"},
                        SimpleNamespace(run_managed_controller=fail))
                verify.assert_called_once_with(output, profile_id=runner.V2_PROFILE_ID,
                    profile_sha256="b" * 64, text_rescue_input_sha256=runner.digest(root / "input-manifest.json"))
            cleanup = json.loads((output / "cleanup.json").read_text())
            self.assertIs(cleanup["text_scale_restore"], verified)
            self.assertEqual(cleanup["status"], "failed")
            self.assertFalse(cleanup["guest"])
            self.assertFalse((output / "run-result.json").exists())

    def test_missing_text_scale_observations_cannot_report_cleanup_passed(self):
        run_root = self.root / "missing-text-scale-observations"
        run_root.mkdir()
        output = run_root / "output"
        self.write_json(run_root / "input-manifest.json", {"run_id": run_root.name})

        @contextmanager
        def desktop(_args, _evidence_root):
            yield {"expectedGuestSid": "S-1-5-21-1-2-3-4", "leaseId": "a" * 32}

        def spawn(*_args, **_keywords):
            self.write_json(output / "acceptance-result.json", {
                "guest_cleanup": True, "process_cleanup": True,
                "text_scale": {"restoration": "verified"},
            })
            self.write_json(output / "transport.json", {"guest_cleanup": True})
            return SimpleNamespace(poll=lambda: 0, wait=lambda timeout: 0)

        with mock.patch.object(runner, "controller_command", return_value=["controller"]), \
                mock.patch.object(runner.launcher, "managed_desktop", side_effect=desktop), \
                mock.patch.object(runner.subprocess, "Popen", side_effect=spawn), \
                mock.patch.object(runner, "finalize_run") as finalize:
            with self.assertRaises(FileNotFoundError):
                runner.execute_run(self.root, self.root, run_root,
                    {"run_id": run_root.name, "mode": "text-scale", "text_scale_percent": 150,
                     "dpi": 96, "width": 800, "height": 600},
                    {"ssh_host": "fixture", "desktop_helper": "C:\\fixture.ps1"}, runner.launcher)
            finalize.assert_not_called()
        self.assertFalse((output / "acceptance-observations.json").exists())
        self.assertEqual(json.loads((output / "cleanup.json").read_text())["status"], "failed")
        errors = json.loads((output / "cleanup-errors.json").read_text())
        self.assertEqual(errors["errors"], [{"file": "acceptance-observations.json",
                                              "error_type": "FileNotFoundError"}])

    def test_four_finalized_producer_fixtures_pass_independent_validator_cli(self):
        validator = EVIDENCE_SCRIPT
        self.assertTrue(validator.is_file(), "independent evidence validator is required")
        runs_root = self.root / "runs"
        runs_root.mkdir()
        fixture = EvidenceFixture(runs_root)

        reader = self.enterContext(runner.launcher.native_evidence_reader(validator.parents[1]))

        def finalize(run_root):
            output = run_root / "output"
            observations = json.loads((output / "acceptance-observations.json").read_text())
            environment = dict(observations["scenario"]["environment"])
            target = json.loads((output / "platform-postlaunch.json").read_text())["target"]
            environment["main_window"] = {
                "hwnd": target["hwnd"],
                "process_id": target["process_id"],
                "rect": target["window_rect"],
                "target_monitor": environment["physical_screen"],
                "target_work_area": environment["work_area"],
            }
            observations["environment"] = environment
            self.write_json(output / "acceptance-observations.json", observations)
            result_path = output / "acceptance-result.json"
            protected_result = json.loads(result_path.read_text())
            protected_result["acceptance_observations"] = observations
            protected_result["observations"] = {
                "file": "acceptance-observations.json",
                "sha256": runner.digest(output / "acceptance-observations.json"),
            }
            self.write_json(result_path, protected_result)
            mode = json.loads((run_root / "input-manifest.json").read_text())["request"]["mode"]
            if mode in {"standard", "text-scale"}:
                (output / "text-raster-metrics.json").unlink()
                runner.write_text_raster_metrics(run_root, reader)
            raw_hashes = {
                name: runner.digest(output / name)
                for name in ("acceptance-result.json", "acceptance-observations.json")
            }
            (run_root / "collection.json").unlink()
            (output / "run-result.json").unlink()
            runner.finalize_run(run_root)
            self.assertEqual(raw_hashes, {
                name: runner.digest(output / name)
                for name in ("acceptance-result.json", "acceptance-observations.json")
            })
            return run_root

        full = finalize(fixture.build(runner.RUNS[0]["run_id"], "full-context"))
        standard = finalize(fixture.build(runner.RUNS[1]["run_id"], "standard"))
        tampered = json.loads((standard / "output" / "acceptance-result.json").read_text())
        tampered["assertions"]["scenario"]["actual_apply"]["scope"] = "fabricated"
        cleanup = json.loads((standard / "output" / "cleanup.json").read_text())
        with self.assertRaisesRegex(ValueError, "does not support semantic assertions"):
            runner.project_raw_semantics(tampered, cleanup, standard, "standard")
        transport_path = standard / "output" / "transport.json"
        original_transport = transport_path.read_bytes()
        transport = json.loads(original_transport)
        transport["observer_process"]["exit_code"] = 7
        self.write_json(transport_path, transport)
        with self.assertRaisesRegex(ValueError, "nonzero exit code"):
            runner.normalize_run_result(
                standard, runner.digest(standard / "input-manifest.json")
            )
        transport["observer_process"]["exit_code"] = True
        self.write_json(transport_path, transport)
        with self.assertRaisesRegex(ValueError, "actual terminal observer"):
            runner.normalize_run_result(
                standard, runner.digest(standard / "input-manifest.json")
            )
        transport_path.write_bytes(original_transport)
        text_scale = finalize(fixture.build(runner.RUNS[2]["run_id"], "text-scale"))
        tooltip = finalize(fixture.build(
            runner.RUNS[3]["run_id"], "tooltip", reference=runner.reference_for(full)
        ))
        with mock.patch.object(
            runner, "source_identity", return_value=(EVIDENCE_SOURCE, EVIDENCE_TREE)
        ):
            runner.validate_all(validator.parent.parent, runs_root, self.root)
        report = json.loads((self.root / "validation-result.json").read_text())
        self.assertEqual(report["status"], "passed")
        self.assertEqual(
            [row["run_id"] for row in report["runs"]],
            [path.name for path in (full, standard, text_scale, tooltip)],
        )

    def test_text_scale_raw_normalization_requires_same_profile_text100_reference(self):
        profile_bytes = (Path(__file__).parents[3] / "config" / runner.V2_PROFILE_FILE).read_bytes()
        profile_hash = hashlib.sha256(profile_bytes).hexdigest()

        def select_v2(run, fixture):
            (run / "inputs" / runner.V2_PROFILE_FILE).write_bytes(profile_bytes)
            manifest_path = run / "input-manifest.json"
            manifest = json.loads(manifest_path.read_text())
            manifest.update({
                "acceptance_profile_id": runner.V2_PROFILE_ID,
                "acceptance_profile_sha256": profile_hash,
                "acceptance_profile": {"file": f"inputs/{runner.V2_PROFILE_FILE}",
                                       "bytes": len(profile_bytes), "sha256": profile_hash},
            })
            self.write_json(manifest_path, manifest)
            fixture.refresh(run)

        for selected, family, other in ((runner.V1_PROFILE_ID, runner.RUNS, runner.V2_RUNS),
                                        (runner.V2_PROFILE_ID, runner.V2_RUNS, runner.RUNS)):
            with self.subTest(profile=selected):
                root = self.root / selected
                root.mkdir()
                fixture = EvidenceFixture(root)
                standard = fixture.build(family[1]["run_id"], "standard")
                text_scale = fixture.build(family[2]["run_id"], "text-scale")
                if selected == runner.V2_PROFILE_ID:
                    select_v2(standard, fixture)
                    select_v2(text_scale, fixture)
                input_hash = runner.digest(text_scale / "input-manifest.json")
                normalized = runner.normalize_run_result(text_scale, input_hash)
                self.assertEqual(normalized["assertions"]["overall"], "passed")
                self.assertTrue(normalized["assertions"]["semantics"]["input_text_enlarged"])

                opposite = fixture.build(other[1]["run_id"], "standard")
                if selected == runner.V1_PROFILE_ID:
                    select_v2(opposite, fixture)
                absent = standard.with_name(standard.name + "-retained")
                standard.rename(absent)
                with self.assertRaisesRegex(ValueError, "selected profile is missing"):
                    runner.normalize_run_result(text_scale, input_hash)
                absent.rename(standard)

                manifest_path = standard / "input-manifest.json"
                manifest = json.loads(manifest_path.read_text())
                manifest["acceptance_profile_id"] = (runner.V1_PROFILE_ID if selected == runner.V2_PROFILE_ID
                                                     else runner.V2_PROFILE_ID)
                self.write_json(manifest_path, manifest)
                with self.assertRaisesRegex(ValueError, "source or profile"):
                    runner.normalize_run_result(text_scale, input_hash)


if __name__ == "__main__":
    unittest.main()
