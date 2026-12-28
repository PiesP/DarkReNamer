"""Validate source-bound raw GUI regression runs and direct references."""

from __future__ import annotations

import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import re
import stat
import statistics
import subprocess
import sys
import uuid

from darkrenamer_tooling.evidence.errors import EvidenceError
from darkrenamer_tooling.evidence.import_trace import (
    summarize_four_addition_completion, validate_import_trace,
)
from darkrenamer_tooling.evidence.png import DecodedPixelBudget, decode_png
from darkrenamer_tooling.contracts.platform import (
    V1_PROFILE_ID, V2_PROFILE_ID, verify_controller_cleanup,
    verify_current_protected_anchor_binding,
)
from darkrenamer_tooling.contracts.tooling import (
    RECORD_NAME, staged_tooling_files, trusted_tooling_inventory,
)
from darkrenamer_tooling.contracts.owned_cleanup import (
    verify_owned_performance_text_scale, verify_preserved_owned_cleanup,
)
from darkrenamer_tooling.campaign.planning import verify_process_job_cleanup


SHA1 = re.compile(r"^[0-9a-f]{40}$")
SHA256 = re.compile(r"^[0-9a-f]{64}$")
SAFE_LEAF = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._-]{0,127}$")
MAX_JSON_BYTES = 8 * 1024 * 1024
MAX_JSON_DEPTH = 64
MAX_ARTIFACT_BYTES = 128 * 1024 * 1024
MAX_COLLECTION_BYTES = 512 * 1024 * 1024
REFERENCE_SCOPE = ["full-context-semantics-v1"]
RUN_MODES = {"full-context", "standard", "text-scale", "tooltip"}
PAIR_MODE = "appearance-pair"
PERFORMANCE_MODE = "performance-sample"
READINESS_BRACKET_CONTRACT = "qpc-polled-readiness-v1"
READINESS_LEGACY_TIP = "d5b1df1c2ca95d258b2839a995753b1c043af265"
IMPORT_TRACE_LEGACY_TIP = "9ea27a73c6c8a03944c4f3a243fefe570e423d79"
INVOCATION_TIMING_LEGACY_TIP = "37544c85168950e20c6310925cc76e4b81d0ef8b"
FOCUSED_CLEAR_MODE = "focused-10k-clear"
FOCUSED_CLEAR_RUN_ID = "focused-10k-clear-v1-1366x768-96-text100"
FOCUSED_CLEAR_SCOPE = "focused-10k-clear-v1"
FOCUSED_PRESERVED_LANE = "focused-preserved-source-built-product-v1"
FOCUSED_PRODUCT_SOURCE_SHA = "8248c73859e3a3ff0e524fd9448acfe965fa3f68"
FOCUSED_PRODUCT_REFERENCE_SHA = "b152761010b16ef74e2a3765241a253778b88e0b"
FOCUSED_ORIGINAL_BUNDLE_SHA256 = "23f42a2c2af9e7a9417e275e10b9415be46dc05a0ecf610527a89e632ec7f38e"
FOCUSED_APPLICATION_SHA256 = "06c5511e042714f5a343e541856f2dbdc3850d5d60eeb62c3c36c2dacfef2f0f"
FOCUSED_PRODUCT_ENTRIES_SHA256 = "7c4fc53698413bbab601629a5a56c1129ecd96aaac4a98af09530f87b4a25735"
FOCUSED_PRODUCT_ENTRIES_COUNT = 104
FOCUSED_CLEAR_PLAN = {
    "ordinary_rows": [100, 1000, 10000], "idle_seconds": 30,
    "sample_interval_ms": 200, "maximum_seconds": 600,
    "clear_command_id": 0x800E, "stop_after_first_clear": True,
    "full_performance_sample": False,
}
FIRST_CLEAR_MODE = "first-clear-observation"
FIRST_CLEAR_RUN_ID = "first-clear-observation-v1-1366x768-96-text100"
FIRST_CLEAR_PRODUCT_REFERENCE_SHA = "d37f73cbb1e93dbc4334b6a92b0bdfbf4a8ddda2"
FIRST_CLEAR_SCOPE = "first-clear-observation-v1"
PICKER_MODE = "picker-identity-observation"
PICKER_RUN_ID = "picker-identity-observation-v1-1366x768-96-text100"
PICKER_SCOPE = "picker-identity-observation-v1"
CUSTOM_MODE = "custom-input-identity-observation"
CUSTOM_RUN_ID = "custom-input-identity-observation-v1-1366x768-96-text100"
CUSTOM_SCOPE = "custom-input-identity-observation-v1"
PICKER_PLAN = {
    "ordinary_rows": [100], "idle_ms": 1000, "picker_settle_ms": 350,
    "sample_interval_ms": 200,
    "maximum_seconds": 120, "command_timeout_ms": 5000,
    "fixture_file_limit": 100, "full_performance_sample": False,
}
CUSTOM_PLAN = {
    "ordinary_rows": [100], "idle_ms": 1000, "sample_interval_ms": 200,
    "maximum_seconds": 120, "command_timeout_ms": 5000,
    "fixture_file_limit": 100, "prompt_settle_ms": 350, "controlled_hidden_ms": 700,
    "confirmed_prefix": "confirmed-", "cancelled_prefix": "cancelled-",
    "prompt_count": 2, "full_performance_sample": False,
}


def first_clear_text_scale_restored(observations: object) -> bool:
    if not isinstance(observations, dict):
        return False
    proof = observations.get("text_scale_restoration")
    if not isinstance(proof, dict) or set(proof) != {
            "schema_version", "baseline", "final", "snapshot_equal"} or \
            type(proof["schema_version"]) is not int or proof["schema_version"] != 1 or \
            proof["snapshot_equal"] is not True:
        return False
    snapshots = (proof["baseline"], proof["final"])
    fields = {"registry_key_existed", "registry_value_existed", "registry_value_kind",
              "registry_value", "ui_settings_raw_factor", "ui_settings_percent"}
    # Python round and the collector's Math.Round both use ties to even.
    for snapshot in snapshots:
        if not isinstance(snapshot, dict) or set(snapshot) != fields or \
                type(snapshot["registry_key_existed"]) is not bool or \
                type(snapshot["registry_value_existed"]) is not bool or \
                (snapshot["registry_value_existed"] and not snapshot["registry_key_existed"]) or \
                type(snapshot["ui_settings_percent"]) is not int or \
                snapshot["ui_settings_percent"] != 100 or \
                type(snapshot["ui_settings_raw_factor"]) not in (int, float) or \
                not 1.0 <= snapshot["ui_settings_raw_factor"] <= 2.25 or \
                not math.isfinite(snapshot["ui_settings_raw_factor"]) or \
                round(snapshot["ui_settings_raw_factor"] * 100) != snapshot["ui_settings_percent"]:
            return False
        if snapshot["registry_value_existed"]:
            if not isinstance(snapshot["registry_value_kind"], str) or \
                    not 0 < len(snapshot["registry_value_kind"]) <= 40 or \
                    type(snapshot["registry_value"]) is not int or \
                    not -(2 ** 63) <= snapshot["registry_value"] < 2 ** 63:
                return False
        elif snapshot["registry_value_kind"] is not None or snapshot["registry_value"] is not None:
            return False
    baseline, final = snapshots
    return all(baseline[field] == final[field] for field in fields if field != "ui_settings_raw_factor") and \
        abs(baseline["ui_settings_raw_factor"] - final["ui_settings_raw_factor"]) < 0.000001


FIRST_CLEAR_PLAN = {
    "ordinary_rows": [100, 1000, 10000], "idle_seconds": 30,
    "sample_interval_ms": 200, "maximum_seconds": 600,
    "clear_command_id": 0x800E, "command_timeout_ms": 5000,
    "passive_poll_limit": 50, "passive_window_ms": 10000,
    "passive_interval_ms": 200, "individual_query_timeout_ms": 50,
    "stop_after_first_clear": True, "full_performance_sample": False,
}
ICON_SETTLEMENT_MODE = "icon-settlement"
RUNTIME_BASELINE_MODE = "runtime-baseline"
RUNTIME_BASELINE_RUN_ID = "runtime-baseline-v2-1366x768-96-text100"
GUI_APPLY_MODE = "gui-apply-feedback"
GUI_APPLY_RUN_PREFIX = "gui-apply-feedback-v1-owned-r3-1366x768-96-text100-"
GUI_APPLY_CASES = ("success-100", "success-1000", "success-10000", "cancel-10000")
GUI_APPLY_PLAN = {
    "success_counts": [100, 1000, 10000], "representative_count": 1000,
    "representative_processes": 6, "first_1000_counts_toward_six": True,
    "single_cancel_count": 10000, "observation_poll_ms": 10,
    "close_readiness_selector": 22, "close_readiness_mask": 31,
}
RUNTIME_BASELINE_PLAN = {
    "startup_cells": ["fresh-system", "saved-system", "saved-english"],
    "idle_seconds": 30, "populated_rows": 1000, "sample_interval_ms": 200,
    "icon_poll_interval_ms": 100, "maximum_seconds": 600,
    "transform_cases": ["grow", "shrink", "no-op"],
    "sample_clock_contract": "qpc-identity-v2",
}
ICON_SETTLEMENT_RUN_ID = "icon-settlement-v1-1366x768-96-text100"
ICON_SETTLEMENT_METHOD = "async-status-v1"
ICON_BASELINE_RUN_ID = "icon-settlement-sync-upper-bound-v1-1366x768-96-text100"
ICON_BASELINE_METHOD = "synchronous-row-count-upper-bound-v1"
ICON_BASELINE_PRODUCT_SOURCE_SHA = "b152761010b16ef74e2a3765241a253778b88e0b"
ICON_SETTLEMENT_PLAN = {
    "ordinary_rows": 1000, "churn_rows": 1000, "extension_classes": 300,
    "poll_interval_ms": 100, "maximum_seconds": 600,
}
PERFORMANCE_RUN_ID = "performance-sample-v2-1366x768-96-text100"
OWNED_PERFORMANCE_RUN_ID = "performance-sample-v2-owned-r3-1366x768-96-text100"
OWNED_PERFORMANCE_PROFILE_SHA256 = "11ce058fdbb51614ac519fabe37fa587fde284fcba4e76ea5e423570243c494f"
PERFORMANCE_ORDERS = ("hidden-visible", "visible-hidden")
PERFORMANCE_PLAN = {
    "iterations": 2, "idle_seconds": 30, "maximum_seconds": 600,
    "ordinary_rows": [100, 1000, 10000], "long_path_rows": 1000,
    "extension_classes": 300, "add_remove_reset_cycles": 3,
    "sample_interval_ms": 200,
}
PERFORMANCE_TIMING_DEFINITIONS = {
    "import": "native Open invocation to observed expected ListView row count; includes observer polling",
    "import_readiness": "row count observed to enabled path-list import command; separate from import elapsed",
    "ordinary-10000": "sum of four 2250-row additions to an existing 1000-row list",
    "full-preview": "prefix command invocation to five representative proposals observed",
    "cycle": "import invocation through edit, reset and clear observations",
    "startup": "process creation bracket and launch invocation to bound main HWND, empty grid and enabled import command",
    "probe": "SendMessageTimeoutW entry to immediate return; configured timeout 50 ms, not complete stall duration",
    "resources": "probe return to completion of process resource queries",
}


def performance_run_id(order: str) -> str:
    require(order in PERFORMANCE_ORDERS, "Performance long-path order is invalid.")
    return f"{PERFORMANCE_RUN_ID}-{order}"


def owned_performance_run_id(order: str) -> str:
    require(order in PERFORMANCE_ORDERS, "Performance long-path order is invalid.")
    return f"{OWNED_PERFORMANCE_RUN_ID}-{order}"
PERFORMANCE_PHASES = (
    "empty-idle", "ordinary-100", "ordinary-1000", "ordinary-10000",
    "single-row", "full-preview", "long-hidden", "long-visible", "extensions",
    "cycle-1", "cycle-2", "cycle-3", "post",
)
PERFORMANCE_TIMINGS = (
    "ordinary-100", "ordinary-1000", "ordinary-10000", "full-preview",
    "long-hidden", "long-visible", "extensions", "cycle-1", "cycle-2", "cycle-3",
)
PERFORMANCE_IMPORT_BOUNDARIES = (
    "picker_request", "picker_found", "open_invoke", "dialog_closed",
    "rows_observed", "command_ready",
)
PERFORMANCE_PREVIEW_BOUNDARIES = (
    "prompt_request", "prompt_found", "commit_invoke", "prompt_closed",
    "first_row_observed", "representatives_observed", "reset_request",
    "reset_returned", "reset_observed",
)
LEGACY_PERFORMANCE_RESPONSE_SOURCE_SHAS = {
    "5a9c948ee95b17402a8eda85458e791fbd0e6e94",
}
PERFORMANCE_RESPONSE_SCHEMA_MARKER = re.compile(
    r"^\$script:PerformanceResponseTimelineSchemaVersion = ([0-9]+)$", re.MULTILINE)
PICKER_FAILURE_SCHEMA_MARKER = re.compile(
    r"^\$script:PickerFailureSchemaVersion = ([0-9]+)$", re.MULTILINE)


def selected_picker_failure_schema(repo: Path, source_sha: str) -> int:
    require(SHA1.fullmatch(source_sha) is not None, "Picker source SHA is invalid.")
    blob = subprocess.run(
        ["git", "show", f"{source_sha}:scripts/modules/powershell/ui-context-scenarios.ps1"],
        cwd=repo, capture_output=True, check=False)
    require(blob.returncode == 0, "Selected picker producer source is unavailable.")
    try:
        producer = blob.stdout.decode("utf-8-sig")
    except UnicodeDecodeError as error:
        raise EvidenceError("Selected picker producer source is not UTF-8.") from error
    versions = PICKER_FAILURE_SCHEMA_MARKER.findall(producer)
    require(versions in (["1"], ["2"], ["3"]) and
            "Failure.SchemaVersion -ne $script:PickerFailureSchemaVersion" in producer and
            "sampler_failure" in producer,
            "Selected picker failure schema marker is unsupported or unused.")
    if versions in (["2"], ["3"]):
        native = subprocess.run(
            ["git", "show", f"{source_sha}:scripts/modules/powershell/ui-native.ps1"],
            cwd=repo, capture_output=True, check=False)
        require(native.returncode == 0 and
                "popup_diagnostic_schema_version" in producer and
                b'knownHiddenInactive ? "owned-hidden-inactive"' in native.stdout and
                f'SchemaVersion = {versions[0]}, Phase = phase'.encode() in native.stdout and
                (versions == ["2"] or
                 b'diagnostic.PopupClass == "DarkReNamerInputWindow"' in native.stdout),
                "Selected picker popup schema does not produce its declared state.")
    return int(versions[0])


PICKER_FAULTS = {"popup-zero", "thread-lookup", "thread-mismatch", "process-mismatch",
                 "direct-owner-mismatch", "hidden", "class-lookup", "class-unavailable"}


def validate_picker_popup(value: object, stage: str, main_handle: int,
                          process_id: int, main_thread_id: int,
                          *, schema_version: int = 1) -> dict | None:
    require(schema_version in {1, 2, 3}, "Picker popup schema version is unsupported.")
    if value is None:
        return None
    popup = exact_keys(value, {"stage", "begin_ticks", "end_ticks", "raw_popup_handle",
        "accepted_popup_handle", "popup_lookup", "popup_process_id", "popup_thread_id",
        "thread_lookup", "thread_lookup_error", "popup_class", "class_lookup",
        "class_lookup_error", "popup_visible", "main_enabled_at_lookup", "visibility_lookup", "direct_owner",
        "owner_lookup", "owner_lookup_error", "owner_chain", "owner_chain_lookup",
        "owner_chain_lookup_error", "disposition", "observed_predicates", "failed_predicates"},
        f"picker {stage} popup")
    require(popup["stage"] == stage, "Picker popup stage differs from the probe boundary.")
    begin = checked_int(popup["begin_ticks"], 1, 2**63 - 1, "picker popup begin")
    end = checked_int(popup["end_ticks"], 1, 2**63 - 1, "picker popup end")
    require(begin < end, "Picker popup QPC bracket is incomplete.")
    raw = checked_int(popup["raw_popup_handle"], 0, 2**63 - 1, "picker raw popup")
    accepted = checked_int(popup["accepted_popup_handle"], 0, 2**63 - 1,
                           "picker accepted popup")
    checked_int(popup["popup_process_id"], 0, 2**32 - 1, "picker popup process")
    checked_int(popup["popup_thread_id"], 0, 2**32 - 1, "picker popup thread")
    checked_int(popup["direct_owner"], 0, 2**63 - 1, "picker direct owner")
    require(type(popup["popup_visible"]) is bool and type(popup["main_enabled_at_lookup"]) is bool and
            isinstance(popup["popup_class"], str) and len(popup["popup_class"]) <= 128 and
            popup["thread_lookup"] in {"not-run", "failed", "complete"} and
            popup["class_lookup"] in {"not-run", "failed", "complete"} and
            popup["visibility_lookup"] in {"not-run", "visible", "hidden"} and
            popup["owner_lookup"] in {"not-run", "returned", "none", "null-with-error"} and
            popup["owner_chain_lookup"] in {"not-run", "main-reached", "ended", "cycle", "limit"},
            "Picker native lookup statuses are invalid.")
    for field in ("thread_lookup_error", "class_lookup_error", "owner_lookup_error",
                  "owner_chain_lookup_error"):
        require(popup[field] is None or type(popup[field]) is int and 0 <= popup[field] <= 0xFFFFFFFF,
                f"Picker {field} is invalid.")
    require((popup["owner_lookup"] == "not-run" and popup["owner_lookup_error"] is None or
             popup["owner_lookup"] == "returned" and popup["direct_owner"] > 0 and
             popup["owner_lookup_error"] is None or
             popup["owner_lookup"] == "none" and popup["direct_owner"] == 0 and
             popup["owner_lookup_error"] == 0 or
             popup["owner_lookup"] == "null-with-error" and popup["direct_owner"] == 0 and
             type(popup["owner_lookup_error"]) is int and popup["owner_lookup_error"] > 0) and
            ((popup["owner_chain_lookup"] == "ended" and popup["direct_owner"] > 0 and
              type(popup["owner_chain_lookup_error"]) is int) or
             (popup["owner_chain_lookup"] != "ended" or popup["direct_owner"] == 0) and
             popup["owner_chain_lookup_error"] is None),
            "GetWindow null result and immediate error cache are incomplete or mislabeled.")
    require(isinstance(popup["owner_chain"], list) and len(popup["owner_chain"]) <= 8 and
            len(set(popup["owner_chain"])) == len(popup["owner_chain"]) and
            all(type(handle) is int and 0 < handle <= 2**63 - 1 for handle in popup["owner_chain"]) and
            (popup["owner_chain"][0] == popup["direct_owner"] if popup["direct_owner"] else
             not popup["owner_chain"]) and
            (popup["owner_chain_lookup"] == "main-reached") ==
                (bool(popup["owner_chain"]) and popup["owner_chain"][-1] == main_handle),
            "Picker owner chain is malformed or unbounded.")
    observed = popup["observed_predicates"]
    failed = popup["failed_predicates"]
    require(type(observed) is list and type(failed) is list and
            all(type(item) is str for item in observed + failed) and
            len(observed) == len(set(observed)) and set(observed) <= PICKER_FAULTS and
            len(failed) == len(set(failed)) and set(failed) <= PICKER_FAULTS and
            set(failed) <= set(observed), "Picker failed predicate list is malformed.")
    disposition = popup["disposition"]
    if raw == 0:
        require(popup["popup_lookup"] == "zero" and disposition == "unavailable" and
                observed == failed == ["popup-zero"] and accepted == 0,
                "Picker zero-popup failure is incomplete.")
    elif raw == main_handle:
        require(popup["popup_lookup"] == "main" and disposition == "main" and
                not observed and not failed and accepted == 0,
                "Picker no-popup transition is invalid.")
    else:
        require(popup["popup_lookup"] == "popup" and
                popup["visibility_lookup"] == ("visible" if popup["popup_visible"] else "hidden") and
                popup["thread_lookup"] != "not-run" and popup["class_lookup"] != "not-run" and
                popup["owner_lookup"] != "not-run" and
                (popup["thread_lookup"] == "failed") == (popup["thread_lookup_error"] is not None) and
                (popup["class_lookup"] == "failed") == (popup["class_lookup_error"] is not None),
                "Picker popup lookup detail is missing.")
        expected_faults = set()
        if popup["thread_lookup"] == "failed": expected_faults.add("thread-lookup")
        if popup["popup_thread_id"] != main_thread_id: expected_faults.add("thread-mismatch")
        if popup["popup_process_id"] != process_id: expected_faults.add("process-mismatch")
        if popup["direct_owner"] != main_handle: expected_faults.add("direct-owner-mismatch")
        if not popup["popup_visible"]: expected_faults.add("hidden")
        if popup["class_lookup"] == "failed":
            expected_faults.update({"class-lookup", "class-unavailable"})
        require(set(observed) == expected_faults and
                (popup["thread_lookup"] == "failed") == (popup["popup_thread_id"] == 0) and
                (popup["class_lookup"] == "failed") == (popup["popup_class"] == "") and
                (popup["owner_chain_lookup"] != "main-reached" or
                 popup["owner_chain"] and popup["owner_chain"][-1] == main_handle),
                "Picker observed predicate list differs from native fields.")
        if disposition == "inactive-ignored":
            require(not popup["popup_visible"] and popup["main_enabled_at_lookup"] and accepted == 0 and not failed and
                    "hidden" in observed,
                    "Picker inactive popup was silently accepted or reclassified.")
        elif disposition == "owned-hidden-inactive":
            require(schema_version in {2, 3} and not popup["popup_visible"] and
                    not popup["main_enabled_at_lookup"] and accepted == 0 and
                    observed == ["hidden"] and not failed and
                    popup["thread_lookup"] == "complete" and
                    popup["class_lookup"] == "complete" and
                    popup["popup_class"] in ({"#32770", "DarkReNamerInputWindow"}
                                             if schema_version == 3 else {"#32770"}) and
                    popup["owner_lookup"] == "returned" and popup["direct_owner"] == main_handle and
                    popup["owner_chain"] == [main_handle] and
                    popup["owner_chain_lookup"] == "main-reached" and
                    popup["popup_process_id"] == process_id and
                    popup["popup_thread_id"] == main_thread_id > 0,
                    "Picker hidden owned popup has unknown identity or mixed faults.")
        elif disposition == "owned-popup":
            require(popup["popup_visible"] and accepted == raw and not observed and not failed and
                    popup["thread_lookup"] == "complete" and
                    popup["class_lookup"] == "complete" and bool(popup["popup_class"]) and
                    popup["owner_lookup"] == "returned" and
                    popup["direct_owner"] == main_handle and
                    popup["popup_process_id"] == process_id and
                    popup["popup_thread_id"] == main_thread_id > 0 and
                    popup["owner_chain_lookup"] == "main-reached",
                    "Picker owned popup identity is incomplete.")
        else:
            require(disposition == "rejected" and accepted == raw and failed == observed and
                    bool(failed), "Picker foreign popup was accepted or lost its failed predicate.")
    return popup


def validate_picker_failure(value: object, *, main_handle: int, process_id: int,
                            process_start_utc_ticks: int,
                            schema_version: int = 1) -> dict:
    failure = exact_keys(value, {"schema_version", "phase", "error_type", "message",
        "sample_begin_ticks", "sample_end_ticks", "probe_begin_ticks", "probe_end_ticks",
        "probe_error_code", "qpc_frequency", "main_before", "main_after", "popup_before",
        "popup_after"}, "picker sampler failure")
    require(schema_version in {1, 2, 3} and type(failure["schema_version"]) is int and
            failure["schema_version"] == schema_version and
            failure["phase"] in ({"empty-idle", "ordinary-100", "custom-confirm",
                                  "custom-cancel", "post"} if schema_version == 3 else
                                 {"empty-idle", "ordinary-100", "post"}) and
            failure["error_type"] in {"InvalidOperationException", "Win32Exception"} and
            isinstance(failure["message"], str) and 0 < len(failure["message"]) <= 256,
            "Picker sampler failure schema or status is invalid.")
    frequency = checked_int(failure["qpc_frequency"], 1, 10**10, "picker QPC frequency")
    sample_begin = checked_int(failure["sample_begin_ticks"], 1, 2**63 - 1,
                               "picker sample begin")
    sample_end = checked_int(failure["sample_end_ticks"], 1, 2**63 - 1,
                             "picker sample end")
    require(sample_begin < sample_end and (sample_end - sample_begin) / frequency <= 120,
            "Picker sample timing is missing or over budget.")
    probe_begin = checked_int(failure["probe_begin_ticks"], 0, 2**63 - 1,
                              "picker probe begin")
    probe_end = checked_int(failure["probe_end_ticks"], 0, 2**63 - 1,
                            "picker probe end")
    require((probe_begin == probe_end == 0) or sample_begin <= probe_begin < probe_end <= sample_end,
            "Picker probe QPC bracket is incomplete.")
    require(failure["probe_error_code"] is None or
            type(failure["probe_error_code"]) is int and
            0 <= failure["probe_error_code"] <= 0xFFFFFFFF,
            "Picker probe error code is invalid.")
    main_rows = []
    for key in ("main_before", "main_after"):
        main = exact_keys(failure[key], {"handle", "process_id", "process_start_utc_ticks",
            "thread_id", "class", "enabled", "lookup", "thread_lookup_error",
            "class_lookup_error"}, f"picker {key}")
        require(int_equals(main["handle"], main_handle) and
                type(main["process_id"]) is int and 0 <= main["process_id"] <= 2**32 - 1 and
                type(main["process_start_utc_ticks"]) is int and
                0 <= main["process_start_utc_ticks"] <= 2**63 - 1 and
                type(main["thread_id"]) is int and 0 <= main["thread_id"] <= 2**32 - 1 and
                isinstance(main["class"], str) and len(main["class"]) <= 128 and
                type(main["enabled"]) is bool and isinstance(main["lookup"], str) and
                (main["lookup"] in {"complete", "process-exited", "thread-failed", "class-failed"} or
                 main["lookup"].startswith("managed-")),
                f"Picker {key} native identity is malformed.")
        if main["lookup"] == "complete":
            require(main["process_id"] == process_id and
                    main["process_start_utc_ticks"] == process_start_utc_ticks and
                    main["thread_id"] > 0 and main["class"],
                    f"Picker {key} complete identity differs from bound process.")
        main_rows.append(main)
    main_thread_id = main_rows[0]["thread_id"]
    before = validate_picker_popup(failure["popup_before"], "before-probe", main_handle,
                                   process_id, main_thread_id, schema_version=schema_version)
    after = validate_picker_popup(failure["popup_after"], "after-probe", main_handle,
                                  process_id, main_thread_id, schema_version=schema_version)
    require(before is not None or probe_begin == 0, "Picker preprobe popup detail is missing.")
    require(after is None or before is not None and probe_end > 0 and
            before["end_ticks"] <= probe_begin and probe_end <= after["begin_ticks"],
            "Picker popup snapshots or probe transition order is incomplete.")
    for popup in (before, after):
        if popup is not None:
            require(sample_begin <= popup["begin_ticks"] < popup["end_ticks"] <= sample_end,
                    "Picker popup lookup lies outside sample timing.")
    if failure["message"] == "Sampler active owned popup identity changed.":
        require((after or before) is not None and
                (after or before)["disposition"] == "rejected" and
                bool((after or before)["failed_predicates"]),
                "Picker rejected popup lacks the failed predicate.")
    return {"status": "failed", "phase": failure["phase"],
            "failed_predicates": (after or before or {}).get("failed_predicates", []),
            "main_identity_before": main_rows[0]["lookup"],
            "main_identity_after": main_rows[1]["lookup"],
            "probe_executed": probe_end > 0}


def selected_performance_response_schema(repo: Path, source_sha: str) -> int:
    require(SHA1.fullmatch(source_sha) is not None, "Performance source SHA is invalid.")
    blob = subprocess.run(
        ["git", "show", f"{source_sha}:scripts/modules/powershell/ui-context-scenarios.ps1"],
        cwd=repo, capture_output=True, check=False)
    require(blob.returncode == 0, "Selected performance producer source is unavailable.")
    try:
        producer = blob.stdout.decode("utf-8-sig")
    except UnicodeDecodeError as error:
        raise EvidenceError("Selected performance producer source is not UTF-8.") from error
    versions = PERFORMANCE_RESPONSE_SCHEMA_MARKER.findall(producer)
    if not versions:
        require(source_sha in LEGACY_PERFORMANCE_RESPONSE_SOURCE_SHAS and
                "response_timeline" not in producer,
                "Selected performance producer lacks an approved response schema marker.")
        return 0
    require(len(versions) == 1 and versions[0] == "1" and
            "schema_version=$script:PerformanceResponseTimelineSchemaVersion" in producer,
            "Selected performance response schema marker is unsupported or unused.")
    return 1
PAIR_RUN_ID = "appearance-pair-light-dark-light"
PAIR_CONFIGURATIONS = {
    "appearance-pair-base-1920x1080-96-text100": ("light", 1920, 1080, 96, 100, False),
    "appearance-pair-fractional-1920x1080-144-text100": ("light", 1920, 1080, 144, 100, False),
    "appearance-pair-high-1920x1080-192-text100": ("light", 1920, 1080, 192, 100, False),
    "appearance-pair-text150-1920x1080-96-text150": ("light", 1920, 1080, 96, 150, False),
    "appearance-pair-forced-colors-1920x1080-96-text100": ("system", 1920, 1080, 96, 100, True),
}
PAIR_SCENES = ("empty", "unchanged", "overflow", "changed", "collision", "warning",
               "selected-active", "selected-inactive")
PAIR_PHASES = ("light-before", "dark", "light-after")
PAIR_SCROLL_AXES = ("horizontal", "vertical")
PAIR_SCROLL_STAGES = ("held", "moving", "released")
PAIR_BUTTON_STATES = ("normal", "disabled", "hover", "pressed", "keyboard-focus")
PAIR_MODAL_SURFACES = {"native-menu": "native-menu", "advanced": "advanced-appearance",
                       "input-prompt": "input-prompt"}
PAIR_DEFAULT_SCENE = "default-columns"
PAIR_SCOPE = "appearance-pair-main-and-interactions-v3"
PAIR_TRANSITION_PHASES = ("before_dark", "after_dark", "before_light", "after_light")
PAIR_SCENE_ROWS = {"empty": 0, "unchanged": 1, **{scene: 60 for scene in PAIR_SCENES[2:]}}


def pair_capture_specs(high_contrast: bool = False) -> dict[str, str]:
    return {
        **({f"appearance-system-{phase}.png": "main-workbench"
            for phase in ("before", "forced-colors", "after")} if high_contrast else {}),
        **{f"appearance-{scene}-{phase}.png": "main-workbench"
           for scene in PAIR_SCENES for phase in PAIR_PHASES},
        **{f"appearance-button-{state}-{phase}.png": "main-workbench"
           for state in PAIR_BUTTON_STATES for phase in PAIR_PHASES},
        **{f"appearance-scroll-{axis}-{stage}-{phase}.png": "main-workbench"
           for axis in PAIR_SCROLL_AXES for stage in PAIR_SCROLL_STAGES for phase in PAIR_PHASES},
        **{f"appearance-{kind}-{phase}.png": surface
           for kind, surface in PAIR_MODAL_SURFACES.items() for phase in PAIR_PHASES},
        **{f"appearance-default-columns-{phase}.png": "main-workbench" for phase in PAIR_PHASES},
    }

FULL_CONTEXT_SEMANTICS = {
    "repeated_scope_exact",
    "repeated_default_cancel",
    "repeated_full_details_exact_document",
    "repeated_full_details_end_visible",
    "repeated_return_default_cancel",
    "repeated_cancel_disk_unchanged",
    "movement_cancelled",
    "movement_applied",
    "movement_destination_reached",
    "movement_content_preserved",
    "movement_identity_preserved",
    "movement_journal_clean",
    "mixed_scope_exact",
    "mixed_examples_exclude_third_move",
    "mixed_third_details_exact_document",
    "mixed_third_details_end_visible",
    "mixed_third_details_closed",
    "mixed_reentry_full_details_exact_document",
    "mixed_reentry_full_details_end_visible",
    "mixed_reentry_default_cancel",
    "mixed_expanded_bottom_reached_or_fits",
    "mixed_default_enter_cancelled",
    "mixed_disk_unchanged",
    "mixed_plan_identity_stable",
    "journal_clean",
    "normal_exit",
}
STANDARD_SEMANTICS = {
    "scope_exact",
    "total_3_selected_1_changed_2",
    "application_confirmed",
    "destination_reached",
    "content_preserved",
    "identity_preserved",
    "journal_clean",
    "input_text_observed",
    "full_details_text_observed",
    "normal_exit",
}
TEXT_SCALE_SEMANTICS = STANDARD_SEMANTICS | {
    "text_scale_requested_150",
    "text_scale_observed_150",
    "input_text_enlarged",
    "full_details_text_enlarged",
    "required_controls_reachable",
    "taskdialog_limit_recorded",
    "settings_restored",
}
TOOLTIP_SEMANTICS = {
    "long_row_tooltip_visible_before_apply",
    "tooltip_hidden_on_entry",
    "tooltip_hidden_settled",
    "tooltip_hidden_after_details_return",
    "tooltip_hidden_after_expansion",
    "tooltip_restored_after_cancel",
    "tooltip_hidden_after_neutral",
    "public_apply_entered",
    "destination_context_visible",
    "cancelled_disk_unchanged",
    "cancelled_fixture_identity_unchanged",
    "full_details_exact_document",
    "full_details_end_visible",
    "full_details_return_default_cancel",
    "expanded_bottom_reached",
    "cancellation_returned_to_preview",
    "journal_clean",
    "normal_exit",
}
FIXED_REQUESTS = {
    "full-context": ("light", 800, 600, 96, 100),
    "standard": ("light", 800, 600, 96, 100),
    "text-scale": ("light", 800, 600, 96, 150),
    "tooltip": ("dark", 1366, 768, 144, 100),
}
FIXED_RUN_IDS = {
    "full-context": "01-full-context-light-800x600-96-text100",
    "standard": "02-standard-light-800x600-96-text100",
    "text-scale": "03-standard-light-800x600-96-text150",
    "tooltip": "04-tooltip-dark-1366x768-144-text100",
}
FIXED_V2_RUN_IDS = {mode: f"{run_id}-owned-v2" for mode, run_id in FIXED_RUN_IDS.items()}
MODE_SEMANTICS = {
    "full-context": FULL_CONTEXT_SEMANTICS,
    "standard": STANDARD_SEMANTICS,
    "text-scale": TEXT_SCALE_SEMANTICS,
    "tooltip": TOOLTIP_SEMANTICS,
}


def require(condition: bool, message: str) -> None:
    if not condition:
        raise EvidenceError(message)


def strict_object(pairs: list[tuple[str, object]]) -> dict[str, object]:
    result: dict[str, object] = {}
    for key, value in pairs:
        if key in result:
            raise EvidenceError(f"JSON contains a duplicate field: {key}")
        result[key] = value
    return result


def reject_constant(value: str) -> None:
    raise EvidenceError(f"JSON contains a non-finite number: {value}")


def exact_keys(value: object, required: set[str], label: str) -> dict:
    require(isinstance(value, dict), f"{label} must be an object.")
    actual = set(value)
    require(actual == required, f"{label} fields are invalid: {sorted(actual ^ required)}")
    return value


def typed_equal(left: object, right: object) -> bool:
    if type(left) is not type(right):
        return False
    if isinstance(left, dict):
        return set(left) == set(right) and all(typed_equal(left[key], right[key]) for key in left)
    if isinstance(left, list):
        return len(left) == len(right) and all(typed_equal(a, b) for a, b in zip(left, right))
    return left == right


def int_equals(value: object, expected: int) -> bool:
    return type(value) is int and value == expected


def validate_rectangle(value: object, label: str) -> dict:
    rectangle = exact_keys(value, {"left", "top", "right", "bottom", "width", "height"}, label)
    for edge in ("left", "top", "right", "bottom"):
        checked_int(rectangle[edge], -32768, 32767, f"{label}.{edge}")
    for dimension in ("width", "height"):
        checked_int(rectangle[dimension], 1, 8192, f"{label}.{dimension}")
    require(rectangle["right"] - rectangle["left"] == rectangle["width"] and
            rectangle["bottom"] - rectangle["top"] == rectangle["height"],
            f"{label} dimensions do not match its edges.")
    return rectangle


def validate_target(value: object, label: str) -> dict:
    target = exact_keys(value, {"hwnd", "process_id", "window_rect"}, label)
    checked_int(target["hwnd"], 1, (1 << 63) - 1, f"{label}.hwnd")
    checked_int(target["process_id"], 1, (1 << 31) - 1, f"{label}.process_id")
    validate_rectangle(target["window_rect"], f"{label}.window_rect")
    return target


def sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def checked_root(path: Path) -> Path:
    require(path.is_absolute(), "Result root must be absolute.")
    require(path == Path(os.path.normpath(path)), "Result root must not contain dot path components.")
    for ancestor in (path, *path.parents):
        try:
            ancestor_info = ancestor.lstat()
        except FileNotFoundError as error:
            raise EvidenceError("Result root ancestor does not exist.") from error
        require(not ancestor.is_symlink(), "Result root must not cross a symlink ancestor.")
    try:
        info = path.lstat()
    except FileNotFoundError as error:
        raise EvidenceError("Result root does not exist.") from error
    require(stat.S_ISDIR(info.st_mode) and not path.is_symlink(),
            "Result root must be an ordinary directory, not a symlink.")
    return path


def safe_relative(value: object, label: str) -> Path:
    require(isinstance(value, str) and value != "", f"{label} must be a relative path.")
    require("\\" not in value, f"{label} must use forward slashes.")
    parts = value.split("/")
    require(all(SAFE_LEAF.fullmatch(part) is not None for part in parts),
            f"{label} contains an unsafe path component.")
    return Path(*parts)


def ordinary_path(root: Path, relative: Path, maximum: int, label: str) -> Path:
    current = root
    for part in relative.parts:
        current = current / part
        try:
            info = current.lstat()
        except FileNotFoundError as error:
            raise EvidenceError(f"{label} is missing: {relative.as_posix()}") from error
        require(not current.is_symlink(), f"{label} crosses a symlink: {relative.as_posix()}")
    require(stat.S_ISREG(info.st_mode), f"{label} must be an ordinary file: {relative.as_posix()}")
    require(info.st_size <= maximum, f"{label} exceeds its size bound: {relative.as_posix()}")
    return current


def read_bytes(root: Path, relative: Path, maximum: int, label: str) -> bytes:
    path = ordinary_path(root, relative, maximum, label)
    data = path.read_bytes()
    require(len(data) <= maximum, f"{label} changed while it was read: {relative.as_posix()}")
    return data


def parse_json_bytes(data: bytes, label: str) -> object:
    try:
        text = data.decode("utf-8-sig")
        depth = 0
        quoted = False
        escaped = False
        for character in text:
            if quoted:
                if escaped:
                    escaped = False
                elif character == "\\":
                    escaped = True
                elif character == '"':
                    quoted = False
            elif character == '"':
                quoted = True
            elif character in "[{":
                depth += 1
                require(depth <= MAX_JSON_DEPTH,
                        f"{label} is not strict UTF-8 JSON: nesting is too deep.")
            elif character in "]}":
                depth -= 1
        return json.loads(
            text,
            object_pairs_hook=strict_object,
            parse_constant=reject_constant,
        )
    except (UnicodeDecodeError, json.JSONDecodeError, RecursionError) as error:
        raise EvidenceError(f"{label} is not strict UTF-8 JSON: {error}") from error


def read_json(root: Path, relative: Path, label: str) -> tuple[object, bytes]:
    data = read_bytes(root, relative, MAX_JSON_BYTES, label)
    return parse_json_bytes(data, label), data


def checked_digest(value: object, label: str) -> str:
    require(isinstance(value, str) and SHA256.fullmatch(value) is not None,
            f"{label} must be a lowercase SHA-256 digest.")
    return value


def checked_int(value: object, minimum: int, maximum: int, label: str) -> int:
    require(type(value) is int and minimum <= value <= maximum,
            f"{label} must be an integer from {minimum} through {maximum}.")
    return value


def checked_number(value: object, minimum: float, maximum: float, label: str) -> float:
    require(type(value) in (int, float) and math.isfinite(value) and minimum <= value <= maximum,
            f"{label} must be a finite number from {minimum} through {maximum}.")
    return float(value)


def checked_artifact(run_root: Path, value: object, label: str) -> dict:
    row = exact_keys(value, {"file", "sha256", "bytes"}, label)
    relative = safe_relative(row["file"], f"{label}.file")
    expected_size = checked_int(row["bytes"], 0, MAX_ARTIFACT_BYTES, f"{label}.bytes")
    expected_hash = checked_digest(row["sha256"], f"{label}.sha256")
    data = read_bytes(run_root, relative, MAX_ARTIFACT_BYTES, label)
    require(len(data) == expected_size and sha256_bytes(data) == expected_hash,
            f"{label} bytes do not match the input manifest.")
    return row


def validate_host_platform(value: object, label: str) -> dict:
    platform = exact_keys(value, {"system", "release", "architecture"}, label)
    require(platform["system"] == "linux", f"{label}.system must be linux.")
    require(all(isinstance(platform[name], str) and 1 <= len(platform[name]) <= 128
                for name in ("release", "architecture")),
            f"{label} release and architecture are required.")
    return platform


def validate_guest_platform(value: object, label: str) -> dict:
    platform = exact_keys(
        value,
        {"system", "product_caption", "os_version", "build", "architecture", "vm_identity_kind", "vm_identity_sha256"},
        label,
    )
    require(platform["system"] == "windows" and platform["architecture"] == "x86_64",
            f"{label} must identify Windows x86_64.")
    require(all(isinstance(platform[name], str) and 1 <= len(platform[name]) <= 128
                for name in ("product_caption", "os_version", "build")),
            f"{label} Windows version/build proof is missing.")
    require("Windows 11" in platform["product_caption"] and platform["build"].isdigit() and
            int(platform["build"]) >= 22000,
            f"{label} must prove a supported Windows 11 build.")
    require(platform["vm_identity_kind"] == "hyper-v-guest-parameters-virtual-machine-id-v1",
            f"{label} VM identity source is invalid.")
    checked_digest(platform["vm_identity_sha256"], f"{label}.vm_identity_sha256")
    return platform


def validate_request(value: object) -> dict:
    fields = {"mode", "appearance", "desktop", "text_scale_percent"}
    if isinstance(value, dict) and "readiness_bracket_contract" in value:
        fields.add("readiness_bracket_contract")
    if isinstance(value, dict) and value.get("mode") == PAIR_MODE and "high_contrast" in value:
        fields.add("high_contrast")
    if isinstance(value, dict) and value.get("mode") == PERFORMANCE_MODE:
        fields.add("performance_plan")
    if isinstance(value, dict) and value.get("mode") == FOCUSED_CLEAR_MODE:
        fields.add("focused_clear_plan")
    if isinstance(value, dict) and value.get("mode") == FIRST_CLEAR_MODE:
        fields.add("first_clear_observation_plan")
    if isinstance(value, dict) and value.get("mode") == PICKER_MODE:
        fields.add("picker_identity_plan")
    if isinstance(value, dict) and value.get("mode") == CUSTOM_MODE:
        fields.add("custom_input_plan")
    if isinstance(value, dict) and value.get("mode") == ICON_SETTLEMENT_MODE:
        fields.update({"settlement_plan", "endpoint_method"})
        if value.get("endpoint_method") == ICON_BASELINE_METHOD:
            fields.add("baseline_product_source_sha")
    if isinstance(value, dict) and value.get("mode") == RUNTIME_BASELINE_MODE:
        fields.add("runtime_baseline_plan")
    if isinstance(value, dict) and value.get("mode") == GUI_APPLY_MODE:
        fields.update({"gui_apply_plan", "gui_apply_case"})
    request = exact_keys(value, fields, "request")
    require("readiness_bracket_contract" not in request or
            (request["mode"] in {PERFORMANCE_MODE, RUNTIME_BASELINE_MODE, GUI_APPLY_MODE} and
             request["readiness_bracket_contract"] == READINESS_BRACKET_CONTRACT),
            "Readiness bracket contract is invalid for this request.")
    require(request["mode"] in RUN_MODES | {PAIR_MODE, PERFORMANCE_MODE, FOCUSED_CLEAR_MODE, FIRST_CLEAR_MODE, PICKER_MODE, CUSTOM_MODE, ICON_SETTLEMENT_MODE, RUNTIME_BASELINE_MODE, GUI_APPLY_MODE},
            "request.mode is invalid.")
    require(request["appearance"] in ({"light", "dark", "system"} if request["mode"] == PAIR_MODE else {"light", "dark"}), "request.appearance is invalid.")
    desktop = exact_keys(request["desktop"], {"width", "height", "dpi"}, "request.desktop")
    checked_int(desktop["width"], 800, 8192, "request.desktop.width")
    checked_int(desktop["height"], 600, 4320, "request.desktop.height")
    checked_int(desktop["dpi"], 96, 480, "request.desktop.dpi")
    text = checked_int(request["text_scale_percent"], 100, 225, "request.text_scale_percent")
    if request["mode"] == PAIR_MODE:
        high_contrast = request.get("high_contrast", False)
        require(type(high_contrast) is bool and
                request["appearance"] == ("system" if high_contrast else "light") and
                text in {100, 150} and (not high_contrast or text == 100) and
                800 <= desktop["width"] <= 1920 and 600 <= desktop["height"] <= 1080 and
                desktop["dpi"] in {96, 120, 144, 192},
                "Appearance pair request is outside its bounded display configurations.")
    elif request["mode"] == PERFORMANCE_MODE:
        require(request["appearance"] == "light" and
                (desktop["width"], desktop["height"], desktop["dpi"], text) == (1366, 768, 96, 100) and
                isinstance(request["performance_plan"], dict) and
                request["performance_plan"].get("long_path_order") in PERFORMANCE_ORDERS and
                request["performance_plan"] == {**PERFORMANCE_PLAN,
                    "long_path_order": request["performance_plan"]["long_path_order"]},
                "Performance request differs from its fixed plan.")
    elif request["mode"] == FOCUSED_CLEAR_MODE:
        require(request["appearance"] == "light" and
                (desktop["width"], desktop["height"], desktop["dpi"], text) == (1366, 768, 96, 100) and
                typed_equal(request["focused_clear_plan"], FOCUSED_CLEAR_PLAN),
                "Focused clear request differs from its fixed plan.")
    elif request["mode"] == FIRST_CLEAR_MODE:
        require(request["appearance"] == "light" and
                (desktop["width"], desktop["height"], desktop["dpi"], text) == (1366, 768, 96, 100) and
                typed_equal(request["first_clear_observation_plan"], FIRST_CLEAR_PLAN),
                "First-clear observation request differs from its fixed plan.")
    elif request["mode"] == PICKER_MODE:
        require(request["appearance"] == "light" and
                (desktop["width"], desktop["height"], desktop["dpi"], text) == (1366, 768, 96, 100) and
                typed_equal(request["picker_identity_plan"], PICKER_PLAN),
                "Picker observation request differs from its fixed plan.")
    elif request["mode"] == CUSTOM_MODE:
        require(request["appearance"] == "light" and
                (desktop["width"], desktop["height"], desktop["dpi"], text) == (1366, 768, 96, 100) and
                typed_equal(request["custom_input_plan"], CUSTOM_PLAN),
                "Custom input observation request differs from its fixed plan.")
    elif request["mode"] == ICON_SETTLEMENT_MODE:
        require(request["appearance"] == "light" and
                (desktop["width"], desktop["height"], desktop["dpi"], text) == (1366, 768, 96, 100) and
                request["endpoint_method"] in {ICON_SETTLEMENT_METHOD, ICON_BASELINE_METHOD} and
                (request["endpoint_method"] != ICON_BASELINE_METHOD or
                 request["baseline_product_source_sha"] == ICON_BASELINE_PRODUCT_SOURCE_SHA) and
                request["settlement_plan"] == ICON_SETTLEMENT_PLAN,
                "Icon settlement request differs from its fixed endpoint method or plan.")
    elif request["mode"] == RUNTIME_BASELINE_MODE:
        require(request["appearance"] == "light" and
                (desktop["width"], desktop["height"], desktop["dpi"], text) == (1366, 768, 96, 100) and
                typed_equal(request["runtime_baseline_plan"], RUNTIME_BASELINE_PLAN),
                "Runtime baseline request differs from its fixed plan.")
    elif request["mode"] == GUI_APPLY_MODE:
        require(request["appearance"] == "light" and
                (desktop["width"], desktop["height"], desktop["dpi"], text) == (1366, 768, 96, 100) and
                request.get("readiness_bracket_contract") == READINESS_BRACKET_CONTRACT and
                request["gui_apply_case"] in GUI_APPLY_CASES and
                typed_equal(request["gui_apply_plan"], GUI_APPLY_PLAN),
                "GUI Apply request differs from its fixed plan.")
    else:
        expected = FIXED_REQUESTS[request["mode"]]
        require((request["appearance"], desktop["width"], desktop["height"], desktop["dpi"], text) == expected,
                "Request does not match its fixed four-cell regression tuple.")
    return request


def requires_readiness_brackets(source_sha: str, source_repo: Path | None = None) -> bool:
    """Only verified source at or before the frozen pre-bracket tip is legacy."""
    if SHA1.fullmatch(source_sha) is None:
        return True
    repo = Path(source_repo) if source_repo is not None else Path.cwd()
    result = subprocess.run(
        ["git", "-C", str(repo), "merge-base", "--is-ancestor", source_sha,
         READINESS_LEGACY_TIP], capture_output=True, check=False)
    return result.returncode != 0


def requires_import_trace(source_sha: str, source_repo: Path | None = None) -> bool:
    """Missing trace is accepted only for verified pre-instrumentation source."""
    if SHA1.fullmatch(source_sha) is None:
        return True
    repo = Path(source_repo) if source_repo is not None else Path.cwd()
    result = subprocess.run(
        ["git", "-C", str(repo), "merge-base", "--is-ancestor", source_sha,
         IMPORT_TRACE_LEGACY_TIP], capture_output=True, check=False)
    return result.returncode != 0


def requires_invocation_timing(source_sha: str, source_repo: Path | None = None) -> bool:
    """Require H1/H2/H3 except for sources verified at or before the uninstrumented tip."""
    if SHA1.fullmatch(source_sha) is None:
        return True
    repo = Path(source_repo) if source_repo is not None else Path.cwd()
    result = subprocess.run(
        ["git", "-C", str(repo), "merge-base", "--is-ancestor", source_sha,
         INVOCATION_TIMING_LEGACY_TIP], capture_output=True, check=False)
    return result.returncode != 0


def validate_reference(value: object, run_id: str) -> dict:
    reference = exact_keys(
        value,
        {"run_id", "input_manifest_sha256", "result_sha256", "scope"},
        "full_context_reference",
    )
    require(isinstance(reference["run_id"], str) and SAFE_LEAF.fullmatch(reference["run_id"]),
            "full_context_reference.run_id is unsafe.")
    require(reference["run_id"] != run_id, "A run cannot reference itself.")
    checked_digest(reference["input_manifest_sha256"], "full_context_reference.input_manifest_sha256")
    checked_digest(reference["result_sha256"], "full_context_reference.result_sha256")
    require(reference["scope"] == REFERENCE_SCOPE,
            "full_context_reference.scope must be the fixed full-context semantic scope.")
    return reference


def validate_input_manifest(run_root: Path, expected_source_sha: str, *,
                            expected_profile_sha256: str | None = None,
                            source_repo: Path | None = None) -> tuple[dict, bytes]:
    value, data = read_json(run_root, Path("input-manifest.json"), "input manifest")
    required = {
        "schema_version", "run_id", "source_sha", "source_tree", "bundle_manifest",
        "artifacts", "private_profile_sha256", "host_preflight", "guest_preflight",
        "request", "expected_guest_platform", "command",
    }
    if isinstance(value, dict) and "full_context_reference" in value:
        required.add("full_context_reference")
    if isinstance(value, dict) and "prepared_bundle" in value:
        required.add("prepared_bundle")
    if isinstance(value, dict) and isinstance(value.get("request"), dict) and value["request"].get("mode") == FOCUSED_CLEAR_MODE:
        required.update({"tooling_source_sha", "tooling_source_tree"})
    if isinstance(value, dict) and isinstance(value.get("request"), dict) and value["request"].get("mode") == FIRST_CLEAR_MODE:
        required.add("product_inputs")
    owned_performance = isinstance(value, dict) and isinstance(value.get("request"), dict) and (
        value["request"].get("mode") == PERFORMANCE_MODE and
        value.get("run_id") in {owned_performance_run_id(order) for order in PERFORMANCE_ORDERS})
    fixed_v2 = isinstance(value, dict) and isinstance(value.get("request"), dict) and (
        value["request"].get("mode") in RUN_MODES and
        value.get("run_id") == FIXED_V2_RUN_IDS[value["request"]["mode"]])
    if isinstance(value, dict) and isinstance(value.get("request"), dict) and (
            value["request"].get("mode") in {PAIR_MODE, FIRST_CLEAR_MODE, PICKER_MODE, CUSTOM_MODE, ICON_SETTLEMENT_MODE, RUNTIME_BASELINE_MODE, GUI_APPLY_MODE} or fixed_v2 or owned_performance):
        required.add("acceptance_profile_id")
        if value.get("acceptance_profile_id") == V2_PROFILE_ID or value["request"].get("mode") == FIRST_CLEAR_MODE:
            required.update({"acceptance_profile", "acceptance_profile_sha256"})
    manifest = exact_keys(value, required, "input manifest")
    require(int_equals(manifest["schema_version"], 1), "input manifest schema_version must be integer 1.")
    require(isinstance(manifest["run_id"], str) and SAFE_LEAF.fullmatch(manifest["run_id"]),
            "input manifest run_id is unsafe.")
    require(manifest["run_id"] == run_root.name, "input manifest run_id differs from its directory.")
    require(manifest["source_sha"] == expected_source_sha,
            "input manifest source_sha does not match the expected exact source SHA.")
    require(isinstance(manifest["source_tree"], str) and SHA1.fullmatch(manifest["source_tree"]),
            "input manifest source_tree is invalid.")
    require(manifest["expected_guest_platform"] == "windows",
            "input manifest must expect a Windows guest.")
    checked_digest(manifest["private_profile_sha256"], "input manifest private_profile_sha256")
    checked_artifact(run_root, manifest["bundle_manifest"], "bundle_manifest")
    artifacts = exact_keys(
        manifest["artifacts"],
        {"application", "runner", "observer", "launcher", "controller", "lockfile", "builder"},
        "artifacts",
    )
    for name, row in artifacts.items():
        checked_artifact(run_root, row, f"artifacts.{name}")
    request = validate_request(manifest["request"])
    if request["mode"] in {PERFORMANCE_MODE, RUNTIME_BASELINE_MODE, GUI_APPLY_MODE} and \
            requires_readiness_brackets(manifest["source_sha"], source_repo):
        require(request.get("readiness_bracket_contract") == READINESS_BRACKET_CONTRACT,
                "Current-source readiness bracket contract is missing.")
    if request["mode"] in {PAIR_MODE, FIRST_CLEAR_MODE, PICKER_MODE, CUSTOM_MODE, ICON_SETTLEMENT_MODE, RUNTIME_BASELINE_MODE, GUI_APPLY_MODE} or fixed_v2 or owned_performance:
        require(manifest["acceptance_profile_id"] in
                ({V2_PROFILE_ID} if request["mode"] in {ICON_SETTLEMENT_MODE, PICKER_MODE, CUSTOM_MODE, RUNTIME_BASELINE_MODE, GUI_APPLY_MODE} or fixed_v2 or owned_performance else
                 {V1_PROFILE_ID} if request["mode"] == FIRST_CLEAR_MODE else {V1_PROFILE_ID, V2_PROFILE_ID}),
                "GUI diagnostic acceptance profile is unsupported.")
        if request["mode"] == FIRST_CLEAR_MODE:
            profile_artifact = checked_artifact(run_root, manifest["acceptance_profile"], "V1 profile")
            require(profile_artifact["file"] == "inputs/vm-automated-v1.json" and
                    manifest["acceptance_profile_sha256"] == profile_artifact["sha256"],
                    "First-clear strict V1 profile binding differs.")
            profile, _ = read_json(run_root, Path(profile_artifact["file"]), "strict V1 profile")
            require(isinstance(profile, dict) and profile.get("schema") == "darkrenamer-vm-automated-profile-v1" and
                    profile.get("profile_id") == V1_PROFILE_ID and int_equals(profile.get("revision"), 1),
                    "First-clear strict V1 profile definition differs.")
        if manifest["acceptance_profile_id"] == V2_PROFILE_ID:
            profile_artifact = checked_artifact(run_root, manifest["acceptance_profile"], "acceptance profile")
            require(profile_artifact["file"] == "inputs/vm-automated-v2.json" and
                    manifest["acceptance_profile_sha256"] == profile_artifact["sha256"],
                    "Appearance V2 profile hash or artifact differs from its immutable manifest.")
            profile, _ = read_json(run_root, Path(profile_artifact["file"]), "appearance V2 profile")
            require(isinstance(profile, dict) and profile.get("schema") == "darkrenamer-vm-automated-profile-v3" and
                    profile.get("profile_id") == V2_PROFILE_ID and int_equals(profile.get("revision"), 3),
                    "Appearance V2 profile definition is invalid.")
            if fixed_v2 or owned_performance or request["mode"] in {PICKER_MODE, CUSTOM_MODE, RUNTIME_BASELINE_MODE, GUI_APPLY_MODE}:
                require(expected_profile_sha256 == profile_artifact["sha256"] and
                        (not (owned_performance or request["mode"] in {PICKER_MODE, CUSTOM_MODE, RUNTIME_BASELINE_MODE, GUI_APPLY_MODE}) or
                         profile_artifact["sha256"] == OWNED_PERFORMANCE_PROFILE_SHA256),
                        "Fixed GUI V2 profile differs from the selected source blob.")
    if request["mode"] == FIRST_CLEAR_MODE:
        product = exact_keys(manifest["product_inputs"],
                             {"reference_source_sha", "entries_sha256", "entries_count"},
                             "first-clear product inputs")
        require(product["reference_source_sha"] == FIRST_CLEAR_PRODUCT_REFERENCE_SHA and
                type(product["entries_count"]) is int and product["entries_count"] > 0,
                "First-clear product input reference differs.")
        checked_digest(product["entries_sha256"], "first-clear product inputs")
    validate_host_platform(manifest["host_preflight"], "input manifest host_preflight")
    validate_guest_platform(manifest["guest_preflight"], "input manifest guest_preflight")
    command = manifest["command"]
    require(isinstance(command, list) and 1 <= len(command) <= 128 and
            all(isinstance(item, str) and 0 < len(item) <= 4096 for item in command),
            "input manifest command must be a bounded argv string array.")
    if request["mode"] in {PAIR_MODE, FIRST_CLEAR_MODE, PICKER_MODE, CUSTOM_MODE, ICON_SETTLEMENT_MODE, RUNTIME_BASELINE_MODE, GUI_APPLY_MODE} or fixed_v2 or owned_performance:
        selected = manifest["acceptance_profile_id"]
        option = "--acceptance-profile-id"
        require(command.count(option) <= 1, "Appearance acceptance profile command is duplicated.")
        if option in command:
            index = command.index(option)
            require(index + 1 < len(command) and command[index + 1] == selected,
                    "Appearance acceptance profile command differs from its manifest.")
        else:
            require(selected == V1_PROFILE_ID, "Appearance V2 profile must be selected explicitly in the command.")
    if fixed_v2:
        require(command == ["python3", "-I", "scripts/run-gui-regression.py", "--output-root",
                            "<external-output-root>", "--connection-profile", "<private-connection-profile>",
                            "--acceptance-profile-id", V2_PROFILE_ID],
                "Fixed GUI V2 command must explicitly select its bound profile.")
    if request["mode"] == PAIR_MODE:
        run_id = manifest["run_id"]
        desktop = request["desktop"]
        requested = (request["appearance"], desktop["width"], desktop["height"], desktop["dpi"],
                     request["text_scale_percent"], request.get("high_contrast", False))
        require((run_id == PAIR_RUN_ID and request["text_scale_percent"] == 100 and
                 request.get("high_contrast", False) is False or
                 run_id in PAIR_CONFIGURATIONS and requested == PAIR_CONFIGURATIONS[run_id]) and
                command[0:3] == ["python3", "-I", "scripts/run-gui-regression.py"] and
                command.count("--diagnostic") == 1 and command.count(PAIR_MODE) == 1,
                "Appearance pair manifest identity or command is invalid.")
    if request["mode"] == PERFORMANCE_MODE:
        order = request["performance_plan"]["long_path_order"]
        prepared = manifest.get("prepared_bundle")
        if prepared is not None:
            prepared = exact_keys(prepared, {"origin", "bundle_manifest_sha256",
                                             "application_sha256"}, "prepared bundle")
            require(prepared["origin"] == "external-prepared-source-built-bundle" and
                    prepared["bundle_manifest_sha256"] == manifest["bundle_manifest"]["sha256"] and
                    prepared["application_sha256"] == artifacts["application"]["sha256"],
                    "Prepared bundle provenance differs from retained run inputs.")
        prepared_args = (["--prepared-bundle-root", "<external-prepared-bundle-root>",
                          "--expected-prepared-application-sha256", prepared["application_sha256"]]
                         if prepared is not None else [])
        require(manifest["run_id"] == (owned_performance_run_id(order) if owned_performance
                                       else performance_run_id(order)) and
                command == ["python3", "-I", "scripts/run-gui-regression.py", "--output-root",
                            "<external-output-root>", "--connection-profile", "<private-connection-profile>",
                            "--diagnostic", PERFORMANCE_MODE, "--performance-column-order", order,
                            *prepared_args,
                            *(["--acceptance-profile-id", V2_PROFILE_ID] if owned_performance else [])],
                "Performance manifest identity or command is invalid.")
    if request["mode"] == FOCUSED_CLEAR_MODE:
        require(manifest["source_sha"] == FOCUSED_PRODUCT_SOURCE_SHA and
                isinstance(manifest["tooling_source_sha"], str) and
                SHA1.fullmatch(manifest["tooling_source_sha"]) is not None and
                isinstance(manifest["tooling_source_tree"], str) and
                SHA1.fullmatch(manifest["tooling_source_tree"]) is not None and
                manifest["tooling_source_sha"] != manifest["source_sha"] and
                artifacts["application"]["sha256"] == FOCUSED_APPLICATION_SHA256,
                "Focused product and separate tooling source identity differs.")
        prepared = exact_keys(manifest.get("prepared_bundle"),
                              {"origin", "bundle_manifest_sha256", "application_sha256",
                               "original_bundle_manifest_sha256", "tooling_record_sha256",
                               "product_source_sha", "tooling_source_sha"},
                              "focused clear prepared bundle")
        require(prepared["origin"] == "preserved-source-built-product-current-tooling" and
                prepared["bundle_manifest_sha256"] == manifest["bundle_manifest"]["sha256"] and
                prepared["application_sha256"] == FOCUSED_APPLICATION_SHA256 and
                prepared["original_bundle_manifest_sha256"] == FOCUSED_ORIGINAL_BUNDLE_SHA256 and
                prepared["product_source_sha"] == manifest["source_sha"] and
                prepared["tooling_source_sha"] == manifest["tooling_source_sha"],
                "Focused preserved product provenance differs from retained inputs.")
        active, _ = read_json(run_root, Path(manifest["bundle_manifest"]["file"]),
                              "focused active bundle")
        active = exact_keys(active, {"schema_version", "lane", "target", "test_binaries",
                                     "product", "harness"}, "focused active bundle")
        product = exact_keys(active["product"], {"source_sha", "source_tree", "source_state",
                                                 "application", "provenance"}, "focused product")
        origin = exact_keys(product["provenance"], {"kind", "reference_source_sha",
            "original_bundle_manifest", "non_tooling_entries_sha256",
            "non_tooling_entries_count", "cargo_lock_sha256"}, "focused origin")
        harness = exact_keys(active["harness"], {"source_sha", "source_tree", "source_state",
            "launcher", "builder", "controller", "runner", "observers", "tooling_record"},
            "focused harness")
        observers = exact_keys(harness["observers"], {"ui"}, "focused observers")
        require(int_equals(active["schema_version"], 2) and
                active["lane"] == FOCUSED_PRESERVED_LANE and
                active["target"] == "x86_64-pc-windows-msvc" and active["test_binaries"] == [] and
                product["source_sha"] == manifest["source_sha"] and
                product["source_tree"] == manifest["source_tree"] and
                product["source_state"] == "clean" and
                origin["kind"] == "preserved-source-built-bundle" and
                origin["reference_source_sha"] == FOCUSED_PRODUCT_REFERENCE_SHA and
                origin["non_tooling_entries_sha256"] == FOCUSED_PRODUCT_ENTRIES_SHA256 and
                int_equals(origin["non_tooling_entries_count"], 104) and
                origin["cargo_lock_sha256"] == artifacts["lockfile"]["sha256"] and
                harness["source_sha"] == manifest["tooling_source_sha"] and
                harness["source_tree"] == manifest["tooling_source_tree"] and
                harness["source_state"] == "clean",
                "Focused active bundle mixes product and tooling identities.")
        def staged(row: object, expected_leaf: str, label: str) -> dict:
            active_row = exact_keys(row, {"file", "sha256"}, label)
            require(active_row["file"] == expected_leaf, label + " filename differs.")
            relative = "inputs/" + expected_leaf
            data = read_bytes(run_root, Path(relative), MAX_ARTIFACT_BYTES, label)
            return checked_artifact(run_root, {"file": relative, "sha256": active_row["sha256"],
                                               "bytes": len(data)}, label)

        original_row = staged(origin["original_bundle_manifest"], "original-bundle.json",
                              "focused original bundle")
        record_row = staged(harness["tooling_record"], RECORD_NAME,
                            "focused tooling record")
        require(original_row["file"] == "inputs/original-bundle.json" and
                original_row["sha256"] == FOCUSED_ORIGINAL_BUNDLE_SHA256 and
                record_row["file"] == "inputs/tooling-record.json" and
                record_row["sha256"] == prepared["tooling_record_sha256"] and
                staged(product["application"], "DarkReNamer.exe", "focused application") ==
                    artifacts["application"] and
                all(staged(harness[key], name, "focused " + key) == artifacts[key]
                    for key, name in (("launcher", "run-gui-regression.py"),
                                      ("builder", "test-windows-vm.py"),
                                      ("controller", "run-windows-vm-tests.ps1"),
                                      ("runner", "windows-vm-guest.ps1"))) and
                staged(observers["ui"], "windows-vm-acceptance.ps1", "focused observer") ==
                    artifacts["observer"],
                "Focused retained product and current harness artifacts differ.")
        original, _ = read_json(run_root, Path(original_row["file"]),
                                "focused original source-built bundle")
        require(original.get("schema_version") == 1 and
                original.get("source_sha") == FOCUSED_PRODUCT_SOURCE_SHA and
                original.get("source_state") == "clean" and
                original.get("target") == active["target"] and
                original.get("application") == {"file": "DarkReNamer.exe",
                                                "sha256": FOCUSED_APPLICATION_SHA256} and
                original.get("cargo_lock_sha256") == origin["cargo_lock_sha256"] and
                isinstance(original.get("test_binaries"), list) and original["test_binaries"],
                "Focused original source-built manifest does not identify the preserved product.")
        require(manifest["run_id"] == FOCUSED_CLEAR_RUN_ID and
                command == ["python3", "-I", "scripts/run-gui-regression.py", "--output-root",
                            "<external-output-root>", "--connection-profile", "<private-connection-profile>",
                            "--diagnostic", FOCUSED_CLEAR_MODE,
                            "--preserved-product-bundle-root", "<external-preserved-product-bundle-root>",
                            "--expected-original-bundle-sha256", FOCUSED_ORIGINAL_BUNDLE_SHA256,
                            "--expected-product-source-sha", FOCUSED_PRODUCT_SOURCE_SHA,
                            "--expected-tooling-source-sha", manifest["tooling_source_sha"],
                            "--expected-prepared-application-sha256", prepared["application_sha256"]],
                "Focused clear manifest identity or command is invalid.")
    if request["mode"] == FIRST_CLEAR_MODE:
        prepared = exact_keys(manifest.get("prepared_bundle"),
                              {"origin", "bundle_manifest_sha256", "application_sha256"},
                              "first-clear prepared bundle")
        require(prepared["origin"] == "external-prepared-source-built-bundle" and
                prepared["bundle_manifest_sha256"] == manifest["bundle_manifest"]["sha256"] and
                prepared["application_sha256"] == artifacts["application"]["sha256"] and
                manifest["run_id"] == FIRST_CLEAR_RUN_ID and
                command == ["python3", "-I", "scripts/run-gui-regression.py", "--output-root",
                            "<external-output-root>", "--connection-profile", "<private-connection-profile>",
                            "--diagnostic", FIRST_CLEAR_MODE,
                            "--prepared-bundle-root", "<external-prepared-bundle-root>",
                            "--expected-prepared-application-sha256", prepared["application_sha256"],
                            "--acceptance-profile-id", V1_PROFILE_ID],
                "First-clear manifest identity or prepared executable differs.")
    if request["mode"] in {PICKER_MODE, CUSTOM_MODE}:
        prepared = exact_keys(manifest.get("prepared_bundle"),
                              {"origin", "bundle_manifest_sha256", "application_sha256"},
                              "picker prepared bundle")
        require(prepared["origin"] == "external-prepared-source-built-bundle" and
                prepared["bundle_manifest_sha256"] == manifest["bundle_manifest"]["sha256"] and
                prepared["application_sha256"] == artifacts["application"]["sha256"] and
                manifest["run_id"] == (PICKER_RUN_ID if request["mode"] == PICKER_MODE else CUSTOM_RUN_ID) and
                command == ["python3", "-I", "scripts/run-gui-regression.py", "--output-root",
                            "<external-output-root>", "--connection-profile", "<private-connection-profile>",
                            "--diagnostic", request["mode"],
                            "--prepared-bundle-root", "<external-prepared-bundle-root>",
                            "--expected-prepared-application-sha256", prepared["application_sha256"],
                            "--acceptance-profile-id", V2_PROFILE_ID] and
                manifest.get("acceptance_profile_sha256") == OWNED_PERFORMANCE_PROFILE_SHA256,
                "Picker manifest identity or prepared executable differs.")
    if request["mode"] == ICON_SETTLEMENT_MODE:
        prepared = manifest.get("prepared_bundle")
        require(prepared is not None, "Icon settlement requires pinned prepared-bundle provenance.")
        prepared = exact_keys(prepared, {"origin", "bundle_manifest_sha256", "application_sha256"},
                              "icon settlement prepared bundle")
        require(prepared["origin"] == "external-prepared-source-built-bundle" and
                prepared["bundle_manifest_sha256"] == manifest["bundle_manifest"]["sha256"] and
                prepared["application_sha256"] == artifacts["application"]["sha256"],
                "Icon settlement prepared executable differs from retained inputs.")
        baseline = request["endpoint_method"] == ICON_BASELINE_METHOD
        method_args = (["--icon-endpoint-method", ICON_BASELINE_METHOD,
                        "--baseline-product-source-sha", ICON_BASELINE_PRODUCT_SOURCE_SHA,
                        "--expected-run-source-sha", manifest["source_sha"]] if baseline else [])
        require(manifest["run_id"] == (ICON_BASELINE_RUN_ID if baseline else ICON_SETTLEMENT_RUN_ID) and
                command == ["python3", "-I", "scripts/run-gui-regression.py", "--output-root",
                            "<external-output-root>", "--connection-profile", "<private-connection-profile>",
                            "--diagnostic", ICON_SETTLEMENT_MODE,
                            "--prepared-bundle-root", "<external-prepared-bundle-root>",
                            "--expected-prepared-application-sha256", prepared["application_sha256"],
                            "--acceptance-profile-id", V2_PROFILE_ID, *method_args],
                "Icon settlement manifest identity or command is invalid.")
    if request["mode"] == RUNTIME_BASELINE_MODE:
        prepared = exact_keys(manifest.get("prepared_bundle"),
                              {"origin", "bundle_manifest_sha256", "application_sha256"},
                              "runtime baseline prepared bundle")
        require(prepared["origin"] == "external-prepared-source-built-bundle" and
                prepared["bundle_manifest_sha256"] == manifest["bundle_manifest"]["sha256"] and
                prepared["application_sha256"] == artifacts["application"]["sha256"] and
                manifest["run_id"] == RUNTIME_BASELINE_RUN_ID and
                command == ["python3", "-I", "scripts/run-gui-regression.py", "--output-root",
                            "<external-output-root>", "--connection-profile", "<private-connection-profile>",
                            "--diagnostic", RUNTIME_BASELINE_MODE,
                            "--prepared-bundle-root", "<external-prepared-bundle-root>",
                            "--expected-prepared-application-sha256", prepared["application_sha256"],
                            "--acceptance-profile-id", V2_PROFILE_ID],
                "Runtime baseline manifest identity or prepared executable differs.")
    if request["mode"] == GUI_APPLY_MODE:
        prepared = exact_keys(manifest.get("prepared_bundle"),
                              {"origin", "bundle_manifest_sha256", "application_sha256"},
                              "GUI Apply prepared bundle")
        case = request["gui_apply_case"]
        require(prepared["origin"] == "external-prepared-source-built-bundle" and
                prepared["bundle_manifest_sha256"] == manifest["bundle_manifest"]["sha256"] and
                prepared["application_sha256"] == artifacts["application"]["sha256"] and
                manifest["run_id"] == GUI_APPLY_RUN_PREFIX + case and
                command == ["python3", "-I", "scripts/run-gui-regression.py", "--output-root",
                            "<external-output-root>", "--connection-profile", "<private-connection-profile>",
                            "--diagnostic", GUI_APPLY_MODE, "--gui-apply-case", case,
                            "--prepared-bundle-root", "<external-prepared-bundle-root>",
                            "--expected-prepared-application-sha256", prepared["application_sha256"],
                            "--acceptance-profile-id", V2_PROFILE_ID],
                "GUI Apply manifest identity or prepared executable differs.")
    else:
        if request["mode"] not in {PERFORMANCE_MODE, FOCUSED_CLEAR_MODE, FIRST_CLEAR_MODE, PICKER_MODE, CUSTOM_MODE, ICON_SETTLEMENT_MODE, RUNTIME_BASELINE_MODE, GUI_APPLY_MODE}:
            require("prepared_bundle" not in manifest,
                    "Prepared bundle provenance is restricted to performance and focused clear runs.")
    if request["mode"] == "tooltip":
        require("full_context_reference" in manifest,
                "The tooltip run requires a direct full-context reference.")
        validate_reference(manifest["full_context_reference"], manifest["run_id"])
    else:
        require("full_context_reference" not in manifest,
                "Only the tooltip run may contain a full-context reference.")
    return manifest, data


def validate_collection(run_root: Path, input_hash: str) -> tuple[dict, bytes, dict[str, dict]]:
    value, data = read_json(run_root, Path("collection.json"), "collection")
    collection = exact_keys(value, {"schema_version", "run_id", "input_manifest_sha256", "files"}, "collection")
    require(int_equals(collection["schema_version"], 1), "collection schema_version must be integer 1.")
    require(collection["run_id"] == run_root.name, "collection run_id mismatch.")
    require(collection["input_manifest_sha256"] == input_hash,
            "collection does not pin the input manifest bytes.")
    rows = collection["files"]
    require(isinstance(rows, list) and 1 <= len(rows) <= 256, "collection.files is invalid.")
    found: dict[str, dict] = {}
    total = 0
    for index, value in enumerate(rows):
        row = exact_keys(value, {"relative_path", "bytes", "sha256"}, f"collection.files[{index}]")
        relative = safe_relative(row["relative_path"], f"collection.files[{index}].relative_path")
        name = relative.as_posix()
        require(name not in found and name != "run-result.json", "collection contains a duplicate or normalized result path.")
        expected_size = checked_int(row["bytes"], 0, MAX_ARTIFACT_BYTES, f"collection.files[{index}].bytes")
        expected_hash = checked_digest(row["sha256"], f"collection.files[{index}].sha256")
        artifact = read_bytes(run_root / "output", relative, MAX_ARTIFACT_BYTES, "collected artifact")
        require(len(artifact) == expected_size and sha256_bytes(artifact) == expected_hash,
                f"Collected artifact does not match its receipt: {name}")
        if name.endswith(".png"):
            require(artifact.startswith(b"\x89PNG\r\n\x1a\n"), f"Collected PNG signature is invalid: {name}")
        found[name] = row
        total += len(artifact)
    require(total <= MAX_COLLECTION_BYTES, "Collected evidence exceeds its aggregate size bound.")
    mandatory = {
        "acceptance-result.json", "acceptance-observations.json", "controller.stdout.txt",
        "controller.stderr.txt", "cleanup.json", "platform-preflight.json", "platform-postlaunch.json",
        "transport.json",
    }
    require(mandatory <= set(found), f"Collection is missing required raw evidence: {sorted(mandatory - set(found))}")
    require(any(name.endswith(".png") for name in found), "Collection contains no original PNG evidence.")
    output = run_root / "output"
    require(output.is_dir() and not output.is_symlink(), "output must be an ordinary directory.")
    actual: set[str] = set()
    for path in output.rglob("*"):
        relative = path.relative_to(output)
        if path.is_dir() and not path.is_symlink():
            continue
        ordinary_path(output, relative, MAX_ARTIFACT_BYTES, "output inventory entry")
        actual.add(relative.as_posix())
    require(actual == set(found) | {"run-result.json"},
            "Output inventory differs from collection plus normalized run-result.json.")
    return collection, data, found


def validate_cleanup(run_root: Path, input_hash: str) -> tuple[dict, bytes]:
    value, data = read_json(run_root / "output", Path("cleanup.json"), "cleanup")
    cleanup = exact_keys(
        value,
        {"schema_version", "run_id", "input_manifest_sha256", "status", "controller_exit_code", "fixture", "process", "guest", "desktop_restore", "text_scale_restore"},
        "cleanup",
    )
    require(int_equals(cleanup["schema_version"], 1) and cleanup["run_id"] == run_root.name,
            "cleanup identity is invalid.")
    require(cleanup["input_manifest_sha256"] == input_hash,
            "cleanup does not pin the input manifest bytes.")
    require(cleanup["status"] == "passed", "cleanup.status must be passed.")
    require(type(cleanup["controller_exit_code"]) is int and cleanup["controller_exit_code"] == 0,
            "cleanup.controller_exit_code must be integer zero.")
    for name in ("fixture", "process", "guest", "desktop_restore", "text_scale_restore"):
        require(cleanup[name] is True, f"cleanup.{name} must be the boolean true.")
    return cleanup, data


def validate_platform_preflight(run_root: Path, manifest: dict, input_hash: str,
                                *, require_postlaunch: bool = True) -> tuple[dict, dict | None]:
    value, _ = read_json(run_root / "output", Path("platform-preflight.json"), "platform preflight")
    preflight = exact_keys(
        value,
        {"schema_version", "run_id", "input_manifest_sha256", "phase", "source_sha", "application_sha256", "runner_sha256", "observer_sha256", "guest_platform"},
        "platform preflight",
    )
    require(int_equals(preflight["schema_version"], 1) and preflight["run_id"] == run_root.name and preflight["phase"] == "pre-launch",
            "platform preflight identity or phase is invalid.")
    require(preflight["input_manifest_sha256"] == input_hash,
            "platform preflight does not pin the input manifest bytes.")
    artifacts = manifest["artifacts"]
    expected = {
        "source_sha": manifest["source_sha"],
        "application_sha256": artifacts["application"]["sha256"],
        "runner_sha256": artifacts["runner"]["sha256"],
        "observer_sha256": artifacts["observer"]["sha256"],
    }
    require(all(preflight[name] == value for name, value in expected.items()),
            "platform preflight source or executable inputs differ from the input manifest.")
    guest = validate_guest_platform(preflight["guest_platform"], "platform preflight guest_platform")
    require(guest == manifest["guest_preflight"],
            "Platform preflight guest differs from the immutable guest preflight.")
    if not require_postlaunch:
        return preflight, None
    post_value, _ = read_json(run_root / "output", Path("platform-postlaunch.json"), "platform postlaunch identity")
    post = exact_keys(
        post_value,
        {"schema_version", "run_id", "input_manifest_sha256", "phase", "vm_identity_kind", "vm_identity_sha256", "target", "identity_observation"},
        "platform postlaunch identity",
    )
    require(int_equals(post["schema_version"], 1) and post["run_id"] == run_root.name and
            post["input_manifest_sha256"] == input_hash and post["phase"] == "post-launch",
            "Platform postlaunch identity or manifest binding is invalid.")
    require(post["vm_identity_kind"] == guest["vm_identity_kind"] and
            post["vm_identity_sha256"] == guest["vm_identity_sha256"],
            "Platform postlaunch VM identity differs from immutable preflight identity.")
    target = validate_target(post["target"], "platform postlaunch target")
    observation = exact_keys(post["identity_observation"], {"source", "session", "target_process_id"},
                             "platform postlaunch identity_observation")
    require(observation["source"] == r"HKLM:\SOFTWARE\Microsoft\Virtual Machine\Guest\Parameters::VirtualMachineId" and
            observation["session"] == "controller-pssession" and
            int_equals(observation["target_process_id"], target["process_id"]),
            "Platform postlaunch identity observation is not bound to the launched target.")
    return preflight, post


def nested(value: object, *path: str) -> object:
    current = value
    for part in path:
        if not isinstance(current, dict) or part not in current:
            return None
        current = current[part]
    return current


def expanded_confirmation_ending(value: object) -> bool:
    detail = nested(value, "technical_details")
    visible = nested(value, "bottom_scroll", "visible_text")
    return (isinstance(detail, str) and "계획 지문" in detail and "목록 버전" in detail and
            bool(detail.splitlines()[-1].strip()) and isinstance(visible, str) and
            nested(value, "bottom_scroll", "input") == "native-edit-ctrl-end" and
            nested(value, "bottom_scroll", "ending_visible") is True and
            visible.endswith(detail.splitlines()[-1]))


def default_cancel(value: object) -> bool:
    return isinstance(value, dict) and value.get("is_default_cancel") is True


def returned_to_preview(value: object, expected_input: str | None = None) -> bool:
    if not isinstance(value, dict):
        return False
    return (expected_input is None or value.get("input") == expected_input) and \
        value.get("returned_to_preview") is True and value.get("default_cancel_preserved") is True


def menu_element_valid(value: object, expected_name: str, *, contains: bool = False) -> bool:
    if not isinstance(value, dict) or set(value) != {
        "automation_id", "name", "control_type", "enabled", "keyboard_focusable",
        "offscreen", "native_handle", "bounds",
    }:
        return False
    name = value.get("name")
    if not isinstance(value.get("automation_id"), str) or not isinstance(name, str) or \
            (expected_name not in name if contains else name != expected_name) or \
            value.get("control_type") != "ControlType.MenuItem" or \
            value.get("enabled") is not True or type(value.get("keyboard_focusable")) is not bool or \
            value.get("offscreen") is not False or type(value.get("native_handle")) is not int:
        return False
    bounds = value.get("bounds")
    return isinstance(bounds, dict) and set(bounds) == {"x", "y", "width", "height"} and \
        all(type(bounds.get(field)) in (int, float) and math.isfinite(bounds[field])
            for field in ("x", "y", "width", "height")) and \
        bounds["width"] > 0 and bounds["height"] > 0


def physical_target_valid(value: object, bounds: object) -> bool:
    if not isinstance(value, dict) or set(value) != {"x", "y", "hit_window", "root_window"} or \
            not isinstance(bounds, dict) or \
            not all(type(value.get(field)) is int for field in ("x", "y", "hit_window", "root_window")):
        return False
    return value["hit_window"] != 0 and value["root_window"] != 0 and \
        bounds["x"] <= value["x"] < bounds["x"] + bounds["width"] and \
        bounds["y"] <= value["y"] < bounds["y"] + bounds["height"]


def valid_apply_entry(value: object) -> bool:
    if not isinstance(value, dict) or set(value) != {"input", "menu_entry"}:
        return False
    if value["input"] == "visible-command-rail":
        return value["menu_entry"] is None
    if value["input"] != "physical-mouse-file-menu-public-apply":
        return False
    menu = value["menu_entry"]
    if not isinstance(menu, dict) or set(menu) != {"file", "file_target", "apply", "apply_target"} or \
            not menu_element_valid(menu["file"], "파일(F)") or \
            not menu_element_valid(menu["apply"], "변경 적용", contains=True):
        return False
    return physical_target_valid(menu["file_target"], menu["file"]["bounds"]) and \
        physical_target_valid(menu["apply_target"], menu["apply"]["bounds"])


def valid_tooltip_apply_entry(value: object) -> bool:
    return isinstance(value, dict) and set(value) == {"input", "menu_entry"} and \
        value["input"] == "keyboard-ctrl-s-with-visible-listview-infotip" and value["menu_entry"] is None


def reachability_valid(value: object) -> bool:
    return isinstance(value, dict) and value.get("status") == "reachable" and \
        value.get("inside_work_area") is True and \
        type(nested(value, "physical_mouse_target", "hit_window")) is int and \
        nested(value, "physical_mouse_target", "hit_window") != 0


def control_visible(value: object, work_area: dict) -> bool:
    if not isinstance(value, dict) or value.get("enabled") is not True or value.get("offscreen") is not False:
        return False
    bounds = value.get("bounds")
    return isinstance(bounds, dict) and all(
        type(bounds.get(name)) in (int, float) and math.isfinite(bounds[name])
        for name in ("x", "y", "width", "height")
    ) and \
        bounds["width"] > 0 and bounds["height"] > 0 and \
        work_area["left"] <= bounds["x"] and work_area["top"] <= bounds["y"] and \
        bounds["x"] + bounds["width"] <= work_area["right"] and \
        bounds["y"] + bounds["height"] <= work_area["bottom"]


def tree_has_visible_control(tree: object, automation_id: str, work_area: dict) -> bool:
    return isinstance(tree, list) and any(
        isinstance(item, dict) and item.get("automation_id") == automation_id and control_visible(item, work_area)
        for item in tree
    )


def validate_raw_environment(scenario: dict, manifest: dict, result: dict) -> None:
    request = manifest["request"]
    actual = result["actual"]
    require(scenario.get("appearance") == request["appearance"],
            "Raw scenario appearance differs from the request.")
    environment = nested(scenario, "environment")
    require(isinstance(environment, dict), "Raw scenario environment is missing.")
    require(typed_equal(environment.get("physical_screen"), actual["monitor"]) and
            typed_equal(environment.get("work_area"), actual["work_area"]),
            "Raw screen/work-area rectangles differ from normalized observed output.")
    require(type(environment.get("hwnd_dpi")) is int and
            environment.get("hwnd_dpi") == actual["hwnd_dpi"] and
            type(environment.get("text_scale_factor_percent")) is int and
            environment.get("text_scale_factor_percent") == actual["text_scale_percent"],
            "Raw DPI or text-scale observation differs from normalized output.")
    requested = environment.get("requested_small_workspace")
    require(isinstance(requested, dict) and type(requested.get("width")) is int and
            requested.get("width") == request["desktop"]["width"] and
            type(requested.get("height")) is int and requested.get("height") == request["desktop"]["height"] and
            requested.get("actual_screen_matches") is True and
            requested.get("display_mode_advertised") is True and
            requested.get("status") == "observed-exact" and
            requested.get("mutation_attempted") is False,
            "Raw requested-workspace proof is incomplete or mismatched.")


def derive_raw_semantics(raw: dict, mode: str, cleanup: dict, result: dict) -> dict[str, bool | None]:
    scenario = nested(raw, "assertions", "scenario")
    require(isinstance(scenario, dict), "Raw observer scenario evidence is missing.")

    if mode == "full-context":
        repeated = nested(scenario, "repeated")
        movement = nested(scenario, "movement")
        mixed = nested(scenario, "mixed")
        require(all(isinstance(value, dict) for value in (repeated, movement, mixed)),
                "Raw full-context scenario records are missing.")
        confirmations = [
            nested(repeated, "zero_deletion_and_a_insertion_confirmation"),
            nested(repeated, "korean_insertion_confirmation"),
        ]
        third = nested(mixed, "third_destination_diagnostic")
        reentry = nested(mixed, "reentry_confirmation")
        default_enter = nested(mixed, "default_enter_cancellation")
        actual_apply = nested(movement, "actual_apply")
        zero = confirmations[0]
        required_controls = ("cancel", "apply", "full_details", "expander")
        require(nested(repeated, "inputs_in_admission_order") ==
                ["0 x101 -> 0 x100", "a x100 -> a x101", "가 x100 -> 가 x101"],
                "Raw repeated admission order differs from the fixed scenario.")
        derived = {
            "repeated_scope_exact": all(nested(value, "scope_exact") is True for value in confirmations) and
                                    all(reachability_valid(nested(zero, "reachability", name)) for name in required_controls),
            "repeated_default_cancel": default_cancel(nested(zero, "default_focus")),
            "repeated_full_details_exact_document": nested(zero, "full_details", "canonical_text", "exact_document") is True,
            "repeated_full_details_end_visible": nested(zero, "full_details", "native_end_scroll", "ending_visible") is True,
            "repeated_return_default_cancel": default_cancel(nested(zero, "full_details", "return_default_cancel")),
            "repeated_cancel_disk_unchanged": nested(repeated, "cancellation_disk_unchanged") is True,
            "movement_cancelled": returned_to_preview(nested(movement, "cancellation_confirmation", "cancellation")) and nested(movement, "cancellation_disk_unchanged") is True,
            "movement_applied": isinstance(actual_apply, dict) and actual_apply.get("input") in {"physical-mouse", "keyboard-enter"} and
                                reachability_valid(nested(actual_apply, "reachability")),
            "movement_destination_reached": nested(actual_apply, "destination_reached") is True,
            "movement_content_preserved": nested(actual_apply, "content_preserved") is True,
            "movement_identity_preserved": nested(actual_apply, "identity_preserved") is True,
            "movement_journal_clean": int_equals(nested(actual_apply, "journal_residue_count"), 0),
            "mixed_scope_exact": nested(reentry, "scope_exact") is True and
                                 all(reachability_valid(nested(reentry, "reachability", name)) for name in required_controls),
            "mixed_examples_exclude_third_move": nested(mixed, "two_of_three_examples_exclude_third_move") is True,
            "mixed_third_details_exact_document": nested(third, "presentation") == "read-only-multiline-edit" and nested(third, "canonical_text", "exact_document") is True,
            "mixed_third_details_end_visible": nested(third, "native_end_scroll", "ending_visible") is True,
            "mixed_third_details_closed": nested(third, "close", "closed") is True,
            "mixed_reentry_full_details_exact_document": nested(reentry, "full_details", "canonical_text", "exact_document") is True,
            "mixed_reentry_full_details_end_visible": nested(reentry, "full_details", "native_end_scroll", "ending_visible") is True,
            "mixed_reentry_default_cancel": default_cancel(nested(reentry, "full_details", "return_default_cancel")),
            "mixed_expanded_bottom_reached_or_fits": expanded_confirmation_ending(nested(reentry, "expanded")),
            "mixed_default_enter_cancelled": default_enter.get("input") == "keyboard-enter-on-default-cancel" and default_cancel(nested(default_enter, "default_focus")) and nested(default_enter, "disk_unchanged") is True and int_equals(nested(default_enter, "journal_residue_count"), 0),
            "mixed_disk_unchanged": returned_to_preview(nested(reentry, "cancellation")) and nested(mixed, "cancellation_disk_unchanged") is True,
            "mixed_plan_identity_stable": nested(mixed, "expanded_plan_identity_stable") is True,
            "journal_clean": all(int_equals(nested(value, "journal_residue_count"), 0) for value in (repeated, mixed, actual_apply, default_enter)),
            "normal_exit": all(int_equals(nested(value, "normal_exit_code"), 0) for value in (repeated, movement, mixed)),
        }
    elif mode in {"standard", "text-scale"}:
        fixture = nested(scenario, "fixture")
        confirmation = nested(scenario, "confirmation")
        apply = nested(scenario, "actual_apply")
        controls_reachable = all(tree_has_visible_control(nested(confirmation, "tree"), automation_id,
                                                          result["actual"]["work_area"])
                                 for automation_id in ("1101", "1102",
                                                       "1103", "2")) and all(
            reachability_valid(nested(confirmation, "reachability", name))
            for name in ("cancel", "apply", "full_details", "expander")
        )
        full_details = nested(confirmation, "full_details")
        cancellation = nested(confirmation, "cancellation")
        derived = {
            "scope_exact": nested(confirmation, "scope_3_1_2") is True and default_cancel(nested(confirmation, "default_focus")) and nested(apply, "scope") == "3/1/2",
            "total_3_selected_1_changed_2": int_equals(nested(fixture, "count"), 3) and int_equals(nested(fixture, "selected"), 1) and int_equals(nested(fixture, "changed"), 2) and int_equals(nested(scenario, "selection", "selected_count"), 1),
            "application_confirmed": isinstance(apply, dict) and valid_apply_entry(nested(apply, "apply_entry")) and nested(apply, "scope") == "3/1/2" and returned_to_preview(cancellation),
            "destination_reached": nested(apply, "destinations_reached") is True,
            "content_preserved": nested(apply, "content_and_identity_preserved") is True and nested(apply, "unchanged_row_preserved") is True,
            "identity_preserved": nested(apply, "content_and_identity_preserved") is True and nested(apply, "unchanged_row_preserved") is True,
            "journal_clean": int_equals(nested(apply, "journal_residue_count"), 0) and int_equals(nested(scenario, "journal_residue_count"), 0) and nested(scenario, "cancellation_disk_unchanged") is True,
            "input_text_observed": None,
            "full_details_text_observed": None,
            "normal_exit": int_equals(nested(scenario, "normal_exit_code"), 0),
        }
        require(nested(full_details, "canonical_text", "exact_document") is True and
                nested(full_details, "copy_contention", "details_handle_preserved") is True and
                nested(full_details, "copy_all_retry", "exact") is True and
                nested(full_details, "native_end_scroll", "ending_visible") is True and
                default_cancel(nested(full_details, "escape_return_default_cancel")),
                "Raw standard full-details evidence is incomplete.")
        blocking = nested(scenario, "blocking")
        if mode == "standard":
            require(isinstance(blocking, dict) and all(nested(blocking, name, "blocked") is True
                    for name in ("no_change", "collision", "invalid_name")),
                    "Raw text100 blocking evidence is incomplete.")
        else:
            require(isinstance(blocking, dict) and blocking.get("status") == "not-run" and
                    blocking.get("reason") == "covered-by-paired-text100-standard-run",
                    "Text150 blocking must be explicitly not-run with the paired-text100 reason.")
        if mode == "text-scale":
            derived.update({
                "text_scale_requested_150": int_equals(nested(raw, "text_scale", "requested_percent"), 150) and int_equals(nested(raw, "text_scale", "registry_percent"), 150),
                "text_scale_observed_150": int_equals(nested(raw, "text_scale", "acceptance_percent"), 150) and int_equals(nested(scenario, "environment", "text_scale_factor_percent"), 150),
                "input_text_enlarged": None,
                "full_details_text_enlarged": None,
                "required_controls_reachable": controls_reachable,
                "taskdialog_limit_recorded": scenario.get("limitations") == ["native-taskdialog-text-scale-not-observed"],
                "settings_restored": cleanup.get("text_scale_restore") is True and nested(raw, "text_scale", "restoration") == "verified",
            })
    else:
        surface = nested(scenario, "surface")
        overlay = nested(surface, "confirmation", "modal_overlay")
        require(isinstance(surface, dict) and isinstance(overlay, dict),
                "Raw tooltip lifecycle evidence is missing.")
        confirmation = nested(surface, "confirmation")
        after_details = nested(overlay, "after_details_return")
        after_expansion = nested(overlay, "after_expansion")
        after_cancel = nested(overlay, "after_cancel")
        apply_entry = nested(confirmation, "apply_entry")
        details = nested(confirmation, "full_details")
        omissions = [
            "second-repeated-fixture", "movement-actual-apply",
            "mixed-destination-third-unsampled-reentry", "default-enter-cancel", "alt-tab-roundtrip",
        ]
        require(scenario.get("mode") == "context-surface" and
                nested(scenario, "full_context_coverage", "omitted") == omissions,
                "Raw tooltip mode or fixed full-context omissions are invalid.")
        derived = {
            "long_row_tooltip_visible_before_apply": nested(overlay, "pre_modal", "visible_before_public_apply") is True and nested(overlay, "pre_modal", "window", "visible") is True,
            "tooltip_hidden_on_entry": overlay.get("owner_disabled") is True and overlay.get("at_entry_bound_tooltip_visible") is False,
            "tooltip_hidden_settled": overlay.get("persisted_visible_tooltip") is False and overlay.get("persisted_essential_overlap") is False,
            "tooltip_hidden_after_details_return": isinstance(after_details, dict) and after_details.get("bound_tooltip_visible") is False and after_details.get("essential_overlap") is False,
            "tooltip_hidden_after_expansion": isinstance(after_expansion, dict) and after_expansion.get("bound_tooltip_visible") is False and after_expansion.get("essential_overlap") is False,
            "tooltip_restored_after_cancel": isinstance(after_cancel, dict) and after_cancel.get("bound_tooltip_reexposed") is True and nested(after_cancel, "window", "visible") is True,
            "tooltip_hidden_after_neutral": nested(after_cancel, "neutral_hidden") is True,
            "public_apply_entered": valid_tooltip_apply_entry(apply_entry) and
                                    nested(confirmation, "scope_exact") is True and
                                    default_cancel(nested(confirmation, "default_focus")) and
                                    all(reachability_valid(nested(confirmation, "reachability", name))
                                        for name in ("cancel", "apply", "full_details", "expander")),
            "destination_context_visible": nested(confirmation, "destination_context_visible") is True,
            "cancelled_disk_unchanged": nested(surface, "cancellation_disk_unchanged") is True,
            "cancelled_fixture_identity_unchanged": nested(surface, "fixture_identity_unchanged") is True,
            "full_details_exact_document": nested(details, "canonical_text", "exact_document") is True,
            "full_details_end_visible": nested(details, "native_end_scroll", "ending_visible") is True,
            "full_details_return_default_cancel": default_cancel(nested(details, "return_default_cancel")),
            "expanded_bottom_reached": expanded_confirmation_ending(nested(confirmation, "expanded")),
            "cancellation_returned_to_preview": returned_to_preview(nested(confirmation, "cancellation")),
            "journal_clean": int_equals(nested(surface, "journal_residue_count"), 0),
            "normal_exit": int_equals(nested(surface, "normal_exit_code"), 0),
        }
    require(set(derived) == MODE_SEMANTICS[mode], "Internal raw semantic mapping is incomplete.")
    return derived


def validate_raw_result(run_root: Path, manifest: dict, result: dict, collection_files: dict[str, dict]) -> dict:
    raw_value, raw_bytes = read_json(run_root / "output", Path("acceptance-result.json"), "raw observer result")
    require(isinstance(raw_value, dict), "raw observer result must be an object.")
    require(int_equals(raw_value.get("schema_version"), 1),
            "Raw observer result schema_version must be integer 1.")
    observer = exact_keys(result["observer_result"], {"file", "sha256", "bytes", "status"}, "observer_result")
    require(observer["file"] == "acceptance-result.json", "observer_result.file is invalid.")
    require(observer["bytes"] == len(raw_bytes) and observer["sha256"] == sha256_bytes(raw_bytes),
            "observer_result does not bind the raw result bytes.")
    receipt = collection_files["acceptance-result.json"]
    require(receipt["bytes"] == len(raw_bytes) and receipt["sha256"] == sha256_bytes(raw_bytes),
            "Raw observer result differs from the collection receipt.")
    require(observer["status"] == raw_value.get("status") == result["status"] == "review_required",
            "Passing raw GUI evidence must remain review_required pending human visual acceptance.")
    artifacts = manifest["artifacts"]
    require(raw_value.get("source_sha") == manifest["source_sha"], "Raw observer source SHA mismatch.")
    require(raw_value.get("application", {}).get("sha256") == artifacts["application"]["sha256"],
            "Raw observer executable SHA mismatch.")
    require(raw_value.get("runner_sha256") == artifacts["runner"]["sha256"], "Raw observer runner SHA mismatch.")
    require(raw_value.get("acceptance_script_sha256") == artifacts["observer"]["sha256"],
            "Raw observer script SHA mismatch.")
    require(raw_value.get("assertions", {}).get("overall") == "passed",
            "Raw observer assertions did not pass.")
    require(raw_value.get("guest_cleanup") is True, "Raw observer did not report clean guest fixtures.")
    for name in ("keyboard", "accessibility", "capture"):
        require(nested(raw_value, name, "status") == "passed",
                f"Raw observer {name} status did not pass.")
    observations, observation_bytes = read_json(
        run_root / "output", Path("acceptance-observations.json"), "raw acceptance observations"
    )
    observation_receipt = collection_files["acceptance-observations.json"]
    require(observation_receipt["bytes"] == len(observation_bytes) and
            observation_receipt["sha256"] == sha256_bytes(observation_bytes),
            "Raw acceptance observations differ from the collection receipt.")
    observation_binding = exact_keys(raw_value.get("observations"), {"file", "sha256"},
                                     "raw observer observations binding")
    require(observation_binding["file"] == "acceptance-observations.json" and
            observation_binding["sha256"] == sha256_bytes(observation_bytes),
            "Protected observer result does not bind the raw observations file.")
    require(typed_equal(raw_value.get("acceptance_observations"), observations),
            "Raw observations differ from the observations embedded in the protected result.")
    require(isinstance(observations, dict) and
            int_equals(observations.get("schema_version"), 1) and
            typed_equal(observations.get("scenario"), nested(raw_value, "assertions", "scenario")),
            "Raw acceptance observations do not exactly mirror the observer scenario.")
    return raw_value


def validate_transport_exit(run_root: Path, collection_files: dict[str, dict], normalized_exit: int) -> dict:
    value, raw = read_json(run_root / "output", Path("transport.json"), "raw transport result")
    receipt = collection_files["transport.json"]
    require(receipt["bytes"] == len(raw) and receipt["sha256"] == sha256_bytes(raw),
            "Raw transport result differs from the collection receipt.")
    require(isinstance(value, dict), "Raw transport result must be an object.")
    require(value.get("status") == "collected", "Raw transport status must be collected.")
    require(value.get("guest_cleanup") is True, "Raw transport guest cleanup must be the boolean true.")
    observer = exact_keys(value.get("observer_process"), {"state", "exit_code"},
                          "transport observer_process")
    require(observer["state"] == "exited", "Transport observer process is not in its terminal state.")
    exit_code = observer["exit_code"]
    require(type(exit_code) is int and exit_code == 0 and exit_code == normalized_exit,
            "Transport observer terminal exit code must be integer zero and match the normalized result.")
    return value


def validate_current_protected_transport(manifest: dict, transport: dict) -> None:
    raw = transport.get("raw_cleanup") if isinstance(transport, dict) else None
    if isinstance(raw, dict) and raw.get("schema_version") == 3:
        guest = manifest["guest_preflight"]
        vm_id = transport.get("vm_id")
        try:
            canonical_vm_id = str(uuid.UUID(vm_id)) if type(vm_id) is str else None
        except ValueError:
            canonical_vm_id = None
        require(canonical_vm_id is not None and vm_id == canonical_vm_id and
                canonical_vm_id != str(uuid.UUID(int=0)) and
                transport.get("vm_identity_kind") == guest["vm_identity_kind"] and
                transport.get("vm_identity_sha256") ==
                    sha256_bytes(canonical_vm_id.encode("ascii")) == guest["vm_identity_sha256"],
                "Protected transport VM identity differs from immutable guest preflight.")
        verify_current_protected_anchor_binding(
            transport, source_sha=manifest.get("tooling_source_sha", manifest["source_sha"]),
            bundle_sha256=manifest["bundle_manifest"]["sha256"])


def validate_pair_transport(run_root: Path, collection_files: dict[str, dict], normalized_exit: int,
                            manifest: dict, raw: dict) -> None:
    transport = validate_transport_exit(run_root, collection_files, normalized_exit)
    if manifest["acceptance_profile_id"] == V2_PROFILE_ID:
        cleanup = verify_controller_cleanup(transport.get("raw_cleanup"), profile_id=V2_PROFILE_ID,
                                            profile_sha256=manifest["acceptance_profile_sha256"])
        validate_current_protected_transport(manifest, transport)
        owned = cleanup["owned_resource_evidence"]
        jobs = raw.get("process_job_cleanup")
        require(isinstance(jobs, list) and jobs and typed_equal(jobs, owned["process_job_cleanup"]) and
                typed_equal(raw.get("observer_lifecycle"), owned["task_execution"]["observer_lifecycle"]),
                "Appearance V2 cleanup does not bind the result Job and observer lifetimes.")
        scenario = nested(raw, "assertions", "scenario")
        candidate_pids = (scenario.get("process_id"), nested(scenario, "default_columns", "process_id"))
        require(all(type(pid) is int and any(job["pid"] == pid for job in jobs) for pid in candidate_pids) and
                len(set(candidate_pids)) == 2,
                "Appearance V2 captured candidates are not both bound to owned process Jobs.")


def validate_raw_semantics(result: dict, raw: dict, mode: str, cleanup: dict,
                           text_metrics: dict[str, dict] | None) -> dict[str, bool | None]:
    derived = derive_raw_semantics(raw, mode, cleanup, result)
    if text_metrics is not None:
        derived["input_text_observed"] = "prefix-input" in text_metrics
        derived["full_details_text_observed"] = "full-details" in text_metrics
    for name, passed in derived.items():
        if passed is not None:
            require(passed is True, f"Raw scenario evidence does not support semantic assertion: {name}")
            require(result["assertions"]["semantics"][name] is True,
                    f"Normalized semantic assertion differs from raw evidence: {name}")
    return derived


def validate_semantics(result: dict, mode: str) -> None:
    assertions = exact_keys(result["assertions"], {"overall", "semantics"}, "assertions")
    require(assertions["overall"] == "passed", "Normalized assertions did not pass.")
    semantics = assertions["semantics"]
    require(isinstance(semantics, dict) and set(semantics) == MODE_SEMANTICS[mode],
            f"{mode} semantic assertion set is incomplete or unexpected.")
    for name, value in semantics.items():
        require(value is True, f"Semantic assertion did not pass: {name}")


def validate_fixed_v2_transport(run_root: Path, collection_files: dict[str, dict],
                                manifest: dict, result: dict, raw: dict) -> None:
    transport = validate_transport_exit(run_root, collection_files, result["exit_code"])
    cleanup = verify_controller_cleanup(transport.get("raw_cleanup"), profile_id=V2_PROFILE_ID,
                                        profile_sha256=manifest["acceptance_profile_sha256"])
    validate_current_protected_transport(manifest, transport)
    owned = cleanup["owned_resource_evidence"]
    jobs = raw.get("process_job_cleanup")
    require(isinstance(jobs, list) and jobs and typed_equal(jobs, owned["process_job_cleanup"]) and
            typed_equal(raw.get("observer_lifecycle"), owned["task_execution"]["observer_lifecycle"]),
            "Fixed GUI V2 candidate Job or observer lifetime differs from the owned cleanup receipt.")
    mode = manifest["request"]["mode"]
    lifecycles = raw.get("process_lifecycles")
    count = 3 if mode == "full-context" else 1
    require(type(lifecycles) is list and len(lifecycles) == len(jobs) == count,
            "Fixed GUI V2 candidate lifecycle count is incomplete.")
    identities = set()
    for index, row in enumerate(lifecycles):
        wrapped = exact_keys(row, {"process_lifecycle"}, f"fixed GUI process lifecycle {index}")
        life = exact_keys(wrapped["process_lifecycle"], {
            "pid", "session_id", "start_time_utc_ticks", "executable_path", "executable_sha256",
            "start_observed", "exit_observed", "exit_method", "exit_code",
        }, f"fixed GUI process lifecycle {index}")
        pid, ticks = life["pid"], life["start_time_utc_ticks"]
        require(type(pid) is int and pid > 0 and type(ticks) is str and
                re.fullmatch(r"[1-9][0-9]{0,18}", ticks) is not None and
                type(life["session_id"]) is int and
                life["session_id"] == owned["runner_session_id"] and
                type(life["executable_path"]) is str and life["executable_path"] and
                life["executable_sha256"] == manifest["artifacts"]["application"]["sha256"] and
                life["start_observed"] is True and life["exit_observed"] is True and
                life["exit_method"] == "normal-close" and int_equals(life["exit_code"], 0),
                "Fixed GUI V2 candidate process did not have a bound normal lifetime.")
        identities.add((pid, ticks))
    require(len(identities) == count and identities ==
            {(job["pid"], job["process_start_time_utc_ticks"]) for job in jobs} and
            result["actual"]["target"]["process_id"] in {pid for pid, _ in identities},
            "Fixed GUI V2 candidate lifetimes differ from the declared closed Jobs or observed target.")


def validate_run_result(
    run_root: Path,
    manifest: dict,
    input_hash: str,
    collection_bytes: bytes,
    cleanup_bytes: bytes,
    preflight: dict,
    postlaunch: dict,
    collection_files: dict[str, dict],
) -> tuple[dict, bytes, dict]:
    value, data = read_json(run_root / "output", Path("run-result.json"), "normalized run result")
    result = exact_keys(
        value,
        {
            "schema_version", "run_id", "input_manifest_sha256", "collection_sha256", "cleanup_sha256",
            "source_sha", "application_sha256", "runner_sha256", "observer_sha256", "observer_result",
            "host_platform", "guest_platform", "actual", "exit_code", "assertions", "status",
        },
        "normalized run result",
    )
    require(int_equals(result["schema_version"], 1) and result["run_id"] == run_root.name,
            "normalized run result identity is invalid.")
    require(result["input_manifest_sha256"] == input_hash,
            "normalized run result does not pin the input manifest bytes.")
    require(result["collection_sha256"] == sha256_bytes(collection_bytes),
            "normalized run result does not pin collection.json bytes.")
    require(result["cleanup_sha256"] == sha256_bytes(cleanup_bytes),
            "normalized run result does not pin cleanup.json bytes.")
    artifacts = manifest["artifacts"]
    expected = {
        "source_sha": manifest["source_sha"],
        "application_sha256": artifacts["application"]["sha256"],
        "runner_sha256": artifacts["runner"]["sha256"],
        "observer_sha256": artifacts["observer"]["sha256"],
    }
    require(all(result[name] == expected_value for name, expected_value in expected.items()),
            "normalized run result source or executable binding mismatch.")
    host = validate_host_platform(result["host_platform"], "host_platform")
    require(host == manifest["host_preflight"],
            "Run result host platform differs from the immutable host preflight.")
    require(result["guest_platform"] == preflight["guest_platform"],
            "Run result guest platform differs from pre-launch proof.")
    actual = exact_keys(
        result["actual"],
        {"appearance", "monitor", "work_area", "target", "hwnd_dpi", "text_scale_percent"},
        "actual",
    )
    request = manifest["request"]
    desktop = request["desktop"]
    require(actual["appearance"] == request["appearance"], "Requested and actual appearance differ.")
    rectangles = {}
    for name in ("monitor", "work_area"):
        rectangles[name] = validate_rectangle(actual[name], f"actual.{name}")
    monitor = rectangles["monitor"]
    work = rectangles["work_area"]
    require(monitor["width"] == desktop["width"] and monitor["height"] == desktop["height"],
            "Requested and actual monitor dimensions differ.")
    require(monitor["left"] <= work["left"] < work["right"] <= monitor["right"] and
            monitor["top"] <= work["top"] < work["bottom"] <= monitor["bottom"],
            "Actual work area lies outside the monitor.")
    target = validate_target(actual["target"], "actual.target")
    require(typed_equal(target, postlaunch["target"]),
            "Normalized target differs from the independent postlaunch target observation.")
    window = target["window_rect"]
    require(work["left"] <= window["left"] < window["right"] <= work["right"] and
            work["top"] <= window["top"] < window["bottom"] <= work["bottom"],
            "Observed launched application window lies outside the work area.")
    checked_int(actual["hwnd_dpi"], 96, 480, "actual.hwnd_dpi")
    require(actual["hwnd_dpi"] == desktop["dpi"], "Requested and actual HWND DPI differ.")
    checked_int(actual["text_scale_percent"], 100, 225, "actual.text_scale_percent")
    require(actual["text_scale_percent"] == request["text_scale_percent"],
            "Requested and actual text scale differ.")
    require(type(result["exit_code"]) is int and result["exit_code"] == 0,
            "Observer exit_code must be integer zero.")
    validate_semantics(result, request["mode"])
    raw = validate_raw_result(run_root, manifest, result, collection_files)
    if manifest.get("acceptance_profile_id") == V2_PROFILE_ID:
        validate_fixed_v2_transport(run_root, collection_files, manifest, result, raw)
    else:
        validate_transport_exit(run_root, collection_files, result["exit_code"])
    return result, data, raw


def validate_observed_text_targets(run_root: Path, collection_files: dict[str, dict], result: dict) -> dict[str, dict]:
    value, raw = read_json(run_root / "output", Path("acceptance-observations.json"), "raw acceptance observations")
    receipt = collection_files["acceptance-observations.json"]
    require(receipt["bytes"] == len(raw) and receipt["sha256"] == sha256_bytes(raw),
            "Raw acceptance observations differ from the collection receipt.")
    require(isinstance(value, dict), "Raw acceptance observations must be an object.")
    rows = value.get("text_raster_targets")
    require(isinstance(rows, list) and len(rows) == 2,
            "Raw acceptance observations require exactly two text raster targets.")
    targets: dict[str, dict] = {}
    for index, row_value in enumerate(rows):
        row = exact_keys(row_value, {"id", "image", "text_sha256", "control", "window", "screenshot_origin", "control_rect"},
                         f"text raster target {index}")
        sample_id = row["id"]
        require(sample_id in {"prefix-input", "full-details"} and sample_id not in targets,
                "Text raster target id is missing or duplicated.")
        image = safe_relative(row["image"], "text raster target image").as_posix()
        require(image in collection_files and image.endswith(".png"),
                "Text raster target image is not a receipt-covered PNG.")
        expected_controls = {
            "prefix-input": {"control_id": 1002, "text": "새 이름"},
            "full-details": {"control_id": 1001, "text": "전체 이름과 경로"},
        }
        control = exact_keys(row["control"], {"observation", "hwnd", "process_id", "control_id", "class_name", "text"},
                             "text raster target control")
        expected_control = expected_controls[sample_id]
        require(control["observation"] == "native-static-v1" and
                int_equals(control["control_id"], expected_control["control_id"]) and
                control["class_name"] == "Static" and control["text"] == expected_control["text"] and
                type(control["hwnd"]) is int and control["hwnd"] > 0 and
                int_equals(control["process_id"], result["actual"]["target"]["process_id"]),
                "Text raster target control identity is not the fixed native app-owned label.")
        expected_text_hash = sha256_bytes(control["text"].encode("utf-8"))
        require(row["text_sha256"] == expected_text_hash,
                "Text raster target digest does not match its exact observed control text.")
        origin = exact_keys(row["screenshot_origin"], {"x", "y"}, "text raster target screenshot_origin")
        checked_int(origin["x"], -32768, 32767, "text raster target screenshot_origin.x")
        checked_int(origin["y"], -32768, 32767, "text raster target screenshot_origin.y")
        rectangle = validate_rectangle(row["control_rect"], "text raster target control_rect")
        window = exact_keys(row["window"], {"hwnd", "process_id", "rect"}, "text raster target window")
        checked_int(window["hwnd"], 1, (1 << 63) - 1, "text raster target window.hwnd")
        checked_int(window["process_id"], 1, (1 << 31) - 1, "text raster target window.process_id")
        window_rect = validate_rectangle(window["rect"], "text raster target window.rect")
        require(window["process_id"] == result["actual"]["target"]["process_id"] and
                origin == {"x": window_rect["left"], "y": window_rect["top"]},
                "Text raster target window/origin is not bound to the launched application process.")
        require(window_rect["left"] <= rectangle["left"] < rectangle["right"] <= window_rect["right"] and
                window_rect["top"] <= rectangle["top"] < rectangle["bottom"] <= window_rect["bottom"],
                "Text raster target control lies outside its observed window.")
        targets[sample_id] = row
    return targets


def validate_text_scale_restoration(run_root: Path, input_hash: str, raw: dict,
                                    collection_files: dict[str, dict]) -> None:
    require("text-scale-restoration.json" in collection_files,
            "Text150 requires a collection-covered restoration record.")
    value, _ = read_json(run_root / "output", Path("text-scale-restoration.json"), "text scale restoration")
    record = exact_keys(
        value,
        {"schema_version", "run_id", "input_manifest_sha256", "status", "original", "restored", "snapshot", "activation_attempt"},
        "text scale restoration",
    )
    require(int_equals(record["schema_version"], 1) and record["run_id"] == run_root.name and
            record["input_manifest_sha256"] == input_hash and record["status"] == "verified",
            "Text scale restoration identity or status is invalid.")
    for name in ("original", "restored"):
        state = exact_keys(record[name], {"registry_value_present", "percent"}, f"text scale restoration {name}")
        require(type(state["registry_value_present"]) is bool,
                f"text scale restoration {name}.registry_value_present must be boolean.")
        if state["registry_value_present"]:
            checked_int(state["percent"], 100, 225, f"text scale restoration {name}.percent")
        else:
            require(state["percent"] is None,
                    f"text scale restoration absent {name} percent must be null.")
    require(record["restored"] == record["original"],
            "Text scale restored registry state differs from the recorded original.")
    raw_scale = nested(raw, "text_scale")
    require(isinstance(raw_scale, dict) and typed_equal(raw_scale.get("original"), record["original"]) and
            raw_scale.get("restoration") == "verified",
            "Raw text-scale record differs from the restoration record.")
    for name in ("snapshot", "activation_attempt"):
        row = exact_keys(record[name], {"file", "sha256"}, f"text scale restoration {name}")
        relative = safe_relative(row["file"], f"text scale restoration {name}.file").as_posix()
        checked_digest(row["sha256"], f"text scale restoration {name}.sha256")
        require(relative in collection_files and collection_files[relative]["sha256"] == row["sha256"],
                f"Text scale restoration {name} is not bound to collected bytes.")
        require(raw_scale.get(name) == row,
                f"Raw text-scale {name} differs from the restoration record.")


def validate_text_metrics(run_root: Path, input_hash: str, collection_files: dict[str, dict], result: dict) -> dict[str, dict]:
    require("text-raster-metrics.json" in collection_files,
            "Standard and text-scale runs require byte-backed text raster metrics.")
    value, _ = read_json(run_root / "output", Path("text-raster-metrics.json"), "text raster metrics")
    document = exact_keys(value, {"schema_version", "run_id", "input_manifest_sha256", "samples"}, "text raster metrics")
    require(int_equals(document["schema_version"], 1) and document["run_id"] == run_root.name,
            "text raster metric identity is invalid.")
    require(document["input_manifest_sha256"] == input_hash,
            "text raster metrics do not pin the input manifest bytes.")
    targets = validate_observed_text_targets(run_root, collection_files, result)
    samples = document["samples"]
    require(isinstance(samples, list) and len(samples) == 2, "Exactly two text raster samples are required.")
    decode_budget = DecodedPixelBudget()
    result: dict[str, dict] = {}
    for index, value in enumerate(samples):
        sample = exact_keys(
            value,
            {"id", "text_sha256", "image", "observed_target", "crop", "raster_sha256", "ink_threshold_max_rgb", "ink_bounds", "ink_pixel_count"},
            f"text sample {index}",
        )
        require(sample["id"] in {"prefix-input", "full-details"} and sample["id"] not in result,
                "Text sample id is missing or duplicated.")
        checked_digest(sample["text_sha256"], "text sample text_sha256")
        target = targets[sample["id"]]
        require(sample["observed_target"] == target and sample["text_sha256"] == target["text_sha256"],
                "Text sample does not bind the raw observed control target and text.")
        image_relative = safe_relative(sample["image"], "text sample image")
        image_name = image_relative.as_posix()
        require(image_name == target["image"], "Text sample image differs from its raw observed target.")
        require(image_name in collection_files and image_name.endswith(".png"),
                "Text sample image is not a receipt-covered PNG.")
        image_data = read_bytes(run_root / "output", image_relative, MAX_ARTIFACT_BYTES, "text sample PNG")
        target_window = target["window"]["rect"]
        width, height, rgba = decode_png(
            image_data,
            image_name,
            expected_dimensions=(target_window["width"], target_window["height"]),
            budget=decode_budget,
        )
        crop = exact_keys(sample["crop"], {"x", "y", "width", "height"}, "text sample crop")
        x = checked_int(crop["x"], 0, width - 1, "text sample crop.x")
        y = checked_int(crop["y"], 0, height - 1, "text sample crop.y")
        crop_width = checked_int(crop["width"], 1, width, "text sample crop.width")
        crop_height = checked_int(crop["height"], 1, height, "text sample crop.height")
        rectangle = target["control_rect"]
        origin = target["screenshot_origin"]
        crop_left = origin["x"] + x
        crop_top = origin["y"] + y
        require(rectangle["left"] <= crop_left and rectangle["top"] <= crop_top and
                crop_left + crop_width <= rectangle["right"] and
                crop_top + crop_height <= rectangle["bottom"],
                "Text sample crop lies outside the observed native text control.")
        require(x + crop_width <= width and y + crop_height <= height, "Text sample crop exceeds the PNG.")
        threshold = checked_int(sample["ink_threshold_max_rgb"], 0, 254, "text sample ink_threshold_max_rgb")
        require(threshold == 120, "Text sample ink threshold must use the fixed value 120.")
        cropped_rgb = bytearray()
        ink_count = 0
        min_x = min_y = None
        max_x = max_y = None
        for row in range(crop_height):
            start = ((y + row) * width + x) * 4
            scan = rgba[start:start + crop_width * 4]
            for column in range(crop_width):
                pixel = scan[column * 4:(column + 1) * 4]
                cropped_rgb.extend(pixel[:3])
                if max(pixel[:3]) < threshold:
                    ink_count += 1
                    min_x = column if min_x is None else min(min_x, column)
                    max_x = column if max_x is None else max(max_x, column)
                    min_y = row if min_y is None else min(min_y, row)
                    max_y = row if max_y is None else max(max_y, row)
        checked_digest(sample["raster_sha256"], "text sample raster_sha256")
        require(sample["raster_sha256"] == sha256_bytes(bytes(cropped_rgb)),
                "Text sample raster digest differs from decoded PNG bytes.")
        require(ink_count > 0, "Text sample contains no threshold-qualified ink.")
        expected_bounds = {
            "x": min_x, "y": min_y,
            "width": max_x - min_x + 1,
            "height": max_y - min_y + 1,
        }
        ink_left = crop_left + expected_bounds["x"]
        ink_top = crop_top + expected_bounds["y"]
        require(rectangle["left"] <= ink_left and rectangle["top"] <= ink_top and
                ink_left + expected_bounds["width"] <= rectangle["right"] and
                ink_top + expected_bounds["height"] <= rectangle["bottom"],
                "Text sample ink lies outside the observed app-owned text control.")
        bounds = exact_keys(sample["ink_bounds"], {"x", "y", "width", "height"}, "text sample ink_bounds")
        for name, expected in expected_bounds.items():
            checked_int(bounds[name], 0 if name in {"x", "y"} else 1, max(width, height), f"ink_bounds.{name}")
            require(bounds[name] == expected, "Text sample ink bounds differ from decoded PNG bytes.")
        require(type(sample["ink_pixel_count"]) is int and sample["ink_pixel_count"] == ink_count,
                "Text sample ink pixel count differs from decoded PNG bytes.")
        result[sample["id"]] = sample
    require(set(result) == {"prefix-input", "full-details"}, "Required text samples are missing.")
    return result


def validate_direct_reference(root: Path, current: dict, expected_source_sha: str,
                              expected_profile_sha256: str | None = None) -> None:
    reference = current["manifest"]["full_context_reference"]
    target_id = reference["run_id"]
    require(SAFE_LEAF.fullmatch(target_id) is not None, "Reference target is unsafe.")
    target = validate_run(root, target_id, expected_source_sha, allow_reference=False,
                          expected_profile_sha256=expected_profile_sha256)
    require(target["manifest"]["request"]["mode"] == "full-context",
            "Referenced run is not a full-context run.")
    require(target["input_hash"] == reference["input_manifest_sha256"],
            "Referenced input manifest digest mismatch.")
    require(target["result_hash"] == reference["result_sha256"],
            "Referenced normalized result digest mismatch.")
    require(target["manifest"]["source_sha"] == current["manifest"]["source_sha"],
            "Referenced run uses another source SHA.")
    require(target["manifest"]["artifacts"]["application"]["sha256"] ==
            current["manifest"]["artifacts"]["application"]["sha256"],
            "Referenced run uses another executable.")
    require(target["manifest"].get("acceptance_profile_id", V1_PROFILE_ID) ==
            current["manifest"].get("acceptance_profile_id", V1_PROFILE_ID) and
            target["manifest"].get("acceptance_profile_sha256") ==
            current["manifest"].get("acceptance_profile_sha256"),
            "Referenced run uses another acceptance profile.")
    require(target["result"]["status"] == "review_required" and
            target["result"]["assertions"]["overall"] == "passed",
            "Referenced full-context run did not pass its machine assertions.")
    require(all(target["result"]["assertions"]["semantics"][name] is True
                for name in FULL_CONTEXT_SEMANTICS),
            "Referenced full-context semantic scope is incomplete.")


def validate_run(root: Path, run_id: str, expected_source_sha: str, *, allow_reference: bool = True,
                 expected_profile_sha256: str | None = None) -> dict:
    require(SAFE_LEAF.fullmatch(run_id) is not None, "Run id is unsafe.")
    run_root = root / run_id
    try:
        info = run_root.lstat()
    except FileNotFoundError as error:
        raise EvidenceError(f"Run directory is missing: {run_id}") from error
    require(stat.S_ISDIR(info.st_mode) and not run_root.is_symlink(), "Run directory must not be a symlink.")
    manifest, input_bytes = validate_input_manifest(run_root, expected_source_sha,
                                                    expected_profile_sha256=expected_profile_sha256)
    input_hash = sha256_bytes(input_bytes)
    cleanup, cleanup_bytes = validate_cleanup(run_root, input_hash)
    collection, collection_bytes, collection_files = validate_collection(run_root, input_hash)
    preflight, postlaunch = validate_platform_preflight(run_root, manifest, input_hash)
    result, result_bytes, raw = validate_run_result(
        run_root, manifest, input_hash, collection_bytes, cleanup_bytes, preflight, postlaunch, collection_files
    )
    mode = manifest["request"]["mode"]
    text_metrics = None
    if mode in {"standard", "text-scale"}:
        text_metrics = validate_text_metrics(run_root, input_hash, collection_files, result)
        if mode == "text-scale":
            validate_text_scale_restoration(run_root, input_hash, raw, collection_files)
    else:
        require("text-raster-metrics.json" not in collection_files,
                "Text raster metrics are allowed only for standard and text-scale runs.")
    validate_raw_environment(nested(raw, "assertions", "scenario"), manifest, result)
    raw_semantics = validate_raw_semantics(result, raw, mode, cleanup, text_metrics)
    current = {
        "manifest": manifest,
        "input_hash": input_hash,
        "cleanup": cleanup,
        "collection": collection,
        "result": result,
        "result_hash": sha256_bytes(result_bytes),
        "text_metrics": text_metrics,
        "raw_semantics": raw_semantics,
    }
    if mode == "tooltip":
        require(allow_reference, "A referenced full-context run cannot contain another reference.")
        validate_direct_reference(root, current, expected_source_sha, expected_profile_sha256)
    return current


def validate_text_pair(runs: list[dict]) -> None:
    by_mode = {run["manifest"]["request"]["mode"]: run for run in runs}
    baseline = by_mode["standard"]["text_metrics"]
    enlarged = by_mode["text-scale"]["text_metrics"]
    for sample_id in ("prefix-input", "full-details"):
        before = baseline[sample_id]
        after = enlarged[sample_id]
        require(before["text_sha256"] == after["text_sha256"],
                f"Text sample changed between text100 and text150: {sample_id}")
        before_height = checked_number(before["ink_bounds"]["height"], 1, 10000, "baseline ink height")
        after_height = checked_number(after["ink_bounds"]["height"], 1, 10000, "enlarged ink height")
        before_width = checked_number(before["ink_bounds"]["width"], 1, 10000, "baseline ink width")
        after_width = checked_number(after["ink_bounds"]["width"], 1, 10000, "enlarged ink width")
        require(after_height >= before_height * 1.25 and after_width >= before_width * 1.25,
                f"Text150 did not visibly enlarge both dimensions of the same rasterized glyphs: {sample_id}")


def pair_region_luma(rgba: bytes, image_width: int, image_height: int,
                     rect: dict, point: str) -> float:
    left, top = int(rect["left"]), int(rect["top"])
    right, bottom = int(rect["right"]), int(rect["bottom"])
    require(0 <= left < right <= image_width and 0 <= top < bottom <= image_height,
            f"Appearance {point} region lies outside its original PNG.")
    x = min(right - 3, max(left + 2, (left + right) // 2))
    y = min(bottom - 3, max(top + 2, (top + bottom) // 2))
    samples = []
    for row in range(y - 2, y + 3):
        for column in range(x - 2, x + 3):
            offset = (row * image_width + column) * 4
            pixel = rgba[offset:offset + 4]
            require(pixel[3] == 255, "Appearance raster region contains transparent pixels.")
            samples.append((pixel[0] * 2126 + pixel[1] * 7152 + pixel[2] * 722) / 10000)
    return sum(samples) / len(samples)


def pair_count_near_color(rgba: bytes, image_width: int, image_height: int,
                          rect: dict, rgb: tuple[int, int, int], tolerance: int = 12) -> int:
    left, top = max(0, int(rect["left"])), max(0, int(rect["top"]))
    right, bottom = min(image_width, int(rect["right"])), min(image_height, int(rect["bottom"]))
    require(right - left >= 8 and bottom - top >= 8,
            "Appearance semantic raster region is clipped or missing.")
    count = 0
    for row in range(top + 2, bottom - 2):
        for column in range(left + 2, right - 2):
            offset = (row * image_width + column) * 4
            pixel = rgba[offset:offset + 4]
            if pixel[3] == 255 and all(abs(pixel[i] - rgb[i]) <= tolerance for i in range(3)):
                count += 1
    return count


def pair_ink_footprint(rgba: bytes, image_width: int, image_height: int,
                       rect: dict, rgb: tuple[int, int, int], label: str) -> dict[str, int]:
    """Bound the painted text within an observed native header or cell."""
    left, top = max(0, round(rect["left"])), max(0, round(rect["top"]))
    right, bottom = min(image_width, round(rect["right"])), min(image_height, round(rect["bottom"]))
    require(right - left >= 8 and bottom - top >= 8,
            f"Appearance default {label} text region is clipped or missing.")
    xs, ys = [], []
    for y in range(top + 2, bottom - 2):
        for x in range(left + 2, right - 2):
            pixel = rgba[(y * image_width + x) * 4:(y * image_width + x) * 4 + 4]
            if pixel[3] == 255 and all(abs(pixel[channel] - rgb[channel]) <= 25 for channel in range(3)):
                xs.append(x)
                ys.append(y)
    require(len(xs) >= 8, f"Appearance default {label} original text ink is missing.")
    return {"pixels": len(xs), "left": min(xs), "right": max(xs),
            "top": min(ys), "bottom": max(ys)}


def require_matching_ink_span(before: dict[str, int], after: dict[str, int],
                              dpi: int, label: str) -> None:
    """Compare the same glyph span while allowing theme antialiasing and ellipsis."""
    x_tolerance = max(5, (dpi * 5 + 48) // 96)
    y_tolerance = max(3, (dpi * 3 + 48) // 96)
    before_width = before["right"] - before["left"] + 1
    before_height = before["bottom"] - before["top"] + 1
    after_width = after["right"] - after["left"] + 1
    after_height = after["bottom"] - after["top"] + 1
    minimum_width_dip = 32 if label == "header" else 40
    require(before_width >= (dpi * minimum_width_dip + 48) // 96 and before_height >= 7 and
            after_width >= before_width * 0.70 and after_height >= before_height * 0.65 and
            after["pixels"] >= before["pixels"] * 0.40 and
            abs(after["left"] - before["left"]) <= x_tolerance and
            abs(after["right"] - before["right"]) <= x_tolerance and
            abs(after["top"] - before["top"]) <= y_tolerance and
            abs(after["bottom"] - before["bottom"]) <= y_tolerance,
            f"Appearance default {label} text ink was clipped or changed with theme.")


def pair_pixel_delta(left: bytes, right: bytes, width: int, height: int, rect: dict) -> int:
    x0, y0 = max(0, int(rect["left"])), max(0, int(rect["top"]))
    x1, y1 = min(width, int(rect["right"])), min(height, int(rect["bottom"]))
    require(x1 - x0 >= 8 and y1 - y0 >= 8, "Appearance interaction raster region is missing.")
    return sum(1 for y in range(y0, y1) for x in range(x0, x1)
               if max(abs(left[(y * width + x) * 4 + channel] -
                          right[(y * width + x) * 4 + channel]) for channel in range(3)) >= 10)


def pair_flat_region(rgba: bytes, width: int, height: int, rect: dict,
                     colors: tuple[tuple[int, int, int], ...], label: str) -> int:
    x0, y0, x1, y1 = (int(rect[key]) for key in ("left", "top", "right", "bottom"))
    require(0 <= x0 < x1 <= width and 0 <= y0 < y1 <= height,
            f"Appearance {label} flat region lies outside its original PNG.")
    counts = [0] * len(colors)
    for y in range(y0, y1):
        for x in range(x0, x1):
            offset = (y * width + x) * 4
            pixel = rgba[offset:offset + 4]
            require(pixel[3] == 255, f"Appearance {label} contains transparent pixels.")
            for index, color in enumerate(colors):
                if all(abs(pixel[channel] - color[channel]) <= 2 for channel in range(3)):
                    counts[index] += 1
    matched = max(counts)
    require(matched * 100 >= (x1 - x0) * (y1 - y0) * 95,
            f"Appearance {label} palette raster violation.")
    return matched


def pair_button_outline(rgba: bytes, width: int, height: int, rect: dict, outline: tuple,
                        fill: tuple, *, shares_top: bool, default: bool = False) -> None:
    x0, y0, x1, y1 = (int(rect[key]) for key in ("left", "top", "right", "bottom"))
    for inset in range(2 if default else 1):
        edges = [(x0 + inset, y0 + inset, x0 + inset + 1, y1 - inset),
                 (x1 - inset - 1, y0 + inset, x1 - inset, y1 - inset),
                 (x0 + inset, y1 - inset - 1, x1 - inset, y1 - inset)]
        if not shares_top:
            edges.append((x0 + inset, y0 + inset, x1 - inset, y0 + inset + 1))
        for left, top, right, bottom in edges:
            pair_flat_region(rgba, width, height, dict(left=left, top=top, right=right, bottom=bottom),
                             (outline,), "button physical outline")
    inset = 2 if default else 1
    # A second outline line is allowed only for the native default cue.
    for left, top, right, bottom in ((x0 + inset + 1, y0 + inset, x1 - inset - 1, y0 + inset + 1),
                                     (x0 + inset + 1, y1 - inset - 1, x1 - inset - 1, y1 - inset),
                                     (x0 + inset, y0 + inset + 1, x0 + inset + 1, y1 - inset - 1),
                                     (x1 - inset - 1, y0 + inset + 1, x1 - inset, y1 - inset - 1)):
        pair_flat_region(rgba, width, height, dict(left=left, top=top, right=right, bottom=bottom),
                         (fill,), "button outline thickness")
    if shares_top:
        pair_flat_region(rgba, width, height, dict(left=x0 + 1, top=y0, right=x1 - 1, bottom=y0 + 1),
                         (fill,), "button shared top seam")


def pair_button_ink(rgba: bytes, width: int, height: int, rect: dict, rgb: tuple) -> set[tuple[int, int]]:
    x0, y0, x1, y1 = (int(rect[key]) for key in ("left", "top", "right", "bottom"))
    require(0 <= x0 < x1 <= width and 0 <= y0 < y1 <= height, "Appearance button ink rectangle is invalid.")
    ink = {(x, y) for y in range(y0 + 2, y1 - 2) for x in range(x0 + 2, x1 - 2)
           if all(abs(rgba[(y * width + x) * 4 + channel] - rgb[channel]) <= 2 for channel in range(3))}
    require(len(ink) >= 8, "Appearance button text has no readable palette-qualified ink.")
    require(all(x0 + 2 < x < x1 - 3 and y0 + 2 < y < y1 - 3 for x, y in ink),
            "Appearance button text touches a clipping edge.")
    return ink


def validate_pair_rendering_environment(value: object, actual: dict) -> dict:
    row = exact_keys(value, {"hwnd", "process_id", "hwnd_dpi", "awareness", "client", "client_query", "system_font_recipe"},
                     "appearance target rendering environment")
    require(int_equals(row["hwnd"], actual["target"]["hwnd"]) and
            int_equals(row["process_id"], actual["target"]["process_id"]) and
            int_equals(row["hwnd_dpi"], actual["hwnd_dpi"]),
            "Appearance rendering environment target identity differs.")
    awareness = exact_keys(row["awareness"], {"query", "context", "value", "per_monitor_v2"},
                           "appearance target DPI awareness")
    require(awareness["query"] == "GetWindowDpiAwarenessContext+GetAwarenessFromDpiAwarenessContext+AreDpiAwarenessContextsEqual" and
            type(awareness["context"]) is int and awareness["context"] != 0 and
            int_equals(awareness["value"], 2) and awareness["per_monitor_v2"] is True,
            "Appearance target DPI awareness is not observed Per-Monitor-V2.")
    client = validate_rectangle(row["client"], "appearance client bounds")
    window = actual["target"]["window_rect"]
    require(row["client_query"] == "GetClientRect+ClientToScreen" and
            window["left"] <= client["left"] < client["right"] <= window["right"] and
            window["top"] <= client["top"] < client["bottom"] <= window["bottom"],
            "Appearance observed client lies outside its bound window.")
    recipe = exact_keys(row["system_font_recipe"], {"query", "dpi", "fonts", "scope"},
                        "appearance system font recipe")
    require(recipe["query"] == "SystemParametersInfoForDpi(SPI_GETNONCLIENTMETRICS)" and
            int_equals(recipe["dpi"], actual["hwnd_dpi"]) and
            recipe["scope"] == "system LOGFONT recipe; not a dereferenced application HFONT",
            "Appearance system font recipe query or DPI differs.")
    fonts = exact_keys(recipe["fonts"], {"MessageFont", "StatusFont"}, "appearance system font roles")
    for role, font in fonts.items():
        font = exact_keys(font, {"family", "height", "width", "weight", "charset", "quality", "italic", "underline", "strikeout"},
                          f"appearance {role} descriptor")
        require(isinstance(font["family"], str) and 1 <= len(font["family"]) <= 31 and
                type(font["height"]) is int and 0 < abs(font["height"]) <= 512 and
                type(font["width"]) is int and abs(font["width"]) <= 512 and
                type(font["weight"]) is int and 0 <= font["weight"] <= 1000 and
                all(type(font[key]) is int and 0 <= font[key] <= 255
                    for key in ("charset", "quality", "italic", "underline", "strikeout")),
                "Appearance system font descriptor is invalid.")
    return row


def validate_pair_transition(scenario: dict, raw: dict, actual: dict) -> dict:
    """Check native viewport samples captured before scene composition can move it."""
    probe = exact_keys(scenario.get("transition_preservation"),
                       {"snapshot_order", "fixture", "observations", "check"},
                       "appearance transition preservation")
    require(probe["snapshot_order"] == list(PAIR_TRANSITION_PHASES),
            "Appearance transition snapshot order differs.")
    fixture = exact_keys(probe["fixture"],
                         {"source", "column_preference_sha256", "row_count"},
                         "appearance transition fixture")
    require(fixture["source"] == "isolated-persisted-user-settings" and
            fixture["column_preference_sha256"] == scenario["fixture"]["column_preferences"]["sha256"] and
            int_equals(fixture["row_count"], 60),
            "Appearance transition fixture differs from the persisted overflow fixture.")
    samples = probe["observations"]
    require(isinstance(samples, list) and len(samples) == 4 and
            [sample.get("phase") for sample in samples if isinstance(sample, dict)] == list(PAIR_TRANSITION_PHASES),
            "Appearance transition before/after observations are missing or reordered.")
    stable_fields = ("executable_sha256", "process_id", "main_handle", "list_handle", "client_bounds",
                     "list_client_bounds", "dpi", "text_scale_percent", "columns", "column_order",
                     "row_count", "current_names", "row_values", "column_preference_sha256",
                     "selection", "top_index")
    first = samples[0]
    require(first.get("executable_sha256") == raw["application"]["sha256"] and
            first.get("process_id") == actual["target"]["process_id"] == scenario["process_id"] and
            first.get("main_handle") == actual["target"]["hwnd"] and
            type(first.get("list_handle")) is int and first["list_handle"] > 0 and
            typed_equal(first.get("client_bounds"), scenario["environment"]["target_rendering"]["client"]) and
            first.get("dpi") == actual["hwnd_dpi"] and
            first.get("text_scale_percent") == actual["text_scale_percent"] and
            isinstance(first.get("columns"), list) and len(first["columns"]) == 8 and
            all(type(width) is int and width >= 0 for width in first["columns"]) and
            first.get("column_order") == list(range(8)) and
            first.get("column_preference_sha256") == fixture["column_preference_sha256"] and
            int_equals(first.get("column_count"), 8) and
            int_equals(first.get("row_count"), 60) and
            isinstance(first.get("list_client_bounds"), list) and len(first["list_client_bounds"]) == 4 and
            all(type(value) is int for value in first["list_client_bounds"]) and
            first["list_client_bounds"][2] > first["list_client_bounds"][0] and
            first["list_client_bounds"][3] > first["list_client_bounds"][1] and
            first["client_bounds"]["left"] <= first["list_client_bounds"][0] < first["list_client_bounds"][2] <= first["client_bounds"]["right"] and
            first["client_bounds"]["top"] <= first["list_client_bounds"][1] < first["list_client_bounds"][3] <= first["client_bounds"]["bottom"] and
            isinstance(first.get("current_names"), list) and len(first["current_names"]) == 60 and
            all(isinstance(name, str) and name for name in first["current_names"]) and
            isinstance(first.get("row_values"), list) and len(first["row_values"]) == 60 and
            all(isinstance(row, list) and len(row) == 8 and
                all(isinstance(value, str) for value in row) and
                row[0] == name for row, name in zip(first["row_values"], first["current_names"], strict=True)) and
            isinstance(first.get("selection"), dict) and
            type(first.get("top_index")) is int and 0 <= first["top_index"] < 60,
            "Appearance transition identity, columns, row values, or viewport anchor is missing.")
    for sample, expected_appearance in zip(samples, ("light", "dark", "dark", "light"), strict=True):
        common = {"phase", "appearance", "executable_sha256", "process_id", "main_handle", "list_handle",
                  "client_bounds", "list_client_bounds", "dpi", "text_scale_percent", "columns", "column_order",
                  "row_count", "column_count", "current_names", "row_values", "selection", "horizontal_scroll",
                  "column_preference_sha256",
                  "vertical_scroll", "top_index", "native_focus", "appearance_menu",
                  "observer_read_native_after", "observer_read_preserved"}
        exact_keys(sample, common | ({"settlement", "settled", "command_focus_transfer"}
                                     if sample["phase"].startswith("after_") else set()),
                   "appearance transition snapshot")
        require(sample.get("appearance") == expected_appearance and
                all(typed_equal(sample.get(key), first[key]) for key in stable_fields) and
                int_equals(sample.get("column_count"), 8) and
                isinstance(sample.get("native_focus"), list) and len(sample["native_focus"]) == 3 and
                all(type(value) is int for value in sample["native_focus"]),
                "Appearance transition process, viewport anchor, or scene state changed.")
        reread = exact_keys(sample.get("observer_read_native_after"),
                            {"horizontal_scroll", "vertical_scroll", "top_index"},
                            "appearance transition observer readback")
        require(sample.get("observer_read_preserved") is True and
                all(isinstance(reread[axis], list) and len(reread[axis]) == 5 and
                    all(type(value) is int for value in reread[axis]) and
                    reread[axis][:4] == sample[axis][:4]
                    for axis in ("horizontal_scroll", "vertical_scroll")) and
                int_equals(reread["top_index"], sample["top_index"]),
                "Appearance observer changed the native viewport while reading row values.")
        if sample["phase"].startswith("after_"):
            settlement = exact_keys(sample.get("settlement"),
                                    {"horizontal_scroll", "vertical_scroll", "top_index"},
                                    "appearance transition settlement")
            transfer = exact_keys(sample.get("command_focus_transfer"),
                                  {"before_control_id", "after_control_id"},
                                  "appearance theme command focus transfer")
            require(sample.get("settled") is True and
                    all(isinstance(settlement[axis], list) and len(settlement[axis]) == 5 and
                        all(type(value) is int for value in settlement[axis]) and
                        settlement[axis][:4] == sample[axis][:4]
                        for axis in ("horizontal_scroll", "vertical_scroll")) and
                    int_equals(settlement["top_index"], sample["top_index"]) and
                    all(type(value) is int and value >= 0 for value in transfer.values()),
                    "Appearance transition settlement or intentional focus transfer is unbound.")
        menu = sample.get("appearance_menu")
        require(isinstance(menu, dict) and menu.get("hwnd") == first["main_handle"] and
                menu.get("pid") == first["process_id"] and
                menu.get("menu_checked") == [
                    {"command_id": 0x9010, "checked": False},
                    {"command_id": 0x9011, "checked": expected_appearance == "light"},
                    {"command_id": 0x9012, "checked": expected_appearance == "dark"},
                ], "Appearance transition theme command state differs.")
        for axis in ("horizontal_scroll", "vertical_scroll"):
            scroll = sample.get(axis)
            require(isinstance(scroll, list) and len(scroll) == 5 and
                    all(type(value) is int for value in scroll) and
                    scroll[1] >= scroll[0] and scroll[2] > 0 and
                    scroll[1] - scroll[0] - scroll[2] + 1 > 0 and
                    scroll[0] < scroll[3] <= scroll[1] - scroll[2] + 1,
                    f"Appearance transition {axis} must contain a valid non-minimum committed position.")
    for before, after in ((samples[0], samples[1]), (samples[2], samples[3])):
        for axis in ("horizontal_scroll", "vertical_scroll"):
            require(before[axis][:4] == after[axis][:4],
                    f"Appearance transition changed committed {axis} before normalization.")
    require(samples[1]["horizontal_scroll"][:4] == samples[2]["horizontal_scroll"][:4] and
            samples[1]["vertical_scroll"][:4] == samples[2]["vertical_scroll"][:4],
            "Appearance transition changed viewport between the two theme commands.")
    check = exact_keys(probe["check"], {"status", "reason"}, "appearance transition observer check")
    require(check["status"] == "passed" and check["reason"] is None,
            "Appearance transition observer check failed.")
    return {"status": "passed", "horizontal_position": first["horizontal_scroll"][3],
            "vertical_position": first["vertical_scroll"][3], "top_index": first["top_index"]}


def default_primary_widths(client_width: int, status_width: int, dpi: int) -> list[int]:
    """Mirror the default, unresized layout arithmetic in darknamer-app/lib.rs."""
    scale = lambda dip: (dip * dpi + 48) // 96
    budget = max(0, client_width - status_width - max(1, scale(1)))
    minimum = [scale(120), scale(120), scale(80)]
    if budget < sum(minimum):
        # The allocator keeps these minima when the client is narrower; only
        # adaptive_primary_column_widths would squeeze them below the minimum.
        return minimum
    remaining = budget - sum(minimum)
    share, extra = divmod(remaining, 5)
    widths = [minimum[0] + share * 2, minimum[1] + share * 2, minimum[2] + share]
    for index in (0, 1, 2, 0, 1)[:extra]:
        widths[index] += 1
    return widths


def validate_pair_default_columns(run_root: Path, raw: dict, collection_files: dict[str, dict],
                                  actual: dict) -> dict:
    """Validate the isolated, unseeded one-row session separately from custom widths."""
    scenario = nested(raw, "assertions", "scenario")
    default = exact_keys(scenario.get("default_columns"),
                         {"fixture", "process_id", "main_handle", "executable_sha256", "steps", "normal_exit_code", "check"},
                         "appearance clean default columns")
    fixture = exact_keys(default["fixture"],
                         {"source", "settings_absent_before_launch", "settings_path_kind", "row_name",
                          "disk_unchanged", "journal_residue_count", "startup_columns"},
                         "appearance clean default fixture")
    row_name = fixture["row_name"]
    require(fixture["source"] == "clean-start-default" and
            fixture["settings_absent_before_launch"] is True and
            fixture["settings_path_kind"] == "isolated-localappdata" and
            isinstance(row_name, str) and 4 <= len(row_name) <= 255 and
            any("\uac00" <= char <= "\ud7a3" for char in row_name) and
            any("\u3040" <= char <= "\u9fff" for char in row_name) and
            fixture["disk_unchanged"] is True and int_equals(fixture["journal_residue_count"], 0) and
            isinstance(fixture["startup_columns"], list) and len(fixture["startup_columns"]) == 8 and
            all(type(width) is int and width >= 0 for width in fixture["startup_columns"]) and
            type(default["process_id"]) is int and default["process_id"] > 0 and
            default["process_id"] != scenario["process_id"] and
            type(default["main_handle"]) is int and default["main_handle"] > 0 and
            default["main_handle"] != actual["target"]["hwnd"] and
            default["executable_sha256"] == raw["application"]["sha256"] and
            int_equals(default["normal_exit_code"], 0),
            "Appearance default session was preseeded, reused, or unbound from the executable.")
    steps = default["steps"]
    require(isinstance(steps, list) and len(steps) == 3 and
            [step.get("phase") for step in steps if isinstance(step, dict)] == list(PAIR_PHASES),
            "Appearance default column Light-Dark-Light phases are missing or reordered.")
    stable = None
    endpoint = {}
    ink_samples = {}
    results = []
    for step in steps:
        phase = step["phase"]
        appearance = "dark" if phase == "dark" else "light"
        require(step.get("appearance") == appearance,
                "Appearance default column theme phase differs.")
        state = step.get("state")
        exact_keys(state, {"column_origin", "columns", "runtime_columns", "column_visibility", "column_order",
                           "list_client_bounds", "list_client_width", "row_count", "current_names", "proposed_name",
                           "current_name_cell", "proposed_name_cell", "apply_enabled", "status", "selection",
                           "horizontal_scroll", "vertical_scroll", "target_rendering", "appearance_menu", "list",
                           "native_list", "native_header", "window", "overlay"},
                   "appearance clean default phase state")
        require(isinstance(state, dict) and state.get("column_origin") == "clean-start-default" and
                int_equals(state.get("row_count"), 1) and state.get("current_names") == [row_name] and
                state.get("proposed_name") == row_name and state.get("apply_enabled") is False and
                state.get("column_visibility") == [True, True, True, False, False, False, False, True] and
                state.get("column_order") == list(range(8)),
                "Appearance default row, Apply, visibility, or native order differs.")
        columns = state.get("columns")
        runtime = exact_keys(state.get("runtime_columns"),
                             {"status_width_px", "optional_widths"}, "appearance runtime columns")
        status_width = runtime["status_width_px"]
        require(isinstance(columns, list) and len(columns) == 3 and
                all(type(width) is int and width > 0 for width in columns) and
                type(status_width) is int and status_width >= (112 * actual["hwnd_dpi"] + 48) // 96 and
                runtime["optional_widths"] == [0, 0, 0, 0] and
                type(state.get("list_client_width")) is int and state["list_client_width"] > 0 and
                columns == default_primary_widths(state["list_client_width"], status_width, actual["hwnd_dpi"]),
                "Appearance automatic default allocation differs from the native layout contract.")
        client_bounds = state.get("list_client_bounds")
        require(isinstance(client_bounds, list) and len(client_bounds) == 4 and
                all(type(value) is int for value in client_bounds) and
                client_bounds[2] - client_bounds[0] == state["list_client_width"] and
                client_bounds[3] > client_bounds[1] and
                fixture["startup_columns"] == columns + runtime["optional_widths"] + [status_width],
                "Appearance default ListView client or clean startup columns differ.")
        for axis in ("horizontal_scroll", "vertical_scroll"):
            scroll = state.get(axis)
            require(scroll is None or isinstance(scroll, list) and len(scroll) == 5 and
                    all(type(value) is int for value in scroll),
                    f"Appearance default {axis} observation is invalid.")
        window = state.get("window")
        require(isinstance(window, dict) and window.get("hwnd") == default["main_handle"] and
                window.get("process_id") == default["process_id"] and
                window.get("hwnd_dpi") == actual["hwnd_dpi"],
                "Appearance default window identity or display DPI differs.")
        rect = validate_rectangle(window.get("rect"), "appearance default window")
        work = actual["work_area"]
        require(work["left"] <= rect["left"] < rect["right"] <= work["right"] and
                work["top"] <= rect["top"] < rect["bottom"] <= work["bottom"],
                "Appearance default window left the bound display work area.")
        default_actual = {**actual, "target": {"hwnd": default["main_handle"],
                                                "process_id": default["process_id"], "window_rect": rect}}
        rendering = validate_pair_rendering_environment(state.get("target_rendering"), default_actual)
        native_list = state.get("native_list")
        native_header = state.get("native_header")
        require(isinstance(native_list, dict) and isinstance(native_header, dict) and
                native_list.get("process_id") == default["process_id"] and
                native_header.get("process_id") == default["process_id"] and
                native_list.get("hwnd") == nested(state, "list", "native_handle") and
                type(native_list.get("hwnd")) is int and native_list["hwnd"] > 0 and
                type(native_header.get("hwnd")) is int and native_header["hwnd"] > 0 and
                native_list.get("hwnd_dpi") == native_header.get("hwnd_dpi") == actual["hwnd_dpi"],
                "Appearance default native list or header identity differs.")
        list_rect = validate_rectangle(native_list.get("rect"), "appearance default list")
        header_rect = validate_rectangle(native_header.get("rect"), "appearance default header")
        require(rect["left"] <= list_rect["left"] < list_rect["right"] <= rect["right"] and
                rect["top"] <= list_rect["top"] < list_rect["bottom"] <= rect["bottom"] and
                list_rect["top"] <= header_rect["top"] < header_rect["bottom"] < list_rect["bottom"],
                "Appearance default list or header geometry is invalid.")
        require(list_rect["left"] <= client_bounds[0] < client_bounds[2] <= list_rect["right"] and
                list_rect["top"] <= client_bounds[1] < client_bounds[3] <= list_rect["bottom"],
                "Appearance default ListView client is outside its native window.")
        selection = state.get("selection")
        require(isinstance(selection, dict) and selection.get("count") in (0, 1) and
                selection.get("name") in (None, row_name) and
                (selection["name"] is None) == (selection["count"] == 0),
                "Appearance default row selection differs.")
        overlay = exact_keys(state.get("overlay"),
                             {"visible_tooltip_count", "neutral_cursor", "dismissed_tooltip_count"},
                             "appearance default overlay")
        require(int_equals(overlay["visible_tooltip_count"], 0) and
                overlay["neutral_cursor"] is True and
                type(overlay["dismissed_tooltip_count"]) is int and
                0 <= overlay["dismissed_tooltip_count"] <= 3 and
                isinstance(state.get("status"), str),
                "Appearance default capture has an unsettled overlay or missing status.")
        menu = state.get("appearance_menu")
        require(isinstance(menu, dict) and menu.get("hwnd") == default["main_handle"] and
                menu.get("pid") == default["process_id"] and
                menu.get("menu_checked") == [
                    {"command_id": 0x9010, "checked": False},
                    {"command_id": 0x9011, "checked": appearance == "light"},
                    {"command_id": 0x9012, "checked": appearance == "dark"},
                ], "Appearance default theme command state differs.")
        invariant = {key: state.get(key) for key in (
            "column_origin", "columns", "runtime_columns", "column_visibility", "column_order",
            "list_client_width", "list_client_bounds", "row_count", "current_names", "proposed_name", "apply_enabled",
            "horizontal_scroll", "vertical_scroll", "native_header", "native_list", "window", "list",
            "selection", "current_name_cell", "proposed_name_cell", "target_rendering", "status")}
        if stable is None:
            stable = invariant
        else:
            require(typed_equal(invariant, stable),
                    "Appearance default columns, viewport, row values, or bounds changed with theme.")
        capture = step.get("capture")
        name = f"appearance-default-columns-{phase}.png"
        receipts = {receipt.get("file"): receipt for receipt in raw["screenshots"]}
        require(isinstance(capture, dict) and capture.get("file") == name and
                capture.get("sha256") == receipts[name].get("sha256") == collection_files[name]["sha256"] and
                receipts[name].get("appearance") == appearance and
                receipts[name].get("surface") == "main-workbench",
                "Appearance default original capture binding differs.")
        width, height, rgba = decode_png(read_bytes(run_root / "output", Path(name), MAX_ARTIFACT_BYTES,
                                                    "appearance default PNG"), name)
        require((width, height) == (capture.get("width"), capture.get("height")) ==
                (rect["width"], rect["height"]),
                "Appearance default original capture dimensions differ.")
        ink = (27, 29, 32) if appearance == "light" else (242, 244, 247)
        phase_ink = {}
        phase_ink["header"] = pair_ink_footprint(rgba, width, height,
            {"left": header_rect["left"] - rect["left"] + 4,
             "right": min(header_rect["right"], header_rect["left"] + columns[0]) - rect["left"] - 4,
             "top": header_rect["top"] - rect["top"],
             "bottom": header_rect["bottom"] - rect["top"]}, ink, "header label")
        for field, column in (("current_name_cell", 0), ("proposed_name_cell", 1)):
            cell = state.get(field)
            bounds = cell.get("bounds") if isinstance(cell, dict) else None
            require(isinstance(cell, dict) and cell.get("name") == row_name and
                    cell.get("offscreen") is False and isinstance(bounds, dict) and
                    all(type(bounds.get(key)) in {int, float} for key in ("x", "y", "width", "height")) and
                    round(bounds["width"]) == columns[column] and bounds["height"] >= 12 and
                    list_rect["top"] < bounds["y"] < bounds["y"] + bounds["height"] <= list_rect["bottom"],
                    f"Appearance default {field} identity or bounded cell geometry differs.")
            if column == 1:
                current_bounds = state["current_name_cell"]["bounds"]
                require(round(bounds["x"] - current_bounds["x"]) == columns[0] and
                        bounds["y"] == current_bounds["y"],
                        "Appearance default current and proposed cells left their native columns.")
            visible = {"left": max(list_rect["left"], round(bounds["x"])) - rect["left"],
                       "right": min(list_rect["right"], round(bounds["x"] + bounds["width"])) - rect["left"],
                       "top": round(bounds["y"]) - rect["top"],
                       "bottom": round(bounds["y"] + bounds["height"]) - rect["top"]}
            if field == "current_name_cell" and phase != "light-before":
                # The native first column also paints the file icon. Its dark
                # foreground can match the text role even when the glyphs are
                # identical. Compare the text within the observed Light glyph
                # span, keeping the same DPI-scaled edge tolerance and native
                # cell bound; an icon cannot rescue erased text in that span.
                baseline = ink_samples["light-before"][field]
                margin = max(5, (actual["hwnd_dpi"] * 5 + 48) // 96) + 2
                visible["left"] = max(visible["left"], baseline["left"] - margin)
                visible["right"] = min(visible["right"], baseline["right"] + margin + 1)
            phase_ink[field] = pair_ink_footprint(rgba, width, height, visible, ink, field)
        divider = (223, 227, 233) if appearance == "light" else (49, 54, 61)
        pair_flat_region(rgba, width, height,
                         {"left": list_rect["left"] - rect["left"] + 8,
                          "right": list_rect["left"] - rect["left"] + 40,
                          "top": header_rect["bottom"] - rect["top"] - 1,
                          "bottom": header_rect["bottom"] - rect["top"]},
                         (divider,), "default header/body divider")
        if phase != "dark":
            endpoint[phase] = (width, height, rgba, rect, rendering)
        ink_samples[phase] = phase_ink
        results.append({"phase": phase, "primary_widths": columns,
                        "status_width": status_width, "list_client_width": state["list_client_width"]})
    for label in ("header", "current_name_cell", "proposed_name_cell"):
        for phase in ("dark", "light-after"):
            require_matching_ink_span(ink_samples["light-before"][label], ink_samples[phase][label],
                                      actual["hwnd_dpi"], label)
    before, after = endpoint["light-before"], endpoint["light-after"]
    require(typed_equal(before[3:], after[3:]) and
            pair_pixel_delta(before[2], after[2], before[0], before[1],
                             {"left": 0, "top": 0, "right": before[0], "bottom": before[1]}) == 0,
            "Appearance clean-default Light endpoints differ in geometry or original raster.")
    check = exact_keys(default["check"], {"status", "reason"}, "appearance default observer check")
    require(check["status"] == "passed" and check["reason"] is None,
            "Appearance default observer check failed.")
    return {"status": "passed", "settings_absent_before_launch": True, "phases": results}


def validate_pair_scenes(run_root: Path, raw: dict, collection_files: dict[str, dict],
                         actual: dict, high_contrast: bool = False) -> dict:
    scenario = nested(raw, "assertions", "scenario")
    require(isinstance(scenario, dict) and scenario.get("appearance") == "light-dark-light" and
            scenario.get("process_id") == actual["target"]["process_id"] and
            scenario.get("normal_exit_code") == 0 and
            nested(scenario, "fixture", "disk_unchanged") is True and
            nested(scenario, "fixture", "journal_residue_count") == 0,
            "Appearance scenario identity, safe fixture, or normal exit is missing.")
    preference = nested(scenario, "fixture", "column_preferences")
    require(isinstance(preference, dict) and preference.get("source") == "isolated-persisted-user-settings" and
            int_equals(preference.get("format_version"), 1) and preference.get("primary_width_dip") == [900, 900, 260] and
            isinstance(preference.get("sha256"), str) and re.fullmatch(r"[0-9a-f]{64}", preference["sha256"]),
            "Appearance persisted column fixture is missing.")
    scenes = scenario.get("scenes")
    require(isinstance(scenes, dict) and set(scenes) == set(PAIR_SCENES),
            "Appearance pair scene set is incomplete.")
    expected_captures = pair_capture_specs(high_contrast)
    require(isinstance(raw.get("screenshots"), list) and len(raw["screenshots"]) == len(expected_captures),
            f"Appearance pair requires exactly {len(expected_captures)} original captures.")
    captures = {row.get("file"): row for row in raw["screenshots"] if isinstance(row, dict)}
    require(set(captures) == set(expected_captures), "Appearance pair captures are duplicated or invalid.")
    require({name for name in collection_files if name.endswith(".png")} == set(expected_captures),
            "Appearance pair collected PNG inventory differs from its captures.")
    rendering = validate_pair_rendering_environment(nested(scenario, "environment", "target_rendering"), actual)
    installed = exact_keys(nested(scenario, "environment", "installed_fonts"),
                           {"query", "count", "family_names_sha256", "encoding", "scope"}, "appearance installed font environment")
    require(installed["query"] == "System.Drawing.Text.InstalledFontCollection" and
            installed["encoding"] == "UTF-8 ordinal sorted names joined by LF" and
            installed["scope"] == "installed family environment; glyph fallback is observed in original rasters" and
            checked_int(installed["count"], 1, 4096, "appearance installed family count") and
            checked_digest(installed["family_names_sha256"], "appearance installed font family digest"),
            "Appearance installed font environment is missing.")
    diagnostics = {}
    for scene in PAIR_SCENES:
        steps = scenes[scene]
        require(isinstance(steps, list) and len(steps) == 3 and
                [step.get("phase") for step in steps if isinstance(step, dict)] == list(PAIR_PHASES),
                f"Appearance {scene} Light-Dark-Light phases are incomplete.")
        stable = None
        measurements = []
        endpoint_rasters = {}
        for step in steps:
            phase = step["phase"]
            appearance = "dark" if phase == "dark" else "light"
            require(step.get("appearance") == appearance, f"Appearance {scene} phase theme differs.")
            state = step.get("state")
            require(isinstance(state, dict) and state.get("row_count") == PAIR_SCENE_ROWS[scene] and
                    state.get("apply_enabled") is (scene in {"changed", "warning"}) and
                    state.get("focus_automation_id") == ("32773" if scene == "selected-inactive" else "1000"),
                    f"Appearance {scene} data, Apply, or settled focus differs.")
            observed_rendering = validate_pair_rendering_environment(state.get("target_rendering"), actual)
            require(typed_equal(observed_rendering, rendering),
                    "Appearance client, awareness, or font recipe changed with theme.")
            focus = state.get("native_focus")
            require(isinstance(focus, list) and len(focus) == 3 and
                    all(type(value) is int for value in focus) and focus[0] > 0 and
                    focus[1] == 0 and str(focus[2]) == state["focus_automation_id"] and
                    (scene == "selected-inactive" or focus[0] == state.get("list", {}).get("native_handle")),
                    f"Appearance {scene} native focus differs from the keyboard target.")
            selected = state.get("selection")
            require(isinstance(selected, dict) and type(selected.get("count")) is int and
                    selected["count"] in (0, 1) and
                    ((selected["count"] == 0 and selected.get("name") is None) or
                     (selected["count"] == 1 and isinstance(selected.get("name"), str) and selected["name"])),
                    f"Appearance {scene} native selection observation is invalid.")
            if scene in {"changed", "collision", "warning", "selected-active", "selected-inactive"}:
                require(selected["count"] == 1, f"Appearance {scene} selected row was lost.")
            selected_cell = state.get("selected_row_cell")
            if scene in {"selected-active", "selected-inactive"}:
                require(isinstance(selected_cell, dict) and selected_cell.get("offscreen") is False and
                        isinstance(selected_cell.get("bounds"), dict),
                        f"Appearance {scene} selected cell is missing.")
                require(type(selected_cell.get("keyboard_focusable")) is bool,
                        f"Appearance {scene} selected cell focusability is invalid.")
            else:
                require(selected_cell is None, f"Appearance {scene} unexpectedly claims a selected cell.")
            if scene in {"collision", "warning"}:
                expected_status = "대상 경로 충돌" if scene == "collision" else "이름 본체가 비어 있는 항목"
                require(expected_status in state.get("status", ""),
                        f"Appearance {scene} semantic warning is missing.")
            proposed = state.get("proposed_cell")
            if scene in {"changed", "collision", "warning"}:
                require(isinstance(proposed, dict) and proposed.get("name") == state.get("proposed_name") and
                        proposed.get("offscreen") is False and
                        isinstance(proposed.get("bounds"), dict) and
                        proposed["bounds"].get("width", 0) >= 20 and
                        selected["name"] != state["current_names"][0],
                        f"Appearance {scene} proposed-name observation is missing or selected.")
                if scene == "collision":
                    require(state["proposed_name"] == "paired-collision.txt", "Appearance collision proposal differs.")
                elif scene == "warning":
                    require(state["proposed_name"] == ".txt", "Appearance invalid proposal differs.")
                else:
                    require(state["proposed_name"] == "paired-change-00.txt", "Appearance changed proposal differs.")
            else:
                require(proposed is None and state.get("proposed_name") is None,
                        f"Appearance {scene} unexpectedly claims a proposed cell.")
            menu = state.get("appearance_menu")
            require(isinstance(menu, dict) and menu.get("hwnd") == actual["target"]["hwnd"] and
                    menu.get("pid") == actual["target"]["process_id"] and
                    menu.get("menu_checked") == [
                        {"command_id": 0x9010, "checked": False},
                        {"command_id": 0x9011, "checked": appearance == "light"},
                        {"command_id": 0x9012, "checked": appearance == "dark"},
                    ], f"Appearance {scene} menu did not confirm the observed theme.")
            require(isinstance(state.get("current_names"), list) and len(state["current_names"]) == state["row_count"] and
                    all(isinstance(name, str) and name for name in state["current_names"]),
                    f"Appearance {scene} row names are incomplete.")
            require(state.get("column_preference_sha256") == preference["sha256"],
                    "Appearance column preference changed.")
            overlay = state.get("overlay")
            require(isinstance(overlay, dict) and set(overlay) ==
                    {"visible_tooltip_count", "neutral_cursor", "dismissed_tooltip_count"} and
                    int_equals(overlay.get("visible_tooltip_count"), 0) and
                    overlay.get("neutral_cursor") is True and
                    type(overlay.get("dismissed_tooltip_count")) is int and
                    0 <= overlay["dismissed_tooltip_count"] <= 3,
                    "Appearance capture has an unsettled or visible tooltip.")
            dpi = actual["hwnd_dpi"]
            expected_widths = [(width * dpi + 48) // 96 for width in preference["primary_width_dip"]]
            require(state.get("columns") == expected_widths,
                    "Appearance column widths differ from persisted settings.")
            proposal_viewport = state.get("proposal_viewport")
            if scene in {"changed", "collision", "warning"}:
                scroll = state.get("horizontal_scroll")
                require(isinstance(scroll, list) and len(scroll) == 5 and
                        all(type(value) is int for value in scroll) and scroll[2] > 0 and
                        scroll[1] - scroll[0] - scroll[2] + 1 > 0,
                        "Appearance proposal lacks a native horizontal viewport.")
                requested = scroll[0] + ((scroll[1] - scroll[0] - scroll[2] + 1) * 45 + 50) // 100
                require(typed_equal(proposal_viewport, {
                    "query": "LVM_SCROLL horizontal scalar pixels after focus", "percent": 45,
                    "requested": requested, "observed": requested,
                }) and scroll[3] == scroll[4] == requested,
                        "Appearance proposal viewport differs from exact native pixel request.")
            else:
                require(proposal_viewport is None, "Appearance non-proposal scene changed the proposal viewport.")
            invariant = {key: state.get(key) for key in (
                "row_count", "current_names", "columns", "horizontal_scroll", "vertical_scroll",
                "horizontal_scrollbar_bounds", "vertical_scrollbar_bounds", "native_list", "native_header",
                "apply_enabled", "status", "selection", "selected_row_cell", "proposed_name", "proposed_cell", "current_name_cell",
                "focus_automation_id", "native_focus", "focused_uia", "list_physical_target", "list", "window", "target_rendering", "proposal_viewport")}
            physical = state.get("list_physical_target")
            require(isinstance(physical, dict) and type(physical.get("hit_window")) is int and
                    physical["hit_window"] > 0 and physical.get("root_window") == actual["target"]["hwnd"],
                    f"Appearance {scene} list was obscured during capture.")
            if stable is None:
                stable = invariant
            else:
                require(typed_equal(invariant, stable),
                        f"Appearance {scene} data, geometry, selection, focus, or scroll state changed with theme.")
            if scene == "overflow":
                for axis in ("horizontal_scroll", "vertical_scroll"):
                    scroll = state.get(axis)
                    require(isinstance(scroll, list) and len(scroll) == 5 and
                            all(type(value) is int for value in scroll) and
                            scroll[1] - scroll[0] + 1 > scroll[2],
                            f"Appearance overflow lacks a native {axis} range.")
                for axis in ("horizontal_scrollbar_bounds", "vertical_scrollbar_bounds"):
                    bounds = state.get(axis)
                    require(isinstance(bounds, list) and len(bounds) == 7 and
                            all(type(value) is int for value in bounds) and
                            bounds[0] < bounds[2] and bounds[1] < bounds[3] and
                            bounds[6] & 0x8000 == 0,
                            f"Appearance overflow lacks a visible native {axis} rectangle.")
            capture = step.get("capture")
            name = f"appearance-{scene}-{phase}.png"
            require(isinstance(capture, dict) and capture.get("file") == name and
                    captures[name].get("sha256") == capture.get("sha256") == collection_files[name]["sha256"] and
                    captures[name].get("appearance") == appearance and
                    captures[name].get("surface") == expected_captures[name],
                    f"Appearance {scene} {phase} capture binding differs.")
            png = read_bytes(run_root / "output", Path(name), MAX_ARTIFACT_BYTES, "appearance PNG")
            width, height, rgba = decode_png(png, name)
            require(width == capture.get("width") == captures[name].get("width") and
                    height == capture.get("height") == captures[name].get("height"),
                    f"Appearance {scene} PNG dimensions differ from observation.")
            if phase != "dark":
                endpoint_rasters[phase] = (width, height, rgba)
            observed_window = state.get("window", {})
            window = observed_window.get("rect", {}) if isinstance(observed_window, dict) else {}
            require(window.get("width") == width and window.get("height") == height,
                    f"Appearance {scene} PNG differs from its captured window bounds.")
            require(observed_window.get("hwnd") == actual["target"]["hwnd"] and
                    observed_window.get("process_id") == actual["target"]["process_id"] and
                    observed_window.get("hwnd_dpi") == actual["hwnd_dpi"] and
                    typed_equal(window, actual["target"]["window_rect"]),
                    f"Appearance {scene} window differs from independent postlaunch bounds.")
            native_list = state.get("native_list", {})
            native_rect = native_list.get("rect", {}) if isinstance(native_list, dict) else {}
            require(native_list.get("hwnd") == state.get("list", {}).get("native_handle") and
                    native_list.get("process_id") == actual["target"]["process_id"] and
                    native_list.get("hwnd_dpi") == actual["hwnd_dpi"] and
                    all(type(native_rect.get(key)) is int for key in ("left", "top", "right", "bottom")) and
                    window["left"] <= native_rect["left"] < native_rect["right"] <= window["right"] and
                    window["top"] <= native_rect["top"] < native_rect["bottom"] <= window["bottom"],
                    f"Appearance {scene} native ListView bounds differ.")
            header = state.get("native_header", {})
            header_rect = validate_rectangle(header.get("rect"), "appearance native header")
            require(type(header.get("hwnd")) is int and header["hwnd"] > 0 and
                    header.get("process_id") == actual["target"]["process_id"] and
                    header.get("hwnd_dpi") == actual["hwnd_dpi"] and
                    native_rect["top"] <= header_rect["top"] < header_rect["bottom"] < native_rect["bottom"],
                    "Appearance native header identity or vertical geometry differs.")
            divider = (223, 227, 233) if appearance == "light" else (49, 54, 61)
            for label, region in (
                ("rail/list divider", {"left": native_rect["left"] - window["left"] - 1,
                                       "right": native_rect["left"] - window["left"],
                                       "top": native_rect["top"] - window["top"] + 8,
                                       "bottom": native_rect["bottom"] - window["top"] - 8}),
                ("header/body divider", {"left": native_rect["left"] - window["left"] + 8,
                                         "right": native_rect["left"] - window["left"] + 40,
                                         "top": header_rect["bottom"] - window["top"] - 1,
                                         "bottom": header_rect["bottom"] - window["top"]}),
                ("status divider", {"left": native_rect["left"] - window["left"] + 8,
                                    "right": native_rect["left"] - window["left"] + 40,
                                    "top": native_rect["bottom"] - window["top"],
                                    "bottom": native_rect["bottom"] - window["top"] + 1}),
            ):
                pair_flat_region(rgba, width, height, region, (divider,), label)
            bounds = state.get("list", {}).get("bounds", {})
            require(all(type(bounds.get(key)) in {int, float} for key in ("x", "y", "width", "height")),
                    f"Appearance {scene} list bounds are missing.")
            x = round(bounds["x"] - window["left"])
            y = round(bounds["y"] - window["top"])
            list_width = round(bounds["width"])
            list_height = round(bounds["height"])
            interior = {"left": x + 8, "right": x + min(40, list_width - 8),
                        "top": y + list_height // 2, "bottom": y + list_height // 2 + 8}
            body_luma = pair_region_luma(rgba, width, height, interior, "list interior")
            sample = {"phase": phase, "body_luma": round(body_luma, 2)}
            if scene in {"changed", "collision", "warning"}:
                proposed_bounds = state["proposed_cell"]["bounds"]
                proposed_rect = {
                    "left": max(native_rect["left"], proposed_bounds["x"]) - window["left"],
                    "top": proposed_bounds["y"] - window["top"],
                    "right": min(native_rect["right"], proposed_bounds["x"] + proposed_bounds["width"]) - window["left"],
                    "bottom": proposed_bounds["y"] + proposed_bounds["height"] - window["top"],
                }
                role_rgb = {
                    "changed": {"light": (35, 83, 151), "dark": (133, 183, 255)},
                    "collision": {"light": (169, 22, 33), "dark": (255, 137, 145)},
                    "warning": {"light": (142, 83, 0), "dark": (255, 194, 92)},
                }[scene][appearance]
                semantic_pixels = pair_count_near_color(rgba, width, height, proposed_rect, role_rgb)
                require(semantic_pixels >= 4,
                        f"Appearance {scene} proposed-name semantic raster violation.")
                sample["proposed_semantic_pixels"] = semantic_pixels
                current = state.get("current_name_cell", {})
                require(isinstance(current, dict) and current.get("name") == state["current_names"][0] and
                        current.get("offscreen") is False, "Appearance current-name cell identity differs.")
                current_bounds = current.get("bounds", {})
                require(all(type(current_bounds.get(key)) in {int, float} for key in ("x", "y", "width", "height")),
                        "Appearance current-name cell bounds are missing.")
                require(current_bounds["width"] == state["columns"][0] and
                        proposed_bounds["width"] == state["columns"][1] and
                        proposed_bounds["x"] - current_bounds["x"] == state["columns"][0] and
                        current_bounds["y"] == proposed_bounds["y"] and current_bounds["height"] == proposed_bounds["height"],
                        "Appearance native name cells differ from their persisted columns.")
                current_region = {
                    "left": max(native_rect["left"], round(current_bounds["x"])) - window["left"],
                    "top": round(current_bounds["y"]) - window["top"],
                    "right": min(native_rect["right"], round(current_bounds["x"] + current_bounds["width"])) - window["left"],
                    "bottom": round(current_bounds["y"] + current_bounds["height"]) - window["top"],
                }
                require(pair_count_near_color(rgba, width, height, current_region, role_rgb, tolerance=8) == 0,
                        "Appearance proposal semantic color leaked into current-name column.")
            if scene == "overflow":
                horizontal_bounds = state["horizontal_scrollbar_bounds"]
                vertical_bounds = state["vertical_scrollbar_bounds"]
                h = {"left": horizontal_bounds[0] - window["left"],
                     "top": horizontal_bounds[1] - window["top"],
                     "right": horizontal_bounds[2] - window["left"],
                     "bottom": horizontal_bounds[3] - window["top"]}
                v = {"left": vertical_bounds[0] - window["left"],
                     "top": vertical_bounds[1] - window["top"],
                     "right": vertical_bounds[2] - window["left"],
                     "bottom": vertical_bounds[3] - window["top"]}
                intersection_left = native_rect["right"] - window["left"] - (v["right"] - v["left"])
                intersection_top = native_rect["bottom"] - window["top"] - (h["bottom"] - h["top"])
                for label, region in {
                    "horizontal_scrollbar": {"left": (h["left"] + h["right"]) // 2 - 4,
                                             "right": (h["left"] + h["right"]) // 2 + 4,
                                             "top": h["top"] + 3, "bottom": h["bottom"] - 3},
                    "vertical_scrollbar": {"left": v["left"] + 3, "right": v["right"] - 3,
                                           "top": (v["top"] + v["bottom"]) // 2 - 4,
                                           "bottom": (v["top"] + v["bottom"]) // 2 + 4},
                    "scrollbar_intersection": {"left": intersection_left + 3,
                                               "right": intersection_left + (v["right"] - v["left"]) - 3,
                                               "top": intersection_top + 3,
                                               "bottom": intersection_top + (h["bottom"] - h["top"]) - 3},
                }.items():
                    sample[label] = round(pair_region_luma(rgba, width, height, region, label), 2)
                    if appearance == "dark" and label == "scrollbar_intersection":
                        sample["intersection_palette_pixels"] = pair_flat_region(
                            rgba, width, height, region, ((20, 22, 25),), "dark scrollbar intersection")
            measurements.append(sample)
        if scene in {"empty", "unchanged"}:
            require(measurements[0]["body_luma"] > 150 and measurements[1]["body_luma"] < 130 and
                    measurements[2]["body_luma"] > 150 and
                    abs(measurements[0]["body_luma"] - measurements[2]["body_luma"]) <= 15,
                    f"Appearance {scene} light/dark/light interior raster violation.")
        before_width, before_height, before_rgba = endpoint_rasters["light-before"]
        after_width, after_height, after_rgba = endpoint_rasters["light-after"]
        require((before_width, before_height) == (after_width, after_height),
                "Appearance Light endpoint raster dimensions differ.")
        client, window = rendering["client"], actual["target"]["window_rect"]
        endpoint_region = {edge: client[edge] - window["left" if edge in ("left", "right") else "top"]
                           for edge in ("left", "top", "right", "bottom")}
        endpoint_delta = pair_pixel_delta(before_rgba, after_rgba, before_width, before_height, endpoint_region)
        require(endpoint_delta == 0, f"Appearance {scene} Light endpoint client raster did not restore.")
        measurements[-1]["light_endpoint_changed_pixels"] = endpoint_delta
        diagnostics[scene] = measurements
    for phase in PAIR_PHASES:
        active_step = scenes["selected-active"][PAIR_PHASES.index(phase)]
        inactive_step = scenes["selected-inactive"][PAIR_PHASES.index(phase)]
        active_image = read_bytes(run_root / "output", Path(active_step["capture"]["file"]),
                                  MAX_ARTIFACT_BYTES, "active selection PNG")
        inactive_image = read_bytes(run_root / "output", Path(inactive_step["capture"]["file"]),
                                    MAX_ARTIFACT_BYTES, "inactive selection PNG")
        active_width, active_height, active_rgba = decode_png(active_image, "active selection")
        inactive_width, inactive_height, inactive_rgba = decode_png(inactive_image, "inactive selection")
        require((active_width, active_height) == (inactive_width, inactive_height),
                "Appearance selection capture geometry changed.")
        active_state = active_step["state"]
        inactive_state = inactive_step["state"]
        active_cell = active_state["selected_row_cell"]
        inactive_cell = inactive_state["selected_row_cell"]
        # UIA focusability may follow the intentional native focus transition.
        require(typed_equal(active_state["selection"], inactive_state["selection"]) and
                typed_equal({key: value for key, value in active_cell.items() if key != "keyboard_focusable"},
                            {key: value for key, value in inactive_cell.items() if key != "keyboard_focusable"}),
                "Appearance active/inactive selection changed native row geometry.")
        selected_bounds = active_state["selected_row_cell"]["bounds"]
        window = active_state["window"]["rect"]
        selected_rect = {"left": selected_bounds["x"] - window["left"],
                         "top": selected_bounds["y"] - window["top"],
                         "right": selected_bounds["x"] + selected_bounds["width"] - window["left"],
                         "bottom": selected_bounds["y"] + selected_bounds["height"] - window["top"]}
        difference = pair_pixel_delta(active_rgba, inactive_rgba, active_width, active_height,
                                      selected_rect)
        require(difference >= 8, "Appearance active/inactive selection raster did not change.")
        diagnostics.setdefault("selection_transition", []).append({"phase": phase, "changed_pixels": difference})

    interactions = scenario.get("interactions")
    require(isinstance(interactions, list) and len(interactions) == len(PAIR_PHASES) and
            [row.get("phase") for row in interactions if isinstance(row, dict)] == list(PAIR_PHASES),
            "Appearance paired interaction phases are incomplete.")

    def capture_pixels(capture: dict, name: str, appearance: str,
                       expected_surface: str) -> tuple[int, int, bytes]:
        require(isinstance(capture, dict) and capture.get("file") == name and
                captures[name].get("sha256") == capture.get("sha256") == collection_files[name]["sha256"] and
                captures[name].get("appearance") == appearance and
                captures[name].get("surface") == expected_surface,
                f"Appearance interaction {name} capture binding differs.")
        width, height, rgba = decode_png(read_bytes(run_root / "output", Path(name),
                                               MAX_ARTIFACT_BYTES, "appearance interaction PNG"), name)
        require(width == capture.get("width") == captures[name].get("width") and
                height == capture.get("height") == captures[name].get("height"),
                f"Appearance interaction {name} dimensions differ.")
        return width, height, rgba

    for interaction in interactions:
        phase = interaction["phase"]
        appearance = "dark" if phase == "dark" else "light"
        require(interaction.get("appearance") == appearance and
                interaction.get("column_preference_sha256") == preference["sha256"] and
                interaction.get("selected") == scenes["selected-inactive"][2]["state"]["selection"],
                "Appearance interaction theme, settings, or selection differs.")
        menu_state = interaction.get("appearance_menu")
        require(isinstance(menu_state, dict) and menu_state.get("hwnd") == actual["target"]["hwnd"] and
                menu_state.get("pid") == actual["target"]["process_id"] and
                menu_state.get("menu_checked") == [
                    {"command_id": 0x9010, "checked": False},
                    {"command_id": 0x9011, "checked": appearance == "light"},
                    {"command_id": 0x9012, "checked": appearance == "dark"},
                ], "Appearance interaction menu theme differs.")
        buttons = interaction.get("buttons")
        require(isinstance(buttons, dict) and set(buttons) == set(PAIR_BUTTON_STATES),
                "Appearance button state set is incomplete.")
        button_rasters = {}
        button_ink = {}
        prefix_bounds = None
        for button_state in PAIR_BUTTON_STATES:
            entry = buttons[button_state]
            require(isinstance(entry, dict) and isinstance(entry.get("control"), dict) and
                    isinstance(entry.get("target"), dict),
                    f"Appearance {button_state} native/UIA button observation is missing.")
            control, target = entry["control"], entry["target"]
            expected_id = "32771" if button_state == "disabled" else "32773"
            expected_focus = "32773" if button_state in {"pressed", "keyboard-focus"} else "1000"
            require(control.get("automation_id") == expected_id and
                    control.get("enabled") is (button_state != "disabled") and
                    control.get("offscreen") is False and
                    entry.get("focus_automation_id") == expected_focus and
                    type(entry.get("native_button_state")) is int and
                    bool(entry["native_button_state"] & 4) is (button_state == "pressed") and
                    bool(entry["native_button_state"] & 8) is (button_state in {"pressed", "keyboard-focus"}) and
                    target.get("root_window") == actual["target"]["hwnd"] and
                    type(target.get("hit_window")) is int and target["hit_window"] > 0,
                    f"Appearance {button_state} button native/UIA state differs.")
            bounds = control.get("bounds", {})
            window = actual["target"]["window_rect"]
            require(all(type(bounds.get(key)) in (int, float) for key in ("x", "y", "width", "height")) and
                    bounds["width"] >= 20 and bounds["height"] >= 16 and
                    bounds["x"] <= target["x"] <= bounds["x"] + bounds["width"] and
                    bounds["y"] <= target["y"] <= bounds["y"] + bounds["height"],
                    f"Appearance {button_state} button bounds differ from its physical target.")
            cursor = entry.get("cursor")
            require(isinstance(cursor, list) and len(cursor) == 4 and all(type(value) is int for value in cursor) and
                    cursor[2] > 0 and cursor[3] == actual["target"]["hwnd"], "Appearance button cursor identity differs.")
            inside = bounds["x"] <= cursor[0] < bounds["x"] + bounds["width"] and bounds["y"] <= cursor[1] < bounds["y"] + bounds["height"]
            require((inside and cursor[2] == control.get("native_handle")) if button_state in {"hover", "pressed"} else not inside,
                    "Appearance button cursor does not match its declared mouse or keyboard state.")
            rect = {"left": bounds["x"] - window["left"], "top": bounds["y"] - window["top"],
                    "right": bounds["x"] + bounds["width"] - window["left"],
                    "bottom": bounds["y"] + bounds["height"] - window["top"]}
            name = f"appearance-button-{button_state}-{phase}.png"
            width, height, rgba = capture_pixels(entry.get("capture"), name, appearance, "main-workbench")
            require((width, height) == (window["width"], window["height"]),
                    f"Appearance {button_state} PNG differs from main window geometry.")
            role_rgb = {
                "light": {"normal": (255, 255, 255), "disabled": (240, 242, 245),
                          "hover": (215, 231, 251), "pressed": (185, 210, 241)},
                "dark": {"normal": (42, 45, 50), "disabled": (30, 33, 37),
                         "hover": (57, 68, 84), "pressed": (28, 34, 43)},
            }[appearance].get(button_state)
            if role_rgb is not None:
                require(pair_count_near_color(rgba, width, height, rect, role_rgb) >= 20,
                        f"Appearance {button_state} button fill raster violation.")
            fill = role_rgb or ((255, 255, 255) if appearance == "light" else (42, 45, 50))
            outline = (177, 183, 192) if appearance == "light" else (83, 89, 99)
            if button_state == "disabled":
                outline = (202, 208, 216) if appearance == "light" else (62, 68, 77)
            pair_button_outline(rgba, width, height, rect, outline, fill, shares_top=button_state != "disabled")
            text_rgb = ((110, 117, 127) if appearance == "light" else (150, 157, 167)) if button_state == "disabled" else (
                (27, 29, 32) if appearance == "light" else (242, 244, 247))
            button_ink[button_state] = pair_button_ink(rgba, width, height, rect, text_rgb)
            if button_state != "disabled":
                require(prefix_bounds is None or typed_equal(prefix_bounds, bounds),
                        "Appearance prefix button geometry changed with interaction state.")
                prefix_bounds = bounds
            button_rasters[button_state] = (rgba, rect)
        require(pair_pixel_delta(button_rasters["normal"][0], button_rasters["hover"][0],
                                 window["width"], window["height"], button_rasters["normal"][1]) >= 20 and
                pair_pixel_delta(button_rasters["hover"][0], button_rasters["pressed"][0],
                                 window["width"], window["height"], button_rasters["normal"][1]) >= 20 and
                pair_pixel_delta(button_rasters["normal"][0], button_rasters["keyboard-focus"][0],
                                 window["width"], window["height"], button_rasters["normal"][1]) >= 8,
                "Appearance hover, pressed, or keyboard-focus raster state did not change.")
        offset = (actual["hwnd_dpi"] + 48) // 96
        translated = {(x + offset, y + offset) for x, y in button_ink["normal"]}
        require(len(translated & button_ink["pressed"]) >= len(translated) * .85 and
                abs(len(translated) - len(button_ink["pressed"])) <= len(translated) * .15,
                "Appearance pressed text did not retain its one-DIP translation without clipping.")
        normal, rect = button_rasters["normal"]
        focused = button_rasters["keyboard-focus"][0]
        inset = (3 * actual["hwnd_dpi"] + 48) // 96
        x0, y0, x1, y1 = (int(rect[key]) for key in ("left", "top", "right", "bottom"))
        cue = {(x, y) for y in range(y0, y1) for x in range(x0, x1)
               if max(abs(normal[(y * width + x) * 4 + channel] - focused[(y * width + x) * 4 + channel])
                      for channel in range(3)) >= 10}
        require(len(cue) >= 8 and all(
            x0 + inset <= x < x1 - inset and y0 + inset <= y < y1 - inset and
            (x in {x0 + inset, x1 - inset - 1} or y in {y0 + inset, y1 - inset - 1}) for x, y in cue),
            "Appearance keyboard-focus cue differs from its three-DIP inset.")

        for kind, surface in PAIR_MODAL_SURFACES.items():
            field = {"native-menu": "native_menu", "advanced": "advanced_appearance",
                     "input-prompt": "input_prompt"}[kind]
            entry = interaction.get(field)
            require(isinstance(entry, dict), f"Appearance {kind} observation is missing.")
            name = f"appearance-{kind}-{phase}.png"
            width, height, rgba = capture_pixels(entry.get("capture"), name, appearance, surface)
            if kind == "native-menu":
                popup = entry.get("popup", {})
                require(entry.get("popup_hwnd") == popup.get("native_handle") and
                        type(entry.get("popup_hwnd")) is int and entry["popup_hwnd"] > 0 and
                        isinstance(popup.get("bounds"), dict) and
                        popup["bounds"].get("width", 0) > 30 and popup["bounds"].get("height", 0) > 20,
                        "Appearance native menu popup binding differs.")
                popup_bounds = popup["bounds"]
                main_window = actual["target"]["window_rect"]
                union_width = max(main_window["right"], round(popup_bounds["x"] + popup_bounds["width"])) - min(main_window["left"], round(popup_bounds["x"]))
                union_height = max(main_window["bottom"], round(popup_bounds["y"] + popup_bounds["height"])) - min(main_window["top"], round(popup_bounds["y"]))
                require(abs(width - union_width) <= 2 and abs(height - union_height) <= 2,
                        "Appearance native menu PNG differs from observed popup geometry.")
                diagnostics.setdefault("native_menu", []).append({"phase": phase, "popup_bounds": popup_bounds})
            else:
                native = entry.get("native_window", {})
                observed = entry.get("window", {})
                rect = native.get("rect", {}) if isinstance(native, dict) else {}
                require(native.get("hwnd") == observed.get("native_handle") and
                        native.get("process_id") == actual["target"]["process_id"] and
                        native.get("hwnd_dpi") == actual["hwnd_dpi"] and
                        rect.get("width") == width and rect.get("height") == height,
                        f"Appearance {kind} native window or raster dimensions differ.")
                dialog_rgb = (247, 248, 250) if appearance == "light" else (26, 28, 32)
                require(pair_count_near_color(rgba, width, height,
                                              {"left": 0, "top": 0, "right": width, "bottom": height},
                                              dialog_rgb) >= 100,
                        f"Appearance {kind} dialog surface raster violation.")
                if kind == "input-prompt":
                    edit = entry.get("edit", {})
                    default = entry.get("default_button", {})
                    require(edit.get("automation_id") == "1004" and edit.get("name") == "붙일 문자열" and
                            default.get("automation_id") == "1" and default.get("enabled") is True and
                            entry.get("default_button_id") == 1 and
                            entry.get("default_button_query") ==
                            "WM_GETDLGCODE(DLGC_BUTTON|DLGC_DEFPUSHBUTTON)+GetDlgCtrlID",
                            "Appearance prompt label or native default button differs.")
                    bounds = default.get("bounds", {})
                    require(all(type(bounds.get(key)) in {int, float} for key in ("x", "y", "width", "height")),
                            "Appearance default button bounds are missing.")
                    default_rect = {"left": bounds["x"] - rect["left"], "top": bounds["y"] - rect["top"],
                                    "right": bounds["x"] + bounds["width"] - rect["left"],
                                    "bottom": bounds["y"] + bounds["height"] - rect["top"]}
                    pair_button_outline(rgba, width, height, default_rect,
                        (35, 83, 151) if appearance == "light" else (42, 102, 194),
                        (255, 255, 255) if appearance == "light" else (42, 45, 50), shares_top=False, default=True)
                    label = exact_keys(entry.get("same_glyph_label"),
                                       {"control", "native_window", "native_class", "text_sha256", "query"},
                                       "appearance same-glyph label")
                    control = label["control"]
                    label_window = label["native_window"]
                    label_rect = validate_rectangle(label_window.get("rect"), "appearance label rectangle")
                    label_bounds = exact_keys(control.get("bounds"), {"x", "y", "width", "height"}, "appearance label UIA bounds")
                    require(label["native_class"].lower() == "static" and
                            label["query"] == "bound STATIC/WM_GETTEXT original prompt raster" and
                            label["text_sha256"] == sha256_bytes("붙일 문자열".encode("utf-8")) and
                            control.get("automation_id") == "1002" and control.get("name") == "붙일 문자열" and
                            control.get("control_type") == "ControlType.Text" and control.get("offscreen") is False and
                            label_window.get("hwnd") == control.get("native_handle") and
                            label_window.get("process_id") == actual["target"]["process_id"] and
                            label_window.get("hwnd_dpi") == actual["hwnd_dpi"] and
                            all(type(label_bounds[key]) in {int, float} and label_bounds[key] == expected
                                for key, expected in {"x": label_rect["left"], "y": label_rect["top"],
                                                      "width": label_rect["width"], "height": label_rect["height"]}.items()),
                            "Appearance same-glyph label identity differs.")
                    x0, y0 = label_rect["left"] - rect["left"], label_rect["top"] - rect["top"]
                    x1, y1 = x0 + label_rect["width"], y0 + label_rect["height"]
                    require(0 <= x0 < x1 <= width and 0 <= y0 < y1 <= height,
                            "Appearance same-glyph label lies outside original prompt PNG.")
                    ink = [(x, y) for y in range(y0, y1) for x in range(x0, x1)
                           if (max(rgba[(y * width + x) * 4:(y * width + x) * 4 + 3]) < 120
                               if appearance == "light" else
                               min(rgba[(y * width + x) * 4:(y * width + x) * 4 + 3]) > 180)]
                    require(len(ink) >= 8, "Appearance same-glyph label has no readable raster ink.")
                    ink_x, ink_y = zip(*ink)
                    require(max(ink_x) < x1 - 1 and max(ink_y) < y1 - 1,
                            "Appearance same-glyph label touches a clipping edge.")
                    diagnostics.setdefault("same_glyph", []).append({
                        "phase": phase, "text_sha256": label["text_sha256"],
                        "width": max(ink_x) - min(ink_x) + 1, "height": max(ink_y) - min(ink_y) + 1,
                        "ink_pixels": len(ink), "control_rect": label_rect,
                    })
        scrollbars = interaction.get("scrollbars")
        require(isinstance(scrollbars, dict) and set(scrollbars) == set(PAIR_SCROLL_AXES),
                "Appearance scrollbar axis observations are incomplete.")
        for axis in PAIR_SCROLL_AXES:
            entry = scrollbars[axis]
            require(isinstance(entry, dict) and type(entry.get("list_hwnd")) is int and
                    entry["list_hwnd"] == scenes["overflow"][0]["state"]["native_focus"][0],
                    "Appearance scrollbar list identity differs.")
            target = entry.get("target", {})
            require(target.get("hit_window") == entry["list_hwnd"] and
                    target.get("root_window") == actual["target"]["hwnd"] and
                    all(type(target.get(key)) is int for key in ("x", "y")),
                    "Appearance scrollbar hit target differs.")
            initial, restored = entry.get("initial_scroll"), entry.get("restored_scroll")
            require(all(isinstance(value, list) and len(value) == 5 and
                        all(type(item) is int for item in value) for value in (initial, restored)) and
                    typed_equal(initial[:4], restored[:4]) and initial[3] == 0,
                    "Appearance scrollbar initial viewport was not restored.")
            steps = entry.get("steps")
            require(isinstance(steps, list) and len(steps) == 3 and
                    [step.get("stage") for step in steps if isinstance(step, dict)] == list(PAIR_SCROLL_STAGES),
                    "Appearance scrollbar tracking stages are incomplete.")
            for step in steps:
                stage = step["stage"]
                gui, bar, scroll = step.get("native_gui"), step.get("components"), step.get("scroll")
                require(isinstance(gui, list) and len(gui) == 3 and
                        all(type(item) is int for item in gui) and gui[0] == entry["list_hwnd"] and
                        gui[1] == (0 if stage == "released" else entry["list_hwnd"]) and gui[2] == 1000,
                        "Appearance scrollbar native capture state differs.")
                require(isinstance(bar, list) and len(bar) == 13 and
                        all(type(item) is int for item in bar) and not (bar[7] & 0x18000),
                        "Appearance scrollbar component observation differs.")
                length = bar[2] - bar[0] if axis == "horizontal" else bar[3] - bar[1]
                require(bar[0] < bar[2] and bar[1] < bar[3] and bar[4] >= 1 and
                        bar[4] <= bar[5] < bar[6] <= length - bar[4],
                        "Appearance scrollbar thumb geometry differs.")
                require(isinstance(scroll, list) and len(scroll) == 5 and
                        all(type(item) is int for item in scroll) and typed_equal(scroll[:3], initial[:3]) and
                        (stage != "released" or scroll[3] > initial[3]),
                        "Appearance scrollbar native drag did not advance the viewport.")
                if stage == "held":
                    require(bar[0] <= target["x"] < bar[2] and bar[1] <= target["y"] < bar[3] and
                            bar[5] <= (target["x"] - bar[0] if axis == "horizontal" else target["y"] - bar[1]) < bar[6],
                            "Appearance scrollbar press missed the native thumb.")
                name = f"appearance-scroll-{axis}-{stage}-{phase}.png"
                width, height, rgba = capture_pixels(step.get("capture"), name, appearance, "main-workbench")
                require((width, height) == (window["width"], window["height"]),
                        "Appearance scrollbar capture dimensions differ.")
                rect = {"left": bar[0] - window["left"], "top": bar[1] - window["top"],
                        "right": bar[2] - window["left"], "bottom": bar[3] - window["top"]}
                palette_pixels = None
                if appearance == "dark":
                    axis_start = rect["left"] if axis == "horizontal" else rect["top"]
                    thumb = dict(rect)
                    thumb["left" if axis == "horizontal" else "top"] = axis_start + bar[5]
                    thumb["right" if axis == "horizontal" else "bottom"] = axis_start + bar[6]
                    thumb = {key: value + (2 if key in ("left", "top") else -2)
                             for key, value in thumb.items()}
                    thumb_colors = (((49, 54, 61),) if bar[10] & 1 else
                                    ((105, 115, 128), (150, 157, 167), (184, 190, 199)))
                    thumb_pixels = pair_flat_region(rgba, width, height, thumb, thumb_colors,
                                                   f"dark {axis} {stage} scrollbar thumb")
                    gaps = ((bar[4], bar[5]), (bar[6], length - bar[4]))
                    start, end = max(gaps, key=lambda gap: gap[1] - gap[0])
                    require(end - start >= 5, "Appearance scrollbar track is too small to observe.")
                    track = dict(rect)
                    track["left" if axis == "horizontal" else "top"] = axis_start + start
                    track["right" if axis == "horizontal" else "bottom"] = axis_start + end
                    track = {key: value + (2 if key in ("left", "top") else -2)
                             for key, value in track.items()}
                    track_pixels = pair_flat_region(rgba, width, height, track, ((20, 22, 25),),
                                                   f"dark {axis} {stage} scrollbar track")
                    palette_pixels = {"thumb": thumb_pixels, "track": track_pixels}
                diagnostics.setdefault("scrollbar_tracking", []).append({
                    "phase": phase, "axis": axis, "stage": stage, "components": bar,
                    "scroll": scroll, "palette_pixels": palette_pixels, "bar_luma": pair_region_luma(rgba, width, height, rect, f"{axis}-{stage}")})
        diagnostics.setdefault("interactions", []).append({"phase": phase, "buttons": list(buttons)})
    if high_contrast:
        diagnostics["system_and_forced_colors"] = validate_pair_high_contrast(run_root, raw, collection_files, actual, capture_pixels)
    else:
        require(scenario.get("high_contrast") is None, "Appearance normal pair contains an unrequested High Contrast probe.")
    return diagnostics


def validate_pair_restoration(run_root: Path, raw: dict, files: dict, reference: object,
                             name: str, version: int) -> dict:
    reference = exact_keys(reference, {"file", "sha256"}, "appearance restoration reference")
    require(reference["file"] == name and name in files and
            reference["sha256"] == files[name]["sha256"], "Appearance restoration artifact binding differs.")
    document, data = read_json(run_root / "output", Path(name), "appearance restoration document")
    require(sha256_bytes(data) == reference["sha256"], "Appearance restoration document changed.")
    document = exact_keys(document, {"schema_version", "source_sha", "acceptance_script_sha256",
        "restoration_required", "restoration_verified", "original", "restored"}, "appearance restoration document")
    require(int_equals(document["schema_version"], version) and
            document["source_sha"] == raw["source_sha"] and
            document["acceptance_script_sha256"] == raw["acceptance_script_sha256"] and
            type(document["restoration_required"]) is bool and document["restoration_verified"] is True and
            isinstance(document["original"], dict) and typed_equal(document["original"], document["restored"]),
            "Appearance restoration scope or original state did not restore exactly.")
    return document


def validate_pair_high_contrast(run_root: Path, raw: dict, files: dict, actual: dict,
                                capture_pixels) -> list[dict]:
    scenario = raw["assertions"]["scenario"]
    contrast = exact_keys(scenario.get("high_contrast"),
        {"snapshot", "restoration_verified", "original_enabled", "acceptance_enabled", "before", "active", "after"},
        "appearance High Contrast probe")
    require(contrast["restoration_verified"] is True and contrast["original_enabled"] is False and
            contrast["acceptance_enabled"] is True and
            nested(raw, "high_contrast", "requested") is True and
            nested(raw, "high_contrast", "restoration") == "verified" and
            typed_equal(nested(raw, "high_contrast", "snapshot"), contrast["snapshot"]),
            "Appearance High Contrast activation or restoration is missing.")
    document = validate_pair_restoration(run_root, raw, files, contrast["snapshot"], "high-contrast-restore.json", 2)
    require(document["restoration_required"] is False, "Appearance High Contrast rescue is still pending.")
    original = exact_keys(document["original"], {"flags", "scheme", "colors", "visual_style"}, "High Contrast original")
    require(type(original["flags"]) is int and 0 <= original["flags"] <= 0xFFFFFFFF and original["flags"] & 0x1001 == 0,
            "Appearance original High Contrast flags are invalid.")
    rows = []
    rasters = {}
    for key, phase in (("before", "before"), ("active", "forced-colors"), ("after", "after")):
        state = contrast[key]
        require(isinstance(state, dict) and state.get("phase") == phase and state.get("appearance") == "system" and
                int_equals(state.get("row_count"), 60) and isinstance(state.get("current_names"), list) and
                len(state["current_names"]) == 60 and all(isinstance(name, str) and name for name in state["current_names"]),
                "Appearance System probe phase or fixture differs.")
        resolution = exact_keys(state.get("resolution"), {"query", "foreground_argb", "resolved_theme", "system_visual_style"},
                                "appearance System resolution")
        color = resolution["foreground_argb"]
        require(resolution["query"] == "UISettings.GetColorValue(UIColorType.Foreground)+SPI_GETHIGHCONTRAST" and
                isinstance(color, list) and len(color) == 4 and
                all(type(value) is int and 0 <= value <= 255 for value in color) and color[0] == 255 and
                nested(resolution, "system_visual_style", "forced_colors") is (key == "active"),
                "Appearance System foreground or Forced Colors observation differs.")
        theme = "native" if key == "active" else "dark" if color[1] * 299 + color[2] * 587 + color[3] * 114 >= 128000 else "light"
        require(resolution["resolved_theme"] == theme, "Appearance System theme resolution differs from observed foreground.")
        menu = state.get("appearance_menu", {})
        require(menu.get("hwnd") == actual["target"]["hwnd"] and menu.get("pid") == actual["target"]["process_id"] and
                menu.get("menu_checked") == [{"command_id": 0x9010, "checked": True},
                    {"command_id": 0x9011, "checked": False}, {"command_id": 0x9012, "checked": False}],
                "Appearance System menu did not remain selected.")
        native = state.get("native_window", {})
        rect = validate_rectangle(native.get("rect"), "appearance System window")
        require(native.get("hwnd") == actual["target"]["hwnd"] and native.get("process_id") == actual["target"]["process_id"] and
                native.get("hwnd_dpi") == actual["hwnd_dpi"], "Appearance System window identity changed.")
        rendering = validate_pair_rendering_environment(state.get("target_rendering"),
            {**actual, "target": {**actual["target"], "window_rect": rect}})
        native_list = state.get("native_list", {})
        list_rect = validate_rectangle(native_list.get("rect"), "appearance System ListView")
        focus = state.get("native_focus")
        require(native_list.get("process_id") == actual["target"]["process_id"] and
                native_list.get("hwnd_dpi") == actual["hwnd_dpi"] and
                typed_equal(focus, [native_list.get("hwnd"), 0, 1000]) and
                nested(state, "overlay", "visible_tooltip_count") == 0 and nested(state, "overlay", "neutral_cursor") is True,
                "Appearance System native focus or tooltip differs.")
        width, height, rgba = capture_pixels(state.get("capture"), f"appearance-system-{phase}.png", "system", "main-workbench")
        require((width, height) == (rect["width"], rect["height"]), "Appearance System PNG geometry differs.")
        colors = exact_keys(state.get("colors"), {"window", "window_text", "button_face", "button_text", "highlight", "highlight_text", "gray_text", "hot_light"}, "appearance System colors")
        require(all(type(value) is int and 0 <= value <= 0xFFFFFF for value in colors.values()), "Appearance System colors are invalid.")
        rgb = lambda value: (value & 255, value >> 8 & 255, value >> 16 & 255)
        cells = exact_keys(state.get("semantic_cells"), {"selected", "unselected"}, "appearance System semantic cells")
        for selected, leaf in ((True, ".txt"), (False, ".log")):
            cell = cells["selected" if selected else "unselected"]
            require(isinstance(cell, dict) and cell.get("name") == leaf and cell.get("offscreen") is False,
                    "Appearance System warning proposal differs.")
            bounds = cell.get("bounds", {})
            require(all(type(bounds.get(field)) in {int, float} for field in ("x", "y", "width", "height")), "Appearance System cell geometry is missing.")
            region = {"left": max(list_rect["left"], round(bounds["x"])) - rect["left"],
                      "top": round(bounds["y"]) - rect["top"],
                      "right": min(list_rect["right"] - 20, round(bounds["x"] + bounds["width"])) - rect["left"],
                      "bottom": round(bounds["y"] + bounds["height"]) - rect["top"]}
            expected = rgb(colors["highlight_text"] if selected else colors["window_text"]) if theme == "native" else (
                rgb(colors["highlight_text"]) if selected else (142, 83, 0) if theme == "light" else (255, 194, 92))
            require(pair_count_near_color(rgba, width, height, region, expected, tolerance=8) >= 3,
                    "Appearance System warning or native selection color precedence failed.")
        rasters[key] = (width, height, rgba, rendering)
        rows.append({"phase": phase, "resolved_theme": theme, "warning_and_selection_precedence": "passed"})
    before, after = contrast["before"], contrast["after"]
    require(typed_equal(original["colors"], before["colors"]) and
            not typed_equal(before["colors"], contrast["active"]["colors"]),
            "Appearance High Contrast did not bind or change the original system palette.")
    require(all(typed_equal(before.get(field), after.get(field)) for field in
                ("resolution", "current_names", "selection", "semantic_cells", "proposal_viewport", "native_focus", "target_rendering", "native_window", "native_list", "horizontal_scroll", "vertical_scroll", "horizontal_components", "vertical_components", "colors")) and
            all(typed_equal(before.get(field), contrast["active"].get(field)) for field in ("current_names", "selection")),
            "Appearance System restoration changed fixture, geometry, focus, or original theme.")
    width, height, before_pixels, rendering = rasters["before"]
    after_width, after_height, after_pixels, _ = rasters["after"]
    window = before["native_window"]["rect"]
    region = {edge: rendering["client"][edge] - window["left" if edge in ("left", "right") else "top"]
              for edge in ("left", "top", "right", "bottom")}
    require((width, height) == (after_width, after_height) and
            pair_pixel_delta(before_pixels, after_pixels, width, height, region) == 0,
            "Appearance System endpoint client raster did not restore.")
    return rows


def validate_pair_run(root: Path, run_id: str, source_sha: str) -> dict:
    require(run_id == PAIR_RUN_ID or run_id in PAIR_CONFIGURATIONS, "Appearance pair run id is invalid.")
    run_root = root / run_id
    require(run_root.is_dir() and not run_root.is_symlink(), "Appearance pair run directory is missing or unsafe.")
    manifest, input_bytes = validate_input_manifest(run_root, source_sha)
    require(manifest["request"]["mode"] == PAIR_MODE, "Appearance pair request mode is missing.")
    input_hash = sha256_bytes(input_bytes)
    _, cleanup_bytes = validate_cleanup(run_root, input_hash)
    _, collection_bytes, files = validate_collection(run_root, input_hash)
    require(sum(row["bytes"] for row in files.values()) <= 120 * 1024 * 1024,
            "Appearance pair exceeds its declared 120 MiB output budget.")
    preflight, postlaunch = validate_platform_preflight(run_root, manifest, input_hash)
    result, result_bytes = read_json(run_root / "output", Path("run-result.json"), "appearance result")
    result = exact_keys(result, {"schema_version", "diagnostic", "run_id", "input_manifest_sha256",
        "collection_sha256", "cleanup_sha256", "source_sha", "application_sha256", "runner_sha256",
        "observer_sha256", "observer_result_sha256", "host_platform", "guest_platform", "actual",
        "status", "exit_code"}, "appearance result")
    artifacts = manifest["artifacts"]
    require(result["schema_version"] == 1 and result["diagnostic"] == PAIR_MODE and
            result["run_id"] == run_id and result["input_manifest_sha256"] == input_hash and
            result["collection_sha256"] == sha256_bytes(collection_bytes) and
            result["cleanup_sha256"] == sha256_bytes(cleanup_bytes) and
            result["source_sha"] == source_sha and
            result["application_sha256"] == artifacts["application"]["sha256"] and
            result["runner_sha256"] == artifacts["runner"]["sha256"] and
            result["observer_sha256"] == artifacts["observer"]["sha256"] and
            result["guest_platform"] == preflight["guest_platform"] and
            result["host_platform"] == manifest["host_preflight"] and
            result["status"] == "review_required" and result["exit_code"] == 0,
            "Appearance result binding or terminal status differs.")
    actual = result["actual"]
    target = validate_target(actual.get("target"), "appearance target")
    require(typed_equal(target, postlaunch["target"]) and
            actual.get("hwnd_dpi") == manifest["request"]["desktop"]["dpi"] and
            actual.get("text_scale_percent") == manifest["request"]["text_scale_percent"],
            "Appearance target or display differs from request and postlaunch observation.")
    monitor = validate_rectangle(actual["monitor"], "appearance monitor")
    work = validate_rectangle(actual["work_area"], "appearance work area")
    require((monitor["width"], monitor["height"]) ==
            (manifest["request"]["desktop"]["width"], manifest["request"]["desktop"]["height"]),
            "Appearance observed monitor geometry differs from requested geometry.")
    window = target["window_rect"]
    require(monitor["left"] <= work["left"] < work["right"] <= monitor["right"] and
            monitor["top"] <= work["top"] < work["bottom"] <= monitor["bottom"] and
            work["left"] <= window["left"] < window["right"] <= work["right"] and
            work["top"] <= window["top"] < window["bottom"] <= work["bottom"],
            "Appearance work area or target window lies outside its monitor.")
    raw, raw_bytes = read_json(run_root / "output", Path("acceptance-result.json"), "appearance observer")
    validate_pair_transport(run_root, files, result["exit_code"], manifest, raw)
    observations, observation_bytes = read_json(run_root / "output", Path("acceptance-observations.json"), "appearance observations")
    require(result["observer_result_sha256"] == sha256_bytes(raw_bytes) == files["acceptance-result.json"]["sha256"] and
            files["acceptance-observations.json"]["sha256"] == sha256_bytes(observation_bytes) and
            raw.get("source_sha") == source_sha and
            raw.get("application", {}).get("sha256") == artifacts["application"]["sha256"] and
            raw.get("runner_sha256") == artifacts["runner"]["sha256"] and
            raw.get("acceptance_script_sha256") == artifacts["observer"]["sha256"] and
            raw.get("observations", {}).get("sha256") == sha256_bytes(observation_bytes) and
            typed_equal(raw.get("acceptance_observations"), observations) and
            typed_equal(raw.get("assertions", {}).get("scenario"), observations.get("scenario")) and
            raw.get("status") == "review_required" and raw.get("guest_cleanup") is True and
            raw.get("assertions", {}).get("overall") == "passed" and
            raw.get("assertions", {}).get("scope") == PAIR_SCOPE and
            nested(raw, "keyboard", "status") == "not_run" and
            nested(raw, "accessibility", "status") == "not_run" and
            nested(raw, "capture", "status") == "passed",
            "Appearance observer source, executable, observation, or cleanup binding differs.")
    environment = observations.get("environment")
    style = environment.get("system_visual_style") if isinstance(environment, dict) else None
    require(isinstance(environment, dict) and environment.get("hwnd_dpi") == actual["hwnd_dpi"] and
            environment.get("text_scale_factor_percent") == manifest["request"]["text_scale_percent"] and
            environment.get("physical_screen") == monitor and
            environment.get("work_area") == actual["work_area"] and
            isinstance(style, dict) and style.get("forced_colors") is False and
            isinstance(style.get("theme_color"), str) and style.get("theme_color") and
            isinstance(style.get("theme_size"), str) and style.get("theme_size") and
            checked_digest(style.get("theme_path_sha256"), "appearance system theme path") and
            observations.get("scenario", {}).get("environment") == environment,
            "Appearance raw and normalized environment binding differs.")
    expected_captures = pair_capture_specs(manifest["request"].get("high_contrast", False))
    screenshots = raw.get("screenshots")
    require(isinstance(screenshots, list) and len(screenshots) == len(expected_captures),
            f"Appearance pair requires exactly {len(expected_captures)} original captures.")
    require(all(isinstance(capture, dict) for capture in screenshots) and
            {capture.get("file") for capture in screenshots} == set(expected_captures) and
            {name for name in files if name.endswith(".png")} == set(expected_captures),
            "Appearance pair original capture inventory is incomplete or duplicated.")
    transition = validate_pair_transition(raw["assertions"]["scenario"], raw, actual)
    default_columns = validate_pair_default_columns(run_root, raw, files, actual)
    diagnostics = validate_pair_scenes(run_root, raw, files, actual, manifest["request"].get("high_contrast", False))
    if manifest["request"]["text_scale_percent"] == 150:
        text = raw.get("text_scale", {})
        require(all(int_equals(text.get(field), 150) for field in ("requested_percent", "registry_percent", "acceptance_percent")) and
                text.get("restoration") == "verified", "Appearance Text150 activation or restoration is missing.")
        restored = validate_pair_restoration(run_root, raw, files, text.get("snapshot"), "text-scale-snapshot.json", 1)
        original = exact_keys(restored["original"], {"registry_key_existed", "registry_value_existed", "registry_value_kind", "registry_value", "ui_settings_raw_factor", "ui_settings_percent"}, "appearance original text scale")
        require(original["registry_key_existed"] is True and type(original["registry_value_existed"]) is bool and
                type(original["ui_settings_raw_factor"]) in {int, float} and original["ui_settings_raw_factor"] == 1.0 and
                int_equals(original["ui_settings_percent"], 100) and
                ((original["registry_value_existed"] and original["registry_value_kind"] == "DWord" and
                  type(original["registry_value"]) is int and 0 <= original["registry_value"] <= 0xFFFFFFFF) or
                 (original["registry_value_existed"] is False and original["registry_value"] is None and original["registry_value_kind"] is None)),
                "Appearance Text150 original setting is invalid or differs from the baseline.")
    return {"run_id": run_id, "mode": PAIR_MODE, "input_manifest_sha256": input_hash,
            "result_sha256": sha256_bytes(result_bytes), "status": "passed",
            "application_sha256": artifacts["application"]["sha256"],
            "build_identity": {"source_tree": manifest["source_tree"],
                               "bundle_manifest_sha256": manifest["bundle_manifest"]["sha256"],
                               "acceptance_profile_id": manifest["acceptance_profile_id"],
                               "acceptance_profile_sha256": manifest.get("acceptance_profile_sha256"),
                               "artifact_sha256": {name: artifact["sha256"] for name, artifact in artifacts.items()}},
            "font_environment": {"installed_fonts": environment["installed_fonts"],
                                 "system_fonts": environment["target_rendering"]["system_font_recipe"]["fonts"]},
            "transition_preservation": transition,
            "clean_default_columns": default_columns,
            "normalized_raster_conformance": "passed-for-declared-scenes",
            "raster_regions": diagnostics, "native_scrollbar_theme": "dark-tracking-and-intersection-validated"}


def validate_focused_pair_results(pairs: list[dict]) -> None:
    require(len(pairs) == len(PAIR_CONFIGURATIONS) and {pair["run_id"] for pair in pairs} == set(PAIR_CONFIGURATIONS),
            "Appearance focused configuration set is incomplete or duplicated.")
    require(len({pair["application_sha256"] for pair in pairs}) == 1,
            "Appearance focused configurations did not use the same executable.")
    require(all(typed_equal(pair["build_identity"], pairs[0]["build_identity"]) for pair in pairs[1:]),
            "Appearance focused configurations did not use the same build bundle.")
    baseline = next(pair for pair in pairs if pair["run_id"] == "appearance-pair-base-1920x1080-96-text100")
    enlarged = next(pair for pair in pairs if pair["run_id"] == "appearance-pair-text150-1920x1080-96-text150")
    require(typed_equal(baseline["font_environment"]["installed_fonts"], enlarged["font_environment"]["installed_fonts"]) and
            all(typed_equal(before[field], enlarged["font_environment"]["system_fonts"][role][field])
                for role, before in baseline["font_environment"]["system_fonts"].items()
                for field in ("family", "weight", "charset", "quality", "italic", "underline", "strikeout")),
            "Appearance Text150 font family environment differs from baseline.")
    require(all([sample.get("phase") for sample in pair["raster_regions"]["same_glyph"]] == list(PAIR_PHASES)
                for pair in (baseline, enlarged)), "Appearance Text150 same-glyph phase set is incomplete.")
    for before, after in zip(baseline["raster_regions"]["same_glyph"], enlarged["raster_regions"]["same_glyph"], strict=True):
        require(before["phase"] == after["phase"] and before["text_sha256"] == after["text_sha256"] and
                after["width"] > before["width"] * 1.15 and after["height"] > before["height"] * 1.15,
            "Appearance Text150 did not enlarge both dimensions of the same glyphs.")


def validate_response_timeline(scenario: dict, samples: list[dict], order: str) -> dict:
    timeline = exact_keys(scenario.get("response_timeline"),
                          {"schema_version", "qpc_frequency", "events"}, "performance response timeline")
    require(type(timeline["schema_version"]) is int and timeline["schema_version"] == 1,
            "Performance response timeline schema version is unsupported.")
    frequency = checked_int(timeline["qpc_frequency"], 1, 10**10,
                            "performance QPC frequency")
    long_order = ("long-visible", "long-hidden") if order == "visible-hidden" else (
        "long-hidden", "long-visible")
    import_operations = ("ordinary-100", "ordinary-1000") + tuple(
        f"ordinary-10000-{index}" for index in range(1, 5)) + long_order + (
        "extensions", "cycle-1", "cycle-2", "cycle-3")
    expected = []
    for operation in import_operations:
        if operation == long_order[0]:
            expected.extend(("full-preview", step) for step in PERFORMANCE_PREVIEW_BOUNDARIES)
        expected.extend((operation, step) for step in PERFORMANCE_IMPORT_BOUNDARIES)
    events = timeline["events"]
    require(isinstance(events, list) and len(events) == len(expected),
            "Performance response timeline is incomplete or over budget.")
    previous_tick = 0
    popup_handles: dict[str, int] = {}
    operation_events: dict[str, dict[str, dict]] = {}
    for index, (event, pair) in enumerate(zip(events, expected, strict=True)):
        row = exact_keys(event, {"operation", "step", "ticks", "window_handle"},
                         f"performance boundary {index}")
        require((row["operation"], row["step"]) == pair,
                "Performance response boundary order differs.")
        operation_events.setdefault(row["operation"], {})[row["step"]] = row
        tick = checked_int(row["ticks"], 1, 2**63 - 1, "performance boundary tick")
        require(tick > previous_tick, "Performance response boundary QPC time regressed.")
        previous_tick = tick
        handle = checked_int(row["window_handle"], 0, 2**63 - 1,
                             "performance boundary window handle")
        is_window_step = row["step"] in {"picker_found", "open_invoke", "dialog_closed",
                                          "prompt_found", "commit_invoke", "prompt_closed"}
        require((handle > 0) == is_window_step,
                "Performance response boundary dialog identity is incomplete.")
        if is_window_step:
            original = popup_handles.setdefault(row["operation"], handle)
            require(handle == original, "Performance response boundary dialog identity changed.")
    require(samples[0]["probe_begin_ticks"] < events[0]["ticks"] and
            events[-1]["ticks"] < samples[-1]["probe_end_ticks"],
            "Performance response boundaries fall outside the sampled QPC domain.")
    timeouts = [row for row in samples if row["probe_status"] == "timeout"]
    stable_modal = sum(not row["main_enabled_before"] and not row["main_enabled"] and
                       row["owned_popup_handle_before"] == row["owned_popup_handle"] > 0
                       for row in timeouts)
    stable_nonmodal = sum(row["main_enabled_before"] and row["main_enabled"] and
                          row["owned_popup_handle_before"] == row["owned_popup_handle"] == 0
                          for row in timeouts)
    operation_intervals = []
    for operation, boundaries in operation_events.items():
        phase = "ordinary-10000" if operation.startswith("ordinary-10000-") else operation
        steps = PERFORMANCE_PREVIEW_BOUNDARIES if operation == "full-preview" else PERFORMANCE_IMPORT_BOUNDARIES
        begin, end = boundaries[steps[0]]["ticks"], boundaries[steps[-1]]["ticks"]
        phase_samples = [row for row in samples if begin <= row["probe_begin_ticks"] <= end]
        require(all(row["phase"] == phase for row in phase_samples),
                "Performance response operation/sample phase differs.")
        segments = (
            (("prompt", "prompt_request", "commit_invoke"),
             ("commit", "commit_invoke", "prompt_closed"),
             ("observation", "prompt_closed", "representatives_observed"),
             ("reset", "reset_request", "reset_observed"))
            if operation == "full-preview" else
            (("picker", "picker_request", "open_invoke"),
             ("commit", "open_invoke", "dialog_closed"),
             ("observation", "dialog_closed", "rows_observed"),
             ("readiness", "rows_observed", "command_ready")))
        for segment, first, last in segments:
            interval_begin, interval_end = boundaries[first]["ticks"], boundaries[last]["ticks"]
            overlaps = [row for row in timeouts if
                        row["probe_begin_ticks"] < interval_end and
                        row["probe_end_ticks"] > interval_begin]
            operation_intervals.append({"operation": operation, "phase": phase,
                "segment": segment, "begin_step": first, "end_step": last,
                "begin_ticks": interval_begin, "end_ticks": interval_end,
                "phase_sample_count": len(phase_samples),
                "phase_join_status": "sampled" if phase_samples else "not-sampled",
                "timeout_probe_overlap_count": len(overlaps)})
    return {"schema_version": 1, "qpc_frequency": frequency,
            "boundary_count": len(events), "import_count": len(import_operations),
            "timeout_endpoint_snapshot_stable_modal": stable_modal,
            "timeout_endpoint_snapshot_stable_nonmodal": stable_nonmodal,
            "timeout_endpoint_snapshot_transition_or_other": len(timeouts) - stable_modal - stable_nonmodal,
            "operation_intervals": operation_intervals,
            "interpretation": "probe-interval-overlap-and-endpoint-snapshots; no modal causation or full stall duration"}


def validate_performance_metrics(scenario: dict, *,
                                 expected_response_schema_version: int | None = None,
                                 require_readiness_brackets: bool = False) -> dict:
    plan = exact_keys(scenario.get("plan"),
                      {"ordinary_rows", "long_path_rows", "extension_classes",
                       "add_remove_reset_cycles", "idle_seconds", "sample_interval_ms", "long_path_order"},
                      "performance plan")
    order = plan["long_path_order"]
    require(order in PERFORMANCE_ORDERS and plan ==
            {**{key: value for key, value in PERFORMANCE_PLAN.items()
                if key not in {"iterations", "maximum_seconds"}}, "long_path_order": order},
            "Performance observed plan differs from the fixed request.")
    require(scenario.get("timing_definitions") == PERFORMANCE_TIMING_DEFINITIONS,
            "Performance timing definitions differ from v2.")
    startup = exact_keys(scenario.get("startup"), {"launch_request_to_ready_ms",
        "process_start_to_ready_lower_ms", "process_start_to_ready_upper_ms",
        "main_hwnd_bound", "empty_grid", "import_command_enabled"}, "performance startup")
    for name in ("launch_request_to_ready_ms", "process_start_to_ready_lower_ms",
                 "process_start_to_ready_upper_ms"):
        require(type(startup[name]) in (int, float) and math.isfinite(startup[name]) and
                0 <= startup[name] <= 600000, "Performance startup timing is invalid.")
    require(0 < startup["process_start_to_ready_lower_ms"] <=
            startup["process_start_to_ready_upper_ms"] <= startup["launch_request_to_ready_ms"] and
            all(startup[key] is True for key in ("main_hwnd_bound", "empty_grid", "import_command_enabled")),
            "Performance launch-to-declared-ready observation is incomplete.")
    timing_order = tuple("long-visible" if name == "long-hidden" else
                         "long-hidden" if name == "long-visible" else name
                         for name in PERFORMANCE_TIMINGS) if order == "visible-hidden" else PERFORMANCE_TIMINGS
    timing_rows = scenario.get("timings")
    require(isinstance(timing_rows, list) and len(timing_rows) == len(timing_order),
            "Performance timing rows are missing or duplicated.")
    timings = {}
    for index, value in enumerate(timing_rows):
        timing_id = timing_order[index]
        fields = {"id", "elapsed_ms", "rows", "observed_rows"}
        if timing_id == "ordinary-10000":
            fields.update({"batch_rows", "batch_command_ready_after_rows_ms"})
        elif timing_id.startswith("cycle-"):
            fields.add("import_command_ready_after_rows_ms")
        elif timing_id != "full-preview":
            fields.add("command_ready_after_rows_ms")
        if timing_id == "full-preview":
            fields.add("command_elapsed_ms")
        if timing_id.startswith("cycle-"):
            fields.add("import_elapsed_ms")
        row = exact_keys(value, fields,
                         f"performance timing {index}")
        require(row["id"] == timing_id, "Performance timing order differs.")
        if timing_id == "ordinary-10000":
            require(row["batch_rows"] == [2250] * 4,
                    "Historical ordinary-10000 four-batch workload differs.")
            readiness = row["batch_command_ready_after_rows_ms"]
            require(isinstance(readiness, list) and len(readiness) == 4,
                    "Performance four-batch command readiness is incomplete.")
        elif timing_id.startswith("cycle-"):
            readiness = [row["import_command_ready_after_rows_ms"]]
        elif timing_id != "full-preview":
            readiness = [row["command_ready_after_rows_ms"]]
        else:
            readiness = []
        require(all(type(value) in (int, float) and math.isfinite(value) and
                    0 <= value <= 600000 for value in readiness),
                "Performance import command readiness is invalid.")
        require(type(row["elapsed_ms"]) in (int, float) and math.isfinite(row["elapsed_ms"]) and
                0 < row["elapsed_ms"] <= 600000, "Performance timing is invalid.")
        if timing_id == "full-preview" or timing_id.startswith("cycle-"):
            component = row["command_elapsed_ms" if timing_id == "full-preview" else "import_elapsed_ms"]
            require(type(component) in (int, float) and math.isfinite(component) and
                    0 < component <= row["elapsed_ms"],
                    "Performance full-operation timing excludes a measured component.")
        expected_rows = {"ordinary-100": 100, "ordinary-1000": 1000,
                         "ordinary-10000": 10000, "full-preview": 10000}.get(row["id"], 1000)
        require(int_equals(row["rows"], expected_rows) and
                int_equals(row["observed_rows"], expected_rows),
                "Performance timing observed row count differs.")
        timings[row["id"]] = row["elapsed_ms"]
    require(scenario.get("clear_row_counts") == [0] * 7,
            "Performance remove cycles did not observe seven empty lists.")
    ordinary_representatives = scenario.get("ordinary_representatives")
    require(ordinary_representatives == [
        {"index": index, "name": f"ordinary-{index:05d}.txt"}
        for index in (0, 4999, 9999)],
        "Performance ordinary first/middle/last observations differ.")
    long_representatives = scenario.get("long_representatives")
    require(isinstance(long_representatives, dict) and set(long_representatives) ==
            {"long-hidden", "long-visible"} and
            all(long_representatives[mode] == [
                {"index": index, "name": f"long-{index:04d}.txt"}
                for index in (0, 499, 999)] for mode in long_representatives),
            "Performance long-path first/middle/last observations differ.")
    require(scenario.get("extension_representatives") == [
        {"index": 0, "name": "extension-0000.e000"},
        {"index": 499, "name": "recurring-0499.txt"},
        {"index": 999, "name": "recurring-0999.txt"}],
        "Performance extension first/middle/last observations differ.")
    preview_rows = scenario.get("full_preview_rows")
    expected_indices = (0, 2499, 4999, 7499, 9999)
    require(isinstance(preview_rows, list) and len(preview_rows) == len(expected_indices),
            "Performance full-list preview probes are missing or duplicated.")
    for index, value in zip(expected_indices, preview_rows, strict=True):
        row = exact_keys(value, {"index", "source", "prefixed", "reset"},
                         f"performance preview probe {index}")
        original = f"ordinary-{index:05d}.txt"
        require(int_equals(row["index"], index) and row["source"] == row["reset"] == original and
                row["prefixed"] == "sample-" + original,
                "Performance full-list preview or reset differs at a representative row.")
    samples = scenario.get("samples")
    require(isinstance(samples, list) and 150 <= len(samples) <= 3000,
            "Performance sample count is outside the fixed 200ms/600s envelope.")
    phase_order = tuple("long-visible" if name == "long-hidden" else
                        "long-hidden" if name == "long-visible" else name
                        for name in PERFORMANCE_PHASES) if order == "visible-hidden" else PERFORMANCE_PHASES
    phases = {phase: [] for phase in phase_order}
    timeline_enabled = "response_timeline" in scenario
    require(expected_response_schema_version in (None, 0, 1),
            "Expected performance response schema is unsupported.")
    if expected_response_schema_version is not None:
        require(timeline_enabled == (expected_response_schema_version == 1),
                "Performance response timeline differs from selected source schema.")
    previous_time = -1
    previous_cpu = -1
    previous_phase = 0
    for index, value in enumerate(samples):
        fields = {"phase", "elapsed_ms", "cpu_ms", "private_bytes", "working_set_bytes",
                  "threads", "handles", "gdi_objects", "ui_response_ms", "probe_status",
                  "probe_error_code", "resource_collection_ms", "sample_gap_ms"}
        if timeline_enabled:
            fields |= {"probe_begin_ticks", "probe_end_ticks", "process_id",
                       "process_start_utc_ticks", "main_window_handle", "main_thread_id",
                       "main_class", "main_enabled", "owned_popup_handle",
                       "owned_popup_thread_id", "owned_popup_class",
                       "main_enabled_before", "owned_popup_handle_before",
                       "owned_popup_thread_id_before", "owned_popup_class_before"}
        sample = exact_keys(value, fields, f"performance sample {index}")
        require(sample["phase"] in phases, "Performance sample phase is invalid.")
        phase_index = phase_order.index(sample["phase"])
        require(phase_index >= previous_phase, "Performance sample phases regressed.")
        previous_phase = phase_index
        elapsed = checked_int(sample["elapsed_ms"], 0, 600000, "performance elapsed_ms")
        cpu = checked_int(sample["cpu_ms"], 0, 6000000, "performance cpu_ms")
        require(elapsed > previous_time and cpu >= previous_cpu,
                "Performance sample time or CPU regressed or duplicated.")
        previous_time, previous_cpu = elapsed, cpu
        for name in ("private_bytes", "working_set_bytes"):
            checked_int(sample[name], 1, 32 * 1024**3, f"performance {name}")
        for name, maximum in (("threads", 4096), ("handles", 1000000), ("gdi_objects", 1000000)):
            checked_int(sample[name], 0, maximum, f"performance {name}")
        for name, maximum in (("ui_response_ms", 5000), ("resource_collection_ms", 600000),
                              ("sample_gap_ms", 600000)):
            require(type(sample[name]) in (int, float) and math.isfinite(sample[name]) and
                    0 <= sample[name] <= maximum, f"Performance {name} is invalid.")
        require(sample["probe_status"] in {"success", "timeout", "failure_unknown"} and
                type(sample["probe_error_code"]) is int and
                0 <= sample["probe_error_code"] <= 0xFFFFFFFF and
                ((sample["probe_status"] == "success" and sample["probe_error_code"] == 0) or
                 (sample["probe_status"] == "timeout" and sample["probe_error_code"] == 1460) or
                 (sample["probe_status"] == "failure_unknown" and
                  sample["probe_error_code"] != 1460)),
                "Performance probe status and native error differ.")
        require((index == 0 and sample["sample_gap_ms"] == 0) or
                (index > 0 and sample["sample_gap_ms"] > 0),
                "Performance sample gap is invalid.")
        if timeline_enabled:
            frequency = scenario["response_timeline"].get("qpc_frequency")
            require(type(frequency) is int and 1 <= frequency <= 10**10,
                    "Performance QPC frequency is invalid.")
            begin = checked_int(sample["probe_begin_ticks"], 1, 2**63 - 1,
                                "performance probe begin QPC")
            end = checked_int(sample["probe_end_ticks"], 1, 2**63 - 1,
                              "performance probe end QPC")
            require(begin < end and (index == 0 or begin > samples[index - 1]["probe_end_ticks"]) and
                    abs((end - begin) * 1000 / frequency - sample["ui_response_ms"]) < 0.05 and
                    (index == 0 or abs((begin - samples[index - 1]["probe_begin_ticks"]) * 1000 /
                                       frequency - sample["sample_gap_ms"]) < 0.05),
                    "Performance probe QPC interval differs from recorded duration or cadence.")
            require(int_equals(sample["process_id"], scenario.get("process_id")) and
                    int_equals(sample["process_start_utc_ticks"], scenario.get("process_start_utc_ticks")) and
                    int_equals(sample["main_window_handle"], nested(scenario, "environment", "main_window", "hwnd")) and
                    type(sample["main_thread_id"]) is int and sample["main_thread_id"] > 0 and
                    isinstance(sample["main_class"], str) and 0 < len(sample["main_class"]) <= 128 and
                    (index == 0 or sample["main_thread_id"] == samples[0]["main_thread_id"] and
                     sample["main_class"] == samples[0]["main_class"]),
                    "Performance sample main HWND/process/thread/class identity differs.")
            for suffix in ("_before", ""):
                popup = checked_int(sample["owned_popup_handle" + suffix], 0, 2**63 - 1,
                                    "performance owned popup handle")
                require(type(sample["main_enabled" + suffix]) is bool and
                        ((popup == 0 and sample["owned_popup_thread_id" + suffix] == 0 and
                          sample["owned_popup_class" + suffix] == "") or
                         (popup > 0 and sample["owned_popup_thread_id" + suffix] == sample["main_thread_id"] and
                          isinstance(sample["owned_popup_class" + suffix], str) and
                          0 < len(sample["owned_popup_class" + suffix]) <= 128)) and
                        sample["probe_status"] != "failure_unknown",
                        "Performance sample modal identity or unknown probe is invalid.")
        phases[sample["phase"]].append(sample)
    require(samples[0]["phase"] == "empty-idle" and samples[-1]["phase"] == "post" and
            phases["empty-idle"][-1]["elapsed_ms"] >= 29000 and
            all(phases[phase] for phase in ("ordinary-10000", "full-preview", "long-hidden",
                                             "long-visible", "extensions", "cycle-1", "cycle-2", "cycle-3")),
            "Performance samples do not cover idle and each expensive import/refresh phase.")
    timeline_metrics = validate_response_timeline(scenario, samples, order) if timeline_enabled else None
    readiness_metrics = None
    if require_readiness_brackets:
        require(timeline_enabled, "Readiness bracket contract requires the raw response timeline.")
        long_order = ("long-visible", "long-hidden") if order == "visible-hidden" else (
            "long-hidden", "long-visible")
        import_operations = ("ordinary-100", "ordinary-1000") + tuple(
            f"ordinary-10000-{number}" for number in range(1, 5)) + long_order + (
            "extensions", "cycle-1", "cycle-2", "cycle-3")
        observations = [("startup", "import-command-enabled", None)]
        observations.extend((operation, predicate, None)
                            for operation in import_operations
                            for predicate in ("expected-row-count", "import-command-enabled"))
        readiness_metrics = validate_readiness_brackets(
            scenario.get("readiness_brackets"), process_id=scenario["process_id"],
            process_start_utc_ticks=scenario["process_start_utc_ticks"],
            main_window_handle=scenario["environment"]["main_window"]["hwnd"],
            expected_frequency=scenario["response_timeline"]["qpc_frequency"],
            operations=observations,
            timeline_events=scenario["response_timeline"]["events"])
        require(readiness_metrics["observations"][1]["first_true_end_ticks"] <
                scenario["response_timeline"]["events"][0]["ticks"],
                "Performance startup command readiness follows the first workload.")
    phase_summary = scenario.get("phase_summary")
    require(isinstance(phase_summary, list) and len(phase_summary) == len(phase_order),
            "Performance per-phase sampling summary is missing.")
    for index, phase in enumerate(phase_order):
        expected = {"phase": phase, "sample_count": len(phases[phase]),
                    "max_sample_gap_ms": max((row["sample_gap_ms"] for row in phases[phase]), default=0),
                    "max_resource_collection_ms": max((row["resource_collection_ms"] for row in phases[phase]), default=0)}
        require(phase_summary[index] == expected,
                "Performance per-phase sampling summary differs from raw samples.")
    columns = exact_keys(scenario.get("columns"),
                         {"hidden_widths", "visible_widths", "extension_widths", "first_values"}, "performance columns")
    require(isinstance(columns["hidden_widths"], list) and columns["hidden_widths"] == [0] * 4 and
            isinstance(columns["visible_widths"], list) and len(columns["visible_widths"]) == 4 and
            all(type(width) is int and width > 0 for width in columns["visible_widths"]) and
            isinstance(columns["extension_widths"], list) and len(columns["extension_widths"]) == 4 and
            all(type(width) is int and width > 0 for width in columns["extension_widths"]) and
            isinstance(columns["first_values"], list) and len(columns["first_values"]) == 4 and
            all(isinstance(value, str) and value for value in columns["first_values"]),
            "Performance auxiliary columns were not observed hidden and visible with values.")
    require(columns["first_values"][0].endswith("long-0000.txt"),
            "Performance full-path column differs from the fixture.")
    require(scenario.get("wakeups") == {"status": "not_run", "reason": "no-supported-process-wakeup-counter"},
            "Unavailable wakeups must remain not_run.")
    require(scenario.get("disk_unchanged") is True and
            int_equals(scenario.get("journal_residue_count"), 0) and
            int_equals(scenario.get("normal_exit_code"), 0),
            "Performance fixture, journal, or normal exit proof is missing.")
    product_trace_metrics = None
    if "product_traces" in scenario:
        expected_stages = (
            ("ordinary-100", 100),
            ("ordinary-1000", 1000),
            ("ordinary-10000-1", 3250),
            ("ordinary-10000-2", 5500),
            ("ordinary-10000-3", 7750),
            ("ordinary-10000-4", 10000),
        )
        raw_traces = scenario.get("product_traces")
        require(isinstance(raw_traces, list) and len(raw_traces) == len(expected_stages),
                "Performance product_traces must contain all six ordinary import stages.")
        require(timeline_enabled, "Performance product_traces require response_timeline QPC frequency.")
        frequency = scenario["response_timeline"]["qpc_frequency"]
        pid = scenario["process_id"]
        start = scenario["process_start_utc_ticks"]
        hwnd = scenario["environment"]["main_window"]["hwnd"]
        product_trace_metrics = []
        product_revision = 0
        previous_command = 0
        owner_thread = None
        timeline_by_op: dict[str, dict[str, int]] = {}
        for event in scenario["response_timeline"]["events"]:
            timeline_by_op.setdefault(event["operation"], {})[event["step"]] = event["ticks"]
        for index, (item, (stage_id, expected_rows)) in enumerate(
                zip(raw_traces, expected_stages, strict=True)):
            item = exact_keys(item, {
                "id", "expected_rows", "picker_request_ticks", "open_ticks",
                "dialog_closed_ticks", "rows_observed_ticks", "command_ready_ticks",
                "product_trace",
            }, f"performance product_trace {index}")
            require(item["id"] == stage_id and int_equals(item["expected_rows"], expected_rows),
                    "Performance product_trace stage identity or expected row count differs.")
            picker_requested = checked_int(item["picker_request_ticks"], 1, 2**63 - 1,
                                           "performance picker request")
            opened = checked_int(item["open_ticks"], 1, 2**63 - 1, "performance open")
            dialog_closed = checked_int(item["dialog_closed_ticks"], 1, 2**63 - 1,
                                        "performance dialog closure")
            observed = checked_int(item["rows_observed_ticks"], 1, 2**63 - 1,
                                   "performance rows observed")
            command = checked_int(item["command_ready_ticks"], 1, 2**63 - 1,
                                  "performance command ready")
            require(previous_command < picker_requested < opened < dialog_closed <= observed <= command,
                    "Performance product_trace observer timestamps are out of order.")
            stage_timeline = timeline_by_op.get(stage_id, {})
            require(stage_timeline.get("picker_request") == picker_requested and
                    stage_timeline.get("open_invoke") == opened and
                    stage_timeline.get("dialog_closed") == dialog_closed and
                    stage_timeline.get("rows_observed") == observed and
                    stage_timeline.get("command_ready") == command,
                    "Performance product_trace timestamps differ from response_timeline.")
            before_frame = item["product_trace"].get("before") if isinstance(item["product_trace"], dict) else None
            require(isinstance(before_frame, dict) and
                    type(before_frame.get("query_end_ticks")) is int and
                    before_frame["query_end_ticks"] < picker_requested,
                    "Performance product_trace pre-query overlaps picker request.")
            validated = validate_import_trace(
                item["product_trace"], opened=opened, observed=observed, command=command,
                frequency=frequency, pid=pid, start=start, hwnd=hwnd,
                expected_generation=index + 1, expected_initial_revision=product_revision)
            after_frame = item["product_trace"]["after"]
            if owner_thread is None:
                owner_thread = after_frame["owner_thread_id"]
            else:
                require(after_frame["owner_thread_id"] == owner_thread,
                        "Performance product_trace owner thread changed across stages.")
            product_revision = after_frame["final_model_revision"]
            previous_command = command
            product_trace_metrics.append({"id": stage_id, **validated})
    return {"sample_count": len(samples), "timings_ms": timings,
            "startup": startup, "phase_summary": phase_summary,
            "cpu_delta_ms": samples[-1]["cpu_ms"] - samples[0]["cpu_ms"],
            "private_peak_bytes": max(row["private_bytes"] for row in samples),
            "working_set_peak_bytes": max(row["working_set_bytes"] for row in samples),
            "private_post_bytes": samples[-1]["private_bytes"],
            "working_set_post_bytes": samples[-1]["working_set_bytes"],
            "threads_peak": max(row["threads"] for row in samples),
            "handles_peak": max(row["handles"] for row in samples),
            "gdi_peak": max(row["gdi_objects"] for row in samples),
            "probe_duration_max_ms": max(row["ui_response_ms"] for row in samples),
            "probe_timeout_count": sum(row["probe_status"] == "timeout" for row in samples),
            "probe_failure_unknown_count": sum(row["probe_status"] == "failure_unknown" for row in samples),
            "wakeups": "not_run",
            **({"response_timeline": timeline_metrics} if timeline_metrics is not None else {}),
            **({"readiness_brackets": readiness_metrics} if readiness_metrics is not None else {}),
            **({"product_traces": product_trace_metrics} if product_trace_metrics is not None else {})}


def validate_performance_lifecycle(lifecycles: object, scenario: dict, application_sha256: str) -> None:
    require(isinstance(lifecycles, list) and len(lifecycles) == 1 and
            isinstance(lifecycles[0], dict),
            "Performance exact process lifecycle did not close normally.")
    lifecycle = lifecycles[0].get("process_lifecycle")
    require(isinstance(lifecycle, dict) and
            int_equals(lifecycle.get("pid"), scenario["process_id"]) and
            str(scenario.get("process_start_utc_ticks")) == lifecycle.get("start_time_utc_ticks") and
            lifecycle.get("executable_sha256") == application_sha256 and
            lifecycle.get("start_observed") is True and
            lifecycle.get("exit_observed") is True and
            lifecycle.get("exit_method") == "normal-close" and
            int_equals(lifecycle.get("exit_code"), 0),
            "Performance exact process lifecycle did not close normally.")


def validate_focused_clear_metrics(scenario: dict) -> dict:
    require(typed_equal(scenario.get("plan"), FOCUSED_CLEAR_PLAN) and
            scenario.get("timing_definitions") == PERFORMANCE_TIMING_DEFINITIONS and
            not any(name in scenario for name in ("columns", "long_representatives",
                                                   "extension_representatives")),
            "Focused clear plan or later-work exclusion differs.")
    startup = exact_keys(scenario.get("startup"), {"launch_request_to_ready_ms",
        "process_start_to_ready_lower_ms", "process_start_to_ready_upper_ms",
        "main_hwnd_bound", "empty_grid", "import_command_enabled"}, "focused startup")
    for name in ("launch_request_to_ready_ms", "process_start_to_ready_lower_ms",
                 "process_start_to_ready_upper_ms"):
        require(type(startup[name]) in (int, float) and math.isfinite(startup[name]) and
                0 < startup[name] <= 600000, "Focused startup timing is invalid.")
    require(startup["process_start_to_ready_lower_ms"] <=
            startup["process_start_to_ready_upper_ms"] <= startup["launch_request_to_ready_ms"] and
            all(startup[name] is True for name in ("main_hwnd_bound", "empty_grid", "import_command_enabled")),
            "Focused startup identity or readiness is incomplete.")
    timings = scenario.get("timings")
    names = ("ordinary-100", "ordinary-1000", "ordinary-10000", "full-preview")
    require(isinstance(timings, list) and len(timings) == 4,
            "Focused clear requires exactly four pre-clear timing rows.")
    for name, row in zip(names, timings, strict=True):
        fields = {"id", "elapsed_ms", "rows", "observed_rows"}
        fields |= ({"batch_rows", "batch_command_ready_after_rows_ms"} if name == "ordinary-10000"
                   else {"command_elapsed_ms"} if name == "full-preview"
                   else {"command_ready_after_rows_ms"})
        row = exact_keys(row, fields, f"focused timing {name}")
        expected_rows = {"ordinary-100": 100, "ordinary-1000": 1000,
                         "ordinary-10000": 10000, "full-preview": 10000}[name]
        require(row["id"] == name and int_equals(row["rows"], expected_rows) and
                int_equals(row["observed_rows"], expected_rows) and
                type(row["elapsed_ms"]) in (int, float) and math.isfinite(row["elapsed_ms"]) and
                0 < row["elapsed_ms"] <= 600000,
                "Focused timing identity or row count differs.")
        readiness = (row["batch_command_ready_after_rows_ms"] if name == "ordinary-10000"
                     else [] if name == "full-preview" else [row["command_ready_after_rows_ms"]])
        require((name != "ordinary-10000" or row["batch_rows"] == [2250] * 4) and
                isinstance(readiness, list) and
                (name != "ordinary-10000" or len(readiness) == 4) and
                all(type(value) in (int, float) and math.isfinite(value) and
                    0 <= value <= 600000 for value in readiness),
                "Focused import readiness or 2250-row chunks differ.")
        if name == "full-preview":
            require(type(row["command_elapsed_ms"]) in (int, float) and
                    0 < row["command_elapsed_ms"] <= row["elapsed_ms"],
                    "Focused preview command duration is invalid.")
    require(scenario.get("ordinary_representatives") == [
        {"index": index, "name": f"ordinary-{index:05d}.txt"}
        for index in (0, 4999, 9999)],
        "Focused 10000-row ordinary fixture differs.")
    preview = scenario.get("full_preview_rows")
    indices = (0, 2499, 4999, 7499, 9999)
    require(isinstance(preview, list) and len(preview) == 5,
            "Focused full preview/reset observations are incomplete.")
    for index, row in zip(indices, preview, strict=True):
        row = exact_keys(row, {"index", "source", "prefixed", "reset"},
                         f"focused preview {index}")
        original = f"ordinary-{index:05d}.txt"
        require(int_equals(row["index"], index) and row["source"] == row["reset"] == original and
                row["prefixed"] == "sample-" + original,
                "Focused preview/reset row differs.")
    first = exact_keys(scenario.get("first_clear"),
                       {"stage", "command_id", "process_id", "main_handle", "pre_clear_rows",
                        "preview_reset", "post_clear_rows"}, "focused first clear")
    require(first["stage"] == "verified-empty" and int_equals(first["command_id"], 0x800E) and
            int_equals(first["pre_clear_rows"], 10000) and
            int_equals(first["post_clear_rows"], 0) and
            first["preview_reset"] == [f"ordinary-{index:05d}.txt" for index in indices] and
            int_equals(first["process_id"], scenario.get("process_id")) and
            type(first["main_handle"]) is int and first["main_handle"] > 0 and
            int_equals(first["main_handle"], nested(scenario, "environment", "main_window", "hwnd")) and
            scenario.get("clear_row_counts") == [0],
            "Focused first clear binding or empty-row postcondition differs.")
    commands = scenario.get("command_sends")
    require(isinstance(commands, list) and len(commands) == 1,
            "Focused clear must send exactly one bounded command.")
    command = exact_keys(commands[0], {"command_id", "scenario_phase", "native_return",
        "message_result", "error_code", "elapsed_ms", "status"}, "focused command")
    require(int_equals(command["command_id"], 0x800E) and
            command["scenario_phase"] == "full-preview-clear" and
            type(command["native_return"]) is int and command["native_return"] != 0 and
            type(command["message_result"]) is int and
            type(command["error_code"]) is int and 0 <= command["error_code"] <= 0xFFFFFFFF and
            type(command["elapsed_ms"]) in (int, float) and
            math.isfinite(command["elapsed_ms"]) and 0 <= command["elapsed_ms"] <= 600000 and
            command["status"] == "success",
            "Focused command did not prove a successful bounded native send.")
    samples = scenario.get("samples")
    phases = ("empty-idle", "ordinary-100", "ordinary-1000", "ordinary-10000",
              "single-row", "full-preview", "post")
    require(isinstance(samples, list) and 150 <= len(samples) <= 3000,
            "Focused sampler did not cover its bounded 30-second idle.")
    by_phase = {name: [] for name in phases}
    previous_elapsed = -1
    previous_phase = 0
    for index, value in enumerate(samples):
        row = exact_keys(value, {"phase", "elapsed_ms", "cpu_ms", "private_bytes",
            "working_set_bytes", "threads", "handles", "gdi_objects", "ui_response_ms",
            "probe_status", "probe_error_code", "resource_collection_ms", "sample_gap_ms"},
            f"focused sample {index}")
        require(row["phase"] in by_phase and phases.index(row["phase"]) >= previous_phase,
                "Focused sampler entered a later performance phase or regressed.")
        previous_phase = phases.index(row["phase"])
        elapsed = checked_int(row["elapsed_ms"], 0, 600000, "focused elapsed_ms")
        require(elapsed > previous_elapsed and
                checked_int(row["cpu_ms"], 0, 6000000, "focused cpu_ms") >= 0 and
                all(type(row[name]) is int and row[name] > 0 for name in
                    ("private_bytes", "working_set_bytes")) and
                all(type(row[name]) is int and row[name] >= 0 for name in
                    ("threads", "handles", "gdi_objects")) and
                all(type(row[name]) in (int, float) and math.isfinite(row[name]) and
                    0 <= row[name] <= 600000 for name in
                    ("ui_response_ms", "resource_collection_ms", "sample_gap_ms")) and
                row["probe_status"] in {"success", "timeout", "failure_unknown"} and
                type(row["probe_error_code"]) is int and
                ((row["probe_status"] == "success" and row["probe_error_code"] == 0) or
                 (row["probe_status"] == "timeout" and row["probe_error_code"] == 1460) or
                 (row["probe_status"] == "failure_unknown" and row["probe_error_code"] != 1460)),
                "Focused sample resource, probe, or time value is invalid.")
        previous_elapsed = elapsed
        by_phase[row["phase"]].append(row)
    require(samples[0]["phase"] == "empty-idle" and samples[-1]["phase"] == "post" and
            by_phase["empty-idle"][-1]["elapsed_ms"] >= 29000 and
            all(by_phase[name] for name in ("ordinary-10000", "full-preview")),
            "Focused sampler lacks idle, import, preview, or post coverage.")
    summary = scenario.get("phase_summary")
    require(isinstance(summary, list) and len(summary) == len(phases) and
            all(summary[index] == {"phase": phase, "sample_count": len(by_phase[phase]),
                "max_sample_gap_ms": max((row["sample_gap_ms"] for row in by_phase[phase]), default=0),
                "max_resource_collection_ms": max((row["resource_collection_ms"] for row in by_phase[phase]), default=0)}
                for index, phase in enumerate(phases)),
            "Focused sampler phase summary differs from raw samples.")
    require(scenario.get("wakeups") == {"status": "not_run", "reason": "no-supported-process-wakeup-counter"} and
            scenario.get("disk_unchanged") is True and
            int_equals(scenario.get("journal_residue_count"), 0) and
            int_equals(scenario.get("normal_exit_code"), 0),
            "Focused fixture, journal, or normal-close evidence is missing.")
    return {"sample_count": len(samples), "first_clear_elapsed_ms": command["elapsed_ms"],
            "first_clear_status": command["status"]}


def verify_focused_product_inventory(repo: Path) -> str:
    def entries(sha: str) -> list[dict]:
        raw = subprocess.check_output(["git", "ls-tree", "-rz", "--full-tree", sha], cwd=repo)
        rows = []
        for entry in raw.split(b"\0"):
            if not entry:
                continue
            identity, name = entry.split(b"\t", 1)
            path = name.decode("utf-8")
            if path.startswith("scripts/") or path in {
                    "DEVELOPMENT.md", "config/tooling-bundle.json", "config/tooling-tests.json"}:
                continue
            mode, kind, oid = identity.decode("ascii").split(" ")
            require(kind == "blob", "Focused original inventory has a non-blob product entry.")
            rows.append({"path": path, "git_object": oid, "mode": mode})
        return rows

    original = entries(FOCUSED_PRODUCT_SOURCE_SHA)
    reference = entries(FOCUSED_PRODUCT_REFERENCE_SHA)
    encoded = json.dumps(original, sort_keys=True, separators=(",", ":")).encode("utf-8")
    require(original == reference and len(original) == FOCUSED_PRODUCT_ENTRIES_COUNT and
            sha256_bytes(encoded) == FOCUSED_PRODUCT_ENTRIES_SHA256,
            "Focused original product differs across the complete non-tooling Git inventory.")
    return subprocess.check_output(["git", "rev-parse", FOCUSED_PRODUCT_SOURCE_SHA + "^{tree}"],
                                   cwd=repo, text=True).strip()


def verify_focused_harness_git(repo: Path, tooling_sha: str, artifacts: dict) -> None:
    """Bind the five staged top-level harness scripts to ordinary Git blobs."""
    names = {"launcher": "run-gui-regression.py", "builder": "test-windows-vm.py",
             "controller": "run-windows-vm-tests.ps1", "runner": "windows-vm-guest.ps1",
             "observer": "windows-vm-acceptance.ps1"}
    for role, name in names.items():
        path = "scripts/" + name
        tree = subprocess.check_output(["git", "ls-tree", tooling_sha, "--", path],
                                       cwd=repo, text=True).strip()
        match = re.fullmatch(r"(100644|100755) blob ([0-9a-f]{40})\t" + re.escape(path), tree)
        require(match is not None, "Focused harness is not one ordinary tracked Git blob: " + path)
        size = int(subprocess.check_output(["git", "cat-file", "-s", match.group(2)],
                                           cwd=repo, text=True).strip())
        require(0 <= size <= 8 * 1024 * 1024,
                "Focused harness Git blob exceeds its bound: " + path)
        source = subprocess.check_output(["git", "show", tooling_sha + ":" + path], cwd=repo)
        require(len(source) == size and sha256_bytes(source) == artifacts[role]["sha256"],
                "Focused harness differs from the selected tooling Git blob: " + path)


def verify_first_clear_product_inputs(repo: Path, manifest: dict) -> None:
    def entries(source: str) -> list[dict]:
        raw = subprocess.check_output(["git", "ls-tree", "-rz", "--full-tree", source], cwd=repo)
        result = []
        for entry in raw.split(b"\0"):
            if not entry:
                continue
            identity, name = entry.split(b"\t", 1)
            path = name.decode("utf-8")
            if path.startswith("scripts/") or path in {
                    "DEVELOPMENT.md", "config/tooling-bundle.json", "config/tooling-tests.json"}:
                continue
            mode, kind, oid = identity.decode("ascii").split(" ")
            require(kind == "blob", "First-clear product inventory has a non-blob entry.")
            result.append({"path": path, "git_object": oid, "mode": mode})
        return result
    original = entries(FIRST_CLEAR_PRODUCT_REFERENCE_SHA)
    current = entries(manifest["source_sha"])
    encoded = json.dumps(current, sort_keys=True, separators=(",", ":")).encode("utf-8")
    require(current == original and len(current) == 109 and
            sha256_bytes(encoded) == "ddec9417f39e08db6ede551ce7cd63b79673a82e03be16e49b5061dac6ba5c78" and
            manifest["product_inputs"] == {
                "reference_source_sha": FIRST_CLEAR_PRODUCT_REFERENCE_SHA,
                "entries_sha256": sha256_bytes(encoded), "entries_count": len(current)},
            "First-clear product/build inputs differ from the observed d37 source.")


def validate_first_clear_collection(run_root: Path, input_hash: str, failed: bool) -> dict[str, dict]:
    collection, _ = read_json(run_root, Path("collection.json"), "first-clear collection")
    collection = exact_keys(collection, {"schema_version", "run_id", "input_manifest_sha256", "files"},
                            "first-clear collection")
    require(int_equals(collection["schema_version"], 1) and
            collection["run_id"] == FIRST_CLEAR_RUN_ID and
            collection["input_manifest_sha256"] == input_hash,
            "First-clear collection identity differs.")
    rows = collection["files"]
    require(isinstance(rows, list) and 1 <= len(rows) <= 256, "First-clear file inventory is invalid.")
    files: dict[str, dict] = {}
    total = 0
    for index, row in enumerate(rows):
        row = exact_keys(row, {"relative_path", "bytes", "sha256"}, f"first-clear file {index}")
        relative = safe_relative(row["relative_path"], f"first-clear file {index}")
        name = relative.as_posix()
        require(name not in files and name != "run-result.json", "Duplicate first-clear collection entry.")
        expected_size = checked_int(row["bytes"], 0, MAX_ARTIFACT_BYTES, name)
        expected_hash = checked_digest(row["sha256"], name)
        data = read_bytes(run_root / "output", relative, MAX_ARTIFACT_BYTES, name)
        require(len(data) == expected_size and sha256_bytes(data) == expected_hash,
                f"First-clear raw file differs from its collection: {name}")
        files[name] = row
        total += len(data)
    require(total <= 32 * 1024 * 1024 and
            sum(name.endswith(".png") for name in files) <= 1,
            "First-clear diagnostic exceeds its 32 MiB/one-PNG cap.")
    mandatory = {"acceptance-result.json", "acceptance-observations.json", "transport.json",
                 "cleanup.json", "platform-preflight.json", "controller.stdout.txt", "controller.stderr.txt"}
    require(mandatory <= set(files), "First-clear diagnostic is missing a required raw file.")
    output = run_root / "output"
    require(output.is_dir() and not output.is_symlink(), "First-clear output is unsafe.")
    actual = set()
    for path in output.rglob("*"):
        relative = path.relative_to(output)
        if path.is_dir() and not path.is_symlink():
            continue
        ordinary_path(output, relative, MAX_ARTIFACT_BYTES, "first-clear output entry")
        actual.add(relative.as_posix())
    require(actual == set(files) | (set() if failed else {"run-result.json"}),
            "First-clear output differs from its complete file inventory.")
    return files


def validate_first_clear_run(root: Path, run_id: str, source_sha: str, repo: Path) -> dict:
    require(run_id == FIRST_CLEAR_RUN_ID, "First-clear run identity differs.")
    run_root = root / run_id
    require(run_root.is_dir() and not run_root.is_symlink(), "First-clear run directory is unsafe.")
    manifest, input_bytes = validate_input_manifest(run_root, source_sha)
    require(manifest["request"]["mode"] == FIRST_CLEAR_MODE and
            manifest["acceptance_profile_sha256"] == sha256_bytes(
                (repo / "config" / "vm-automated-v1.json").read_bytes()),
            "First-clear strict V1 source profile changed.")
    verify_first_clear_product_inputs(repo, manifest)
    input_hash = sha256_bytes(input_bytes)
    failed = not (run_root / "output" / "run-result.json").exists()
    files = validate_first_clear_collection(run_root, input_hash, failed)
    raw, raw_bytes = read_json(run_root / "output", Path("acceptance-result.json"), "first-clear observer")
    observations, observations_bytes = read_json(run_root / "output", Path("acceptance-observations.json"),
                                                  "first-clear observations")
    transport, _ = read_json(run_root / "output", Path("transport.json"), "first-clear transport")
    cleanup, _ = read_json(run_root / "output", Path("cleanup.json"), "first-clear cleanup")
    preflight, _ = read_json(run_root / "output", Path("platform-preflight.json"),
                             "first-clear platform preflight")
    preflight = exact_keys(preflight, {"schema_version", "run_id", "input_manifest_sha256",
        "phase", "source_sha", "application_sha256", "runner_sha256", "observer_sha256",
        "guest_platform"}, "first-clear platform preflight")
    artifacts = manifest["artifacts"]
    require(int_equals(preflight["schema_version"], 1) and preflight["run_id"] == run_id and
            preflight["input_manifest_sha256"] == input_hash and preflight["phase"] == "pre-launch" and
            preflight["source_sha"] == source_sha and
            preflight["application_sha256"] == artifacts["application"]["sha256"] and
            preflight["runner_sha256"] == artifacts["runner"]["sha256"] and
            preflight["observer_sha256"] == artifacts["observer"]["sha256"] and
            validate_guest_platform(preflight["guest_platform"], "first-clear guest") ==
            manifest["guest_preflight"],
            "First-clear prelaunch source, inputs, or guest identity differs.")
    require(isinstance(transport, dict) and transport.get("host_platform") == "Unix" and
            transport.get("vm_identity_kind") == manifest["guest_preflight"]["vm_identity_kind"] and
            transport.get("vm_identity_sha256") == manifest["guest_preflight"]["vm_identity_sha256"] and
            isinstance(transport.get("vm_id"), str) and
            re.fullmatch(r"[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}",
                         transport["vm_id"]) is not None and
            str(uuid.UUID(transport["vm_id"])) == transport["vm_id"] and
            sha256_bytes(transport["vm_id"].encode("ascii")) == transport["vm_identity_sha256"] and
            transport.get("status") == "collected",
            "First-clear collected transport differs from authenticated preflight identity.")
    require(files["acceptance-result.json"]["sha256"] == sha256_bytes(raw_bytes) and
            files["acceptance-observations.json"]["sha256"] == sha256_bytes(observations_bytes) and
            isinstance(raw, dict) and isinstance(observations, dict) and
            raw.get("observations") == {"file": "acceptance-observations.json",
                                        "sha256": sha256_bytes(observations_bytes)} and
            typed_equal(raw.get("acceptance_observations"), observations) and
            typed_equal(nested(raw, "assertions", "scenario"), observations.get("scenario")),
            "First-clear observer does not bind collected scenario bytes.")
    scenario = observations.get("scenario")
    require(isinstance(scenario, dict) and
            raw.get("source_sha") == source_sha and
            nested(raw, "application", "sha256") == artifacts["application"]["sha256"] and
            raw.get("runner_sha256") == artifacts["runner"]["sha256"] and
            raw.get("acceptance_script_sha256") == artifacts["observer"]["sha256"] and
            nested(raw, "assertions", "scope") == FIRST_CLEAR_SCOPE and
            scenario.get("mode") == FIRST_CLEAR_MODE and
            typed_equal(scenario.get("plan"), FIRST_CLEAR_PLAN) and
            scenario.get("executable_sha256") == artifacts["application"]["sha256"],
            "First-clear source, product, or distinct plan binding differs.")
    environment = scenario.get("environment")
    require(isinstance(environment, dict) and
            nested(environment, "physical_screen", "width") == 1366 and
            nested(environment, "physical_screen", "height") == 768 and
            environment.get("hwnd_dpi") == 96 and
            environment.get("text_scale_factor_percent") == 100 and
            nested(environment, "main_window", "process_id") == scenario.get("process_id") and
            nested(scenario, "startup", "empty_grid") is True and
            nested(scenario, "startup", "main_hwnd_bound") is True and
            nested(scenario, "startup", "import_command_enabled") is True,
            "First-clear observed display, startup, or process binding differs.")
    ordinary = scenario.get("ordinary_representatives")
    preview = scenario.get("full_preview_rows")
    require(ordinary == [{"index": index, "name": f"ordinary-{index:05d}.txt"}
                         for index in (0, 4999, 9999)] and
            preview == [{"index": index, "source": f"ordinary-{index:05d}.txt",
                         "prefixed": f"sample-ordinary-{index:05d}.txt",
                         "reset": f"ordinary-{index:05d}.txt"}
                        for index in (0, 2499, 4999, 7499, 9999)],
            "First-clear fixed ordinary fixture or preview/reset observations differ.")
    timings = scenario.get("timings")
    require(isinstance(timings, list) and len(timings) == 4 and
            [row.get("id") for row in timings if isinstance(row, dict)] ==
            ["ordinary-100", "ordinary-1000", "ordinary-10000", "full-preview"] and
            [row.get("rows") for row in timings] == [100, 1000, 10000, 10000] and
            [row.get("observed_rows") for row in timings] == [100, 1000, 10000, 10000] and
            timings[2].get("batch_rows") == [2250, 2250, 2250, 2250] and
            isinstance(timings[2].get("batch_command_ready_after_rows_ms"), list) and
            len(timings[2]["batch_command_ready_after_rows_ms"]) == 4 and
            all(type(row.get("elapsed_ms")) in (int, float) and
                math.isfinite(row["elapsed_ms"]) and 0 < row["elapsed_ms"] < 600000
                for row in timings),
            "First-clear completed pre-command import/preview timing sequence differs.")
    samples = scenario.get("partial_samples") if failed else scenario.get("samples")
    prefix_phases = ["empty-idle", "ordinary-100", "ordinary-1000", "ordinary-10000",
                     "single-row", "full-preview"]
    phase_order = prefix_phases if failed else prefix_phases + ["post"]
    require(isinstance(samples, list) and 6 <= len(samples) <= 3000 and
            all(isinstance(row, dict) and row.get("phase") in phase_order and
                type(row.get("elapsed_ms")) in (int, float) and
                math.isfinite(row["elapsed_ms"]) and 0 <= row["elapsed_ms"] <= 600000
                for row in samples) and
            [phase for phase in prefix_phases if any(row["phase"] == phase for row in samples)] == prefix_phases and
            [phase_order.index(row["phase"]) for row in samples] == sorted(
                phase_order.index(row["phase"]) for row in samples) and
            max(row["elapsed_ms"] for row in samples if row["phase"] == "empty-idle") -
            min(row["elapsed_ms"] for row in samples if row["phase"] == "empty-idle") >= 29000,
            "First-clear retained samples do not cover the fixed idle/import/preview prefix.")
    screenshots = raw.get("screenshots")
    require(isinstance(screenshots, list) and len(screenshots) == 1 and
            screenshots[0].get("file") == "performance-empty.png" and
            screenshots[0].get("sha256") == files.get("performance-empty.png", {}).get("sha256"),
            "First-clear original empty-idle screenshot is unbound.")
    first = scenario.get("first_clear")
    sends = scenario.get("command_sends")
    first_keys = {"schema_version", "stage", "command_id", "process_id", "main_handle",
                  "pre_clear_rows", "preview_reset", "post_clear_rows", "native_identity",
                  "polls", "poll_status", "poll_elapsed_ms"}
    require(isinstance(first, dict) and set(first) == first_keys |
            ({"poll_error_type"} if first.get("poll_status") == "observer-error" else set()) and
            int_equals(first.get("schema_version"), 1) and
            int_equals(first.get("command_id"), 32782) and
            first.get("preview_reset") == [f"ordinary-{index:05d}.txt"
                                           for index in (0, 2499, 4999, 7499, 9999)] and
            int_equals(first.get("pre_clear_rows"), 10000) and
            isinstance(sends, list) and len(sends) == 1 and
            sends[0].get("command_id") == 32782 and
            sends[0].get("scenario_phase") == "full-preview-clear",
            "First-clear diagnostic must contain exactly one original clear command.")
    identity = first.get("native_identity")
    require(isinstance(identity, dict) and set(identity) == {
                "process_id", "creation_filetime", "main_handle", "list_handle",
                "main_thread_id", "list_thread_id", "main_class", "list_class",
                "list_parent", "list_control_id"} and
            all(type(identity[name]) is int and identity[name] > 0 for name in
                ("process_id", "creation_filetime", "main_handle", "list_handle",
                 "main_thread_id", "list_thread_id", "list_parent")) and
            type(identity["list_control_id"]) is int and
            identity["main_class"] == "DarkReNamerWindow" and
            identity["list_class"] == "SysListView32" and
            identity["list_parent"] == identity["main_handle"] and
            identity["list_control_id"] == 1000 and
            identity["process_id"] == scenario.get("process_id") == first.get("process_id") and
            identity["main_handle"] == first.get("main_handle") ==
            nested(environment, "main_window", "hwnd") and
            identity["main_thread_id"] == identity["list_thread_id"] and
            type(scenario.get("process_start_utc_ticks")) is int and
            identity["creation_filetime"] + 504911232000000000 ==
            scenario["process_start_utc_ticks"],
            "First-clear native process or original HWND identity differs.")
    lifecycles = raw.get("process_lifecycles")
    jobs = raw.get("process_job_cleanup")
    require(isinstance(lifecycles, list) and len(lifecycles) == 1 and
            isinstance(jobs, list) and len(jobs) == 1 and
            nested(lifecycles[0], "process_lifecycle", "pid") == identity["process_id"] and
            nested(lifecycles[0], "process_lifecycle", "start_time_utc_ticks") ==
            str(scenario["process_start_utc_ticks"]) and
            nested(lifecycles[0], "process_lifecycle", "executable_sha256") ==
            artifacts["application"]["sha256"] and
            nested(lifecycles[0], "process_lifecycle", "start_observed") is True and
            jobs[0].get("pid") == identity["process_id"] and
            jobs[0].get("process_start_time_utc_ticks") ==
            str(scenario["process_start_utc_ticks"]),
            "First-clear native creation lifetime is not bound to the owned Job ledger.")
    observer_process = transport.get("observer_process") if isinstance(transport, dict) else None
    require(isinstance(observer_process, dict) and observer_process.get("state") == "exited" and
            type(observer_process.get("exit_code")) is int and
            isinstance(cleanup, dict) and cleanup.get("run_id") == run_id and
            cleanup.get("input_manifest_sha256") == input_hash and
            type(cleanup.get("controller_exit_code")) is int,
            "First-clear actual process or cleanup receipt is absent.")
    if failed:
        require(raw.get("status") == "failed" and
                raw.get("failure_reason") == "gui_regression_observer_failed" and
                sends[0].get("status") == "timeout" and
                int_equals(sends[0].get("error_code"), 1460) and
                int_equals(sends[0].get("native_return"), 0) and
                type(sends[0].get("elapsed_ms")) in (int, float) and
                5000 <= sends[0]["elapsed_ms"] <= 10000 and
                observer_process["exit_code"] != 0 and cleanup["controller_exit_code"] != 0,
                "First-clear timeout must remain a real failed command and process exit.")
        polls = first.get("polls")
        require(isinstance(polls, list) and len(polls) <= 50 and
                first.get("post_clear_rows") is None and first.get("stage") == "send-failed" and
                first.get("poll_status") in {"budget-exhausted", "poll-limit", "identity-unknown", "observer-error"},
                "First-clear timeout passive observation is incomplete or misclassified.")
        prior_elapsed = -1
        prior_index = -1
        polls_fully_bound = True
        for poll in polls:
            require(isinstance(poll, dict) and set(poll) == {
                        "index", "elapsed_ms", "status", "creation_filetime", "count_status",
                        "count_error", "count_elapsed_ms", "row_count", "response_status",
                        "response_error", "response_elapsed_ms"} and
                    type(poll["index"]) is int and prior_index < poll["index"] < 50 and
                    type(poll["elapsed_ms"]) is int and prior_elapsed <= poll["elapsed_ms"] <= 600000 and
                    poll["status"] in {"identity-bound", "identity-drift", "identity-unavailable"} and
                    poll["count_status"] in {"returned", "failed", "invalid-result", "not-run"} and
                    poll["response_status"] in {"returned", "failed", "not-run"} and
                    type(poll["count_error"]) is int and type(poll["response_error"]) is int and
                    type(poll["count_elapsed_ms"]) in (int, float) and
                    type(poll["response_elapsed_ms"]) in (int, float) and
                    math.isfinite(poll["count_elapsed_ms"]) and
                    math.isfinite(poll["response_elapsed_ms"]) and
                    0 <= poll["count_elapsed_ms"] <= 600000 and
                    0 <= poll["response_elapsed_ms"] <= 600000 and
                    (poll["row_count"] is None or
                     (poll["status"] == "identity-bound" and poll["count_status"] == "returned" and
                      type(poll["row_count"]) is int and 0 <= poll["row_count"] <= 10000)) and
                    (poll["status"] != "identity-bound" or
                     poll["creation_filetime"] == identity["creation_filetime"]),
                    "First-clear passive poll identity, count, or bounds differ.")
            polls_fully_bound = polls_fully_bound and poll["status"] == "identity-bound"
            prior_elapsed, prior_index = poll["elapsed_ms"], poll["index"]
        require(type(first.get("poll_elapsed_ms")) is int and
                0 <= first["poll_elapsed_ms"] <= 600000,
                "First-clear monotonic poll budget is unavailable.")
        closure = first_clear_text_scale_restored(observations) and all(cleanup.get(key) is True for key in
                      ("fixture", "process", "guest", "desktop_restore", "text_scale_restore"))
        job = jobs[0]
        job_closed = job.get("job_empty") is True and job.get("job_closed") is True and \
            job.get("capture_complete") is True and job.get("status") == "clean" and \
            int_equals(job.get("active_processes_at_close"), 0) and \
            (job.get("forced_termination") is not True or
             (type(job.get("primary_process_active_at_stop")) is bool and
              type(job.get("termination_exit_code")) is int))
        closure = closure and raw.get("process_cleanup") is True and job_closed and \
            cleanup.get("status") == "passed" and transport.get("guest_cleanup") is True
        if closure:
            try:
                verify_controller_cleanup(transport.get("raw_cleanup"), profile_id=V1_PROFILE_ID)
            except EvidenceError:
                closure = False
        complete_window = len(polls) == 50 and prior_index == 49 and polls_fully_bound and \
            first["poll_elapsed_ms"] <= 10000 and all(row["elapsed_ms"] <= 10000 for row in polls) and \
            first["poll_status"] == "poll-limit"
        return {"run_id": run_id, "status": "failure-observed" if closure and complete_window else "incomplete",
                "timeout_observed": True,
                "command_status": "timeout", "observer_exit_code": observer_process["exit_code"],
                "controller_exit_code": cleanup["controller_exit_code"],
                "resource_cleanup": "passed" if closure else "incomplete",
                "passive_poll_count": len(polls), "passive_window_complete": complete_window,
                "max_count_wall_ms": max((row["count_elapsed_ms"] for row in polls), default=None),
                "max_response_wall_ms": max((row["response_elapsed_ms"] for row in polls), default=None),
                "final_row_count": (polls[-1]["row_count"] if complete_window and
                                    polls[-1]["count_status"] == "returned" else None),
                "performance_acceptance": "not-run"}
    require(raw.get("status") == "review_required" and
            sends[0].get("status") == "success" and first.get("stage") == "verified-empty" and
            first.get("polls") == [] and first.get("poll_status") == "not-started" and
            int_equals(first.get("poll_elapsed_ms"), 0) and
            int_equals(first.get("post_clear_rows"), 0) and observer_process["exit_code"] == 0 and
            cleanup["controller_exit_code"] == 0 and cleanup.get("status") == "passed" and
            first_clear_text_scale_restored(observations),
            "Within-deadline first clear lacks a successful diagnostic result.")
    validate_cleanup(run_root, input_hash)
    validate_collection(run_root, input_hash)
    validate_performance_lifecycle(lifecycles, scenario, artifacts["application"]["sha256"])
    require(raw.get("process_cleanup") is True and raw.get("guest_cleanup") is True and
            jobs[0].get("job_empty") is True and jobs[0].get("job_closed") is True and
            jobs[0].get("capture_complete") is True and jobs[0].get("status") == "clean" and
            int_equals(jobs[0].get("active_processes_at_close"), 0) and
            jobs[0].get("forced_termination") is False,
            "Within-deadline first-clear Job did not close after normal process exit.")
    verify_controller_cleanup(transport.get("raw_cleanup"), profile_id=V1_PROFILE_ID)
    return {"run_id": run_id, "status": "observed-within-deadline",
            "command_status": "success", "performance_acceptance": "not-run"}


def validate_focused_clear_run(root: Path, run_id: str, source_sha: str,
                               tooling_repo: Path) -> dict:
    require(run_id == FOCUSED_CLEAR_RUN_ID, "Focused clear run id is invalid.")
    run_root = root / run_id
    require(run_root.is_dir() and not run_root.is_symlink(),
            "Focused clear run directory is missing or unsafe.")
    manifest, input_bytes = validate_input_manifest(run_root, source_sha)
    require(manifest["request"]["mode"] == FOCUSED_CLEAR_MODE,
            "Focused clear request mode is missing.")
    record_path = Path("inputs/tooling-record.json")
    record, _ = read_json(run_root, record_path, "focused tooling record")
    roles = tuple(row["role"] for row in record.get("modules", []))
    require({"vm-launcher", "powershell-controller-entry", "powershell-ui-entry",
             "powershell-guest-entry"}.issubset(roles) and
            record == {"schema_version": 1, **trusted_tooling_inventory(tooling_repo, manifest["tooling_source_sha"], roles)} and
            set(staged_tooling_files(run_root / "inputs")) ==
                {RECORD_NAME, "tooling-bundle.json", *(row["file"] for row in record["modules"])} and
            subprocess.check_output(["git", "rev-parse", "HEAD^{tree}"], cwd=tooling_repo,
                                    text=True).strip() == manifest["tooling_source_tree"] and
            verify_focused_product_inventory(tooling_repo) == manifest["source_tree"],
            "Focused current tooling closure or original product tree differs.")
    verify_focused_harness_git(tooling_repo, manifest["tooling_source_sha"], manifest["artifacts"])
    input_hash = sha256_bytes(input_bytes)
    _, cleanup_bytes = validate_cleanup(run_root, input_hash)
    _, collection_bytes, files = validate_collection(run_root, input_hash)
    require(sum(row["bytes"] for row in files.values()) <= 32 * 1024 * 1024 and
            {name for name in files if name.endswith(".png")} == {"performance-empty.png"},
            "Focused clear exceeds its 32 MiB/one-PNG output budget.")
    _, postlaunch = validate_platform_preflight(run_root, manifest, input_hash)
    result, _ = read_json(run_root / "output", Path("run-result.json"), "focused result")
    result = exact_keys(result, {"schema_version", "diagnostic", "run_id", "input_manifest_sha256",
        "collection_sha256", "cleanup_sha256", "source_sha", "application_sha256",
        "observer_sha256", "observer_result_sha256", "status", "exit_code"}, "focused result")
    artifacts = manifest["artifacts"]
    require(int_equals(result["schema_version"], 1) and
            result["diagnostic"] == FOCUSED_CLEAR_MODE and result["run_id"] == run_id and
            result["input_manifest_sha256"] == input_hash and
            result["collection_sha256"] == sha256_bytes(collection_bytes) and
            result["cleanup_sha256"] == sha256_bytes(cleanup_bytes) and
            result["source_sha"] == source_sha and
            result["application_sha256"] == artifacts["application"]["sha256"] and
            result["observer_sha256"] == artifacts["observer"]["sha256"] and
            result["status"] == "review_required" and int_equals(result["exit_code"], 0),
            "Focused result binding or terminal status differs.")
    transport = validate_transport_exit(run_root, files, 0)
    verify_controller_cleanup(transport.get("raw_cleanup"), profile_id=V1_PROFILE_ID)
    raw, raw_bytes = read_json(run_root / "output", Path("acceptance-result.json"),
                               "focused observer")
    observations, observation_bytes = read_json(run_root / "output",
        Path("acceptance-observations.json"), "focused observations")
    require(result["observer_result_sha256"] == sha256_bytes(raw_bytes) ==
            files["acceptance-result.json"]["sha256"] and
            sha256_bytes(observation_bytes) == files["acceptance-observations.json"]["sha256"] and
            raw.get("observations") == {"file": "acceptance-observations.json",
                                        "sha256": sha256_bytes(observation_bytes)} and
            typed_equal(raw.get("acceptance_observations"), observations) and
            typed_equal(nested(raw, "assertions", "scenario"), observations.get("scenario")),
            "Focused observer observations are not bound to protected bytes.")
    require(int_equals(raw.get("schema_version"), 2) and
            "source_sha" not in raw and
            raw.get("lane") == FOCUSED_PRESERVED_LANE and
            raw.get("product") == read_json(run_root, Path(manifest["bundle_manifest"]["file"]),
                                             "focused active bundle")[0]["product"] and
            raw.get("harness") == read_json(run_root, Path(manifest["bundle_manifest"]["file"]),
                                             "focused active bundle")[0]["harness"] and
            raw.get("observer_role") == "ui" and
            nested(raw, "application", "sha256") == artifacts["application"]["sha256"] and
            raw.get("runner_sha256") == artifacts["runner"]["sha256"] and
            raw.get("acceptance_script_sha256") == artifacts["observer"]["sha256"] and
            raw.get("status") == "review_required" and
            nested(raw, "assertions", "overall") == "passed" and
            nested(raw, "assertions", "scope") == FOCUSED_CLEAR_SCOPE and
            raw.get("process_cleanup") is True and raw.get("guest_cleanup") is True and
            nested(raw, "keyboard", "status") == "not_run" and
            nested(raw, "accessibility", "status") == "not_run" and
            nested(raw, "capture", "status") == "passed",
            "Focused observer source, scope, or cleanup differs.")
    scenario = observations.get("scenario")
    require(isinstance(scenario, dict) and scenario.get("mode") == FOCUSED_CLEAR_MODE and
            scenario.get("appearance") == "light" and
            scenario.get("executable_sha256") == artifacts["application"]["sha256"] and
            type(scenario.get("executable_bytes")) is int and scenario["executable_bytes"] > 0 and
            int_equals(scenario.get("process_id"), postlaunch["target"]["process_id"]) and
            nested(scenario, "environment", "main_window", "process_id") == scenario["process_id"] and
            nested(scenario, "environment", "hwnd_dpi") == 96 and
            nested(scenario, "environment", "text_scale_factor_percent") == 100,
            "Focused product, PID, or display identity differs.")
    validate_performance_lifecycle(raw.get("process_lifecycles"), scenario,
                                   artifacts["application"]["sha256"])
    captures = raw.get("screenshots")
    require(isinstance(captures, list) and len(captures) == 1 and
            captures[0].get("file") == "performance-empty.png" and
            captures[0].get("sha256") == files["performance-empty.png"]["sha256"],
            "Focused empty-idle PNG is missing or unbound.")
    metrics = validate_focused_clear_metrics(scenario)
    return {"run_id": run_id, "source_sha": source_sha,
            "application_sha256": artifacts["application"]["sha256"],
            "bundle_mode": "preserved-product-current-tooling", "process_id": scenario["process_id"],
            "observation": metrics, "full_four_run_regression": "not-run",
            "performance_batch": "not-run", "release_campaign": "not-run"}


def validate_owned_performance_desktop(run_root: Path, files: dict[str, dict],
                                       manifest: dict, transport: dict, owned: dict) -> str:
    documents = {}
    for leaf in ("desktop-lease.json", "desktop-start-response.json", "desktop-stop-response.json"):
        require(leaf in files and files[leaf]["bytes"] <= 64 * 1024,
                f"Owned performance indexed {leaf} is unavailable.")
        value, data = read_json(run_root / "output", Path(leaf), f"owned performance {leaf}")
        require(files[leaf]["bytes"] == len(data) and
                files[leaf]["sha256"] == sha256_bytes(data),
                f"Owned performance {leaf} differs from indexed bytes.")
        documents[leaf] = value
    lease, start, stop = (documents[name] for name in
                          ("desktop-lease.json", "desktop-start-response.json", "desktop-stop-response.json"))
    lease_id = lease.get("lease_id")
    desktop = manifest["request"]["desktop"]
    require(type(lease_id) is str and re.fullmatch(r"[0-9a-f]{32}", lease_id) is not None and
            transport.get("desktop_lease_id") == start.get("leaseId") == stop.get("leaseId") == lease_id and
            start.get("status") == "ready" and stop.get("status") == "stopped" and
            stop.get("lifecycleStatus") == "closed" and
            type(start.get("processId")) is int and start["processId"] > 0 and
            stop.get("processId") == start["processId"] and
            start.get("expectedGuestSid") == owned["runner_sid"] and
            start.get("expectedDpi") == lease.get("expected_dpi") == desktop["dpi"] and
            start.get("expectedDesktopWidth") == lease.get("requested_width") == desktop["width"] and
            start.get("expectedDesktopHeight") == lease.get("requested_height") == desktop["height"] and
            lease.get("mode") == "managed-rdp" and lease.get("start_status") == "ready" and
            lease.get("stop_status") == "stopped" and lease.get("cleanup_observed") is True and
            lease.get("requested_scale") == 100,
            "Owned performance actual managed desktop lease did not stop with its bound identity.")
    return lease_id


def validate_owned_performance_transport(run_root: Path, files: dict[str, dict], manifest: dict,
                                         raw: dict, scenario: dict, postlaunch: dict,
                                         *, picker: bool = False,
                                         gui_apply: bool = False) -> dict:
    transport = validate_transport_exit(run_root, files, 0)
    cleanup = verify_controller_cleanup(transport.get("raw_cleanup"), profile_id=V2_PROFILE_ID,
                                        profile_sha256=manifest["acceptance_profile_sha256"])
    validate_current_protected_transport(manifest, transport)
    owned = cleanup["owned_resource_evidence"]
    jobs = raw.get("process_job_cleanup")
    require(type(jobs) is list and len(jobs) == 1 and
            typed_equal(jobs, owned["process_job_cleanup"]) and
            typed_equal(raw.get("observer_lifecycle"), owned["task_execution"]["observer_lifecycle"]),
            "Owned performance must bind one candidate Job and the raw observer lifetime.")
    lifecycle_rows = raw.get("process_lifecycles")
    require(type(lifecycle_rows) is list and len(lifecycle_rows) == 1 and
            type(lifecycle_rows[0]) is dict and set(lifecycle_rows[0]) == {"process_lifecycle"},
            "Owned performance must retain one candidate lifecycle.")
    lifecycle = exact_keys(lifecycle_rows[0]["process_lifecycle"], {
        "pid", "session_id", "start_time_utc_ticks", "creation_filetime", "executable_path",
        "executable_sha256", "start_observed", "exit_observed", "exit_method", "exit_code",
    }, "owned performance process lifecycle")
    native = exact_keys(scenario.get("native_process_lifetime"), {
        "pid", "creation_filetime", "checkpoints", "terminal_exit_filetime",
    }, "owned performance native lifetime")
    pid = lifecycle["pid"]
    filetime = native["creation_filetime"]
    ticks = lifecycle["start_time_utc_ticks"]
    require(type(pid) is int and 0 < pid <= 0xFFFFFFFF and
            type(filetime) is int and 0 < filetime < 2**63 and
            type(native["pid"]) is int and native["pid"] == pid and
            type(lifecycle["creation_filetime"]) is int and lifecycle["creation_filetime"] == filetime and
            type(ticks) is str and re.fullmatch(r"[1-9][0-9]{0,18}", ticks) is not None and
            int(ticks) == filetime + 504_911_232_000_000_000 and
            type(scenario.get("process_start_utc_ticks")) is int and
            scenario["process_start_utc_ticks"] == int(ticks) and
            scenario["process_id"] == postlaunch["target"]["process_id"] == pid and
            lifecycle["session_id"] == owned["runner_session_id"] and
            lifecycle["executable_sha256"] == manifest["artifacts"]["application"]["sha256"] and
            lifecycle["start_observed"] is True and lifecycle["exit_observed"] is True and
            lifecycle["exit_method"] == "normal-close" and type(lifecycle["exit_code"]) is int and
            lifecycle["exit_code"] == 0 and
            type(native["terminal_exit_filetime"]) is int and
            native["terminal_exit_filetime"] > filetime,
            "Owned performance native candidate lifetime or normal exit is unbound.")
    checkpoints = native["checkpoints"]
    require(type(checkpoints) is list and [row.get("phase") if type(row) is dict else None
                                               for row in checkpoints] ==
            (["pre-work"] if gui_apply else ["pre-work", "idle", "post"] if picker else
             ["pre-work", "idle", "ordinary-10000", "post"]) and
            all(type(row.get("creation_filetime")) is int and row["creation_filetime"] == filetime
                for row in checkpoints),
            "Owned performance same-handle lifetime checkpoints are incomplete.")
    verify_process_job_cleanup(jobs, expected_processes=[(pid, int(ticks))])
    require(owned["declared_processes"] == [{"pid": pid, "start_time_utc_ticks": ticks}] and
            owned["task_execution"]["terminal"] is True and
            owned["task_execution"]["exit_code"] == 0,
            "Owned performance process declaration or observer task differs.")
    lease_id = validate_owned_performance_desktop(run_root, files, manifest, transport, owned)
    ambient = {
        phase: {"processes": cleanup[processes], "tasks": cleanup[tasks]}
        for phase, processes, tasks in (
            ("before", "unexpected_runner_processes", "unexpected_runner_tasks"),
            ("after_intervention", "unexpected_runner_processes_after_intervention",
             "unexpected_runner_tasks_after_intervention"),
            ("after_delete", "unexpected_runner_processes_after_delete",
             "unexpected_runner_tasks_after_delete"))
    }
    return {"owned_cleanup": "owned-clean", "desktop_lease_id": lease_id,
            "ambient_delta_counts": {
                phase: {kind: len(rows) for kind, rows in ledger.items()}
                for phase, ledger in ambient.items()},
            "ambient_delta_ledger": ambient}


def validate_picker_collection(run_root: Path, input_hash: str, failed: bool) -> dict[str, dict]:
    """Read a bounded original inventory even when the observer failed before capture."""
    collection, _ = read_json(run_root, Path("collection.json"), "picker collection")
    collection = exact_keys(collection, {"schema_version", "run_id", "input_manifest_sha256", "files"},
                            "picker collection")
    custom = run_root.name == CUSTOM_RUN_ID
    capture = "custom-100-after.png" if custom else "picker-100-after.png"
    require(int_equals(collection["schema_version"], 1) and
            collection["run_id"] == run_root.name and
            collection["input_manifest_sha256"] == input_hash,
            "Picker collection identity differs.")
    rows = collection["files"]
    require(isinstance(rows, list) and 1 <= len(rows) <= 256, "Picker collection inventory is invalid.")
    files = {}
    total = 0
    for index, row in enumerate(rows):
        row = exact_keys(row, {"relative_path", "bytes", "sha256"}, f"picker file {index}")
        name = safe_relative(row["relative_path"], f"picker file {index}").as_posix()
        require(name not in files and name != "run-result.json", "Picker collection is duplicated.")
        data = read_bytes(run_root / "output", Path(name), MAX_ARTIFACT_BYTES, name)
        require(len(data) == checked_int(row["bytes"], 0, MAX_ARTIFACT_BYTES, name) and
                sha256_bytes(data) == checked_digest(row["sha256"], name),
                f"Picker collected bytes differ: {name}")
        if name.endswith(".png"):
            require(data.startswith(b"\x89PNG\r\n\x1a\n"), "Picker PNG signature is invalid.")
        files[name] = row
        total += len(data)
    require(total <= 32 * 1024 * 1024 and
            {name for name in files if name.endswith(".png")} <= {capture} and
            (failed or capture in files),
            "Picker output exceeds its 32 MiB/one-PNG envelope.")
    require({"acceptance-result.json", "acceptance-observations.json", "transport.json",
             "cleanup.json", "platform-preflight.json", "controller.stdout.txt",
             "controller.stderr.txt"} <= set(files), "Picker original evidence is missing.")
    output = run_root / "output"
    require(output.is_dir() and not output.is_symlink(), "Picker output directory is unsafe.")
    actual = set()
    for path in output.rglob("*"):
        relative = path.relative_to(output)
        if path.is_dir() and not path.is_symlink():
            continue
        ordinary_path(output, relative, MAX_ARTIFACT_BYTES, "picker output entry")
        actual.add(relative.as_posix())
    require(actual == set(files) | (set() if failed else {"run-result.json"}),
            "Picker output differs from original collection.")
    return files


def validate_picker_run(root: Path, run_id: str, source_sha: str, repo: Path) -> dict:
    require(run_id in {PICKER_RUN_ID, CUSTOM_RUN_ID}, "Popup run ID differs.")
    custom = run_id == CUSTOM_RUN_ID
    mode = CUSTOM_MODE if custom else PICKER_MODE
    scope = CUSTOM_SCOPE if custom else PICKER_SCOPE
    plan = CUSTOM_PLAN if custom else PICKER_PLAN
    plan_key = "custom_input_plan" if custom else "picker_identity_plan"
    capture = "custom-100-after.png" if custom else "picker-100-after.png"
    run_root = root / run_id
    require(run_root.is_dir() and not run_root.is_symlink(), "Picker run directory is unsafe.")
    manifest, input_bytes = validate_input_manifest(
        run_root, source_sha, expected_profile_sha256=OWNED_PERFORMANCE_PROFILE_SHA256)
    require(manifest["request"]["mode"] == mode and
            typed_equal(manifest["request"][plan_key], plan),
            "Popup source-bound request differs.")
    schema_version = selected_picker_failure_schema(repo, source_sha)
    require(not custom or schema_version == 3,
            "Custom input observation requires source-selected popup schema 3.")
    input_hash = sha256_bytes(input_bytes)
    failed = not (run_root / "output" / "run-result.json").exists()
    files = validate_picker_collection(run_root, input_hash, failed)
    has_failed_postlaunch = failed and "platform-postlaunch.json" in files
    if has_failed_postlaunch:
        require(custom, "Failed picker postlaunch identity is present without a qualified target.")
    artifacts = manifest["artifacts"]
    _, postlaunch = validate_platform_preflight(run_root, manifest, input_hash,
                                               require_postlaunch=not failed or has_failed_postlaunch)
    raw, raw_bytes = read_json(run_root / "output", Path("acceptance-result.json"), "picker observer")
    observations, observation_bytes = read_json(run_root / "output", Path("acceptance-observations.json"),
                                                "picker observations")
    require(files["acceptance-result.json"]["sha256"] == sha256_bytes(raw_bytes) and
            files["acceptance-observations.json"]["sha256"] == sha256_bytes(observation_bytes) and
            raw.get("observations") == {"file": "acceptance-observations.json",
                                        "sha256": sha256_bytes(observation_bytes)} and
            typed_equal(raw.get("acceptance_observations"), observations) and
            typed_equal(nested(raw, "assertions", "scenario"), observations.get("scenario")) and
            raw.get("source_sha") == source_sha and
            nested(raw, "application", "sha256") == artifacts["application"]["sha256"] and
            raw.get("runner_sha256") == artifacts["runner"]["sha256"] and
            raw.get("acceptance_script_sha256") == artifacts["observer"]["sha256"] and
            (failed or nested(raw, "assertions", "scope") == scope),
            "Picker observer identity or protected observations differ.")
    scenario = observations.get("scenario")
    require(isinstance(scenario, dict) and scenario.get("mode") == mode and
            typed_equal(scenario.get("plan"), plan) and
            scenario.get("executable_sha256") == artifacts["application"]["sha256"] and
            (failed or int_equals(scenario.get("process_id"), postlaunch["target"]["process_id"])) and
            nested(scenario, "environment", "main_window", "process_id") == scenario["process_id"] and
            nested(scenario, "environment", "hwnd_dpi") == 96 and
            nested(scenario, "environment", "text_scale_factor_percent") == 100,
            "Picker process, display, or fixed workload differs.")
    require((scenario.get("popup_diagnostic_schema_version") == schema_version if schema_version in {2, 3} else
             "popup_diagnostic_schema_version" not in scenario),
            "Picker popup schema marker differs from selected source.")
    main_handle = checked_int(nested(scenario, "environment", "main_window", "hwnd"),
                              1, 2**63 - 1, "picker main HWND")
    start_ticks = checked_int(scenario.get("process_start_utc_ticks"), 1, 2**63 - 1,
                              "picker process start")
    timeline = exact_keys(scenario.get("response_timeline"),
                          {"schema_version", "qpc_frequency", "events"}, "picker response timeline")
    require(int_equals(timeline["schema_version"], 1), "Picker response timeline schema differs.")
    frequency = checked_int(timeline["qpc_frequency"], 1, 10**10, "picker QPC frequency")
    events = timeline["events"]
    require(isinstance(events, list) and len(events) <= (15 if custom else 6),
            "Popup boundary count exceeds its fixed diagnostic.")
    expected_boundaries = ([('ordinary-100', step) for step in PERFORMANCE_IMPORT_BOUNDARIES] +
                           [('full-preview', step) for step in PERFORMANCE_PREVIEW_BOUNDARIES[:5]] +
                           [('custom-cancel', step) for step in
                            ('prompt_request', 'prompt_found', 'cancel_invoke', 'prompt_closed')]
                           if custom else
                           [('ordinary-100', step) for step in PERFORMANCE_IMPORT_BOUNDARIES])
    previous = 0
    for index, event in enumerate(events):
        event = exact_keys(event, {"operation", "step", "ticks", "window_handle"},
                           f"picker boundary {index}")
        require((event["operation"], event["step"]) == expected_boundaries[index],
                "Popup boundaries are reordered or incomplete.")
        tick = checked_int(event["ticks"], 1, 2**63 - 1, "picker boundary QPC")
        require(tick > previous, "Picker boundary QPC regressed.")
        previous = tick
        handle = checked_int(event["window_handle"], 0, 2**63 - 1, "picker boundary HWND")
        require((handle > 0) == (event["step"] in {"picker_found", "open_invoke", "dialog_closed",
                                                "prompt_found", "commit_invoke", "cancel_invoke",
                                                "prompt_closed"}),
                "Popup boundary HWND is missing.")
    if len(events) >= 3:
        require(events[1]["window_handle"] == events[2]["window_handle"],
                "Picker found and invoked HWND identities differ.")
    if len(events) >= 4:
        require(events[2]["window_handle"] == events[3]["window_handle"],
                "Picker invoked and closed HWND identities differ.")
    if custom and len(events) >= 15:
        require(events[7]["window_handle"] == events[8]["window_handle"] ==
                events[9]["window_handle"] > 0 and
                events[12]["window_handle"] == events[13]["window_handle"] ==
                events[14]["window_handle"] > 0,
                "Custom input prompt handles or retirement sequence differ.")
    failure = scenario.get("sampler_failure")
    post_stop = scenario.get("post_stop_failure") if custom else None
    transfer = scenario.get("sample_transfer_failure") if custom else None
    unverified_transfer = custom and failed and transfer is not None
    retained_complete = custom and failed and failure is None and isinstance(scenario.get("samples"), list)
    samples = ([] if unverified_transfer else
               scenario.get("samples") if retained_complete or not failed else
               scenario.get("partial_samples"))
    require(isinstance(samples, list) and
            (len(samples) == 0 if unverified_transfer else 1 <= len(samples) <= 650),
            "Picker samples are empty, missing, or exceed the bounded observer.")
    last_probe = 0
    for index, sample in enumerate(samples):
        require(isinstance(sample, dict), "Picker sample is malformed.")
        require(sample.get("phase") in ({"empty-idle", "ordinary-100", "custom-confirm",
                                         "custom-cancel", "post"} if custom else
                                        {"empty-idle", "ordinary-100", "post"}) and
                int_equals(sample.get("process_id"), scenario["process_id"]) and
                int_equals(sample.get("process_start_utc_ticks"), start_ticks) and
                int_equals(sample.get("main_window_handle"), main_handle) and
                type(sample.get("main_thread_id")) is int and sample["main_thread_id"] > 0 and
                sample.get("main_class") == "DarkReNamerWindow" and
                sample.get("probe_status") in {"success", "timeout"},
                f"Picker sample {index} native main identity differs.")
        begin = checked_int(sample.get("probe_begin_ticks"), 1, 2**63 - 1, "picker probe begin")
        end = checked_int(sample.get("probe_end_ticks"), 1, 2**63 - 1, "picker probe end")
        require(last_probe < begin < end and (end - begin) / frequency <= 0.1,
                "Picker probe bracket is invalid or exceeds its 50 ms timeout tolerance.")
        if custom:
            error_code = sample.get("probe_error_code")
            response_ms = sample.get("ui_response_ms")
            require(type(error_code) is int and
                    ((sample["probe_status"] == "success" and error_code == 0) or
                     (sample["probe_status"] == "timeout" and error_code == 1460)) and
                    type(response_ms) in (int, float) and math.isfinite(response_ms) and
                    0 <= response_ms <= 100 and
                    abs((end - begin) * 1000 / frequency - response_ms) < 0.05,
                    "Custom input probe native status or QPC duration differs.")
        last_probe = end
        before = validate_picker_popup(sample.get("popup_before"), "before-probe", main_handle,
                                       scenario["process_id"], sample["main_thread_id"],
                                       schema_version=schema_version)
        after = validate_picker_popup(sample.get("popup_after"), "after-probe", main_handle,
                                      scenario["process_id"], sample["main_thread_id"],
                                      schema_version=schema_version)
        require(before is not None and after is not None and
                before["end_ticks"] <= begin and end <= after["begin_ticks"] and
                sample.get("owned_popup_handle_before") == before["accepted_popup_handle"] and
                sample.get("owned_popup_handle") == after["accepted_popup_handle"] and
                sample.get("main_enabled_before") == before["main_enabled_at_lookup"] and
                sample.get("main_enabled") == after["main_enabled_at_lookup"],
                "Picker sample popup transition is missing or inconsistent.")
        for suffix, popup in (("_before", before), ("", after)):
            if popup["disposition"] == "owned-hidden-inactive":
                require(sample.get(f"owned_popup_thread_id{suffix}") == 0 and
                        sample.get(f"owned_popup_class{suffix}") == "",
                        "Picker hidden inactive popup leaked into the active endpoint.")
    if custom and (not failed or retained_complete):
        control = exact_keys(scenario.get("controlled_hidden_input"),
                             {"schema_version", "prompt_handle", "hide_request_ticks",
                              "hidden_observed_ticks", "restore_request_ticks",
                              "restored_observed_ticks"}, "controlled hidden custom input")
        require(control["schema_version"] == 1 and
                control["prompt_handle"] == events[7]["window_handle"] and
                events[7]["ticks"] < control["hide_request_ticks"] <
                control["hidden_observed_ticks"] < control["restore_request_ticks"] <
                control["restored_observed_ticks"] < events[8]["ticks"] and
                (control["restore_request_ticks"] - control["hidden_observed_ticks"]) /
                frequency >= 0.65,
                "Controlled custom input hide and restore bracket differs.")
        confirm_popups = [popup for row in samples if row["phase"] == "custom-confirm"
                          for popup in (row["popup_before"], row["popup_after"])]
        require(any(popup["disposition"] == "owned-hidden-inactive" and
                    popup["raw_popup_handle"] == control["prompt_handle"] and
                    popup["popup_class"] == "DarkReNamerInputWindow" and
                    not popup["main_enabled_at_lookup"] and
                    control["hidden_observed_ticks"] <= popup["begin_ticks"] <
                    popup["end_ticks"] <= control["restore_request_ticks"]
                    for popup in confirm_popups) and
                any(popup["disposition"] == "owned-popup" and
                    popup["raw_popup_handle"] == control["prompt_handle"] and
                    popup["popup_class"] == "DarkReNamerInputWindow" and
                    control["restored_observed_ticks"] <= popup["begin_ticks"] <
                    popup["end_ticks"] <= events[8]["ticks"]
                    for popup in confirm_popups),
                "Controlled custom input lacks bound hidden and restored popup samples.")
    if failed:
        if unverified_transfer:
            marker = exact_keys(transfer, {"schema_version", "stage",
                                           "reported_raw_sample_count",
                                           "reported_last_probe_end_ticks"},
                                "custom sample transfer failure")
            require(type(marker["schema_version"]) is int and marker["schema_version"] == 1 and
                    marker["stage"] == "convert-stopped-samples" and
                    type(marker["reported_raw_sample_count"]) is int and
                    1 <= marker["reported_raw_sample_count"] <= 650 and
                    type(marker["reported_last_probe_end_ticks"]) is int and
                    0 < marker["reported_last_probe_end_ticks"] <= 2**63 - 1 and
                    failure is None and post_stop is None and not retained_complete and
                    "samples" not in scenario and "partial_samples" not in scenario and
                    "sampler_failure" not in scenario and "post_stop_failure" not in scenario and
                    len(events) == len(expected_boundaries) and
                    events[-1]["ticks"] < marker["reported_last_probe_end_ticks"] and
                    raw.get("status") == "failed" and
                    raw.get("failure_reason") == "gui_regression_observer_failed" and
                    nested(raw, "assertions", "overall") == "failed" and
                    not has_failed_postlaunch,
                    "Custom sample transfer failure is unbounded or mixed with verified samples.")
            detail = {"status": "failed", "kind": "sample-transfer",
                      "stage": marker["stage"], "sample_coverage": "unverified",
                      "reported_raw_sample_count": marker["reported_raw_sample_count"]}
        elif failure is not None:
            require(post_stop is None and not retained_complete and
                    (not custom or "samples" not in scenario) and raw.get("status") == "failed",
                    "Picker sampler failure was mixed with a completed sample record.")
            detail = validate_picker_failure(failure, main_handle=main_handle,
                                             process_id=scenario["process_id"],
                                             process_start_utc_ticks=start_ticks,
                                             schema_version=schema_version)
            require(failure["qpc_frequency"] == frequency and
                    samples[-1]["probe_end_ticks"] <= failure["sample_begin_ticks"],
                    "Picker failure is not ordered after retained samples.")
        else:
            require(custom and retained_complete and "partial_samples" not in scenario and
                    len(events) == len(expected_boundaries) and
                    samples[0]["probe_begin_ticks"] < events[0]["ticks"] and
                    events[-1]["ticks"] < samples[-1]["probe_end_ticks"],
                    "Custom input failed receipt lacks completed bounded samples.")
            if post_stop is not None:
                marker = exact_keys(post_stop, {"schema_version", "stage", "sample_count",
                                                "last_probe_end_ticks"}, "custom post-stop failure")
                require(marker["schema_version"] == 1 and
                        marker["stage"] in {"capture", "fixture-readback", "journal-readback",
                                            "normal-close", "native-exit", "owned-dispose"} and
                        int_equals(marker["sample_count"], len(samples)) and
                        int_equals(marker["last_probe_end_ticks"], samples[-1]["probe_end_ticks"]) and
                        raw.get("status") == "failed" and
                        raw.get("failure_reason") == "gui_regression_observer_failed" and
                        nested(raw, "assertions", "overall") == "failed" and
                        not has_failed_postlaunch,
                        "Custom post-stop observer failure differs from its bounded stage.")
                detail = {"status": "failed", "kind": "post-stop-observer",
                          "stage": marker["stage"]}
            else:
                observer_cleanup = (raw.get("status") == "failed" and
                    raw.get("failure_reason") in {
                        "runtime_cleanup_failed", "text_scale_restore_failed",
                        "execution_state_restore_failed", "desktop_lock_release_failed",
                        "owned_process_cleanup_observation_failed", "raw_cleanup_failed"} and
                    nested(raw, "assertions", "overall") == "passed" and
                    not has_failed_postlaunch)
                controller_cleanup = (raw.get("status") == "review_required" and
                    raw.get("failure_reason") is None and has_failed_postlaunch and
                    nested(raw, "assertions", "overall") == "passed")
                require(observer_cleanup or controller_cleanup,
                        "Custom completed receipt has no bounded cleanup failure class.")
                detail = {"status": "failed", "kind": "observer-cleanup" if observer_cleanup
                          else "controller-cleanup", "reason": raw.get("failure_reason")}
        transport, _ = read_json(run_root / "output", Path("transport.json"), "picker transport")
        cleanup, _ = read_json(run_root / "output", Path("cleanup.json"), "picker cleanup")
        require(transport.get("status") == "failed" and
                transport.get("guest_cleanup") is False and
                cleanup.get("status") == "failed" and
                cleanup.get("run_id") == run_id and
                cleanup.get("input_manifest_sha256") == input_hash,
                "Picker failed transport or cleanup binding differs.")
        lifetime = exact_keys(scenario.get("native_process_lifetime"),
            {"pid", "creation_filetime", "checkpoints", "terminal_exit_filetime"},
            "picker failed native lifetime")
        require(int_equals(lifetime["pid"], scenario["process_id"]) and
                int_equals(lifetime["creation_filetime"], start_ticks - 504911232000000000) and
                (lifetime["terminal_exit_filetime"] is None if not retained_complete or
                 post_stop is not None and post_stop["stage"] != "owned-dispose" else
                 type(lifetime["terminal_exit_filetime"]) is int and
                 lifetime["terminal_exit_filetime"] > lifetime["creation_filetime"]) and
                isinstance(lifetime["checkpoints"], list) and
                1 <= len(lifetime["checkpoints"]) <= 3 and
                all(isinstance(row, dict) and
                    int_equals(row.get("creation_filetime"), lifetime["creation_filetime"])
                    for row in lifetime["checkpoints"]),
                "Picker failed native lifetime is unbound.")
        require(typed_equal(raw.get("process_job_cleanup"),
                            nested(transport, "raw_cleanup", "owned_resource_evidence",
                                   "process_job_cleanup")) and
                typed_equal(raw.get("observer_lifecycle"),
                            nested(transport, "raw_cleanup", "owned_resource_evidence",
                                   "task_execution", "observer_lifecycle")),
                "Picker failed observer and owned Job proof differ.")
        validate_current_protected_transport(manifest, transport)
        owned = verify_preserved_owned_cleanup(run_root / "output", profile_id=V2_PROFILE_ID,
                                                profile_sha256=OWNED_PERFORMANCE_PROFILE_SHA256)
        require(owned == {"environment": "strict-failed", "owned_cleanup": "owned-clean",
                          "acceptance": "rejected"},
                "Picker failed execution cannot qualify as accepted cleanup.")
        return {"run_id": run_id, "status": "failure-observed", "failure": detail,
                "retained_samples": len(samples), "resource_cleanup": "owned-clean",
                "postlaunch": "verified-but-nonqualifying" if has_failed_postlaunch else "unavailable",
                "acceptance": "rejected",
                **({"sample_coverage": "unverified"} if unverified_transfer else {}),
                "full_performance_sample": "not-run"}
    require(failure is None and post_stop is None and transfer is None and
            len(events) == len(expected_boundaries) and
            samples[0]["probe_begin_ticks"] < events[0]["ticks"] and
            events[-1]["ticks"] < samples[-1]["probe_end_ticks"] and
            raw.get("status") == "review_required" and
            nested(raw, "assertions", "overall") == "passed" and
            raw.get("process_cleanup") is True and raw.get("guest_cleanup") is True,
            "Picker successful observer or complete timeline differs.")
    picker = exact_keys(scenario.get("custom_input" if custom else "picker"),
        ({"expected_rows", "observed_rows", "import_command_ready", "picker_closed",
          "fixture_files", "confirmed_prompt_handle", "confirmed_prompt_class",
          "confirmed_prompt_visible", "confirmed_prompt_enabled", "confirmed_preview",
          "cancelled_prompt_handle", "cancelled_prompt_class", "cancelled_prompt_visible",
          "cancelled_prompt_enabled", "cancelled_preview", "confirmed_then_reset",
          "cancellation_retired"} if custom else
         {"expected_rows", "observed_rows", "import_command_ready", "picker_closed",
          "import_elapsed_ms", "fixture_files"}),
        "custom input result" if custom else "picker one-import result")
    timings = scenario.get("timings")
    require(isinstance(timings, list) and len(timings) == 1 and
            isinstance(timings[0], dict) and
            timings[0].get("id") == "ordinary-100" and
            int_equals(timings[0].get("rows"), 100) and
            int_equals(timings[0].get("observed_rows"), 100) and
            not any(name in scenario for name in
                    ("ordinary_representatives", "long_representatives", "extension_representatives",
                     "full_preview_rows", "extensions", "cycles")),
            "Picker receipt includes missing or later performance workload stages.")
    require(picker["expected_rows"] == picker["observed_rows"] == picker["fixture_files"] == 100 and
            picker["import_command_ready"] is True and picker["picker_closed"] is True and
            (custom or type(picker["import_elapsed_ms"]) in (int, float) and
             0 < picker["import_elapsed_ms"] <= 120000) and
            scenario.get("disk_unchanged") is True and
            int_equals(scenario.get("journal_residue_count"), 0) and
            int_equals(scenario.get("normal_exit_code"), 0),
            "Picker one-import completion or fixture readback differs.")
    if custom:
        require(picker["confirmed_prompt_handle"] == events[7]["window_handle"] and
                picker["cancelled_prompt_handle"] == events[12]["window_handle"] and
                picker["confirmed_prompt_class"] == picker["cancelled_prompt_class"] ==
                    "DarkReNamerInputWindow" and
                all(picker[name] is True for name in
                    ("confirmed_prompt_visible", "confirmed_prompt_enabled",
                     "cancelled_prompt_visible", "cancelled_prompt_enabled",
                     "confirmed_then_reset", "cancellation_retired")) and
                picker["confirmed_preview"] == "confirmed-ordinary-00000.txt" and
                picker["cancelled_preview"] == "ordinary-00000.txt",
                "Custom input confirm, cancel, or retirement result differs.")
        for phase, found, invoke, handle in (
            ("custom-confirm", 7, 8, picker["confirmed_prompt_handle"]),
            ("custom-cancel", 12, 13, picker["cancelled_prompt_handle"])):
            visible = [popup for row in samples if row["phase"] == phase
                       for popup in (row["popup_before"], row["popup_after"])
                       if popup["disposition"] == "owned-popup" and
                       popup["raw_popup_handle"] == handle and
                       popup["popup_class"] == "DarkReNamerInputWindow" and
                       popup["main_enabled_at_lookup"] is False and
                       events[found]["ticks"] <= popup["begin_ticks"] <
                       popup["end_ticks"] <= events[invoke]["ticks"]]
            require(visible, f"The {phase} custom input was not sampled while shown.")
        require(any(row["phase"] == "post" and row["main_enabled"] is True and
                    row["owned_popup_handle"] == 0 for row in samples),
                "Custom input did not retire before normal close.")
    snapshots = [row[key] for row in samples for key in ("popup_before", "popup_after")
                 if row["phase"] == "ordinary-100"]
    visible = [popup for popup in snapshots
               if popup["disposition"] == "owned-popup" and
               popup["raw_popup_handle"] == events[1]["window_handle"] and
               popup["popup_class"] == "#32770" and
               popup["begin_ticks"] < events[2]["ticks"] and
               popup["end_ticks"] > events[1]["ticks"]]
    require(visible,
            "A bound owned popup was not sampled during picker settlement; observation is inconclusive.")
    _, cleanup_bytes = validate_cleanup(run_root, input_hash)
    collection, collection_bytes, _ = validate_collection(run_root, input_hash)
    result, _ = read_json(run_root / "output", Path("run-result.json"), "picker result")
    result = exact_keys(result, {"schema_version", "diagnostic", "run_id", "input_manifest_sha256",
        "collection_sha256", "cleanup_sha256", "source_sha", "application_sha256",
        "observer_sha256", "observer_result_sha256", "status", "exit_code"}, "picker result")
    require(int_equals(result["schema_version"], 1) and result["diagnostic"] == mode and
            result["run_id"] == run_id and result["input_manifest_sha256"] == input_hash and
            result["collection_sha256"] == sha256_bytes(collection_bytes) and
            result["cleanup_sha256"] == sha256_bytes(cleanup_bytes) and
            result["source_sha"] == source_sha and
            result["application_sha256"] == artifacts["application"]["sha256"] and
            result["observer_sha256"] == artifacts["observer"]["sha256"] and
            result["observer_result_sha256"] == sha256_bytes(raw_bytes) and
            result["status"] == "review_required" and int_equals(result["exit_code"], 0),
            "Picker normalized result differs from protected raw evidence.")
    owned_verdict = validate_owned_performance_transport(run_root, files, manifest, raw,
                                                          scenario, postlaunch, picker=True)
    verify_owned_performance_text_scale(observations)
    validate_performance_lifecycle(raw.get("process_lifecycles"), scenario,
                                   artifacts["application"]["sha256"])
    captures = raw.get("screenshots")
    require(isinstance(captures, list) and len(captures) == 1 and
            captures[0].get("file") == capture and
            captures[0].get("sha256") == files[capture]["sha256"],
            "Picker one original screenshot is missing or unbound.")
    return {"run_id": run_id, "status": "observed", "source_sha": source_sha,
            "application_sha256": artifacts["application"]["sha256"],
            "sample_count": len(samples),
            ("custom_prompt_intervals_sampled" if custom else "picker_interval_sampled"): True,
            **({"controlled_hidden_input_sampled": True} if custom else {}),
            "full_performance_sample": "not-run", **owned_verdict}


def validate_performance_run(root: Path, run_id: str, source_sha: str, *,
                             expected_profile_sha256: str | None = None,
                             expected_response_schema_version: int = 0,
                             source_repo: Path | None = None) -> dict:
    owned = expected_profile_sha256 is not None
    require(run_id in {(owned_performance_run_id(order) if owned else performance_run_id(order))
                       for order in PERFORMANCE_ORDERS}, "Performance run id is invalid.")
    run_root = root / run_id
    require(run_root.is_dir() and not run_root.is_symlink(), "Performance run directory is missing or unsafe.")
    manifest, input_bytes = validate_input_manifest(
        run_root, source_sha, expected_profile_sha256=expected_profile_sha256,
        source_repo=source_repo)
    require(manifest["request"]["mode"] == PERFORMANCE_MODE, "Performance request mode is missing.")
    input_hash = sha256_bytes(input_bytes)
    _, cleanup_bytes = validate_cleanup(run_root, input_hash)
    _, collection_bytes, files = validate_collection(run_root, input_hash)
    require(sum(row["bytes"] for row in files.values()) <= 32 * 1024 * 1024 and
            sum(name.endswith(".png") for name in files) == 1,
            "Performance sample exceeds its 32 MiB/one-PNG output budget.")
    preflight, postlaunch = validate_platform_preflight(run_root, manifest, input_hash)
    result, _ = read_json(run_root / "output", Path("run-result.json"), "performance result")
    result = exact_keys(result, {"schema_version", "diagnostic", "run_id", "input_manifest_sha256",
        "collection_sha256", "cleanup_sha256", "source_sha", "application_sha256",
        "observer_sha256", "observer_result_sha256", "status", "exit_code"}, "performance result")
    artifacts = manifest["artifacts"]
    require(int_equals(result["schema_version"], 1) and result["diagnostic"] == PERFORMANCE_MODE and
            result["run_id"] == run_id and result["input_manifest_sha256"] == input_hash and
            result["collection_sha256"] == sha256_bytes(collection_bytes) and
            result["cleanup_sha256"] == sha256_bytes(cleanup_bytes) and
            result["source_sha"] == source_sha and
            result["application_sha256"] == artifacts["application"]["sha256"] and
            result["observer_sha256"] == artifacts["observer"]["sha256"] and
            result["status"] == "review_required" and int_equals(result["exit_code"], 0),
            "Performance result binding or terminal status differs.")
    validate_transport_exit(run_root, files, 0)
    raw, raw_bytes = read_json(run_root / "output", Path("acceptance-result.json"), "performance observer")
    observations, observation_bytes = read_json(run_root / "output", Path("acceptance-observations.json"),
                                                "performance observations")
    require(result["observer_result_sha256"] == sha256_bytes(raw_bytes) == files["acceptance-result.json"]["sha256"] and
            sha256_bytes(observation_bytes) == files["acceptance-observations.json"]["sha256"] and
            raw.get("observations") == {"file": "acceptance-observations.json",
                                        "sha256": sha256_bytes(observation_bytes)} and
            typed_equal(raw.get("acceptance_observations"), observations) and
            typed_equal(nested(raw, "assertions", "scenario"), observations.get("scenario")),
            "Performance protected observer observations are not source-bound.")
    require(raw.get("source_sha") == source_sha and
            nested(raw, "application", "sha256") == artifacts["application"]["sha256"] and
            raw.get("runner_sha256") == artifacts["runner"]["sha256"] and
            raw.get("acceptance_script_sha256") == artifacts["observer"]["sha256"] and
            raw.get("status") == "review_required" and
            nested(raw, "assertions", "overall") == "passed" and
            nested(raw, "assertions", "scope") == "performance-sample-p1-p3-v2" and
            raw.get("process_cleanup") is True and raw.get("guest_cleanup") is True and
            nested(raw, "capture", "status") == "passed",
            "Performance observer identity, scope, or cleanup differs.")
    scenario = observations.get("scenario")
    require(isinstance(scenario, dict) and scenario.get("mode") == PERFORMANCE_MODE and
            scenario.get("plan", {}).get("long_path_order") ==
            manifest["request"]["performance_plan"]["long_path_order"] and
            scenario.get("appearance") == "light" and
            scenario.get("executable_sha256") == artifacts["application"]["sha256"] and
            type(scenario.get("executable_bytes")) is int and scenario["executable_bytes"] > 0 and
            int_equals(scenario.get("process_id"), postlaunch["target"]["process_id"]) and
            nested(scenario, "environment", "main_window", "process_id") == scenario["process_id"] and
            nested(scenario, "environment", "hwnd_dpi") == 96 and
            nested(scenario, "environment", "text_scale_factor_percent") == 100,
            "Performance source executable, process, or display identity differs.")
    validate_performance_lifecycle(raw.get("process_lifecycles"), scenario,
                                   artifacts["application"]["sha256"])
    owned_verdict = None
    if owned:
        verify_owned_performance_text_scale(observations)
        owned_verdict = validate_owned_performance_transport(
            run_root, files, manifest, raw, scenario, postlaunch)
    captures = raw.get("screenshots")
    require("performance-empty.png" in files, "Performance empty-idle PNG is absent from collection.")
    require(isinstance(captures, list) and len(captures) == 1 and
            captures[0].get("file") == "performance-empty.png" and
            captures[0].get("sha256") == files["performance-empty.png"]["sha256"],
            "Performance empty-idle PNG evidence is missing or unbound.")
    metrics = validate_performance_metrics(
        scenario, expected_response_schema_version=expected_response_schema_version,
        require_readiness_brackets=manifest["request"].get(
            "readiness_bracket_contract") == READINESS_BRACKET_CONTRACT)
    return {"run_id": run_id, "source_sha": source_sha,
            "application_sha256": artifacts["application"]["sha256"],
            "bundle_mode": "prepared" if "prepared_bundle" in manifest else "built",
            "process_id": scenario["process_id"], "metrics": metrics,
            **({"observation": "complete", **owned_verdict,
                "environment_claim": "v2-owned-resources-revision-3"} if owned_verdict else {}),
            "full_four_run_regression": "not-run", "release_campaign": "not-run"}


ICON_STATUS_FIELDS = {"version", "session", "generation", "bootstrap", "queued", "inflight",
                      "undrained", "unresolved_rows", "cursor", "settled", "worker_joined",
                      "reconcile_rows", "batch_ack", "status_revision", "demand_exhausted",
                      "demand_remaining", "model_revision", "unavailable_or_retiring"}


def validate_icon_status(value: object, rows: int, label: str) -> dict:
    status = exact_keys(value, ICON_STATUS_FIELDS, label)
    require(int_equals(status["version"], 1), f"{label} version differs from the frozen scalar seam.")
    for name in ("session", "generation", "status_revision", "model_revision"):
        require(isinstance(status[name], str) and status[name].isascii() and
                status[name].isdigit() and len(status[name]) <= 20 and
                int(status[name]) <= 2**64 - 1,
                f"{label}.{name} is not a bounded unsigned decimal identity.")
    require(int(status["session"]) > 0 and int(status["status_revision"]) % 2 == 0,
            f"{label} session or seqlock revision is invalid.")
    for name, maximum in (("bootstrap", 2), ("queued", 64), ("inflight", 1),
                          ("undrained", 64), ("unresolved_rows", rows), ("cursor", rows),
                          ("reconcile_rows", rows), ("batch_ack", 64),
                          ("demand_remaining", rows)):
        checked_int(status[name], 0, maximum, f"{label}.{name}")
    require(all(type(status[name]) is bool for name in
                ("settled", "worker_joined", "demand_exhausted", "unavailable_or_retiring")) and
            status["queued"] + status["inflight"] + status["undrained"] <= 64,
            f"{label} flags or combined request bound differ.")
    return status


def icon_terminal(status: dict) -> bool:
    return (status["bootstrap"] == 1 and status["settled"] is True and
            status["worker_joined"] is False and status["unavailable_or_retiring"] is False and
            int(status["session"]) > 0 and
            status["demand_exhausted"] is True and status["demand_remaining"] == 0 and
            all(status[name] == 0 for name in ("queued", "inflight", "undrained",
                "unresolved_rows", "reconcile_rows", "batch_ack")))


def validate_icon_settlement_metrics(scenario: object) -> dict:
    scenario = exact_keys(scenario, {"mode", "endpoint_method", "plan", "environment",
        "process_id", "process_start_utc_ticks", "executable_sha256", "phases",
        "disk_unchanged", "journal_residue_count", "worker_join_evidence",
        "normal_exit_code", "appearance"}, "icon settlement scenario")
    require(scenario["mode"] == ICON_SETTLEMENT_MODE and
            scenario["endpoint_method"] == ICON_SETTLEMENT_METHOD and
            scenario["plan"] == ICON_SETTLEMENT_PLAN and
            scenario["appearance"] == "light", "Icon settlement method or plan differs.")
    phases = scenario["phases"]
    require(isinstance(phases, list) and len(phases) == 2,
            "Icon settlement requires its two fixed import phases.")
    endpoints = []
    sessions = set()
    generations = []
    for index, phase in enumerate(phases):
        phase = exact_keys(phase, {"id", "rows", "data_ready_ms", "icon_settled_observed_ms",
            "first_status", "settled_status", "confirmation_status", "poll_count",
            "unstable_query_attempts",
            "sampled_peak_pending", "sampled_peak_unresolved_rows", "representative_names"},
            f"icon phase {index}")
        expected_id = ("ordinary-cached", "interleaved-churn")[index]
        names = (["ordinary-0000.txt", "ordinary-0499.txt", "ordinary-0999.txt"] if index == 0 else
                 ["extension-0000.e000", "recurring-0401.txt", "recurring-0999.txt"])
        require(phase["id"] == expected_id and int_equals(phase["rows"], 1000) and
                phase["representative_names"] == names,
                "Icon settlement phase identity, rows, or representative text differs.")
        for name in ("data_ready_ms", "icon_settled_observed_ms"):
            require(type(phase[name]) in (int, float) and math.isfinite(phase[name]) and
                    0 < phase[name] <= 600000, f"Icon settlement {name} is invalid.")
        require(phase["icon_settled_observed_ms"] >= phase["data_ready_ms"],
                "Icon settlement preceded its data-ready endpoint.")
        checked_int(phase["poll_count"], 2, 6000, "icon poll count")
        checked_int(phase["unstable_query_attempts"], 0, 6000, "unstable icon query count")
        require(phase["poll_count"] + phase["unstable_query_attempts"] <= 6000,
                "Icon status polling exceeds the finite diagnostic envelope.")
        checked_int(phase["sampled_peak_pending"], 0, 64, "sampled pending peak")
        checked_int(phase["sampled_peak_unresolved_rows"], 0, 1000, "sampled unresolved peak")
        first = validate_icon_status(phase["first_status"], 1000, "icon first status")
        terminal = validate_icon_status(phase["settled_status"], 1000, "icon settled status")
        confirmation = validate_icon_status(phase["confirmation_status"], 1000,
                                            "icon confirmation status")
        require(first["bootstrap"] != 2 and icon_terminal(terminal) and
                icon_terminal(confirmation) and int(terminal["generation"]) > 0 and
                terminal["session"] == confirmation["session"] == first["session"] and
                terminal["generation"] == confirmation["generation"] and
                terminal["model_revision"] == first["model_revision"] and
                terminal["model_revision"] == confirmation["model_revision"] and
                phase["sampled_peak_pending"] >= max(
                    first["queued"] + first["inflight"] + first["undrained"],
                    terminal["queued"] + terminal["inflight"] + terminal["undrained"]) and
                phase["sampled_peak_unresolved_rows"] >= max(
                    first["unresolved_rows"], terminal["unresolved_rows"]),
                "Icon settlement did not prove a stable full-generation terminal state.")
        sessions.add(terminal["session"])
        generations.append(int(terminal["generation"]))
        endpoints.append({"id": expected_id, "data_ready_ms": phase["data_ready_ms"],
                          "icon_settled_observed_ms": phase["icon_settled_observed_ms"],
                          "sampled_peak_pending": phase["sampled_peak_pending"]})
    require(len(sessions) == 1 and generations[1] > generations[0],
            "Icon settlement session or clear/repopulation generation differs.")
    join = exact_keys(scenario["worker_join_evidence"], {"kind", "observed"},
                      "icon worker join evidence")
    require(join == {"kind": "source-contract-inference", "observed": False},
            "Icon worker join was falsely labeled as directly observed.")
    require(scenario["disk_unchanged"] is True and
            int_equals(scenario["journal_residue_count"], 0) and
            int_equals(scenario["normal_exit_code"], 0),
            "Icon settlement fixture, journal, or normal exit differs.")
    return {"endpoint_method": ICON_SETTLEMENT_METHOD, "phases": endpoints,
            "baseline_icon_endpoint": "not-measured", "worker_join_evidence": join}


def validate_icon_baseline_metrics(scenario: object) -> dict:
    scenario = exact_keys(scenario, {"mode", "endpoint_method", "endpoint_coverage",
        "baseline_product_source_sha", "plan", "environment", "process_id",
        "process_start_utc_ticks", "executable_sha256", "phases", "disk_unchanged",
        "journal_residue_count", "normal_exit_code", "appearance"},
        "icon synchronous baseline scenario")
    require(scenario["mode"] == ICON_SETTLEMENT_MODE and
            scenario["endpoint_method"] == ICON_BASELINE_METHOD and
            scenario["endpoint_coverage"] ==
                "source-derived-synchronous-lookup-completion-upper-bound" and
            scenario["baseline_product_source_sha"] == ICON_BASELINE_PRODUCT_SOURCE_SHA and
            scenario["plan"] == ICON_SETTLEMENT_PLAN and scenario["appearance"] == "light",
            "Icon synchronous baseline method, source reference, or plan differs.")
    phases = scenario["phases"]
    require(isinstance(phases, list) and len(phases) == 2,
            "Icon synchronous baseline requires its two fixed import phases.")
    endpoints = []
    for index, phase in enumerate(phases):
        phase = exact_keys(phase, {"id", "rows", "data_ready_ms",
            "synchronous_lookup_completion_upper_bound_ms", "representative_names"},
            f"icon synchronous baseline phase {index}")
        expected_id = ("ordinary-cached", "interleaved-churn")[index]
        names = (["ordinary-0000.txt", "ordinary-0499.txt", "ordinary-0999.txt"] if index == 0 else
                 ["extension-0000.e000", "recurring-0401.txt", "recurring-0999.txt"])
        ready = phase["data_ready_ms"]
        require(phase["id"] == expected_id and int_equals(phase["rows"], 1000) and
                phase["representative_names"] == names and
                type(ready) in (int, float) and math.isfinite(ready) and 0 < ready <= 600000 and
                type(phase["synchronous_lookup_completion_upper_bound_ms"]) in (int, float) and
                phase["synchronous_lookup_completion_upper_bound_ms"] == ready,
                "Icon synchronous baseline phase does not bind RowCount to its source upper bound.")
        endpoints.append({"id": expected_id, "data_ready_ms": ready,
                          "synchronous_lookup_completion_upper_bound_ms": ready})
    require(scenario["disk_unchanged"] is True and
            int_equals(scenario["journal_residue_count"], 0) and
            int_equals(scenario["normal_exit_code"], 0),
            "Icon synchronous baseline fixture, journal, or normal exit differs.")
    return {"endpoint_method": ICON_BASELINE_METHOD,
            "endpoint_coverage": scenario["endpoint_coverage"], "phases": endpoints,
            "actual_icon_visibility_endpoint": "not-measured",
            "worker_or_queue_endpoint": "not-measured"}


def validate_icon_owned_transport(transport: dict, manifest: dict, raw: dict,
                                  scenario: dict) -> None:
    cleanup = verify_controller_cleanup(transport.get("raw_cleanup"), profile_id=V2_PROFILE_ID,
                                        profile_sha256=manifest["acceptance_profile_sha256"])
    validate_current_protected_transport(manifest, transport)
    owned = cleanup["owned_resource_evidence"]
    jobs = raw.get("process_job_cleanup")
    require(isinstance(jobs, list) and len(jobs) == 1 and
            typed_equal(jobs, owned["process_job_cleanup"]) and
            typed_equal(raw.get("observer_lifecycle"), owned["task_execution"]["observer_lifecycle"]) and
            int_equals(jobs[0]["pid"], scenario["process_id"]) and
            str(jobs[0]["process_start_time_utc_ticks"]) == str(scenario["process_start_utc_ticks"]),
            "Icon settlement result is not bound to one owned Job and observer lifetime.")


def validate_icon_settlement_run(root: Path, run_id: str, source_sha: str) -> dict:
    require(run_id in {ICON_SETTLEMENT_RUN_ID, ICON_BASELINE_RUN_ID},
            "Icon settlement run id is invalid.")
    run_root = root / run_id
    require(run_root.is_dir() and not run_root.is_symlink(), "Icon settlement run directory is missing or unsafe.")
    manifest, input_bytes = validate_input_manifest(run_root, source_sha)
    require(manifest["request"]["mode"] == ICON_SETTLEMENT_MODE,
            "Icon settlement request mode is missing.")
    baseline = manifest["request"]["endpoint_method"] == ICON_BASELINE_METHOD
    require(run_id == (ICON_BASELINE_RUN_ID if baseline else ICON_SETTLEMENT_RUN_ID),
            "Icon settlement run id and declared endpoint method differ.")
    input_hash = sha256_bytes(input_bytes)
    _, cleanup_bytes = validate_cleanup(run_root, input_hash)
    _, collection_bytes, files = validate_collection(run_root, input_hash)
    require(sum(row["bytes"] for row in files.values()) <= 32 * 1024 * 1024 and
            sum(name.endswith(".png") for name in files) == 1,
            "Icon settlement exceeds its fixed 32 MiB/one-PNG output budget.")
    _, postlaunch = validate_platform_preflight(run_root, manifest, input_hash)
    result, _ = read_json(run_root / "output", Path("run-result.json"), "icon settlement result")
    result = exact_keys(result, {"schema_version", "diagnostic", "run_id", "input_manifest_sha256",
        "collection_sha256", "cleanup_sha256", "source_sha", "application_sha256",
        "observer_sha256", "observer_result_sha256", "status", "exit_code"}, "icon settlement result")
    artifacts = manifest["artifacts"]
    require(int_equals(result["schema_version"], 1) and result["diagnostic"] == ICON_SETTLEMENT_MODE and
            result["run_id"] == run_id and result["input_manifest_sha256"] == input_hash and
            result["collection_sha256"] == sha256_bytes(collection_bytes) and
            result["cleanup_sha256"] == sha256_bytes(cleanup_bytes) and
            result["source_sha"] == source_sha and
            result["application_sha256"] == artifacts["application"]["sha256"] and
            result["observer_sha256"] == artifacts["observer"]["sha256"] and
            result["status"] == "review_required" and int_equals(result["exit_code"], 0),
            "Icon settlement normalized identity or terminal status differs.")
    transport = validate_transport_exit(run_root, files, 0)
    raw, raw_bytes = read_json(run_root / "output", Path("acceptance-result.json"), "icon settlement observer")
    observations, observation_bytes = read_json(run_root / "output", Path("acceptance-observations.json"),
                                                "icon settlement observations")
    require(result["observer_result_sha256"] == sha256_bytes(raw_bytes) == files["acceptance-result.json"]["sha256"] and
            sha256_bytes(observation_bytes) == files["acceptance-observations.json"]["sha256"] and
            raw.get("observations") == {"file": "acceptance-observations.json",
                                        "sha256": sha256_bytes(observation_bytes)} and
            typed_equal(raw.get("acceptance_observations"), observations) and
            typed_equal(nested(raw, "assertions", "scenario"), observations.get("scenario")),
            "Icon settlement protected observations are not source-bound.")
    require(raw.get("source_sha") == source_sha and
            nested(raw, "application", "sha256") == artifacts["application"]["sha256"] and
            raw.get("runner_sha256") == artifacts["runner"]["sha256"] and
            raw.get("acceptance_script_sha256") == artifacts["observer"]["sha256"] and
            raw.get("status") == "review_required" and
            nested(raw, "assertions", "overall") == "passed" and
            nested(raw, "assertions", "scope") ==
                ("icon-settlement-sync-upper-bound-v1" if baseline else
                 "icon-settlement-async-status-v1") and
            raw.get("process_cleanup") is True and raw.get("guest_cleanup") is True and
            nested(raw, "capture", "status") == "passed",
            "Icon settlement observer identity, scope, or cleanup differs.")
    scenario = observations.get("scenario")
    metrics = (validate_icon_baseline_metrics(scenario) if baseline else
               validate_icon_settlement_metrics(scenario))
    validate_icon_owned_transport(transport, manifest, raw, scenario)
    require(scenario.get("executable_sha256") == artifacts["application"]["sha256"] and
            int_equals(scenario.get("process_id"), postlaunch["target"]["process_id"]) and
            nested(scenario, "environment", "main_window", "process_id") == scenario["process_id"] and
            nested(scenario, "environment", "hwnd_dpi") == 96 and
            nested(scenario, "environment", "text_scale_factor_percent") == 100,
            "Icon settlement source executable, process, start time, or display binding differs.")
    validate_performance_lifecycle(raw.get("process_lifecycles"), scenario,
                                   artifacts["application"]["sha256"])
    captures = raw.get("screenshots")
    require("icon-settlement-empty.png" in files and
            isinstance(captures, list) and len(captures) == 1 and
            captures[0].get("file") == "icon-settlement-empty.png" and
            captures[0].get("sha256") == files["icon-settlement-empty.png"]["sha256"],
            "Icon settlement empty-list capture is missing or unbound.")
    return {"run_id": run_id, "source_sha": source_sha,
            "application_sha256": artifacts["application"]["sha256"],
            "bundle_mode": "prepared", "process_id": scenario["process_id"],
            **({"baseline_product_source_sha": ICON_BASELINE_PRODUCT_SOURCE_SHA} if baseline else {}),
            "metrics": metrics, "full_four_run_regression": "not-run", "release_campaign": "not-run"}


def runtime_language_preference_hash(value: int) -> str:
    record = bytearray(b"DRLANG\0\0" + bytes((1, 0, 0, 0, value, 0, 0, 0)))
    checksum = 2166136261
    for byte in record:
        checksum = ((checksum ^ byte) * 16777619) & 0xffffffff
    return sha256_bytes(record + checksum.to_bytes(4, "little"))


def runtime_ms(value: object, label: str, *, minimum: float = 0) -> float:
    require(type(value) in (int, float) and math.isfinite(value) and
            minimum <= value <= 600000, f"{label} is outside the fixed runtime envelope.")
    return value


def validate_runtime_icon_receipt(value: object, label: str) -> dict:
    receipt = exact_keys(value, {"data_ready_ms", "icon_settled_observed_ms", "first_status",
        "settled_status", "confirmation_status", "poll_count", "unstable_query_attempts",
        "sampled_peak_pending", "sampled_peak_unresolved_rows"}, label)
    ready = runtime_ms(receipt["data_ready_ms"], f"{label}.data_ready_ms", minimum=0.001)
    settled = runtime_ms(receipt["icon_settled_observed_ms"],
                         f"{label}.icon_settled_observed_ms", minimum=ready)
    checked_int(receipt["poll_count"], 2, 6000, f"{label}.poll_count")
    checked_int(receipt["unstable_query_attempts"], 0, 6000,
                f"{label}.unstable_query_attempts")
    require(receipt["poll_count"] + receipt["unstable_query_attempts"] <= 6000,
            f"{label} exceeded its bounded status polling plan.")
    checked_int(receipt["sampled_peak_pending"], 0, 64, f"{label}.sampled_peak_pending")
    checked_int(receipt["sampled_peak_unresolved_rows"], 0, 1000,
                f"{label}.sampled_peak_unresolved_rows")
    first = validate_icon_status(receipt["first_status"], 1000, f"{label}.first_status")
    terminal = validate_icon_status(receipt["settled_status"], 1000,
                                    f"{label}.settled_status")
    confirmation = validate_icon_status(receipt["confirmation_status"], 1000,
                                        f"{label}.confirmation_status")
    require(first["bootstrap"] != 2 and icon_terminal(terminal) and
            icon_terminal(confirmation) and int(terminal["generation"]) > 0 and
            first["session"] == terminal["session"] == confirmation["session"] and
            first["model_revision"] == terminal["model_revision"] == confirmation["model_revision"] and
            terminal["generation"] == confirmation["generation"] and
            receipt["sampled_peak_pending"] >= max(
                first["queued"] + first["inflight"] + first["undrained"],
                terminal["queued"] + terminal["inflight"] + terminal["undrained"]) and
            receipt["sampled_peak_unresolved_rows"] >= max(
                first["unresolved_rows"], terminal["unresolved_rows"]),
            f"{label} did not bind a stable full-generation icon endpoint.")
    return receipt


RUNTIME_PHASES = ("empty-idle", "import-1000", "icon-settlement", "populated-idle",
                  "transform-grow", "transform-shrink", "transform-no-op", "post")


def validate_runtime_samples(cell: dict) -> dict:
    samples = cell["samples"]
    require(type(samples) is list and 200 <= len(samples) <= 3000,
            "Runtime baseline raw sample count is incomplete or excessive.")
    grouped = {phase: [] for phase in RUNTIME_PHASES}
    clock = cell["startup"]["clock"]
    frequency = clock["qpc_frequency"]
    first_allowed = clock["command_ready_ticks"]
    last_allowed = min(2**63 - 1, clock["launch_request_ticks"] + 600 * frequency)
    main_handle = nested(cell["environment"], "main_window", "hwnd")
    previous_time, previous_cpu, previous_phase = -1, -1, 0
    previous_begin, previous_end, main_thread = None, None, None
    for index, value in enumerate(samples):
        row = exact_keys(value, {"phase", "elapsed_ms", "cpu_ms", "private_bytes",
            "working_set_bytes", "threads", "handles", "gdi_objects", "ui_response_ms",
            "probe_status", "probe_error_code", "resource_collection_ms", "sample_gap_ms",
            "probe_begin_ticks", "probe_end_ticks", "process_id", "process_start_utc_ticks",
            "main_thread_id", "main_window_handle"},
            f"runtime sample {index}")
        begin = checked_int(row["probe_begin_ticks"], first_allowed, last_allowed,
                            "runtime sample probe_begin_ticks")
        end = checked_int(row["probe_end_ticks"], begin, last_allowed,
                          "runtime sample probe_end_ticks")
        thread = checked_int(row["main_thread_id"], 1, 0xffffffff,
                             "runtime sample main_thread_id")
        require(begin < end and (previous_end is None or previous_end <= begin) and
                (main_thread is None or thread == main_thread) and
                int_equals(row["process_id"], cell["process_id"]) and
                int_equals(row["process_start_utc_ticks"], cell["process_start_utc_ticks"]) and
                int_equals(row["main_window_handle"], main_handle),
                "Runtime baseline sample QPC interval or bound process/window/thread identity differs.")
        probe_ms = (end - begin) * 1000.0 / frequency
        response_ms = runtime_ms(row["ui_response_ms"], "runtime sample ui_response_ms")
        gap_ms = runtime_ms(row["sample_gap_ms"], "runtime sample sample_gap_ms")
        require(probe_ms <= 5000 and abs(response_ms - probe_ms) <= 0.001 and
                (previous_begin is None or
                 abs(gap_ms -
                     (begin - previous_begin) * 1000.0 / frequency) <= 0.001),
                "Runtime baseline sample QPC interval differs from reported probe or gap time.")
        previous_begin, previous_end, main_thread = begin, end, thread
        require(type(row["phase"]) is str and row["phase"] in grouped,
                "Runtime baseline sample phase is invalid.")
        phase_index = RUNTIME_PHASES.index(row["phase"])
        require(phase_index >= previous_phase, "Runtime baseline sample phase regressed.")
        previous_phase = phase_index
        elapsed = checked_int(row["elapsed_ms"], 0, 600000, "runtime sample elapsed_ms")
        cpu = checked_int(row["cpu_ms"], 0, 6000000, "runtime sample cpu_ms")
        require(elapsed > previous_time and cpu >= previous_cpu,
                "Runtime baseline sample clock or CPU regressed or duplicated.")
        previous_time, previous_cpu = elapsed, cpu
        for name in ("private_bytes", "working_set_bytes"):
            checked_int(row[name], 1, 32 * 1024**3, f"runtime sample {name}")
        for name, maximum in (("threads", 4096), ("handles", 1000000), ("gdi_objects", 1000000)):
            checked_int(row[name], 0, maximum, f"runtime sample {name}")
        for name, maximum in (("ui_response_ms", 5000), ("resource_collection_ms", 5000),
                              ("sample_gap_ms", 5000)):
            runtime_ms(row[name], f"runtime sample {name}")
            require(row[name] <= maximum, f"Runtime baseline {name} exceeded its sample bound.")
        require(row["probe_status"] in {"success", "timeout"} and
                type(row["probe_error_code"]) is int and
                ((row["probe_status"] == "success" and row["probe_error_code"] == 0) or
                 (row["probe_status"] == "timeout" and row["probe_error_code"] == 1460)) and
                ((index == 0 and row["sample_gap_ms"] == 0) or
                 (index > 0 and row["sample_gap_ms"] > 0)),
                "Runtime baseline sampler probe or cadence is invalid.")
        grouped[row["phase"]].append(row)
    for phase, observed in (("empty-idle", cell["empty_idle"]),
                            ("populated-idle", cell["populated_idle"])):
        window = grouped[phase]
        require(len(window) >= 100 and len(window) <= 250 and
                window[-1]["elapsed_ms"] - window[0]["elapsed_ms"] >= 28000 and
                runtime_ms(observed["elapsed_ms"], f"{phase}.elapsed_ms", minimum=30000) <= 45000,
                f"Runtime baseline {phase} lacks its measured 30-second sample window.")
    require(samples[0]["phase"] == "empty-idle" and samples[-1]["phase"] == "post" and
            len(grouped["post"]) >= 1,
            "Runtime baseline sample phase endpoints are incomplete.")
    summary = cell["phase_summary"]
    require(type(summary) is list and len(summary) == len(RUNTIME_PHASES),
            "Runtime baseline phase summary is incomplete.")
    for index, phase in enumerate(RUNTIME_PHASES):
        expected = {"phase": phase, "sample_count": len(grouped[phase]),
                    "max_sample_gap_ms": max((row["sample_gap_ms"] for row in grouped[phase]), default=0.0),
                    "max_resource_collection_ms": max((row["resource_collection_ms"] for row in grouped[phase]), default=0.0)}
        require(typed_equal(summary[index], expected),
                "Runtime baseline phase summary differs from the raw samples.")
    resources = []
    for phase, window in grouped.items():
        if not window:
            continue
        resources.append({"phase": phase, "sample_count": len(window),
            "sample_span_ms": window[-1]["elapsed_ms"] - window[0]["elapsed_ms"],
            "sampled_cpu_delta_ms": window[-1]["cpu_ms"] - window[0]["cpu_ms"],
            "first_private_bytes": window[0]["private_bytes"],
            "last_private_bytes": window[-1]["private_bytes"],
            **{f"peak_{name}": max(row[name] for row in window) for name in
               ("private_bytes", "working_set_bytes", "threads", "handles", "gdi_objects")},
            "probe_timeouts": sum(row["probe_status"] == "timeout" for row in window),
            "max_ui_response_ms": max(row["ui_response_ms"] for row in window)})
    return {"sample_count": len(samples), "empty_idle_samples": len(grouped["empty-idle"]),
            "populated_idle_samples": len(grouped["populated-idle"]),
            "sampled_phase_resources": resources}


RUNTIME_DEFAULT_APPEARANCE = {
    "theme": 0, "density": 0, "emphasis": 1, "show_separators": True,
    "show_preview_tint": True, "show_empty_safety": True,
}


def decode_runtime_appearance_preference(data: bytes) -> dict:
    # Mirror preferences.rs decode_appearance, including its independent reserved bytes.
    require(type(data) is bytes and len(data) == 24,
            "Runtime appearance preference length is invalid.")
    require(data[:8] == b"DRAPPR\0\0" and data[8:12] == bytes((1, 8, 0, 0)),
            "Runtime appearance preference header is invalid.")
    checksum = 2166136261
    for byte in data[:20]:
        checksum = ((checksum ^ byte) * 16777619) & 0xffffffff
    require(int.from_bytes(data[20:24], "little") == checksum,
            "Runtime appearance preference checksum is invalid.")
    require(data[18:20] == b"\0\0" and data[12] <= 2 and data[13] <= 3 and
            data[14] <= 2 and all(value in (0, 1) for value in data[15:18]),
            "Runtime appearance preference reserved bytes, enums, or flags are invalid.")
    return {"theme": data[12], "density": data[13], "emphasis": data[14],
            "show_separators": data[15] == 1, "show_preview_tint": data[16] == 1,
            "show_empty_safety": data[17] == 1}


def validate_runtime_appearance_preference(value: object) -> None:
    if value == "absent":
        return
    record = exact_keys(value, {"status", "bytes", "sha256", "bytes_hex", "value"},
                        "runtime persisted appearance preference")
    require(record["status"] == "valid-saved" and int_equals(record["bytes"], 24) and
            type(record["bytes_hex"]) is str and
            re.fullmatch(r"[0-9a-f]{48}", record["bytes_hex"]) is not None,
            "Runtime persisted appearance record is not a bounded product-format snapshot.")
    data = bytes.fromhex(record["bytes_hex"])
    decoded = decode_runtime_appearance_preference(data)
    require(typed_equal(record["value"], decoded) and
            typed_equal(decoded, RUNTIME_DEFAULT_APPEARANCE) and
            record["sha256"] == sha256_bytes(data),
            "Runtime persisted appearance differs from the default System snapshot or its bytes.")


def validate_runtime_appearance(environment: dict, process_id: int) -> dict:
    observation = exact_keys(environment.get("appearance"),
        {"preference_before", "preference_after", "pre_launch_resolution", "ready_resolution",
         "pre_close_resolution", "ready_menu", "pre_close_menu"}, "runtime appearance")
    require(observation["preference_before"] == "absent",
            "Runtime baseline startup appearance preference override is present or unobserved.")
    validate_runtime_appearance_preference(observation["preference_after"])
    for phase in ("pre_launch_resolution", "ready_resolution", "pre_close_resolution"):
        resolution = exact_keys(observation[phase],
            {"query", "foreground_argb", "resolved_theme", "system_visual_style"},
            f"runtime appearance {phase}")
        color = resolution["foreground_argb"]
        style = exact_keys(resolution["system_visual_style"],
            {"theme_path_sha256", "theme_color", "theme_size", "forced_colors"},
            f"runtime appearance {phase} visual style")
        require(resolution["query"] ==
                "UISettings.GetColorValue(UIColorType.Foreground)+SPI_GETHIGHCONTRAST" and
                type(color) is list and len(color) == 4 and
                all(type(value) is int and 0 <= value <= 255 for value in color) and
                color[0] == 255 and style["forced_colors"] is False and
                resolution["resolved_theme"] == "light" and
                color[1] * 299 + color[2] * 587 + color[3] * 114 < 128000 and
                type(style["theme_path_sha256"]) is str and
                SHA256.fullmatch(style["theme_path_sha256"]) is not None and
                all(type(style[name]) is str and len(style[name]) <= 4096
                    for name in ("theme_color", "theme_size")),
                "Runtime baseline System appearance is not observed Light without Forced Colors.")
    session = None
    for phase in ("ready_menu", "pre_close_menu"):
        menu = exact_keys(observation[phase], {"hwnd", "pid", "session_id", "menu_checked"},
                          f"runtime appearance {phase}")
        checked_int(menu["session_id"], 1, 0xffffffff, "runtime appearance menu session")
        require(typed_equal(menu, {
            "hwnd": nested(environment, "main_window", "hwnd"), "pid": process_id,
            "session_id": menu["session_id"], "menu_checked": [
                {"command_id": 0x9010, "checked": True},
                {"command_id": 0x9011, "checked": False},
                {"command_id": 0x9012, "checked": False}]}) and
                (session is None or menu["session_id"] == session),
                "Runtime baseline System appearance menu is not bound to its product window.")
        session = menu["session_id"]
    return observation


RUNTIME_STARTUP_INTERVALS = {
    "launch_request_to_main_bound_ms": ("launch_request_ticks", "main_window_bound_ticks"),
    "process_start_to_main_bound_lower_ms": ("process_create_end_ticks", "main_window_bound_ticks"),
    "process_start_to_main_bound_upper_ms": ("process_create_begin_ticks", "main_window_bound_ticks"),
    "main_bound_to_ready_ms": ("main_window_bound_ticks", "command_ready_ticks"),
    "launch_request_to_ready_ms": ("launch_request_ticks", "command_ready_ticks"),
    "process_start_to_ready_lower_ms": ("process_create_end_ticks", "command_ready_ticks"),
    "process_start_to_ready_upper_ms": ("process_create_begin_ticks", "command_ready_ticks"),
}


def validate_readiness_brackets(value: object, *, process_id: int,
                                process_start_utc_ticks: int, main_window_handle: int,
                                expected_frequency: int,
                                operations: list[tuple[str, str, int | None]],
                                startup_ready_ticks: int | None = None,
                                expected_main_bound_ticks: int | None = None,
                                timeline_events: list[dict] | None = None) -> dict:
    """Validate raw observer queries; these bound observation, not screen presentation."""
    require(isinstance(value, list) and len(value) == len(operations) + 1,
            "Readiness bracket inventory is missing or duplicated.")
    frequency = None
    previous_end = 0
    boundaries = {(row["operation"], row["step"]): row["ticks"]
                  for row in (timeline_events or [])}
    summaries = []
    for index, record in enumerate(value):
        expected_operation, expected_predicate, _ = (
            ("startup-main-window", "bound-main-window", None) if index == 0
            else operations[index - 1])
        fields = {"operation", "predicate", "observation", "qpc_frequency",
                  "process_id", "process_start_utc_ticks", "main_window_handle"}
        fields.update({"begin_ticks", "end_ticks"} if index == 0 else {"probes"})
        row = exact_keys(record, fields, f"readiness bracket {index}")
        require(row["operation"] == expected_operation and
                row["predicate"] == expected_predicate and
                row["observation"] == ("opaque-observer-envelope" if index == 0 else
                                       "polled-monotonic-predicate"),
                "Readiness bracket operation or predicate differs.")
        require(int_equals(row["process_id"], process_id) and
                int_equals(row["process_start_utc_ticks"], process_start_utc_ticks) and
                int_equals(row["main_window_handle"], main_window_handle),
                "Readiness bracket product process or main window identity differs.")
        observed_frequency = checked_int(row["qpc_frequency"], 1, 10**10,
                                         "readiness QPC frequency")
        frequency = observed_frequency if frequency is None else frequency
        require(observed_frequency == frequency == expected_frequency,
                "Readiness QPC clock differs from the bound product observation clock.")
        if index == 0:
            begin = checked_int(row["begin_ticks"], 1, 2**63 - 1, "main discovery begin")
            end = checked_int(row["end_ticks"], 1, 2**63 - 1, "main discovery end")
            require(begin < end and end - begin <= 600 * frequency and
                    (expected_main_bound_ticks is None or end == expected_main_bound_ticks),
                    "Main-window discovery envelope is invalid.")
            previous_end = end
            summaries.append({"operation": expected_operation,
                              "observation": "opaque-observer-envelope",
                              "begin_ticks": begin, "end_ticks": end})
            continue
        probes = row["probes"]
        require(isinstance(probes, list) and 1 <= len(probes) <= 6001,
                "Readiness query count is missing or unbounded.")
        first_begin = None
        last_false_begin = None
        last_false_end = None
        for probe_index, probe in enumerate(probes):
            query = exact_keys(probe, {"begin_ticks", "end_ticks", "ready"},
                               f"readiness query {index}:{probe_index}")
            begin = checked_int(query["begin_ticks"], 1, 2**63 - 1,
                                "readiness query begin")
            end = checked_int(query["end_ticks"], 1, 2**63 - 1,
                              "readiness query end")
            require(type(query["ready"]) is bool and begin <= end and
                    begin > previous_end and end - begin <= 600 * frequency and
                    (query["ready"] is (probe_index == len(probes) - 1)),
                    "Readiness queries are unordered, failed, or premature.")
            first_begin = begin if first_begin is None else first_begin
            previous_end = end
            if not query["ready"]:
                last_false_begin, last_false_end = begin, end
        bracket_begin = last_false_begin if last_false_begin is not None else first_begin
        bracket_end = previous_end
        require(bracket_end - bracket_begin <= 600 * frequency and
                (last_false_end is None or last_false_end < probes[-1]["begin_ticks"]),
                "Readiness observation bracket is inverted or out of bounds.")
        expected_end = operations[index - 1][2]
        if expected_end is None and timeline_events is not None:
            step = "rows_observed" if expected_predicate == "expected-row-count" else "command_ready"
            expected_end = boundaries.get((expected_operation, step))
        require(expected_end is None or bracket_end == expected_end,
                "Readiness first-positive query differs from its declared endpoint.")
        if expected_operation == "startup" and startup_ready_ticks is not None:
            require(bracket_end == startup_ready_ticks,
                    "Startup readiness bracket differs from the raw startup clock.")
        summaries.append({"operation": expected_operation, "predicate": expected_predicate,
                          "observation": "polled-monotonic-predicate",
                          "query_count": len(probes),
                          "last_false_begin_ticks": last_false_begin,
                          "first_true_end_ticks": bracket_end,
                          "uncertainty_ms": (bracket_end - bracket_begin) * 1000 / frequency,
                          "actual_intervals_ms": [
                              (probes[i]["begin_ticks"] - probes[i - 1]["end_ticks"]) *
                              1000 / frequency for i in range(1, len(probes))]})
    return {"qpc_frequency": frequency, "observations": summaries}


def validate_idle_cpu_windows(value: object, *, process_id: int,
                              process_start_utc_ticks: int, main_window_handle: int,
                              frequency: int, startup_ready_ticks: int) -> list[dict]:
    require(isinstance(value, list) and len(value) == 2,
            "Runtime idle CPU windows are missing or duplicated.")
    summaries = []
    previous_end = startup_ready_ticks
    for index, phase in enumerate(("empty-idle", "populated-idle")):
        window = exact_keys(value[index], {"phase", "before", "after"},
                            f"runtime {phase} CPU window")
        require(window["phase"] == phase, "Runtime idle CPU window phase order differs.")
        snapshots = []
        for name in ("before", "after"):
            snapshot = exact_keys(window[name], {"begin_ticks", "end_ticks", "process_id",
                "process_start_utc_ticks", "main_window_handle", "cpu_total_ticks"},
                f"runtime {phase} {name} CPU snapshot")
            begin = checked_int(snapshot["begin_ticks"], 1, 2**63 - 1,
                                "runtime idle CPU query begin")
            end = checked_int(snapshot["end_ticks"], 1, 2**63 - 1,
                              "runtime idle CPU query end")
            checked_int(snapshot["cpu_total_ticks"], 0, 2**63 - 1,
                        "runtime process CPU total ticks")
            require(begin <= end and end - begin <= 30 * frequency and
                    int_equals(snapshot["process_id"], process_id) and
                    int_equals(snapshot["process_start_utc_ticks"], process_start_utc_ticks) and
                    int_equals(snapshot["main_window_handle"], main_window_handle),
                    "Runtime idle CPU query or process binding differs.")
            snapshots.append(snapshot)
        before, after = snapshots
        elapsed_lower_ms = (after["begin_ticks"] - before["end_ticks"]) * 1000 / frequency
        elapsed_upper_ms = (after["end_ticks"] - before["begin_ticks"]) * 1000 / frequency
        cpu_delta_ms = (after["cpu_total_ticks"] - before["cpu_total_ticks"]) / 10000
        require(before["begin_ticks"] > previous_end and
                elapsed_lower_ms >= 30000 and elapsed_upper_ms <= 600000 and
                0 <= cpu_delta_ms <= elapsed_upper_ms * 64,
                "Runtime idle CPU interval is short, inverted, or impossible.")
        previous_end = after["end_ticks"]
        summaries.append({"phase": phase, "elapsed_lower_ms": elapsed_lower_ms,
                          "elapsed_upper_ms": elapsed_upper_ms,
                          "cpu_delta_ms": cpu_delta_ms})
    return summaries


def validate_runtime_startup(value: object, label: str) -> dict:
    startup = exact_keys(value, {"clock", *RUNTIME_STARTUP_INTERVALS,
        "main_hwnd_bound", "empty_grid", "import_command_enabled"}, label)
    ticks = ("launch_request_ticks", "process_create_begin_ticks", "process_create_end_ticks",
             "main_window_bound_ticks", "command_ready_ticks")
    clock = exact_keys(startup["clock"], {"qpc_frequency", *ticks}, f"{label}.clock")
    for name, number in clock.items():
        checked_int(number, 1, 2**63 - 1, f"{label}.clock.{name}")
    require(all(clock[left] <= clock[right] for left, right in zip(ticks, ticks[1:])),
            "Runtime baseline raw startup boundaries are inverted.")
    for name, (begin, end) in RUNTIME_STARTUP_INTERVALS.items():
        observed = runtime_ms(startup[name], f"{label}.{name}",
                              minimum=0.001 if name == "launch_request_to_ready_ms" else 0)
        expected = (clock[end] - clock[begin]) * 1000.0 / clock["qpc_frequency"]
        # The producer rounds to three decimals. Compare with the unrounded
        # endpoint delta so .NET/Python midpoint differences stay inside the rounding envelope.
        require(0 <= expected <= 600000 and abs(observed - expected) <= 0.00051 and
                abs(observed * 1000 - round(observed * 1000)) <= 0.000001,
                f"Runtime baseline startup interval {name} differs from its raw QPC boundaries.")
    require(all(startup[name] is True for name in
                ("main_hwnd_bound", "empty_grid", "import_command_enabled")),
            "Runtime baseline main window or command readiness observation is incomplete.")
    return startup


def validate_runtime_early_host_receipt(run_root: Path, files: dict[str, dict],
                                        manifest: dict, transport: dict, owned: dict,
                                        input_hash: str) -> dict:
    leaf = "runtime-baseline-early-host.json"
    require(leaf in files and files[leaf]["bytes"] <= 8192,
            "Runtime baseline early host receipt is missing or oversized.")
    receipt, data = read_json(run_root / "output", Path(leaf), "runtime baseline early host receipt")
    receipt = exact_keys(receipt, {"schema_version", "kind", "run_id", "run_name",
        "host_output_root", "input_manifest_sha256", "source_sha", "tooling_source_sha",
        "bundle_manifest_sha256", "application_sha256", "vm_id", "runner_sid",
        "runner_session_id", "guest_root", "trusted_task_root", "trusted_application_path",
        "action_executable", "action_arguments_sha256", "action_working_directory",
        "task_principal_sid", "desktop_lease_id",
        "desktop_nonce", "anchor_nonce", "root_created_utc"}, "runtime early host receipt")
    require(len(data) == files[leaf]["bytes"] and sha256_bytes(data) == files[leaf]["sha256"],
            "Runtime baseline early host receipt differs from indexed bytes.")
    for name in ("run_id", "run_name", "input_manifest_sha256", "source_sha",
                 "tooling_source_sha", "bundle_manifest_sha256", "application_sha256",
                 "vm_id", "runner_sid", "guest_root", "trusted_task_root",
                 "trusted_application_path", "action_executable", "action_arguments_sha256",
                 "action_working_directory", "task_principal_sid",
                 "desktop_lease_id", "anchor_nonce"):
        require(type(receipt[name]) is str and 0 < len(receipt[name]) <= 4096,
                f"Runtime baseline early host {name} is invalid.")
    roots = owned["root_records"]
    task = owned["task_execution"]
    anchor = owned["protected_anchor_initial"]
    trusted_bundle = roots["trusted"]["path"] + r"\bundle"
    expected_application = trusted_bundle + r"\DarkReNamer.exe"
    output_path = receipt["host_output_root"]
    require(type(output_path) is str and len(output_path) <= 4096 and
            (output_path.startswith("/") or re.match(r"^[A-Za-z]:\\", output_path)) and
            output_path.replace("\\", "/").endswith("/" + manifest["run_id"] + "/output") and
            ".." not in output_path.replace("\\", "/").split("/"),
            "Runtime baseline early host output path is not bound to its run leaf.")
    created = receipt["root_created_utc"]
    require(type(created) is str and
            re.fullmatch(r"\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d{7}Z", created) is not None and
            created >= anchor["pre_name_utc"],
            "Runtime baseline early root creation time is invalid.")
    require(int_equals(receipt["schema_version"], 1) and
            receipt["kind"] == "runtime_baseline_early_host_identity" and
            receipt["run_id"] == manifest["run_id"] == RUNTIME_BASELINE_RUN_ID and
            receipt["run_name"] == owned["run_name"] == task["task_name"] and
            receipt["input_manifest_sha256"] == input_hash and
            receipt["source_sha"] == manifest["source_sha"] and
            receipt["tooling_source_sha"] == manifest.get("tooling_source_sha", manifest["source_sha"]) ==
                anchor["source_sha"] and
            receipt["bundle_manifest_sha256"] == manifest["bundle_manifest"]["sha256"] ==
                anchor["bundle_sha256"] and
            receipt["application_sha256"] == manifest["artifacts"]["application"]["sha256"] and
            receipt["vm_id"] == transport["vm_id"] == anchor["vm_id"] and
            receipt["runner_sid"] == owned["runner_sid"] and
            int_equals(receipt["runner_session_id"], owned["runner_session_id"]) and
            receipt["guest_root"].casefold() == roots["guest"]["path"].casefold() and
            receipt["trusted_task_root"].casefold() == roots["trusted"]["path"].casefold() and
            receipt["trusted_application_path"].casefold() == expected_application.casefold() and
            receipt["action_executable"].casefold() == task["action_executable"].casefold() and
            receipt["action_arguments_sha256"] ==
                sha256_bytes(task["action_arguments"].encode("utf-8")) and
            receipt["action_working_directory"].casefold() ==
                roots["trusted"]["path"].casefold() and
            receipt["task_principal_sid"] == owned["runner_sid"] and
            ('-bundleroot "' + trusted_bundle + '"').casefold() in
                task["action_arguments"].casefold() and
            receipt["desktop_lease_id"] == transport["desktop_lease_id"] and
            type(receipt["desktop_nonce"]) is str and
            re.fullmatch(r"[0-9a-f]{32}", receipt["desktop_nonce"]) is not None and
            receipt["desktop_nonce"] == transport.get("runtime_early_desktop_nonce") and
            receipt["anchor_nonce"] == anchor["anchor_nonce"],
            "Runtime baseline early host receipt differs from the bound source, task, or owned roots.")
    return receipt


def validate_runtime_baseline_metrics(scenario: object, *,
                                      require_readiness_brackets: bool = False) -> dict:
    scenario = exact_keys(scenario, {"mode", "plan", "system_resolution", "executable_sha256",
        "cells", "environment", "disk_unchanged", "journal_residue_count", "wakeups", "appearance"},
        "runtime baseline scenario")
    require(scenario["mode"] == RUNTIME_BASELINE_MODE and
            typed_equal(scenario["plan"], RUNTIME_BASELINE_PLAN) and
            scenario["appearance"] == "light" and scenario["disk_unchanged"] is True and
            int_equals(scenario["journal_residue_count"], 0) and
            scenario["wakeups"] == {"status": "not_run", "reason": "no-supported-process-wakeup-counter"},
            "Runtime baseline scenario plan, disk, or measurement scope differs.")
    resolution = exact_keys(scenario["system_resolution"],
                            {"language", "selected_tag", "preferred_tags"}, "system language")
    tags = resolution["preferred_tags"]
    require(type(tags) is list and 1 <= len(tags) <= 128 and
            all(type(tag) is str and 0 < len(tag) <= 128 for tag in tags),
            "Runtime baseline system language inventory is invalid.")
    selected = next((tag for tag in tags if re.match(r"^(ko|en|ja)(?:-|$)", tag, re.I)), None)
    require(resolution["language"] == "ko" and type(resolution["selected_tag"]) is str and
            resolution["selected_tag"] == selected and
            re.match(r"^ko(?:-|$)", resolution["selected_tag"], re.I) is not None,
            "Runtime baseline prepared VM did not resolve System to Korean.")
    cells = scenario["cells"]
    require(type(cells) is list and len(cells) == 3 and
            [row.get("id") if type(row) is dict else None for row in cells] ==
            RUNTIME_BASELINE_PLAN["startup_cells"],
            "Runtime baseline requires exactly three ordered independent startup cells.")
    require(type(scenario["executable_sha256"]) is str and
            SHA256.fullmatch(scenario["executable_sha256"]) is not None,
            "Runtime baseline executable hash is invalid.")
    metrics = []
    for index, cell in enumerate(cells):
        cell = exact_keys(cell, {"id", "preference_kind", "preference_value", "resolved_language",
            "process_id", "process_start_utc_ticks", "startup", "preference_before",
            "preference_after", "menu", "empty_idle", "import", "icon_settlement",
            "populated_idle", "transforms", "samples", "phase_summary", "normal_exit_code",
            "disk_unchanged", "journal_residue_count", "environment"} |
            ({"readiness_brackets", "idle_cpu_windows"} if require_readiness_brackets else set()),
            f"runtime baseline cell {index}")
        expected_id = RUNTIME_BASELINE_PLAN["startup_cells"][index]
        expected_value, language = ((0, "ko") if index < 2 else (2, "en"))
        require(cell["id"] == expected_id and cell["preference_kind"] ==
                ("absent" if index == 0 else "valid-saved") and
                int_equals(cell["preference_value"], expected_value) and
                cell["resolved_language"] == language and
                cell["disk_unchanged"] is True and
                int_equals(cell["journal_residue_count"], 0) and
                int_equals(cell["normal_exit_code"], 0) and
                type(cell["process_id"]) is int and cell["process_id"] > 0 and
                type(cell["process_start_utc_ticks"]) is int and
                cell["process_start_utc_ticks"] > 504911232000000000,
                "Runtime baseline cell identity, exit, or fixture differs.")
        before = exact_keys(cell["preference_before"], {"status", "value", "sha256"},
                            f"runtime baseline {expected_id} preference before")
        after = exact_keys(cell["preference_after"], {"status", "value", "sha256"},
                           f"runtime baseline {expected_id} preference after")
        expected_hash = runtime_language_preference_hash(expected_value)
        require((before == {"status": "absent", "value": None, "sha256": None} if index == 0 else
                 typed_equal(before, {"status": "valid-saved", "value": expected_value, "sha256": expected_hash})) and
                (after == {"status": "absent", "value": None, "sha256": None} or
                 typed_equal(after, {"status": "valid-saved", "value": 0, "sha256": expected_hash})
                 if index == 0 else typed_equal(after, before)),
                "Runtime baseline exact language preference bytes or state differ.")
        menu = exact_keys(cell["menu"], {"parent", "options", "checked_command"},
                          f"runtime baseline {expected_id} menu")
        parent, system_label = (("언어(&L) · 다음 실행부터", "시스템 언어") if language == "ko"
                                else ("&Language · next startup", "System language"))
        require(typed_equal(menu, {"checked_command": 0x9020 + expected_value,
                                  "parent": parent,
                                  "options": [system_label, "한국어", "English", "日本語"]}),
                "Runtime baseline resolved menu radio or labels differ.")
        startup = validate_runtime_startup(cell["startup"], f"runtime baseline {expected_id} startup")
        request_ms = startup["launch_request_to_ready_ms"]
        environment = cell["environment"]
        region = exact_keys(nested(environment, "region"), {"culture", "ui_culture", "timezone"},
                            "runtime baseline region")
        require(all(type(region[name]) is str and 0 < len(region[name]) <= 128 for name in region) and
                typed_equal(region, nested(scenario["environment"], "region")),
                "Runtime baseline cell region differs from the fixed VM region.")
        require(nested(environment, "physical_screen", "width") == 1366 and
                nested(environment, "physical_screen", "height") == 768 and
                nested(environment, "hwnd_dpi") == 96 and
                nested(environment, "text_scale_factor_percent") == 100 and
                int_equals(nested(environment, "main_window", "process_id"), cell["process_id"]) and
                type(nested(environment, "main_window", "hwnd")) is int and
                nested(environment, "main_window", "hwnd") > 0,
                "Runtime baseline cell display or bound main HWND differs.")
        if require_readiness_brackets:
            readiness = validate_readiness_brackets(
                cell["readiness_brackets"], process_id=cell["process_id"],
                process_start_utc_ticks=cell["process_start_utc_ticks"],
                main_window_handle=environment["main_window"]["hwnd"],
                expected_frequency=startup["clock"]["qpc_frequency"],
                expected_main_bound_ticks=startup["clock"]["main_window_bound_ticks"],
                operations=[("startup", "import-command-enabled", startup["clock"]["command_ready_ticks"])] +
                ([ ("runtime-import-1000", "expected-row-count", cell["import"]["row_observed_ticks"]),
                   ("runtime-import-1000", "import-command-enabled", cell["import"]["command_ready_ticks"]) ]
                 if index == 0 else []),
                startup_ready_ticks=startup["clock"]["command_ready_ticks"])
            if index == 0:
                require(readiness["observations"][2]["first_true_end_ticks"] <=
                        readiness["observations"][3]["first_true_end_ticks"],
                        "Runtime import readiness completed before row observation.")
        validate_runtime_appearance(environment, cell["process_id"])
        if index:
            require(all(cell[name] is None for name in ("empty_idle", "import", "icon_settlement",
                "populated_idle", "transforms", "samples", "phase_summary") +
                (("idle_cpu_windows",) if require_readiness_brackets else ())),
                "Saved-language startup cell contained undeclared workload.")
            metrics.append({"id": expected_id, "startup_ms": request_ms, "startup": startup})
            continue
        require(typed_equal(scenario["environment"], environment) and
                int_equals(exact_keys(cell["empty_idle"], {"elapsed_ms", "rows"}, "empty idle")["rows"], 0) and
                int_equals(exact_keys(cell["populated_idle"], {"elapsed_ms", "rows", "end_status"},
                           "populated idle")["rows"], 1000),
                "Runtime baseline fresh System idle state differs.")
        imported = exact_keys(cell["import"], {"rows", "observed_rows", "data_ready_ms",
            "command_ready_after_rows_ms"} |
            ({"open_ticks", "row_observed_ticks", "command_ready_ticks"}
             if require_readiness_brackets else set()), "runtime import")
        require(int_equals(imported["rows"], 1000) and int_equals(imported["observed_rows"], 1000) and
                runtime_ms(imported["data_ready_ms"], "import data ready", minimum=0.001) > 0 and
                runtime_ms(imported["command_ready_after_rows_ms"], "import command ready") >= 0,
                "Runtime baseline one ordinary import or command readiness differs.")
        if require_readiness_brackets:
            require(all(type(imported[name]) is int and imported[name] > 0 for name in
                        ("open_ticks", "row_observed_ticks", "command_ready_ticks")) and
                    imported["open_ticks"] < imported["row_observed_ticks"] <=
                    imported["command_ready_ticks"],
                    "Runtime import raw readiness endpoints are unordered.")
            cpu_windows = validate_idle_cpu_windows(
                cell["idle_cpu_windows"], process_id=cell["process_id"],
                process_start_utc_ticks=cell["process_start_utc_ticks"],
                main_window_handle=environment["main_window"]["hwnd"],
                frequency=startup["clock"]["qpc_frequency"],
                startup_ready_ticks=startup["clock"]["command_ready_ticks"])
        receipt = validate_runtime_icon_receipt(cell["icon_settlement"], "runtime icon settlement")
        after = validate_icon_status(cell["populated_idle"]["end_status"], 1000,
                                     "runtime populated idle icon status")
        require(imported["data_ready_ms"] == receipt["data_ready_ms"] and
                icon_terminal(after) and
                all(after[name] == receipt["confirmation_status"][name] for name in
                    ("session", "generation", "model_revision")),
                "Runtime baseline populated idle did not retain the settled icon generation.")
        transforms = cell["transforms"]
        require(type(transforms) is list and len(transforms) == 3,
                "Runtime baseline requires exactly three proposal transforms.")
        for transform, (name, target) in zip(transforms,
            (("grow", "expanded-ordinary-0000.txt"), ("shrink", "x.txt"),
             ("no-op", "ordinary-0000.txt")), strict=True):
            row = exact_keys(transform, {"id", "source", "proposal", "reset",
                "edit_elapsed_ms", "reset_elapsed_ms", "reset_required"},
                f"runtime transform {name}")
            require(row["id"] == name and row["source"] == row["reset"] == "ordinary-0000.txt" and
                    row["proposal"] == target and row["reset_required"] is (name != "no-op") and
                    runtime_ms(row["edit_elapsed_ms"], f"runtime {name} edit", minimum=0.001) > 0 and
                    (runtime_ms(row["reset_elapsed_ms"], f"runtime {name} reset", minimum=0.001) > 0
                     if name != "no-op" else runtime_ms(row["reset_elapsed_ms"], "runtime no-op reset") == 0),
                    "Runtime baseline proposal or reset differs.")
        metrics.append({"id": expected_id, "startup_ms": request_ms, "startup": startup,
                        "import": imported, "transforms": transforms,
                        "icon_settled_observed_ms": receipt["icon_settled_observed_ms"],
                        **({"idle_cpu_windows": cpu_windows} if require_readiness_brackets else {}),
                        **validate_runtime_samples(cell)})
    require(len({(cell["process_id"], cell["process_start_utc_ticks"]) for cell in cells}) == 3,
            "Runtime baseline startup cells reused a product process.")
    require(all(cells[index]["process_start_utc_ticks"] < cells[index + 1]["process_start_utc_ticks"]
                for index in range(2)) and
            cells[-1]["process_start_utc_ticks"] - cells[0]["process_start_utc_ticks"] <= 6000000000,
            "Runtime baseline startup cell creation times did not advance inside its fixed deadline.")
    return {"cells": metrics, "wakeups": "not-measured"}


def validate_runtime_baseline_run(root: Path, run_id: str, source_sha: str,
                                  *, source_repo: Path | None = None) -> dict:
    require(run_id == RUNTIME_BASELINE_RUN_ID, "Runtime baseline run id is invalid.")
    run_root = root / run_id
    require(run_root.is_dir() and not run_root.is_symlink(), "Runtime baseline run directory is missing.")
    manifest, input_bytes = validate_input_manifest(
        run_root, source_sha, expected_profile_sha256=OWNED_PERFORMANCE_PROFILE_SHA256,
        source_repo=source_repo)
    require(manifest["request"]["mode"] == RUNTIME_BASELINE_MODE,
            "Runtime baseline request mode differs.")
    input_hash = sha256_bytes(input_bytes)
    _, cleanup_bytes = validate_cleanup(run_root, input_hash)
    _, collection_bytes, files = validate_collection(run_root, input_hash)
    require(sum(row["bytes"] for row in files.values()) <= 32 * 1024 * 1024 and
            sum(name.endswith(".png") for name in files) == 1,
            "Runtime baseline exceeds its fixed 32 MiB/one-PNG output budget.")
    _, postlaunch = validate_platform_preflight(run_root, manifest, input_hash)
    result, _ = read_json(run_root / "output", Path("run-result.json"), "runtime baseline result")
    result = exact_keys(result, {"schema_version", "diagnostic", "run_id", "input_manifest_sha256",
        "collection_sha256", "cleanup_sha256", "source_sha", "application_sha256",
        "observer_sha256", "observer_result_sha256", "status", "exit_code"},
        "runtime baseline result")
    artifacts = manifest["artifacts"]
    require(int_equals(result["schema_version"], 1) and
            result["diagnostic"] == RUNTIME_BASELINE_MODE and result["run_id"] == run_id and
            result["input_manifest_sha256"] == input_hash and
            result["collection_sha256"] == sha256_bytes(collection_bytes) and
            result["cleanup_sha256"] == sha256_bytes(cleanup_bytes) and
            result["source_sha"] == source_sha and
            result["application_sha256"] == artifacts["application"]["sha256"] and
            result["observer_sha256"] == artifacts["observer"]["sha256"] and
            result["status"] == "review_required" and int_equals(result["exit_code"], 0),
            "Runtime baseline normalized result or retained hash differs.")
    transport = validate_transport_exit(run_root, files, 0)
    raw, raw_bytes = read_json(run_root / "output", Path("acceptance-result.json"),
                               "runtime baseline observer")
    observations, observation_bytes = read_json(run_root / "output",
                                                Path("acceptance-observations.json"),
                                                "runtime baseline observations")
    require(result["observer_result_sha256"] == sha256_bytes(raw_bytes) ==
            files["acceptance-result.json"]["sha256"] and
            sha256_bytes(observation_bytes) == files["acceptance-observations.json"]["sha256"] and
            raw.get("observations") == {"file": "acceptance-observations.json",
                                        "sha256": sha256_bytes(observation_bytes)} and
            typed_equal(raw.get("acceptance_observations"), observations) and
            typed_equal(nested(raw, "assertions", "scenario"), observations.get("scenario")),
            "Runtime baseline protected observations are not source-bound.")
    require(raw.get("source_sha") == source_sha and
            nested(raw, "application", "sha256") == artifacts["application"]["sha256"] and
            raw.get("runner_sha256") == artifacts["runner"]["sha256"] and
            raw.get("acceptance_script_sha256") == artifacts["observer"]["sha256"] and
            raw.get("status") == "review_required" and
            nested(raw, "assertions", "overall") == "passed" and
            nested(raw, "assertions", "scope") == "runtime-baseline-production-v2" and
            raw.get("process_cleanup") is True and raw.get("guest_cleanup") is True and
            nested(raw, "capture", "status") == "passed" and
            nested(raw, "keyboard", "status") == "not_run" and
            nested(raw, "accessibility", "status") == "not_run",
            "Runtime baseline observer identity, scope, or cleanup differs.")
    require(int_equals(raw.get("schema_version"), 1) and
            int_equals(observations.get("schema_version"), 1) and
            observations.get("run_id") == run_id,
            "Runtime baseline raw observer or observation identity differs.")
    scenario = observations.get("scenario")
    metrics = validate_runtime_baseline_metrics(
        scenario, require_readiness_brackets=manifest["request"].get(
            "readiness_bracket_contract") == READINESS_BRACKET_CONTRACT)
    require(scenario["executable_sha256"] == artifacts["application"]["sha256"],
            "Runtime baseline scenario executable hash differs.")
    cleanup = verify_controller_cleanup(transport.get("raw_cleanup"), profile_id=V2_PROFILE_ID,
                                        profile_sha256=manifest["acceptance_profile_sha256"])
    validate_current_protected_transport(manifest, transport)
    owned = cleanup["owned_resource_evidence"]
    early_receipt = validate_runtime_early_host_receipt(
        run_root, files, manifest, transport, owned, input_hash)
    jobs = raw.get("process_job_cleanup")
    require(type(jobs) is list and len(jobs) == 3 and
            typed_equal(jobs, owned["process_job_cleanup"]) and
            typed_equal(raw.get("observer_lifecycle"), owned["task_execution"]["observer_lifecycle"]),
            "Runtime baseline must bind three owned Jobs and the observer lifetime.")
    expected = [(cell["process_id"], cell["process_start_utc_ticks"])
                for cell in scenario["cells"]]
    verify_process_job_cleanup(jobs, expected_processes=expected)
    # The controller inventory is unordered; cells, lifecycles and Jobs retain launch order.
    require([(job["pid"], job["process_start_time_utc_ticks"]) for job in jobs] ==
            [(pid, str(ticks)) for pid, ticks in expected],
            "Runtime baseline owned Jobs differ from launch order.")
    require(len(owned["declared_processes"]) == 3 and
            {(row["pid"], row["start_time_utc_ticks"]) for row in owned["declared_processes"]} ==
            {(pid, str(ticks)) for pid, ticks in expected} and
            owned["task_execution"]["terminal"] is True and
            owned["task_execution"]["exit_code"] == 0 and
            postlaunch["target"]["process_id"] in {pid for pid, _ in expected},
            "Runtime baseline declared process inventory or postlaunch target differs.")
    lifecycles = raw.get("process_lifecycles")
    require(type(lifecycles) is list and len(lifecycles) == 3,
            "Runtime baseline product lifecycles are incomplete.")
    shared_executable_path = None
    for cell, wrapped in zip(scenario["cells"], lifecycles, strict=True):
        life = exact_keys(exact_keys(wrapped, {"process_lifecycle"},
                                     "runtime lifecycle")["process_lifecycle"],
                          {"pid", "session_id", "start_time_utc_ticks", "creation_filetime",
                           "executable_path", "executable_sha256", "start_observed",
                           "exit_observed", "exit_method", "exit_code"}, "runtime product lifecycle")
        path = life["executable_path"]
        require(type(path) is str and re.fullmatch(r"[A-Za-z]:\\.+", path) is not None and
                (shared_executable_path is None or path == shared_executable_path) and
                path.casefold() == early_receipt["trusted_application_path"].casefold(),
                "Runtime baseline product executable paths differ or are not absolute Windows paths.")
        shared_executable_path = path
        require(int_equals(life["pid"], cell["process_id"]) and
                type(life["creation_filetime"]) is int and
                type(life["session_id"]) is int and
                life["start_time_utc_ticks"] == str(cell["process_start_utc_ticks"]) and
                life["creation_filetime"] == cell["process_start_utc_ticks"] -
                    504911232000000000 and
                life["session_id"] == owned["runner_session_id"] and
                nested(cell["environment"], "appearance", "ready_menu", "session_id") ==
                    owned["runner_session_id"] and
                type(life["executable_path"]) is str and life["executable_path"] and
                life["executable_sha256"] == artifacts["application"]["sha256"] and
                life["start_observed"] is True and life["exit_observed"] is True and
                life["exit_method"] == "normal-close" and int_equals(life["exit_code"], 0),
                "Runtime baseline product lifecycle did not close normally from the source executable.")
    validate_owned_performance_desktop(run_root, files, manifest, transport, owned)
    verify_owned_performance_text_scale(observations)
    captures = raw.get("screenshots")
    capture = "runtime-baseline-populated.png"
    require(capture in files and type(captures) is list and len(captures) == 1 and
            captures[0].get("file") == capture and
            captures[0].get("sha256") == files[capture]["sha256"],
            "Runtime baseline settled populated screenshot is missing or unbound.")
    return {"run_id": run_id, "source_sha": source_sha,
            "application_sha256": artifacts["application"]["sha256"],
            "bundle_mode": "prepared", "metrics": metrics,
            "full_four_run_regression": "not-run", "performance_batch": "not-run",
            "release_campaign": "not-run"}


def validate_gui_import_feedback_clock(value: object, *, opened: int, observed: int,
                                       command: int, frequency: int, pid: int,
                                       start: int, hwnd: int) -> tuple[int, int]:
    pair = exact_keys(value, {"definition", "before", "after"},
                      "GUI import feedback event")
    require(pair["definition"] ==
            "owner-thread-import-cancel-control-availability-committed",
            "GUI import feedback does not identify the native control state.")
    fields = {"query_begin_ticks", "query_end_ticks", "qpc_frequency", "revision",
              "import_feedback_ticks", "process_id", "process_start_utc_ticks",
              "main_window_handle"}
    before, after = (exact_keys(pair[side], fields, f"GUI import feedback {side} clock")
                     for side in ("before", "after"))
    for frame in (before, after):
        require(all(int_equals(frame[key], expected) for key, expected in (
            ("qpc_frequency", frequency), ("process_id", pid),
            ("process_start_utc_ticks", start), ("main_window_handle", hwnd))),
            "GUI import feedback clock frequency or product identity differs.")
        begin = checked_int(frame["query_begin_ticks"], 1, 2**63 - 1,
                            "import feedback query begin")
        end = checked_int(frame["query_end_ticks"], 1, 2**63 - 1,
                          "import feedback query end")
        checked_int(frame["revision"], 0, 2**63 - 1, "import feedback revision")
        checked_int(frame["import_feedback_ticks"], 0, 2**63 - 1,
                    "import feedback event tick")
        require(begin <= end and end - begin <= frequency,
                "GUI import feedback query interval is invalid or unbounded.")
    tick = after["import_feedback_ticks"]
    require(before["revision"] == before["import_feedback_ticks"] == 0 and
            before["query_end_ticks"] < opened < tick < observed <= command <
            after["query_begin_ticks"] <= after["query_end_ticks"] and
            after["revision"] == 1 and tick < after["query_begin_ticks"],
            "GUI import control feedback is missing, stale, or follows ready rows.")
    return tick, after["query_end_ticks"]


def validate_gui_apply_owner_clock(value: object, *, event: str, request_ticks: int,
                                   feedback_end_ticks: int, frequency: int, pid: int,
                                   start: int, hwnd: int,
                                   permitted_prior_revisions: range = range(1),
                                   previous: dict | None = None) -> tuple[int, dict]:
    pair = exact_keys(value, {"before", "after"}, f"GUI Apply {event} owner acceptance")
    fields = {"query_begin_ticks", "query_end_ticks", "qpc_frequency", "revision",
              "initial_apply_accepted_ticks", "confirmation_accepted_ticks",
              "cancel_accepted_ticks", "cancel_kind", "process_id",
              "process_start_utc_ticks", "main_window_handle"}
    before, after = (exact_keys(pair[side], fields, f"GUI Apply {event} {side} clock")
                     for side in ("before", "after"))
    for frame in (before, after):
        require(all(int_equals(frame[key], expected) for key, expected in (
            ("qpc_frequency", frequency), ("process_id", pid),
            ("process_start_utc_ticks", start), ("main_window_handle", hwnd))),
            "GUI Apply owner clock frequency or process identity differs.")
        begin = checked_int(frame["query_begin_ticks"], 1, 2**63 - 1,
                            "GUI Apply clock query begin")
        end = checked_int(frame["query_end_ticks"], 1, 2**63 - 1,
                          "GUI Apply clock query end")
        require(begin <= end and end - begin <= frequency and
                checked_int(frame["revision"], 0, 2**63 - 1,
                            "GUI Apply clock revision") >= 0 and
                all(checked_int(frame[key], 0, 2**63 - 1,
                                f"GUI Apply {key}") >= 0 for key in (
                    "initial_apply_accepted_ticks", "confirmation_accepted_ticks",
                    "cancel_accepted_ticks")) and
                checked_int(frame["cancel_kind"], 0, 4,
                            "GUI Apply cancel kind") in (0, 4) and
                ((frame["cancel_accepted_ticks"] == 0) == (frame["cancel_kind"] == 0)),
                "GUI Apply clock frame is invalid or unbounded.")
    key = {"initial": "initial_apply_accepted_ticks",
           "confirmation": "confirmation_accepted_ticks",
           "cancel": "cancel_accepted_ticks"}[event]
    require(before["query_end_ticks"] < request_ticks <= feedback_end_ticks <
            after["query_begin_ticks"] and
            before[key] == 0 and after["revision"] == before["revision"] + 1 and
            (request_ticks < after[key] if event == "cancel" else
             request_ticks <= after[key]) and after[key] <= feedback_end_ticks and
            after[key] <= after["query_begin_ticks"] and
            (after["cancel_kind"] == 4 if event == "cancel" else
             after["cancel_kind"] == 0),
            "GUI Apply owner acceptance is stale, unordered, or follows feedback.")
    if event == "initial":
        require(before["revision"] in permitted_prior_revisions and
                all(before[name] == 0 for name in (
                    "initial_apply_accepted_ticks", "confirmation_accepted_ticks",
                    "cancel_accepted_ticks")) and
                after["confirmation_accepted_ticks"] == after["cancel_accepted_ticks"] == 0,
                "GUI Apply initial owner event was already present before invocation.")
    else:
        require(previous is not None and
                previous["query_end_ticks"] < before["query_begin_ticks"] and
                before["revision"] == previous["revision"] and
                before["initial_apply_accepted_ticks"] ==
                    after["initial_apply_accepted_ticks"] ==
                    previous["initial_apply_accepted_ticks"] and
                (event != "cancel" or
                 before["confirmation_accepted_ticks"] ==
                    after["confirmation_accepted_ticks"] ==
                    previous["confirmation_accepted_ticks"]) and
                (event != "confirmation" or
                 before["cancel_accepted_ticks"] == after["cancel_accepted_ticks"] == 0),
                "GUI Apply owner clock no longer matches the prior accepted event.")
    return after[key], after


def validate_gui_import_invocation_timing(value: object, *, opened: int,
                                          accepted: int, observed: int,
                                          frequency: int, pid: int,
                                          start: int, hwnd: int) -> dict:
    """Validate one owned MTA Invoke receipt without assuming Invoke returns before acceptance."""
    timing = exact_keys(value, {
        "schema_version", "h1_ticks", "h2_ticks", "h3_ticks", "outcome",
        "request_open_ticks",
        "qpc_frequency", "process_id", "process_start_utc_ticks",
        "main_window_handle",
    }, "GUI import Invoke timing")
    h1 = checked_int(timing["h1_ticks"], 1, 2**63 - 1, "Invoke MTA entry")
    h2 = checked_int(timing["h2_ticks"], 1, 2**63 - 1, "Invoke call entry")
    h3 = checked_int(timing["h3_ticks"], 1, 2**63 - 1, "Invoke return or exception")
    require(int_equals(timing["schema_version"], 1) and
            timing["outcome"] == "returned" and
            int_equals(timing["request_open_ticks"], opened) and
            all(int_equals(timing[key], expected) for key, expected in (
                ("qpc_frequency", frequency), ("process_id", pid),
                ("process_start_utc_ticks", start), ("main_window_handle", hwnd))) and
            opened <= h1 <= h2 <= accepted <= observed and h2 <= h3 <= observed,
            "GUI import Invoke timing is missing, foreign, or unordered.")
    return {
        **timing,
        "accepted_import_start_ticks": accepted,
        "h0_to_h1_ms": (h1 - opened) * 1000 / frequency,
        "h1_to_h2_ms": (h2 - h1) * 1000 / frequency,
        "h2_to_product_acceptance_ms": (accepted - h2) * 1000 / frequency,
        "h2_to_h3_ms": (h3 - h2) * 1000 / frequency,
        "invoke_return_order": "before-or-at-acceptance" if h3 <= accepted else
                               "after-acceptance",
    }


def validate_gui_apply_metrics(scenario: object, initial: object, final: object,
                               *, require_product_trace: bool = False,
                               require_invocation_timing: bool = False) -> dict:
    scenario = exact_keys(scenario, {
        "mode", "case", "count", "qpc_frequency", "executable_sha256",
        "fixture_initial", "fixture_final", "native_process_lifetime", "process_id",
        "process_start_utc_ticks", "main_window_handle", "environment", "imports",
        "icon_settlement", "apply_request", "apply_execution", "journal_residue_count",
        "verification_begin_ticks", "verification_end_ticks", "samples",
        "close_readiness_wait", "close_readiness", "normal_close", "readiness_brackets",
        "appearance",
    } | ({"cancel"} if isinstance(scenario, dict) and scenario.get("case") == "cancel-10000"
         else set()), "GUI Apply scenario")
    case = scenario["case"]
    require(scenario["mode"] == GUI_APPLY_MODE and case in GUI_APPLY_CASES and
            scenario["appearance"] == "light", "GUI Apply mode or case differs.")
    count = int(case.split("-")[-1])
    cancelled = case == "cancel-10000"
    require(int_equals(scenario["count"], count) and
            int_equals(scenario["journal_residue_count"], 0),
            "GUI Apply count or journal disposition differs.")
    frequency = checked_int(scenario["qpc_frequency"], 1, 10**10, "GUI Apply QPC frequency")
    pid = checked_int(scenario["process_id"], 1, 0xffffffff, "GUI Apply process")
    start = checked_int(scenario["process_start_utc_ticks"], 1, 2**63 - 1,
                        "GUI Apply process start")
    hwnd = checked_int(scenario["main_window_handle"], 1, 2**63 - 1,
                       "GUI Apply main window")
    require(isinstance(initial, list) and isinstance(final, list) and
            len(initial) == len(final) == count, "GUI Apply full fixture inventories differ.")
    identities = set()
    for index, (before, after) in enumerate(zip(initial, final, strict=True)):
        before = exact_keys(before, {"name", "content_sha256", "identity"},
                            f"GUI Apply initial file {index}")
        after = exact_keys(after, {"name", "content_sha256", "identity"},
                           f"GUI Apply final file {index}")
        name = f"ordinary-{index:05d}.txt"
        content = hashlib.sha256(f"gui-apply-{index:05d}".encode("ascii")).hexdigest()
        identity = before["identity"]
        require(before["name"] == name and
                after["name"] == (name if cancelled else "sample-" + name) and
                before["content_sha256"] == after["content_sha256"] == content and
                isinstance(identity, str) and
                re.fullmatch(r"[0-9a-f]{8}:[0-9a-f]{16}", identity) is not None and
                after["identity"] == identity and identity not in identities,
                "GUI Apply file name, content, or NTFS identity differs.")
        identities.add(identity)
    imports = scenario["imports"]
    rows = [count] if count <= 1000 else [1000, 3250, 5500, 7750, 10000]
    require(isinstance(imports, list) and len(imports) == len(rows),
            "GUI Apply import stage count differs.")
    operations = []
    previous_command = 0
    import_feedback_tick = None
    import_feedback_discovered = None
    product_traces = []
    invocation_timings = []
    product_revision = 0
    product_thread = None
    for index, (item, expected_rows) in enumerate(zip(imports, rows, strict=True)):
        item = exact_keys(item, {"id", "expected_rows", "open_ticks",
                                 "rows_observed_ticks", "command_ready_ticks", "first_feedback"} |
                          ({"product_trace", "picker_request_ticks", "dialog_closed_ticks"} if require_product_trace or
                           isinstance(item, dict) and "product_trace" in item else set()) |
                          ({"invoke_timing"} if require_invocation_timing or
                           isinstance(item, dict) and "invoke_timing" in item else set()),
                          f"GUI Apply import {index}")
        stage = "initial" if index == 0 else f"remainder-{index - 1}"
        opened = checked_int(item["open_ticks"], 1, 2**63 - 1, "import Open")
        observed = checked_int(item["rows_observed_ticks"], 1, 2**63 - 1,
                               "import rows observed")
        command = checked_int(item["command_ready_ticks"], 1, 2**63 - 1,
                              "import command ready")
        require(item["id"] == stage and int_equals(item["expected_rows"], expected_rows) and
                previous_command < opened < observed <= command,
                "GUI Apply import Open, row, or command order differs.")
        if index == 0 and count >= 1000:
            import_feedback_tick, import_feedback_discovered = \
                validate_gui_import_feedback_clock(
                    item["first_feedback"], opened=opened, observed=observed,
                    command=command, frequency=frequency, pid=pid, start=start,
                    hwnd=hwnd)
        else:
            require(item["first_feedback"] is None,
                    "GUI Apply import feedback was attached to a different stage.")
        if "product_trace" in item:
            picker_requested = checked_int(item["picker_request_ticks"], 1, 2**63 - 1,
                                            "import picker request")
            dialog_closed = checked_int(item["dialog_closed_ticks"], 1, 2**63 - 1,
                                        "import dialog closure discovery")
            require(picker_requested < opened < dialog_closed <= observed,
                    "Import picker request or observed dialog closure is out of order.")
            trace = validate_import_trace(
                item["product_trace"], opened=opened, observed=observed, command=command,
                frequency=frequency, pid=pid, start=start, hwnd=hwnd,
                expected_generation=index + 1, expected_initial_revision=product_revision)
            frame = item["product_trace"]["after"]
            if "invoke_timing" in item:
                invocation = {"id": stage, "request_open_ticks": opened,
                              "generation": frame["generation"],
                              "session_id": frame["session_id"],
                              **validate_gui_import_invocation_timing(
                    item["invoke_timing"], opened=opened,
                    accepted=frame["events"]["accepted_import_start"],
                    observed=observed, frequency=frequency, pid=pid,
                    start=start, hwnd=hwnd)}
                feedback_interval = trace["first_functional_feedback_interval"]
                invocation["first_functional_feedback_interval_ticks"] = feedback_interval
                invocation["first_functional_feedback_tick"] = trace["first_functional_feedback_tick"]
                invocation["first_functional_feedback_gap"] = trace["first_functional_feedback_gap"]
                invocation["accepted_to_first_feedback_interval_ms"] = (
                    {"lower_ms": (feedback_interval["lower_ticks"] -
                                  frame["events"]["accepted_import_start"]) * 1000 / frequency,
                     "upper_ms": (feedback_interval["upper_ticks"] -
                                  frame["events"]["accepted_import_start"]) * 1000 / frequency}
                    if feedback_interval is not None else "not-observed")
                invocation_timings.append(invocation)
            require(product_thread in (None, frame["owner_thread_id"]),
                    "GUI import trace changed the owner thread across operations.")
            product_thread = frame["owner_thread_id"]
            product_revision = frame["final_model_revision"]
            if index == 0 and count >= 1000:
                require(frame["events"]["cancel_ready"] == import_feedback_tick,
                        "Import trace and retained Cancel-control clock disagree.")
            product_traces.append({"id": stage, "expected_rows": expected_rows,
                "picker_request_ticks": picker_requested, "dialog_closed_ticks": dialog_closed,
                "open_to_dialog_closed_observed_ms": (dialog_closed - opened) * 1000 / frequency,
                "dialog_closed_discovery_minus_product_acceptance_ms":
                    (dialog_closed - frame["events"]["accepted_import_start"]) * 1000 / frequency,
                **trace})
        elif "invoke_timing" in item:
            raise EvidenceError("GUI import Invoke timing has no product acceptance boundary.")
        operations.extend(((f"gui-apply-{stage}", "expected-row-count", observed),
                           (f"gui-apply-{stage}", "import-command-enabled", command)))
        previous_command = command
    icon = exact_keys(scenario["icon_settlement"], {
        "data_ready_ms", "icon_settled_observed_ms", "first_status", "settled_status",
        "confirmation_status", "poll_count", "unstable_query_attempts",
        "sampled_peak_pending", "sampled_peak_unresolved_rows"}, "GUI Apply icon settlement")
    settled = validate_icon_status(icon["settled_status"], count, "GUI Apply settled icons")
    confirmed_icons = validate_icon_status(icon["confirmation_status"], count,
                                           "GUI Apply confirmed icons")
    require(icon_terminal(settled) and icon_terminal(confirmed_icons) and
            settled["generation"] == confirmed_icons["generation"] and
            settled["model_revision"] == confirmed_icons["model_revision"] and
            runtime_ms(icon["icon_settled_observed_ms"], "GUI Apply icon settlement", minimum=0.001) >=
            runtime_ms(icon["data_ready_ms"], "GUI Apply icon data ready", minimum=0.001),
            "GUI Apply icons were not settled before the preview and close path.")
    request = exact_keys(scenario["apply_request"], {"input", "request_ticks",
        "owner_thread_acceptance",
        "planning_feedback", "confirmation_ready", "confirmation_handle",
        "expected_changed_rows"}, "GUI Apply request")
    execution = exact_keys(scenario["apply_execution"], {"invocation_ticks",
        "owner_thread_acceptance", "first_feedback",
        "outcome", "operation_ready", "native_preview_synchronization", "result_status", "rows",
        "import_command_enabled", "apply_command_enabled"}, "GUI Apply execution")
    requested = checked_int(request["request_ticks"], 1, 2**63 - 1, "Apply request")
    invoked = checked_int(execution["invocation_ticks"], 1, 2**63 - 1,
                          "confirmation invocation")
    require(request["input"] == "visible-command-rail" and
            int_equals(request["expected_changed_rows"], count) and
            int_equals(request["confirmation_handle"],
                       checked_int(request["confirmation_handle"], 1, 2**63 - 1,
                                   "confirmation HWND")) and
            previous_command < requested < invoked,
            "GUI Apply input or confirmation order differs.")
    planning = request["planning_feedback"]
    if count >= 1000:
        require(isinstance(planning, dict) and
                planning.get("predicate") == "planning-status" and
                requested <= planning["probes"][0]["begin_ticks"],
                "GUI Apply planning feedback is missing or predates its request.")
        operations.append(("apply-request", "planning-status",
                           planning["probes"][-1]["end_ticks"]))
    else:
        require(planning is None, "GUI Apply short case contains undeclared planning feedback.")
    confirmation = request["confirmation_ready"]
    require(isinstance(confirmation, dict) and
            confirmation["probes"][-1]["end_ticks"] < invoked,
            "GUI Apply confirmation was not actionable before acceptance.")
    operations.append(("apply-confirmation", "bound-actionable-confirmation",
                       confirmation["probes"][-1]["end_ticks"]))
    initial_feedback_end = (planning["probes"][-1]["end_ticks"] if planning is not None
                            else confirmation["probes"][-1]["end_ticks"])
    initial_accepted, initial_frame = validate_gui_apply_owner_clock(
        request["owner_thread_acceptance"], event="initial", request_ticks=requested,
        feedback_end_ticks=initial_feedback_end, frequency=frequency,
        pid=pid, start=start, hwnd=hwnd,
        permitted_prior_revisions=range(1 if count >= 1000 else 0,
                                        len(imports) + 1))
    require(confirmation["probes"][-1]["end_ticks"] <
            initial_frame["query_begin_ticks"] and
            initial_frame["query_end_ticks"] < invoked,
            "Initial Apply owner clock was read outside the post-confirmation interval.")
    feedback = execution["first_feedback"]
    require(isinstance(feedback, dict) and
            invoked <= feedback["probes"][0]["begin_ticks"],
            "GUI Apply execution feedback predates confirmation acceptance.")
    operations.append(("apply-accepted", "execution-busy-status",
                       feedback["probes"][-1]["end_ticks"]))
    accepted, confirmation_frame = validate_gui_apply_owner_clock(
        execution["owner_thread_acceptance"], event="confirmation",
        request_ticks=invoked, feedback_end_ticks=feedback["probes"][-1]["end_ticks"],
        frequency=frequency, pid=pid, start=start, hwnd=hwnd, previous=initial_frame)
    require(confirmation["probes"][-1]["end_ticks"] <
            execution["owner_thread_acceptance"]["before"]["query_begin_ticks"],
            "Confirmation owner clock was read before the actionable confirmation.")
    cancel_request = None
    cancel_accepted = None
    cancel_first_feedback = None
    intermediate_ack_observed = False
    if cancelled:
        cancellation = exact_keys(scenario["cancel"], {"request_ticks", "first_feedback",
            "first_feedback_observation", "intermediate_ack", "owner_thread_acceptance",
            "control_id", "control_handle", "requested_from"},
            "active Apply cancellation")
        cancel_request = checked_int(cancellation["request_ticks"], 1, 2**63 - 1,
                                     "active Apply Cancel request")
        cancel_first_feedback = cancellation["first_feedback"]
        observed = exact_keys(cancellation["first_feedback_observation"], {
            "kind", "status", "cancel_enabled", "cancel_offscreen", "control_id",
            "control_handle"}, "first corresponding Cancel feedback")
        intermediate_ack_observed = observed["kind"] == "intermediate-request-status"
        intermediate_status = (
            observed["status"] == "적용 취소를 요청했습니다. 파일 처리 결과가 표시될 때까지 기다려 주세요." or
            isinstance(observed["status"], str) and
            observed["status"].startswith("취소 요청됨 · 처리 결과를 기다려 주세요"))
        terminal_statuses = {
            "파일 변경을 시작하기 전에 취소했습니다.",
            "요청에 따라 변경을 취소하고 원래 상태로 복원했습니다.",
            "요청에 따라 변경을 취소했습니다.",
        }
        require(int_equals(cancellation["control_id"], 1009) and
                cancellation["requested_from"] == "active-apply-worker" and
                isinstance(cancel_first_feedback, dict) and
                feedback["probes"][-1]["end_ticks"] < cancel_request <=
                cancel_first_feedback["probes"][0]["begin_ticks"] and
                int_equals(observed["control_id"], 1009) and
                checked_int(cancellation["control_handle"], 1, 2**63 - 1,
                            "Cancel control handle") ==
                checked_int(observed["control_handle"], 1, 2**63 - 1,
                            "observed Cancel control handle") and
                type(observed["cancel_enabled"]) is bool and
                type(observed["cancel_offscreen"]) is bool and
                isinstance(observed["status"], str) and
                ((intermediate_ack_observed and intermediate_status and
                  observed["cancel_enabled"] is False and
                  observed["cancel_offscreen"] is False and
                  cancellation["intermediate_ack"] == "observed") or
                 (observed["kind"] == "terminal-cancel-status" and
                  observed["status"] in terminal_statuses and
                  cancellation["intermediate_ack"] == "not-observed")),
                "Active Apply Cancel is not after execution feedback.")
        operations.append(("active-apply-cancel", "first-corresponding-cancel-feedback",
                           cancel_first_feedback["probes"][-1]["end_ticks"]))
        cancel_accepted, _ = validate_gui_apply_owner_clock(
            cancellation["owner_thread_acceptance"], event="cancel",
            request_ticks=cancel_request,
            feedback_end_ticks=cancel_first_feedback["probes"][-1]["end_ticks"],
            frequency=frequency, pid=pid, start=start, hwnd=hwnd,
            previous=confirmation_frame)
        require(feedback["probes"][-1]["end_ticks"] <
                cancellation["owner_thread_acceptance"]["before"]["query_begin_ticks"],
                "Cancel owner clock was read before execution feedback.")
    ready = execution["operation_ready"]
    native_sync = exact_keys(execution["native_preview_synchronization"], {
        "selector", "value", "qpc_frequency", "query_begin_ticks", "query_end_ticks",
        "process_id", "process_start_utc_ticks", "main_window_handle"},
        "GUI Apply native preview synchronization")
    final_probe = ready["probes"][-1]
    sync_begin = checked_int(native_sync["query_begin_ticks"], 1, 2**63 - 1,
                             "GUI Apply native synchronization query begin")
    sync_end = checked_int(native_sync["query_end_ticks"], 1, 2**63 - 1,
                           "GUI Apply native synchronization query end")
    require(int_equals(native_sync["selector"], 34) and
            int_equals(native_sync["value"], 1) and
            all(int_equals(native_sync[key], value) for key, value in
                (("qpc_frequency", frequency), ("process_id", pid),
                 ("process_start_utc_ticks", start), ("main_window_handle", hwnd))) and
            final_probe["begin_ticks"] <= sync_begin <= sync_end <= final_probe["end_ticks"],
            "GUI Apply native preview was not synchronized inside its final ready probe.")
    cancel_outcomes = {
        "파일 변경을 시작하기 전에 취소했습니다.": "cancelled-before-mutation",
        "요청에 따라 변경을 취소하고 원래 상태로 복원했습니다.": "rolled-back",
        "요청에 따라 변경을 취소했습니다.": "cancelled-rollback-unproven",
    }
    require(isinstance(ready, dict) and
            ready["probes"][-1]["end_ticks"] >
                (cancel_request if cancelled else feedback["probes"][-1]["end_ticks"]) and
            execution["outcome"] == (cancel_outcomes.get(execution["result_status"])
                                      if cancelled else "completed") and
            (not cancelled or intermediate_ack_observed or
             cancellation["first_feedback_observation"]["status"] ==
                execution["result_status"]) and
            int_equals(execution["rows"], count) and
            execution["import_command_enabled"] is True and
            execution["apply_command_enabled"] is cancelled and
            (execution["result_status"] in cancel_outcomes if cancelled else
             execution["result_status"] ==
                 f"{count}개 변경 완료 · 목록에 실제 결과를 반영했습니다."),
            "GUI Apply terminal model, native row, command, or cancellation result differs.")
    operations.append(("apply-result", "cancelled-result-and-commands" if cancelled else
                       "completed-result-rows-and-commands", ready["probes"][-1]["end_ticks"]))
    wait = scenario["close_readiness_wait"]
    operations.append(("idle-close", "close-readiness-mask31", wait["probes"][-1]["end_ticks"]))
    brackets = validate_readiness_brackets(scenario["readiness_brackets"],
        process_id=pid, process_start_utc_ticks=start, main_window_handle=hwnd,
        expected_frequency=frequency, operations=operations)
    actual = scenario["readiness_brackets"][1:]
    references = []
    after_imports = 2 * len(imports)
    references.extend((after_imports + offset, record) for offset, record in enumerate(
        ([planning] if planning is not None else []) + [confirmation, feedback] +
        ([scenario["cancel"]["first_feedback"]] if cancelled else []) + [ready, wait]))
    require(all(typed_equal(actual[index], record) for index, record in references),
            "GUI Apply endpoint references differ from their raw observer brackets.")
    verified_begin = checked_int(scenario["verification_begin_ticks"], 1, 2**63 - 1,
                                 "GUI Apply verification begin")
    verified_end = checked_int(scenario["verification_end_ticks"], 1, 2**63 - 1,
                               "GUI Apply verification end")
    close_ready = exact_keys(scenario["close_readiness"], {"selector", "required_mask", "flags",
        "query_begin_ticks", "query_end_ticks", "process_id", "process_start_utc_ticks",
        "main_window_handle"}, "GUI Apply idle close readiness")
    close = exact_keys(scenario["normal_close"], {"request_ticks", "exit_observed_ticks",
        "qpc_frequency", "process_id", "process_start_utc_ticks", "main_window_handle",
        "exit_code", "job_cleanup"}, "GUI Apply normal close")
    require(ready["probes"][-1]["end_ticks"] < verified_begin <= verified_end <=
            wait["probes"][0]["begin_ticks"] and
            int_equals(close_ready["selector"], 22) and
            int_equals(close_ready["required_mask"], 31) and
            int_equals(close_ready["flags"], 31) and
            all(int_equals(close_ready[key], value) for key, value in
                (("process_id", pid), ("process_start_utc_ticks", start),
                 ("main_window_handle", hwnd))) and
            wait["probes"][-1]["end_ticks"] < close_ready["query_begin_ticks"] <=
            close_ready["query_end_ticks"] < close["request_ticks"] <
            close["exit_observed_ticks"] and
            all(int_equals(close[key], value) for key, value in
                (("qpc_frequency", frequency), ("process_id", pid),
                 ("process_start_utc_ticks", start), ("main_window_handle", hwnd),
                 ("exit_code", 0))) and
            isinstance(close["job_cleanup"], dict) and
            close["job_cleanup"].get("status") == "clean",
            "GUI Apply verification, idle close readiness, exit, or owned Job order differs.")
    samples = scenario["samples"]
    require(isinstance(samples, list) and 1 <= len(samples) <= 3000 and
            all(isinstance(sample, dict) and sample.get("process_id") == pid and
                sample.get("process_start_utc_ticks") == start and
                sample.get("main_window_handle") == hwnd for sample in samples),
            "GUI Apply resource samples are missing or changed process identity.")
    return {"case": case, "count": count, "outcome": execution["outcome"],
            "import_product_traces": product_traces or "not-measured",
            "import_invocation_timings": invocation_timings or "not-measured",
            "four_addition_product_completion":
                summarize_four_addition_completion(product_traces[1:])
                if len(product_traces) == 5 else "not-measured",
            "four_addition_observer_inclusive_ms":
                sum((item["rows_observed_ticks"] - item["open_ticks"]) * 1000 / frequency
                    for item in imports[1:]) if count == 10000 else "not-measured",
            "import_first_feedback_committed_ms":
                (import_feedback_tick - imports[0]["open_ticks"]) * 1000 / frequency
                if import_feedback_tick is not None else "not-measured",
            "import_feedback_clock_discovery_upper_ms":
                (import_feedback_discovered - imports[0]["open_ticks"]) * 1000 / frequency
                if import_feedback_discovered is not None else "not-measured",
            "apply_planning_feedback_upper_ms":
                (planning["probes"][-1]["end_ticks"] - requested) * 1000 / frequency
                if planning is not None else "not-measured",
            "apply_initial_owner_acceptance_ms":
                (initial_accepted - requested) * 1000 / frequency,
            "apply_execution_feedback_upper_ms":
                (feedback["probes"][-1]["end_ticks"] - accepted) * 1000 / frequency,
            "apply_execution_feedback_from_invocation_upper_ms":
                (feedback["probes"][-1]["end_ticks"] - invoked) * 1000 / frequency,
            "cancel_owner_acceptance_ms":
                (cancel_accepted - cancel_request) * 1000 / frequency
                if cancelled else "not-measured",
            "cancel_first_corresponding_feedback_kind":
                cancellation["first_feedback_observation"]["kind"] if cancelled else "not-measured",
            "cancel_first_corresponding_feedback_upper_ms":
                (cancel_first_feedback["probes"][-1]["end_ticks"] -
                 cancel_request) * 1000 / frequency if cancelled else "not-measured",
            "cancel_owner_to_first_feedback_upper_ms":
                (cancel_first_feedback["probes"][-1]["end_ticks"] -
                 cancel_accepted) * 1000 / frequency if cancelled else "not-measured",
            "cancel_intermediate_ack_upper_ms":
                (cancel_first_feedback["probes"][-1]["end_ticks"] -
                 cancel_request) * 1000 / frequency if intermediate_ack_observed
                else "not-observed" if cancelled else "not-measured",
            "cancel_to_operation_ready_upper_ms":
                (ready["probes"][-1]["end_ticks"] - cancel_request) * 1000 / frequency
                if cancelled else "not-measured",
            "apply_request_to_confirmation_upper_ms":
                (confirmation["probes"][-1]["end_ticks"] - requested) * 1000 / frequency,
            "confirm_to_operation_ready_upper_ms":
                (ready["probes"][-1]["end_ticks"] - accepted) * 1000 / frequency,
            "idle_close_to_exit_upper_ms":
                (close["exit_observed_ticks"] - close["request_ticks"]) * 1000 / frequency,
            "qpc_frequency": frequency, "query_uncertainty": brackets["observations"],
            "native_preview_synchronized": True,
            "presentation_latency": "not-measured", "sample_count": len(samples)}


def validate_gui_apply_run(root: Path, run_id: str, source_sha: str,
                           *, source_repo: Path | None = None) -> dict:
    require(run_id in {GUI_APPLY_RUN_PREFIX + case for case in GUI_APPLY_CASES},
            "GUI Apply run ID is outside its fixed case choices.")
    run_root = root / run_id
    require(run_root.is_dir() and not run_root.is_symlink(), "GUI Apply run is missing.")
    manifest, input_bytes = validate_input_manifest(
        run_root, source_sha, expected_profile_sha256=OWNED_PERFORMANCE_PROFILE_SHA256,
        source_repo=source_repo)
    require(manifest["request"]["mode"] == GUI_APPLY_MODE and
            run_id == GUI_APPLY_RUN_PREFIX + manifest["request"]["gui_apply_case"],
            "GUI Apply manifest does not bind its fixed case.")
    input_hash = sha256_bytes(input_bytes)
    _, cleanup_bytes = validate_cleanup(run_root, input_hash)
    _, collection_bytes, files = validate_collection(run_root, input_hash)
    require(sum(row["bytes"] for row in files.values()) <= 32 * 1024 * 1024 and
            sum(name.endswith(".png") for name in files) == 1,
            "GUI Apply run exceeds its fixed 32 MiB/one-PNG output budget.")
    _, postlaunch = validate_platform_preflight(run_root, manifest, input_hash)
    normalized, _ = read_json(run_root / "output", Path("run-result.json"),
                              "GUI Apply normalized result")
    normalized = exact_keys(normalized, {"schema_version", "diagnostic", "run_id",
        "input_manifest_sha256", "collection_sha256", "cleanup_sha256", "source_sha",
        "application_sha256", "observer_sha256", "observer_result_sha256", "status",
        "exit_code"}, "GUI Apply normalized result")
    artifacts = manifest["artifacts"]
    require(int_equals(normalized["schema_version"], 1) and
            normalized["diagnostic"] == GUI_APPLY_MODE and normalized["run_id"] == run_id and
            normalized["input_manifest_sha256"] == input_hash and
            normalized["collection_sha256"] == sha256_bytes(collection_bytes) and
            normalized["cleanup_sha256"] == sha256_bytes(cleanup_bytes) and
            normalized["source_sha"] == source_sha and
            normalized["application_sha256"] == artifacts["application"]["sha256"] and
            normalized["observer_sha256"] == artifacts["observer"]["sha256"] and
            normalized["status"] == "review_required" and int_equals(normalized["exit_code"], 0),
            "GUI Apply normalized result is missing or differs from raw evidence.")
    raw, raw_bytes = read_json(run_root / "output", Path("acceptance-result.json"),
                               "GUI Apply observer result")
    observations, observation_bytes = read_json(run_root / "output",
        Path("acceptance-observations.json"), "GUI Apply observations")
    require(normalized["observer_result_sha256"] == sha256_bytes(raw_bytes) ==
            files["acceptance-result.json"]["sha256"] and
            sha256_bytes(observation_bytes) == files["acceptance-observations.json"]["sha256"] and
            raw.get("observations") == {"file": "acceptance-observations.json",
                                        "sha256": sha256_bytes(observation_bytes)} and
            typed_equal(raw.get("acceptance_observations"), observations) and
            typed_equal(nested(raw, "assertions", "scenario"), observations.get("scenario")),
            "GUI Apply raw observations are unbound or changed.")
    require(raw.get("source_sha") == source_sha and
            nested(raw, "application", "sha256") == artifacts["application"]["sha256"] and
            raw.get("runner_sha256") == artifacts["runner"]["sha256"] and
            raw.get("acceptance_script_sha256") == artifacts["observer"]["sha256"] and
            raw.get("status") == "review_required" and
            nested(raw, "assertions", "overall") == "passed" and
            nested(raw, "assertions", "scope") == "gui-apply-feedback-v1" and
            raw.get("process_cleanup") is True and raw.get("guest_cleanup") is True and
            nested(raw, "capture", "status") == "passed" and
            nested(raw, "keyboard", "status") == "not_run" and
            nested(raw, "accessibility", "status") == "not_run" and
            int_equals(observations.get("schema_version"), 1) and
            observations.get("run_id") == run_id,
            "GUI Apply observer scope, source, cleanup, or identity differs.")
    scenario = observations.get("scenario")
    require(isinstance(scenario, dict) and
            scenario.get("executable_sha256") == artifacts["application"]["sha256"],
            "GUI Apply scenario executable differs from the prepared bundle.")
    inventories = []
    for label, leaf in (("initial", "gui-apply-initial.json"),
                        ("final", "gui-apply-final.json")):
        reference = exact_keys(scenario.get("fixture_" + label), {"file", "sha256"},
                               f"GUI Apply {label} inventory reference")
        require(reference["file"] == leaf and leaf in files and
                reference["sha256"] == files[leaf]["sha256"],
                "GUI Apply full inventory is not indexed and bound.")
        inventory, inventory_bytes = read_json(run_root / "output", Path(leaf),
                                                f"GUI Apply {label} inventory")
        require(sha256_bytes(inventory_bytes) == reference["sha256"],
                "GUI Apply full inventory bytes differ from their reference.")
        inventories.append(inventory)
    metrics = validate_gui_apply_metrics(
        scenario, *inventories, require_product_trace=requires_import_trace(source_sha, source_repo),
        require_invocation_timing=requires_invocation_timing(source_sha, source_repo))
    transport = validate_transport_exit(run_root, files, 0)
    owned = validate_owned_performance_transport(run_root, files, manifest, raw, scenario,
                                                 postlaunch, gui_apply=True)
    require(typed_equal(raw["process_job_cleanup"][0], scenario["normal_close"]["job_cleanup"]),
            "GUI Apply close returned a different owned Job receipt.")
    verify_owned_performance_text_scale(observations)
    captures = raw.get("screenshots")
    leaf = "gui-apply-imported.png"
    require(leaf in files and isinstance(captures, list) and len(captures) == 1 and
            captures[0].get("file") == leaf and
            captures[0].get("sha256") == files[leaf]["sha256"],
            "GUI Apply imported screenshot is absent or unbound.")
    return {"run_id": run_id, "source_sha": source_sha,
            "application_sha256": artifacts["application"]["sha256"],
            "observer_sha256": artifacts["observer"]["sha256"],
            "runner_sha256": artifacts["runner"]["sha256"],
            "profile_sha256": manifest["acceptance_profile_sha256"],
            "bundle_manifest_sha256": manifest["bundle_manifest"]["sha256"],
            "process_id": scenario["process_id"],
            "process_start_utc_ticks": scenario["process_start_utc_ticks"],
            "input_manifest_sha256": input_hash,
            "collection_sha256": sha256_bytes(collection_bytes),
            "cleanup_sha256": sha256_bytes(cleanup_bytes),
            "observer_result_sha256": sha256_bytes(raw_bytes),
            "bundle_mode": "prepared", "metrics": metrics,
            "owned_cleanup": owned["owned_cleanup"],
            "transport_status": transport["status"],
            "full_four_run_regression": "not-run", "release_campaign": "not-run"}


def validate_gui_apply_campaign_index(index_path: Path, source_sha: str,
                                      *, source_repo: Path | None = None) -> dict:
    require(index_path.is_absolute() and
            index_path == Path(os.path.normpath(index_path)) and
            SAFE_LEAF.fullmatch(index_path.name) is not None,
            "GUI Apply campaign index path is not a fixed ordinary file.")
    index, _ = read_json(checked_root(index_path.parent), Path(index_path.name),
                         "GUI Apply campaign index")
    index = exact_keys(index, {"schema_version", "diagnostic", "source_sha", "runs"},
                       "GUI Apply campaign index")
    order = ["success-100", "success-1000", "success-10000",
             *("success-1000" for _ in range(5)), "cancel-10000"]
    require(int_equals(index["schema_version"], 1) and
            index["diagnostic"] == "gui-apply-feedback-campaign-v1" and
            index["source_sha"] == source_sha and
            isinstance(index["runs"], list) and len(index["runs"]) == len(order),
            "GUI Apply campaign declaration is incomplete or from another source.")
    results = []
    roots = set()
    identities = set()
    previous_start = 0
    artifact_binding = None
    receipt_fields = ("input_manifest_sha256", "collection_sha256",
                      "cleanup_sha256", "observer_result_sha256")
    for number, (case, item) in enumerate(zip(order, index["runs"], strict=True), 1):
        item = exact_keys(item, {"case", "result_root", *receipt_fields},
                          f"GUI Apply campaign run {number}")
        require(item["case"] == case and type(item["result_root"]) is str,
                "GUI Apply campaign case order or result root differs.")
        root = checked_root(Path(item["result_root"]))
        require(str(root) not in roots, "GUI Apply campaign reused a result root.")
        roots.add(str(root))
        measured = validate_gui_apply_run(root, GUI_APPLY_RUN_PREFIX + case, source_sha,
                                          source_repo=source_repo)
        require(all(item[field] == measured[field] and
                    checked_digest(item[field], f"GUI Apply {field}")
                    for field in receipt_fields),
                "GUI Apply campaign receipt hashes differ from canonical run evidence.")
        binding = tuple(measured[field] for field in (
            "source_sha", "application_sha256", "observer_sha256", "runner_sha256",
            "profile_sha256", "bundle_manifest_sha256"))
        artifact_binding = binding if artifact_binding is None else artifact_binding
        require(binding == artifact_binding,
                "GUI Apply campaign changed source, executable, observer, runner, or profile.")
        identity = (measured["process_id"], measured["process_start_utc_ticks"])
        require(identity not in identities and identity[1] > previous_start,
                "GUI Apply campaign reused or reordered a product process identity.")
        identities.add(identity)
        previous_start = identity[1]
        results.append(measured)
    repeated = [results[1], *results[3:8]]
    summaries = {}
    goals = {"import_first_feedback_committed_ms": 200,
             "apply_planning_feedback_upper_ms": 200,
             "apply_execution_feedback_upper_ms": 200,
             "idle_close_to_exit_upper_ms": 500}
    for field in (*goals, "apply_request_to_confirmation_upper_ms",
                  "confirm_to_operation_ready_upper_ms"):
        values = [row["metrics"][field] for row in repeated]
        require(all(type(value) in (int, float) and math.isfinite(value) and value >= 0
                    for value in values),
                f"GUI Apply campaign {field} is missing a measured representative value.")
        goal = goals.get(field)
        median = statistics.median(values)
        summaries[field] = {"values_ms": values, "median_ms": median,
                            "range_ms": [min(values), max(values)],
                            "provisional_goal_ms": goal,
                            "median_within_goal": median <= goal if goal is not None else None,
                            "exceedance_runs": [index + 1 for index, value in enumerate(values)
                                                if goal is not None and value > goal]}
    cancel_metrics = results[-1]["metrics"]
    cancel_kind = cancel_metrics["cancel_first_corresponding_feedback_kind"]
    require(cancel_kind in ("intermediate-request-status", "terminal-cancel-status") and
            type(cancel_metrics["cancel_first_corresponding_feedback_upper_ms"]) in
                (int, float) and
            math.isfinite(cancel_metrics["cancel_first_corresponding_feedback_upper_ms"]) and
            cancel_metrics["cancel_first_corresponding_feedback_upper_ms"] >= 0 and
            type(cancel_metrics["cancel_owner_acceptance_ms"]) in (int, float) and
            math.isfinite(cancel_metrics["cancel_owner_acceptance_ms"]) and
            cancel_metrics["cancel_owner_acceptance_ms"] >= 0 and
            type(cancel_metrics["cancel_owner_to_first_feedback_upper_ms"]) in
                (int, float) and
            math.isfinite(cancel_metrics["cancel_owner_to_first_feedback_upper_ms"]) and
            cancel_metrics["cancel_owner_to_first_feedback_upper_ms"] >= 0 and
            type(cancel_metrics["cancel_to_operation_ready_upper_ms"]) in
                (int, float) and
            math.isfinite(cancel_metrics["cancel_to_operation_ready_upper_ms"]) and
            cancel_metrics["cancel_to_operation_ready_upper_ms"] >= 0 and
            ((cancel_kind == "intermediate-request-status" and
              type(cancel_metrics["cancel_intermediate_ack_upper_ms"]) in (int, float) and
              math.isfinite(cancel_metrics["cancel_intermediate_ack_upper_ms"]) and
              cancel_metrics["cancel_intermediate_ack_upper_ms"] >= 0) or
             (cancel_kind == "terminal-cancel-status" and
              cancel_metrics["cancel_intermediate_ack_upper_ms"] == "not-observed")),
            "GUI Apply campaign Cancel feedback metrics differ from the typed endpoint.")
    return {"schema_version": 1, "diagnostic": "gui-apply-feedback-campaign-v1",
            "status": "measured", "campaign_complete": True, "source_sha": source_sha,
            "application_sha256": artifact_binding[1],
            "profile_sha256": artifact_binding[4],
            "run_count": len(results), "representative_count": len(repeated),
            "runs": results, "representative_summaries": summaries,
            "cancel_case_disposition": results[-1]["metrics"]["outcome"],
            "cancel_case_first_feedback_kind": cancel_kind,
            "cancel_case_first_corresponding_feedback_upper_ms":
                cancel_metrics["cancel_first_corresponding_feedback_upper_ms"],
            "cancel_case_first_feedback_within_200_ms":
                cancel_metrics["cancel_first_corresponding_feedback_upper_ms"] <= 200,
            "cancel_case_owner_acceptance_ms":
                cancel_metrics["cancel_owner_acceptance_ms"],
            "cancel_case_owner_to_first_feedback_upper_ms":
                cancel_metrics["cancel_owner_to_first_feedback_upper_ms"],
            "cancel_case_intermediate_ack_upper_ms":
                cancel_metrics["cancel_intermediate_ack_upper_ms"],
            "cancel_case_intermediate_ack_within_200_ms":
                (cancel_metrics["cancel_intermediate_ack_upper_ms"] <= 200
                 if cancel_kind == "intermediate-request-status" else "inconclusive"),
            "cancel_case_to_operation_ready_upper_ms":
                results[-1]["metrics"]["cancel_to_operation_ready_upper_ms"],
            "p95": "not-estimated", "release_campaign": "not-run"}


def parse_arguments(argv=None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--result-root", type=Path)
    parser.add_argument("--expected-source-sha", required=True)
    parser.add_argument("--run", action="append", dest="runs")
    parser.add_argument("--gui-apply-campaign-index", type=Path)
    parser.add_argument("--require-complete-set", action="store_true")
    parser.add_argument("--acceptance-profile-id", choices=[V1_PROFILE_ID, V2_PROFILE_ID])
    parser.add_argument("--diagnostic", choices=[PAIR_MODE, PERFORMANCE_MODE, FOCUSED_CLEAR_MODE, FIRST_CLEAR_MODE, PICKER_MODE, CUSTOM_MODE, ICON_SETTLEMENT_MODE, RUNTIME_BASELINE_MODE, GUI_APPLY_MODE])
    parser.add_argument("--configuration-set", choices=["focused"])
    return parser.parse_args(argv)


def main(repo: Path, argv=None) -> int:
    args = parse_arguments(argv)
    require(SHA1.fullmatch(args.expected_source_sha) is not None,
            "--expected-source-sha must be a full lowercase Git SHA.")
    if args.gui_apply_campaign_index is not None:
        require(args.result_root is None and not args.runs and
                args.diagnostic == GUI_APPLY_MODE and
                args.acceptance_profile_id == V2_PROFILE_ID and
                not args.require_complete_set and args.configuration_set is None,
                "GUI Apply campaign index is a separate nine-run verifier invocation.")
        blob = subprocess.run(["git", "show",
                               f"{args.expected_source_sha}:config/vm-automated-v2.json"],
                              cwd=repo, capture_output=True, check=False)
        require(blob.returncode == 0 and
                sha256_bytes(blob.stdout) == OWNED_PERFORMANCE_PROFILE_SHA256,
                "GUI Apply campaign profile differs from reviewed V2 revision-3 bytes.")
        report = validate_gui_apply_campaign_index(
            args.gui_apply_campaign_index, args.expected_source_sha, source_repo=repo)
        print(json.dumps(report, ensure_ascii=False, indent=2))
        return 0
    require(args.result_root is not None and args.runs is not None,
            "GUI evidence requires a result root and declared runs.")
    require(args.acceptance_profile_id is None or args.diagnostic is None or
            (args.diagnostic in {PERFORMANCE_MODE, PICKER_MODE, CUSTOM_MODE, RUNTIME_BASELINE_MODE, GUI_APPLY_MODE} and args.acceptance_profile_id == V2_PROFILE_ID),
            "Fixed GUI profile selection cannot be used for this diagnostic.")
    root = checked_root(args.result_root)
    require(len(args.runs) == len(set(args.runs)), "Run ids must be unique.")
    if args.diagnostic == GUI_APPLY_MODE:
        require(not args.require_complete_set and args.configuration_set is None and
                len(args.runs) == 1 and
                args.runs[0] in {GUI_APPLY_RUN_PREFIX + case for case in GUI_APPLY_CASES} and
                args.acceptance_profile_id == V2_PROFILE_ID,
                "GUI Apply feedback requires one declared V2-owned case per run.")
        blob = subprocess.run(["git", "show", f"{args.expected_source_sha}:config/vm-automated-v2.json"],
                              cwd=repo, capture_output=True, check=False)
        require(blob.returncode == 0 and sha256_bytes(blob.stdout) == OWNED_PERFORMANCE_PROFILE_SHA256,
                "GUI Apply source profile differs from reviewed V2 revision-3 bytes.")
        measured = validate_gui_apply_run(root, args.runs[0], args.expected_source_sha,
                                          source_repo=repo)
        print(json.dumps({"schema_version": 1, "diagnostic": GUI_APPLY_MODE,
                          "status": "case-measured", "campaign_complete": False,
                          "source_sha": args.expected_source_sha,
                          "runs": [measured], "full_four_run_regression": "not-run",
                          "release_campaign": "not-run"}, ensure_ascii=False, indent=2))
        return 0
    if args.diagnostic == RUNTIME_BASELINE_MODE:
        require(not args.require_complete_set and args.configuration_set is None and
                args.runs == [RUNTIME_BASELINE_RUN_ID] and
                args.acceptance_profile_id == V2_PROFILE_ID,
                "Runtime baseline requires its single fixed V2-owned source-bound run.")
        blob = subprocess.run(["git", "show", f"{args.expected_source_sha}:config/vm-automated-v2.json"],
                              cwd=repo, capture_output=True, check=False)
        require(blob.returncode == 0 and sha256_bytes(blob.stdout) == OWNED_PERFORMANCE_PROFILE_SHA256,
                "Runtime baseline source profile differs from reviewed V2 revision-3 bytes.")
        measured = validate_runtime_baseline_run(
            root, args.runs[0], args.expected_source_sha, source_repo=repo)
        print(json.dumps({"schema_version": 1, "diagnostic": RUNTIME_BASELINE_MODE,
                          "status": "measured", "source_sha": args.expected_source_sha,
                          "runs": [measured], "full_four_run_regression": "not-run",
                          "performance_batch": "not-run", "release_campaign": "not-run"},
                         ensure_ascii=False, indent=2))
        return 0
    if args.diagnostic in {PICKER_MODE, CUSTOM_MODE}:
        custom = args.diagnostic == CUSTOM_MODE
        require(not args.require_complete_set and args.configuration_set is None and
                args.runs == [CUSTOM_RUN_ID if custom else PICKER_RUN_ID] and
                args.acceptance_profile_id == V2_PROFILE_ID,
                "Popup observation requires one V2-owned source-bound run.")
        blob = subprocess.run(["git", "show", f"{args.expected_source_sha}:config/vm-automated-v2.json"],
                              cwd=repo, capture_output=True, check=False)
        require(blob.returncode == 0 and sha256_bytes(blob.stdout) == OWNED_PERFORMANCE_PROFILE_SHA256,
                "Picker source profile differs from reviewed V2 revision-3 bytes.")
        observed = validate_picker_run(root, args.runs[0], args.expected_source_sha, repo)
        print(json.dumps({"schema_version": 1, "diagnostic": args.diagnostic,
                          "status": observed["status"], "source_sha": args.expected_source_sha,
                          "runs": [observed], "full_four_run_regression": "not-run",
                          "performance_batch": "not-run", "release_campaign": "not-run"},
                         ensure_ascii=False, indent=2))
        return 0 if observed["status"] == "observed" else 1
    if args.diagnostic == PERFORMANCE_MODE:
        owned = args.acceptance_profile_id == V2_PROFILE_ID
        require(not args.require_complete_set and args.configuration_set is None and
                len(args.runs) == 1 and args.runs[0] in
                {(owned_performance_run_id(order) if owned else performance_run_id(order))
                 for order in PERFORMANCE_ORDERS},
                "Performance sample requires its single declared opt-in run and cannot complete acceptance.")
        profile_digest = None
        if owned:
            blob = subprocess.run(["git", "show", f"{args.expected_source_sha}:config/vm-automated-v2.json"],
                                  cwd=repo, capture_output=True, check=False)
            require(blob.returncode == 0 and sha256_bytes(blob.stdout) == OWNED_PERFORMANCE_PROFILE_SHA256,
                    "Owned performance source profile differs from the reviewed revision-3 blob.")
            profile_digest = OWNED_PERFORMANCE_PROFILE_SHA256
        measured = validate_performance_run(
            root, args.runs[0], args.expected_source_sha,
            expected_profile_sha256=profile_digest,
            source_repo=repo,
            expected_response_schema_version=selected_performance_response_schema(
                repo, args.expected_source_sha))
        print(json.dumps({"schema_version": 1, "diagnostic": PERFORMANCE_MODE,
                          "status": "measured", "source_sha": args.expected_source_sha,
                          "runs": [measured], "full_four_run_regression": "not-run",
                          "release_campaign": "not-run"}, ensure_ascii=False, indent=2))
        return 0
    if args.diagnostic == FOCUSED_CLEAR_MODE:
        require(not args.require_complete_set and args.configuration_set is None and
                args.runs == [FOCUSED_CLEAR_RUN_ID],
                "Focused clear requires its single declared diagnostic run.")
        observed = validate_focused_clear_run(root, args.runs[0], args.expected_source_sha, repo)
        print(json.dumps({"schema_version": 1, "diagnostic": FOCUSED_CLEAR_MODE,
                          "status": "observed", "source_sha": args.expected_source_sha,
                          "runs": [observed], "full_four_run_regression": "not-run",
                          "performance_batch": "not-run", "release_campaign": "not-run"},
                         ensure_ascii=False, indent=2))
        return 0
    if args.diagnostic == FIRST_CLEAR_MODE:
        require(not args.require_complete_set and args.configuration_set is None and
                args.runs == [FIRST_CLEAR_RUN_ID],
                "First-clear observation requires its single distinct diagnostic run.")
        observed = validate_first_clear_run(root, args.runs[0], args.expected_source_sha, repo)
        report = {"schema_version": 1, "diagnostic": FIRST_CLEAR_MODE,
                  "status": observed["status"], "source_sha": args.expected_source_sha,
                  "runs": [observed], "full_four_run_regression": "not-run",
                  "performance_batch": "not-run", "release_campaign": "not-run"}
        print(json.dumps(report, ensure_ascii=False, indent=2))
        return 0 if observed["status"] != "incomplete" else 1
    if args.diagnostic == ICON_SETTLEMENT_MODE:
        require(not args.require_complete_set and args.configuration_set is None and
                len(args.runs) == 1 and args.runs[0] in
                {ICON_SETTLEMENT_RUN_ID, ICON_BASELINE_RUN_ID},
                "Icon settlement requires its single opt-in run and cannot complete acceptance.")
        measured = validate_icon_settlement_run(root, args.runs[0], args.expected_source_sha)
        print(json.dumps({"schema_version": 1, "diagnostic": ICON_SETTLEMENT_MODE,
                          "status": ("upper-bound-observed" if args.runs[0] == ICON_BASELINE_RUN_ID
                                     else "measured"), "source_sha": args.expected_source_sha,
                          "runs": [measured], "full_four_run_regression": "not-run",
                          "release_campaign": "not-run"}, ensure_ascii=False, indent=2))
        return 0
    if args.diagnostic == PAIR_MODE:
        focused = args.configuration_set == "focused"
        require(not args.require_complete_set and
                (set(args.runs) == set(PAIR_CONFIGURATIONS) if focused else args.runs == [PAIR_RUN_ID]),
                "Appearance pair requires its declared opt-in run set and cannot complete the four-cell set.")
        pairs = [validate_pair_run(root, run_id, args.expected_source_sha) for run_id in args.runs]
        require(len({pair["application_sha256"] for pair in pairs}) == 1,
                "Appearance focused configurations did not use the same executable.")
        if focused:
            validate_focused_pair_results(pairs)
        print(json.dumps({
            "schema_version": 1, "diagnostic": PAIR_MODE, "status": "passed",
            "source_sha": args.expected_source_sha, "runs": pairs,
            "configuration_set": "focused" if focused else "standalone", "same_executable": "passed",
            "state_invariance": "passed", "raster_regions": "passed",
            "unnormalized_transition_preservation": "passed",
            "normalized_raster_conformance": "passed-for-declared-scenes",
            "clean_start_default_allocation": "passed",
            "native_scrollbar_theme": "dark-tracking-and-intersection-validated",
            "rendering_conformance": "passed-for-declared-scenes", "design_approval": "not-assessed",
            "omitted_scenes": ["normal OS Light/Dark transitions"] if focused else ["forced-colors", "system-theme-following"],
            "full_four_run_regression": "not-run", "release_campaign": "not-run",
        }, ensure_ascii=False, indent=2))
        return 0
    require(args.configuration_set is None, "Focused configurations require appearance-pair diagnostic mode.")
    selected_profile = args.acceptance_profile_id or V1_PROFILE_ID
    profile_sha256 = None
    if selected_profile == V2_PROFILE_ID:
        blob = subprocess.run(["git", "show", f"{args.expected_source_sha}:config/vm-automated-v2.json"],
                              cwd=repo, capture_output=True, check=False)
        require(blob.returncode == 0 and 0 < len(blob.stdout) <= MAX_JSON_BYTES,
                "Fixed GUI V2 profile blob is unavailable at the selected source SHA.")
        profile_sha256 = sha256_bytes(blob.stdout)
    runs = [validate_run(root, run_id, args.expected_source_sha,
                         expected_profile_sha256=profile_sha256) for run_id in args.runs]
    require(all(run["manifest"].get("acceptance_profile_id", V1_PROFILE_ID) == selected_profile
                for run in runs), "Fixed GUI validation selection differs from run profiles.")
    modes = [run["manifest"]["request"]["mode"] for run in runs]
    require(len(modes) == len(set(modes)), "Validated runs contain duplicate modes.")
    if {"standard", "text-scale"} <= set(modes):
        validate_text_pair(runs)
    if args.require_complete_set:
        require(set(modes) == RUN_MODES, "Complete validation requires exactly the four representative modes.")
        fixed_ids = FIXED_V2_RUN_IDS if selected_profile == V2_PROFILE_ID else FIXED_RUN_IDS
        require(all(run["manifest"]["run_id"] == fixed_ids[run["manifest"]["request"]["mode"]]
                    for run in runs), "Complete validation run ids do not match the fixed four-cell leaves.")
        if selected_profile == V2_PROFILE_ID:
            require(all(run["manifest"].get("acceptance_profile_sha256") == profile_sha256
                        for run in runs), "Complete validation mixes V2 profile blobs.")
        require(len({run["manifest"]["source_tree"] for run in runs}) == 1,
                "Complete validation runs use different source trees.")
        require(len({run["manifest"]["artifacts"]["application"]["sha256"] for run in runs}) == 1,
                "Complete validation runs use different executables.")
        require(len({run["manifest"]["artifacts"]["lockfile"]["sha256"] for run in runs}) == 1,
                "Complete validation runs use different Cargo.lock bytes.")
        validate_text_pair(runs)
    print(json.dumps({
        "schema_version": 1,
        "status": "passed",
        "source_sha": args.expected_source_sha,
        "runs": [
            {
                "run_id": run["manifest"]["run_id"],
                "mode": run["manifest"]["request"]["mode"],
                "input_manifest_sha256": run["input_hash"],
                "result_sha256": run["result_hash"],
                "status": run["result"]["status"],
            }
            for run in runs
        ],
        "visual_review": "required",
        "human_acceptance": False,
    }, ensure_ascii=False, indent=2))
    return 0


def cli(repo: Path, argv=None, tooling=None) -> int:
    del tooling
    try:
        return main(repo, argv)
    except (EvidenceError, OSError, KeyError) as error:
        print(str(error), file=sys.stderr)
        return 1
