"""Pure fixed-cell predicates. Callers supply their own raw inputs and raster proof."""

from __future__ import annotations

import math


FULL_CONTEXT_SEMANTICS = {
    "repeated_scope_exact", "repeated_default_cancel",
    "repeated_full_details_exact_document", "repeated_full_details_end_visible",
    "repeated_return_default_cancel", "repeated_cancel_disk_unchanged",
    "movement_cancelled", "movement_applied", "movement_destination_reached",
    "movement_content_preserved", "movement_identity_preserved", "movement_journal_clean",
    "mixed_scope_exact", "mixed_examples_exclude_third_move",
    "mixed_third_details_exact_document", "mixed_third_details_end_visible",
    "mixed_third_details_closed", "mixed_reentry_full_details_exact_document",
    "mixed_reentry_full_details_end_visible", "mixed_reentry_default_cancel",
    "mixed_expanded_bottom_reached_or_fits", "mixed_default_enter_cancelled",
    "mixed_disk_unchanged", "mixed_plan_identity_stable", "journal_clean", "normal_exit",
}
STANDARD_SEMANTICS = {
    "scope_exact", "total_3_selected_1_changed_2", "application_confirmed",
    "destination_reached", "content_preserved", "identity_preserved", "journal_clean",
    "input_text_observed", "full_details_text_observed", "normal_exit",
}
TEXT_SCALE_SEMANTICS = STANDARD_SEMANTICS | {
    "text_scale_requested_150", "text_scale_observed_150", "input_text_enlarged",
    "full_details_text_enlarged", "required_controls_reachable",
    "taskdialog_limit_recorded", "settings_restored",
}
TOOLTIP_SEMANTICS = {
    "long_row_tooltip_visible_before_apply", "tooltip_hidden_on_entry",
    "tooltip_hidden_settled", "tooltip_hidden_after_details_return",
    "tooltip_hidden_after_expansion", "tooltip_restored_after_cancel",
    "tooltip_hidden_after_neutral", "public_apply_entered", "destination_context_visible",
    "cancelled_disk_unchanged", "cancelled_fixture_identity_unchanged",
    "full_details_exact_document", "full_details_end_visible",
    "full_details_return_default_cancel", "expanded_bottom_reached",
    "cancellation_returned_to_preview", "journal_clean", "normal_exit",
}
MODE_SEMANTICS = {
    "full-context": FULL_CONTEXT_SEMANTICS,
    "standard": STANDARD_SEMANTICS,
    "text-scale": TEXT_SCALE_SEMANTICS,
    "tooltip": TOOLTIP_SEMANTICS,
}


def int_equals(value: object, expected: int) -> bool:
    return type(value) is int and value == expected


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


def full_context_semantics(scenario: dict, require) -> dict[str, bool]:
    repeated = nested(scenario, "repeated")
    movement = nested(scenario, "movement")
    mixed = nested(scenario, "mixed")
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
    return {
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
        "mixed_default_enter_cancelled": nested(default_enter, "input") == "keyboard-enter-on-default-cancel" and default_cancel(nested(default_enter, "default_focus")) and nested(default_enter, "disk_unchanged") is True and int_equals(nested(default_enter, "journal_residue_count"), 0),
        "mixed_disk_unchanged": returned_to_preview(nested(reentry, "cancellation")) and nested(mixed, "cancellation_disk_unchanged") is True,
        "mixed_plan_identity_stable": nested(mixed, "expanded_plan_identity_stable") is True,
        "journal_clean": all(int_equals(nested(value, "journal_residue_count"), 0) for value in (repeated, mixed, actual_apply, default_enter)),
        "normal_exit": all(int_equals(nested(value, "normal_exit_code"), 0) for value in (repeated, movement, mixed)),
    }


def standard_semantics(scenario: dict, mode: str, raw: dict, cleanup: dict,
                       work_area: dict, require) -> dict[str, bool | None]:
    fixture = nested(scenario, "fixture")
    confirmation = nested(scenario, "confirmation")
    apply = nested(scenario, "actual_apply")
    controls_reachable = all(
        tree_has_visible_control(nested(confirmation, "tree"), automation_id, work_area)
        for automation_id in ("1101", "1102", "1103", "2")
    ) and all(
        reachability_valid(nested(confirmation, "reachability", name))
        for name in ("cancel", "apply", "full_details", "expander")
    )
    full_details = nested(confirmation, "full_details")
    cancellation = nested(confirmation, "cancellation")
    preserved = (nested(apply, "content_and_identity_preserved") is True and
                 nested(apply, "unchanged_row_preserved") is True)
    derived = {
        "scope_exact": nested(confirmation, "scope_3_1_2") is True and default_cancel(nested(confirmation, "default_focus")) and nested(apply, "scope") == "3/1/2",
        "total_3_selected_1_changed_2": int_equals(nested(fixture, "count"), 3) and int_equals(nested(fixture, "selected"), 1) and int_equals(nested(fixture, "changed"), 2) and int_equals(nested(scenario, "selection", "selected_count"), 1),
        "application_confirmed": isinstance(apply, dict) and valid_apply_entry(nested(apply, "apply_entry")) and nested(apply, "scope") == "3/1/2" and returned_to_preview(cancellation),
        "destination_reached": nested(apply, "destinations_reached") is True,
        "content_preserved": preserved,
        "identity_preserved": preserved,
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
    if mode == "standard":
        blocking = scenario.get("blocking")
        require(isinstance(blocking, dict) and all(nested(blocking, name, "blocked") is True
                for name in ("no_change", "collision", "invalid_name")),
                "Raw text100 blocking evidence is incomplete.")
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
    return derived


def paired_blocking(scenario: dict) -> bool:
    blocking = scenario.get("blocking")
    return (isinstance(blocking, dict) and blocking.get("status") == "not-run" and
            blocking.get("reason") == "covered-by-paired-text100-standard-run")


def tooltip_scope(scenario: dict) -> bool:
    return scenario.get("mode") == "context-surface" and nested(
        scenario, "full_context_coverage", "omitted") == [
            "second-repeated-fixture", "movement-actual-apply",
            "mixed-destination-third-unsampled-reentry", "default-enter-cancel", "alt-tab-roundtrip",
        ]


def tooltip_semantics(scenario: dict) -> dict[str, bool]:
    surface = nested(scenario, "surface")
    overlay = nested(surface, "confirmation", "modal_overlay")
    confirmation = nested(surface, "confirmation")
    after_details = nested(overlay, "after_details_return")
    after_expansion = nested(overlay, "after_expansion")
    after_cancel = nested(overlay, "after_cancel")
    apply_entry = nested(confirmation, "apply_entry")
    details = nested(confirmation, "full_details")
    return {
        "long_row_tooltip_visible_before_apply": nested(overlay, "pre_modal", "visible_before_public_apply") is True and nested(overlay, "pre_modal", "window", "visible") is True,
        "tooltip_hidden_on_entry": nested(overlay, "owner_disabled") is True and nested(overlay, "at_entry_bound_tooltip_visible") is False,
        "tooltip_hidden_settled": nested(overlay, "persisted_visible_tooltip") is False and nested(overlay, "persisted_essential_overlap") is False,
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
