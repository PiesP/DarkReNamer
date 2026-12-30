use std::cell::{Cell, RefCell, UnsafeCell};
use std::collections::{HashMap, HashSet, VecDeque};
#[cfg(test)]
use std::env;

#[cfg(test)]
use std::fs;
use std::io;
use std::marker::PhantomData;
#[cfg(test)]
use std::mem::size_of;

#[cfg(test)]
use std::path::Path;
use std::path::PathBuf;
use std::ptr::NonNull;
#[cfg(test)]
use std::ptr::null;
use std::ptr::null_mut;
use std::rc::Rc;
use std::sync::Arc;

#[cfg(test)]
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use std::thread;

use crate::icon_cache::IconCacheKey;
use crate::proposal_history::ProposalHistory;

use crate::preferences::lifecycle::PreferencePersistence;
#[cfg(test)]
use crate::preferences::{AppearancePreferencesWriter, PreferencesWriter};
use crate::preferences::{
    appearance_path_for_journal_root, load_appearance_or_default,
    load_or_default as load_column_preferences, path_for_journal_root, shown_columns,
};
#[cfg(test)]
use crate::rename::{
    ExecutionControl, ExecutionPhase, ExecutionProgress, RenameExecutor, RenamePlanner,
    WindowsRenameBackend,
};
use crate::rename::{FileJournal, JournalRoot, ModelRevision, next_model_revision};
#[cfg(test)]
use darknamer_core::LegacyListItem;
use darknamer_core::{
    DestinationParentMutationError, LegacyAppendIndex, LegacyInputError, LegacyList,
    LegacySortMode, LegacyText, ProposalMutationError,
};
use icon_worker::{BorrowedSystemImageList, IconShared};
use import_trace::ImportCompletionTrace;
use import_trace::{ICONS_SETTLED, IMPORT_COMMAND_READY};

mod appearance;
mod appearance_dialog;
mod application;
mod apply_dialog;
mod clipboard;
mod command_dispatch;
mod command_rail;
mod dialog;
mod drag_drop;
mod icon_worker;
mod import_trace;
mod language;
mod list_view;
mod menu;
mod popup_menu;
mod recovery_ui;
#[path = "../resource_ids.rs"]
mod resource_ids;
mod safe_runtime;
mod text_io;
#[cfg(test)]
mod visual_capture;
mod worker;

fn proposal_mutation_error_message(error: ProposalMutationError) -> &'static str {
    match error {
        ProposalMutationError::InvalidInput(LegacyInputError::NonPositiveWidth) => {
            crate::i18n::common::Text::InvalidWidth.get()
        }
        ProposalMutationError::InvalidInput(_) => crate::i18n::common::Text::InvalidInput.get(),
        ProposalMutationError::ParentBudgetExceeded { .. } => {
            crate::i18n::common::Text::FolderLimit.get()
        }
        ProposalMutationError::NameBudgetExceeded { .. }
        | ProposalMutationError::AggregateBudgetExceeded { .. }
        | ProposalMutationError::PlannedPathAggregateBudgetExceeded { .. }
        | ProposalMutationError::ArithmeticOverflow => {
            crate::i18n::common::Text::ProposalLimit.get()
        }
        ProposalMutationError::AllocationFailed => crate::i18n::common::Text::ProposalMemory.get(),
    }
}

fn destination_parent_mutation_error_message(
    error: DestinationParentMutationError,
) -> &'static str {
    match error {
        DestinationParentMutationError::ParentBudgetExceeded { .. }
        | DestinationParentMutationError::AggregateBudgetExceeded { .. }
        | DestinationParentMutationError::PlannedPathAggregateBudgetExceeded { .. }
        | DestinationParentMutationError::ArithmeticOverflow => {
            crate::i18n::common::Text::FolderLimit.get()
        }
        DestinationParentMutationError::AllocationFailed => {
            crate::i18n::common::Text::FolderMemory.get()
        }
    }
}

#[cfg(test)]
use ::windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
#[cfg(test)]
use ::windows::Win32::System::Variant::{VARIANT, VARIANT_0, VARIANT_0_0, VARIANT_0_0_0, VT_I4};
#[cfg(test)]
use ::windows::Win32::UI::Accessibility::{
    AccessibleObjectFromWindow, CUIAutomation, IAccessible, IUIAutomation, IUIAutomationElement,
    IUIAutomationInvokePattern, IUIAutomationSelectionItemPattern, IUIAutomationTogglePattern,
    ToggleState_On, TreeScope_Descendants, UIA_ControlTypePropertyId, UIA_E_NOTSUPPORTED,
    UIA_InvokePatternId, UIA_MenuControlTypeId, UIA_MenuItemControlTypeId, UIA_NamePropertyId,
    UIA_SelectionItemPatternId, UIA_TogglePatternId,
};
#[cfg(test)]
use ::windows::core::Interface;
#[cfg(test)]
use application::take_attached_menu_for_destroy;
use clipboard::copy_clipboard;
use command_dispatch::{
    AcceleratorTable, PreparedCommandAction, PreparedTaskDialogDisposition,
    PreparedTaskDialogPolicy, PreparedTaskDialogSession, ProgrammaticListUpdateGuard,
    begin_prepared_task_dialog, clear_selection, dispatch_command, finish_import_worker_result,
    focused_index, programmatic_list_update_active, run_prepared_command_action, select_rows,
    selected_indices, take_prepared_task_dialog,
};
#[cfg(test)]
use command_dispatch::{legacy_atoi, prompt_spec, recovery_command_allowed};
#[cfg(test)]
use command_dispatch::{
    run_prepared_file_dialog_with_destination_validation, run_prepared_preview_details,
    select_rows_with_focus,
};

use command_rail::CommandRail;
use dialog::{
    OwnerEnableGuard, PreparedFileDialogKind, PreparedFileDialogSelection,
    PreparedRecoveryExportDirectory, PreparedTaskDialogButton, PreparedTaskDialogSpec,
    PreparedTextDetails, PromptAppearance, PromptChoices, PromptResult, PromptSpec,
    TEXT_DETAILS_BUTTON_ID, TaskDialogButtonSpec, TaskDialogSpec, copy_clipboard_or_report,
    prompt_input_or_report, select_prepared_file_dialog, select_prepared_task_dialog, set_status,
    task_dialog, text_details,
};
#[cfg(test)]
use dialog::{PromptState, create_prompt_children, modal_native_dialog};
#[cfg(test)]
use dialog::{prepare_recovery_export_directory_for_test, window_text};
use drag_drop::{DropTargetRegistrations, register_drop_targets};

#[cfg(test)]
use appearance::draw_owner_rail_button;
use list_view::{
    LIST_VIEW_EXTENDED_STYLES, RenderedRow, handle_header_end_track, handle_list_custom_draw,
    handle_list_infotip, install_list_view_notification_subclass, native_list_header_height_px,
    native_status_column_minimum_px, poll_icon_work, refresh, refresh_all_rows,
    refresh_changed_rows, refresh_proposal_rows, remove_list_view_notification_subclass,
    schedule_icon_poll, update_column_visibility, update_dpi_metrics, update_primary_column_widths,
};
#[cfg(test)]
use menu::create_drop_overlay;
use menu::{
    OwnedFont, OwnedMenu, OwnerMenuDataStore, OwnerMenuKind, apply_cancel_control_state,
    apply_command_states, arrange, child, context_menu_command_allowed, create_children,
    create_message_font, handle_focus_navigation, handle_owner_menu_char, measure_text,
    move_window_dip, owner_menu_has_submenu, owner_menu_is_separator, owner_menu_kind,
    owner_menu_label, owner_menu_uses_radio, place_list_view_below_siblings,
    prepare_list_context_menu, prepare_menu_appearance, query_high_contrast_active,
    record_child_focus, refresh_forced_colors, refresh_system_fonts, restore_child_focus,
    schedule_focus_target, set_drop_overlay_control, update_controls,
};
#[cfg(test)]
use menu::{
    create_empty_state_controls, create_status_controls, measure_font_metrics,
    set_empty_state_controls,
};
#[cfg(test)]
use menu::{create_owner_draw_menu_for_test, create_status_font, owner_menu_accessibility_label};
use popup_menu::{
    PendingPopupMenuRequests, PopupMenuPalette, PopupMenuRequest, PopupMenuUpdate,
    menu_belongs_to_root, refresh_installed_popup_menus, update_popup_menu,
};
#[cfg(test)]
use popup_menu::{
    popup_menu_test_counters, record_popup_menu_notification, reset_popup_menu_test_counters,
};
use recovery_ui::{
    PreparedDiscardTaskDialog, PreparedRecoveryExport, confirm_startup_recovery,
    prepare_discard_staged_journal, prepare_recovery_export, run_prepared_discard_task_dialog,
    run_prepared_recovery_export, show_recovery_status,
};
#[cfg(test)]
use recovery_ui::{recover_confirmed_active_journal, rediscover_after_staged_discard};

#[cfg(test)]
use safe_runtime::initialize_safe_runtime_at;
use safe_runtime::{
    JournalRole, SafeRuntime, StartupJournalBlock, cleanup_file_journal, initialize_safe_runtime,
};
use text_io::{
    compare_windows, legacy_path, path_wide, read_legacy_text_cancellable, wide,
    write_legacy_text_to_target,
};
#[cfg(test)]
use text_io::{read_legacy_text, write_legacy_text};

use windows_sys::Win32::Foundation::{HWND, LRESULT};
#[cfg(test)]
use windows_sys::Win32::Foundation::{LPARAM, RECT, WPARAM};

#[cfg(test)]
use windows_sys::Win32::Graphics::Gdi::{
    COLOR_BTNFACE, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, GetBkColor, GetBkMode,
    GetPixel, GetTextColor, HBITMAP, HGDIOBJ, OPAQUE,
};
#[cfg(test)]
use windows_sys::Win32::Graphics::Gdi::{COLOR_INFOBK, COLOR_INFOTEXT};
#[cfg(test)]
use windows_sys::Win32::Graphics::Gdi::{
    COLOR_WINDOW, COLOR_WINDOWTEXT, DeleteObject, GetDC, GetSysColor, GetSysColorBrush, HDC,
    ReleaseDC, SelectObject, SetBkColor, SetBkMode, SetTextColor, UpdateWindow,
};
#[cfg(test)]
use windows_sys::Win32::Storage::FileSystem::MoveFileW;

#[cfg(test)]
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;

#[cfg(test)]
use windows_sys::Win32::System::Ole::{OleInitialize, OleUninitialize};
use windows_sys::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};

#[cfg(test)]
use windows_sys::Win32::System::SystemServices::{
    SS_CENTERIMAGE, SS_ENDELLIPSIS, SS_NOPREFIX, SS_OWNERDRAW,
};
#[cfg(test)]
use windows_sys::Win32::System::SystemServices::{SS_NOTIFY, SS_SUNKEN, SS_TYPEMASK};

#[cfg(test)]
use windows_sys::Win32::UI::Accessibility::{
    ROLE_SYSTEM_MENUITEM, ROLE_SYSTEM_MENUPOPUP, STATE_SYSTEM_HASPOPUP,
};
#[cfg(test)]
use windows_sys::Win32::UI::Controls::CDIS_FOCUS;
#[cfg(test)]
use windows_sys::Win32::UI::Controls::{
    CDDS_ITEMPREPAINT, CDDS_POSTPAINT, CDDS_PREPAINT, CDDS_SUBITEM, CDIS_SELECTED, CDRF_DODEFAULT,
    CDRF_NEWFONT, CDRF_NOTIFYITEMDRAW, CDRF_NOTIFYPOSTPAINT, ICC_LISTVIEW_CLASSES,
    ICC_WIN95_CLASSES, INITCOMMONCONTROLSEX, InitCommonControlsEx, LVIF_TEXT, LVITEMW,
    LVM_GETHEADER, LVM_INSERTITEMW, LVN_MARQUEEBEGIN, LVS_REPORT, NM_CUSTOMDRAW, NMCUSTOMDRAW,
    NMHDR, NMLVCUSTOMDRAW,
};
#[cfg(test)]
use windows_sys::Win32::UI::Controls::{
    DRAWITEMSTRUCT, MEASUREITEMSTRUCT, ODS_DEFAULT, ODS_FOCUS, ODS_SELECTED, ODT_BUTTON, ODT_MENU,
    STATE_SYSTEM_UNAVAILABLE, TTM_GETTIPBKCOLOR, TTM_GETTIPTEXTCOLOR,
};

#[cfg(test)]
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, IsWindowEnabled, SetFocus};
#[cfg(test)]
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};

#[cfg(test)]
use windows_sys::Win32::UI::WindowsAndMessaging::{
    BM_CLICK, BS_FLAT, BS_MULTILINE, BS_TYPEMASK, CHILDID_SELF, FindWindowExW, GW_CHILD,
    GW_HWNDLAST, GW_HWNDNEXT, GWL_STYLE, GetClassNameW, GetDlgCtrlID, GetMenu, GetWindow,
    GetWindowThreadProcessId, HWND_TOP, MF_BYPOSITION, MIIM_FTYPE, OBJID_CLIENT, OBJID_MENU,
    STATE_SYSTEM_CHECKED, TPM_LEFTALIGN, TPM_LEFTBUTTON, TPM_RETURNCMD, TPM_TOPALIGN,
    TrackPopupMenuEx, WM_CANCELMODE,
};
#[cfg(test)]
use windows_sys::Win32::UI::WindowsAndMessaging::{
    BN_CLICKED, BS_DEFPUSHBUTTON, BS_OWNERDRAW, BS_PUSHBUTTON, CBS_DROPDOWNLIST, CheckMenuItem,
    CreateWindowExW, DestroyMenu, DestroyWindow, ES_AUTOHSCROLL, EnableMenuItem, GetClientRect,
    GetMenuItemCount, GetMenuItemInfoW, GetSubMenu, GetWindowRect, GetWindowTextLengthW,
    GetWindowTextW, IDCANCEL, IDOK, IsWindow, IsWindowVisible, KillTimer, MENUITEMINFOW,
    MF_BYCOMMAND, MF_CHECKED, MF_GRAYED, MF_OWNERDRAW, MF_SEPARATOR, MIIM_DATA, MIIM_SUBMENU,
    SW_HIDE, SW_SHOW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SendMessageW, SetForegroundWindow,
    SetMenu, SetWindowLongPtrW, SetWindowPos, ShowWindow, WM_COMMAND, WM_NOTIFY, WM_TIMER,
    WS_BORDER, WS_CHILD, WS_CLIPSIBLINGS, WS_OVERLAPPEDWINDOW, WS_TABSTOP, WS_VISIBLE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GWLP_USERDATA, GetParent, GetWindowLongPtrW, HMENU, MessageBoxW, PostMessageW, SetTimer,
    USER_TIMER_MINIMUM, WM_APP,
};
#[cfg(test)]
use worker::{AdmissionProgressPhase, start_import_worker_from};
use worker::{
    AdmissionWorker, ApplyWorker, ImportKind, ImportWorker, PlanWorker, PreparedWorkerTaskDialog,
    admit_paths, apply_changes, finalize_admission_start, finalize_admission_start_failure,
    finish_apply_after_message_loop_failure, handle_admission_completion,
    handle_admission_progress, handle_apply_completion, handle_apply_progress,
    handle_import_completion, handle_plan_completion, handle_preferences_wake,
    prepare_window_close, record_import_feedback_after_layout, report_admission_start_error,
    request_active_worker_cancel, request_window_close,
    request_worker_shutdown_after_message_loop_failure, run_prepared_worker_task_dialog,
    start_import_worker, start_preferences_writers, try_finish_window_close,
};
#[cfg(test)]
use worker::{AdmissionWorkerResult, ApplyWorkerResult, PlanWorkerResult};
#[cfg(test)]
use worker::{install_controlled_admission_worker, publish_controlled_admission_progress};

#[cfg(test)]
use appearance::apply_tooltip_appearance;
use appearance::{
    AppearanceResources, SeparatorSurface, StaticControlColors, WinRtGuard,
    apply_auxiliary_dwm_title_frame, apply_native_appearance_nonblocking, draw_custom_button,
    draw_owner_button, draw_owner_main_button, draw_owner_menu, draw_owner_separator,
    erase_themed_background, measure_owner_menu, paint_menu_bottom_edge,
    query_system_text_scale_factor, query_system_theme, refresh_system_theme,
    static_control_colors,
};
#[cfg(test)]
use appearance::{NativeThemeTarget, apply_native_appearance, apply_native_control_theme};

use appearance_dialog::{
    AppearanceDialogPlatform, AppearanceDialogSession, NativeAppearanceDialogPlatform,
    PreparedAppearanceAction, active_appearance_dialog, cancel_appearance_dialog,
    destroy_cancelled_appearance_dialog, finish_appearance_dialog, handle_appearance_preview,
    notify_appearance_dialog_accessibility, prepare_appearance_dialog,
    run_prepared_appearance_action,
};

#[cfg(test)]
use crate::minimum_main_client_height;
use crate::{
    ADD_FILES, APPLY, BASE_DPI, COMMAND_UI_SPECS, ColumnState, CommandId, CommandPlacement,
    CommandRailSpec, CommandUiSpec, FocusState, ForcedColorsState, LayoutRect, MeasuredFontMetrics,
    NATIVE_STATUS_COLUMN_WIDTH_DIP, PresentationLocks, PreviewCountCache, PreviewCounts,
    PreviewIssueCache, PreviewSynchronization, ResolvedTheme, ResolvedUiAppearance,
    SemanticPalette, StatusChromeGeometry, StatusLayoutInput, UiAppearance, UiPresentation,
    UiStatus, WorkerActivity, WorkspaceChromeGeometry, about_text,
    calculate_command_rail_separator_layout, default_column_states, scale_dip,
};
#[cfg(test)]
use crate::{
    APPEARANCE_ADVANCED, AppThemeMode, DROP_ACCEPTING_TEXT, DROP_FULL_TEXT, DROP_LOCKED_TEXT,
    DROP_UNSUPPORTED_TEXT, DropPresentation, EMPTY_STATE_ADD_LABEL, EMPTY_STATE_INSTRUCTION,
    EmptyStatePresentation, GRAPHITE_DARK, IMPORT_PATHS, INITIAL_HEIGHT, INITIAL_WIDTH, LEFT_RAIL,
    PreviewEmphasis, REPLACE, RESET, RIGHT_RAIL, RailDensity, RailDensityPreference, RailMode,
    SHOW_FULL_PATH, STATUS_CANCEL_LABEL, THEME_DARK, THEME_LIGHT, THEME_SYSTEM, UNIFY_PATH,
    VERSION, calculate_command_rail_layout, command_menu_label, command_ui_spec,
    empty_state_safety_copy, rail_tool_spec, semantic_palette,
};

const LIST_ID: usize = 1000;
const STATUS_MESSAGE_ID: usize = 1007;
const STATUS_COUNT_ID: usize = 1008;
const CANCEL_WORKER_ID: u16 = 1009;
const EMPTY_INSTRUCTION_ID: u16 = 1010;
const EMPTY_SAFETY_ID: u16 = 1011;
const EMPTY_ADD_ID: u16 = ADD_FILES;
use crate::rename::storage::{ACTIVE as ACTIVE_JOURNAL_LEAF, CANDIDATE as CANDIDATE_JOURNAL_LEAF};
const EXPORT_RECOVERY_JOURNAL: u16 = 0x9000;
const DISCARD_STAGED_JOURNAL: u16 = 0x9001;
const SHOW_RECOVERY_STATUS: u16 = 0x9002;
const WM_APP_APPLY_PROGRESS: u32 = WM_APP + 0x40;
const WM_APP_APPLY_COMPLETE: u32 = WM_APP + 0x41;
const WM_APP_PLAN_COMPLETE: u32 = WM_APP + 0x42;
const WM_APP_ADMISSION_COMPLETE: u32 = WM_APP + 0x43;
const WM_APP_RESTORE_FOCUS: u32 = WM_APP + 0x44;
const WM_APP_PREFERENCES_WAKE: u32 = WM_APP + 0x45;
const WM_APP_ADMISSION_STARTED: u32 = WM_APP + 0x46;
const WM_APP_APPEARANCE_PREVIEW: u32 = WM_APP + 0x47;
const WM_APP_APPEARANCE_FINISH: u32 = WM_APP + 0x48;
const WM_APP_APPEARANCE_ACCESSIBILITY: u32 = WM_APP + 0x49;
const WM_APP_APPEARANCE_DISMISS: u32 = WM_APP + 0x4A;
const WM_APP_APPEARANCE_ARM: u32 = WM_APP + 0x4B;
const WM_APP_LAYOUT: u32 = WM_APP + 0x4C;
const WM_APP_EMPTY_SAFETY_COPY: u32 = WM_APP + 0x4D;
const WM_APP_APPEARANCE_RESTORE_FOCUS: u32 = WM_APP + 0x4E;
const WM_APP_FINISH_CLOSE: u32 = WM_APP + 0x4F;
const WM_APP_MENU_REDRAW: u32 = WM_APP + 0x50;
const WM_APP_SHOW_DEFERRED_MESSAGE: u32 = WM_APP + 0x51;
const WM_APP_POPUP_MENU_UPDATE: u32 = WM_APP + 0x52;
const WM_APP_IMPORT_COMPLETE: u32 = WM_APP + 0x53;
const WM_APP_ICON_WAKE: u32 = WM_APP + 0x54;
const WM_APP_ICON_WORK: u32 = WM_APP + 0x55;
const WM_APP_ICON_STATUS: u32 = WM_APP + 0x56;
const WM_APP_ICON_CONTINUE: u32 = WM_APP + 0x57;
const APPLY_POLL_TIMER_ID: usize = 0xD4A1;
const PREFERENCES_POLL_TIMER_ID: usize = 0xD4A2;
const STATUS_RENDER_TIMER_ID: usize = 0xD4A3;
const DEFERRED_MESSAGE_TIMER_ID: usize = 0xD4A4;
const ICON_POLL_TIMER_ID: usize = 0xD4A5;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum CallbackStateStatus {
    Available,
    Leased,
    ReclaimPendingLeased,
    ReclaimPendingIdle,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ReclaimDisposition {
    Reclaimed,
    Deferred,
}

/// Owns callback state separately from the lease cell used to guard it.
///
/// Windows publishes a raw pointer to this allocation. Callback entry touches
/// only `status` or a disjoint scalar sidecar; it does not create a reference to
/// `value` unless the lease changes from `Available` to `Leased`. All access is
/// confined to the UI thread.
struct CallbackState<T, R = ()> {
    status: Cell<CallbackStateStatus>,
    reclaim_held: Cell<bool>,
    menu_edge_color: Cell<Option<u32>>,
    retirement: UnsafeCell<Option<R>>,
    icon_retirement: UnsafeCell<Option<Arc<IconShared>>>,
    value: UnsafeCell<T>,
}

struct CallbackStateLease<T, R = ()> {
    slot: NonNull<CallbackState<T, R>>,
    _ui_thread_only: PhantomData<Rc<()>>,
}

/// A UI-thread run-scope owner for a window slot after its publication ends.
/// Construct only while the slot is live; drop after all tracked work joins.
struct CallbackReclaimHold<T, R = ()> {
    slot: NonNull<CallbackState<T, R>>,
    _ui_thread_only: PhantomData<Rc<()>>,
}

impl<T, R> CallbackReclaimHold<T, R> {
    unsafe fn new(slot: *mut CallbackState<T, R>) -> Option<Self> {
        let slot = NonNull::new(slot)?;
        // SAFETY: the caller owns this still-live UI-thread slot. The hold
        // retains its allocation after publication is removed.
        if !unsafe { CallbackState::hold_reclaim(slot.as_ptr()) } {
            return None;
        }
        Some(Self {
            slot,
            _ui_thread_only: PhantomData,
        })
    }
}

impl<T, R> Drop for CallbackReclaimHold<T, R> {
    fn drop(&mut self) {
        // SAFETY: this token owns the exact hold from construction, and its
        // retained allocation remains live until this release completes.
        unsafe { CallbackState::release_reclaim_hold(self.slot.as_ptr()) };
    }
}

impl<T, R> CallbackState<T, R> {
    fn into_raw(value: T) -> *mut Self {
        Box::into_raw(Box::new(Self {
            status: Cell::new(CallbackStateStatus::Available),
            reclaim_held: Cell::new(false),
            menu_edge_color: Cell::new(None),
            retirement: UnsafeCell::new(None),
            icon_retirement: UnsafeCell::new(None),
            value: UnsafeCell::new(value),
        }))
    }

    unsafe fn try_lease(slot: *mut Self) -> Option<CallbackStateLease<T, R>> {
        let slot = NonNull::new(slot)?;
        // SAFETY: the caller guarantees that `slot` is either the currently
        // published allocation or a still-live allocation whose reclamation is
        // pending on its sole lease. `status` is disjoint from `value`.
        let status = unsafe { &*std::ptr::addr_of!((*slot.as_ptr()).status) };
        if status.get() != CallbackStateStatus::Available {
            return None;
        }
        status.set(CallbackStateStatus::Leased);
        Some(CallbackStateLease {
            slot,
            _ui_thread_only: PhantomData,
        })
    }

    unsafe fn menu_edge_color(slot: *mut Self) -> Option<u32> {
        let slot = NonNull::new(slot)?;
        // SAFETY: the caller guarantees that this is the live UI-thread slot.
        // This scalar Cell is disjoint from both the leased value and the
        // retirement sidecar and creates no reference to either one.
        let color = unsafe { &*std::ptr::addr_of!((*slot.as_ptr()).menu_edge_color) };
        color.get()
    }

    unsafe fn is_busy(slot: *mut Self) -> bool {
        let Some(slot) = NonNull::new(slot) else {
            return false;
        };
        // SAFETY: the caller guarantees that this is the live UI-thread slot.
        // Reading the disjoint status Cell creates no reference to `value`.
        let status = unsafe { &*std::ptr::addr_of!((*slot.as_ptr()).status) };
        status.get() != CallbackStateStatus::Available
    }

    unsafe fn set_menu_edge_color(slot: *mut Self, color: Option<u32>) {
        let Some(slot) = NonNull::new(slot) else {
            return;
        };
        // SAFETY: all access is serialized on the owning UI thread and touches
        // only this scalar Cell, never the possibly leased value or retirement.
        let sidecar = unsafe { &*std::ptr::addr_of!((*slot.as_ptr()).menu_edge_color) };
        sidecar.set(color);
    }

    unsafe fn request_reclaim(slot: *mut Self) -> ReclaimDisposition {
        let Some(slot) = NonNull::new(slot) else {
            return ReclaimDisposition::Deferred;
        };
        // SAFETY: the caller has unpublished this UI-thread-owned allocation,
        // so no new callback can acquire it. A pending outer lease keeps the
        // allocation live until `CallbackStateLease::drop`.
        // SAFETY: these disjoint Cells belong to the live UI-thread allocation.
        let (status, held) = unsafe {
            (
                &*std::ptr::addr_of!((*slot.as_ptr()).status),
                &*std::ptr::addr_of!((*slot.as_ptr()).reclaim_held),
            )
        };
        match status.get() {
            CallbackStateStatus::Available => {
                if held.get() {
                    status.set(CallbackStateStatus::ReclaimPendingIdle);
                    ReclaimDisposition::Deferred
                } else {
                    // SAFETY: publication was cleared, and neither a lease nor
                    // a run-scope hold can retain this exact allocation.
                    unsafe { drop(Box::from_raw(slot.as_ptr())) };
                    ReclaimDisposition::Reclaimed
                }
            }
            CallbackStateStatus::Leased => {
                status.set(CallbackStateStatus::ReclaimPendingLeased);
                ReclaimDisposition::Deferred
            }
            CallbackStateStatus::ReclaimPendingLeased | CallbackStateStatus::ReclaimPendingIdle => {
                ReclaimDisposition::Deferred
            }
        }
    }

    /// Retains an unpublished slot while a run-scope worker is still tracked.
    /// The caller must release this hold after the worker has actually joined.
    unsafe fn hold_reclaim(slot: *mut Self) -> bool {
        let Some(slot) = NonNull::new(slot) else {
            return false;
        };
        // SAFETY: the caller owns the live UI-thread slot and touches only
        // Cells disjoint from its possibly leased value.
        let (status, held) = unsafe {
            (
                &*std::ptr::addr_of!((*slot.as_ptr()).status),
                &*std::ptr::addr_of!((*slot.as_ptr()).reclaim_held),
            )
        };
        if held.get()
            || !matches!(
                status.get(),
                CallbackStateStatus::Available | CallbackStateStatus::Leased
            )
        {
            return false;
        }
        held.set(true);
        true
    }

    /// Ends the run-scope hold after its worker has joined. A still-active
    /// callback lease completes reclamation when that lease exits.
    unsafe fn release_reclaim_hold(slot: *mut Self) -> ReclaimDisposition {
        let Some(slot) = NonNull::new(slot) else {
            return ReclaimDisposition::Deferred;
        };
        // SAFETY: the hold itself keeps this UI-thread allocation live until
        // this method has decided whether it is the final owner.
        let (status, held) = unsafe {
            (
                &*std::ptr::addr_of!((*slot.as_ptr()).status),
                &*std::ptr::addr_of!((*slot.as_ptr()).reclaim_held),
            )
        };
        if !held.replace(false) {
            return ReclaimDisposition::Deferred;
        }
        if status.get() == CallbackStateStatus::ReclaimPendingIdle {
            // SAFETY: publication and the sole lease already ended; releasing
            // this hold is the unique remaining Box reclamation path.
            unsafe { drop(Box::from_raw(slot.as_ptr())) };
            ReclaimDisposition::Reclaimed
        } else {
            ReclaimDisposition::Deferred
        }
    }

    unsafe fn install_retirement(slot: *mut Self, retirement: R) -> Result<(), R> {
        let Some(slot) = NonNull::new(slot) else {
            return Err(retirement);
        };
        // SAFETY: the caller owns this UI-thread slot and accesses only the
        // sidecar UnsafeCell, which is disjoint from any leased state value.
        let sidecar = unsafe { &mut *(*slot.as_ptr()).retirement.get() };
        if sidecar.is_some() {
            Err(retirement)
        } else {
            *sidecar = Some(retirement);
            Ok(())
        }
    }

    unsafe fn take_retirement(slot: *mut Self) -> Option<R> {
        let slot = NonNull::new(slot)?;
        // SAFETY: all access is serialized on the owning UI thread and touches
        // only the sidecar UnsafeCell, never the possibly leased state value.
        unsafe { (&mut *(*slot.as_ptr()).retirement.get()).take() }
    }

    /// A disjoint UI-thread sidecar remains accessible during an outer lease.
    unsafe fn install_icon_retirement(slot: *mut Self, shared: Arc<IconShared>) -> bool {
        let Some(slot) = NonNull::new(slot) else {
            return false;
        };
        // SAFETY: the run scope owns this live slot; no AppState value borrow
        // reaches this disjoint sidecar, which is installed once before use.
        let sidecar = unsafe { &mut *(*slot.as_ptr()).icon_retirement.get() };
        if sidecar.is_some() {
            return false;
        }
        *sidecar = Some(shared);
        true
    }

    unsafe fn request_icon_retirement(slot: *mut Self) {
        let Some(slot) = NonNull::new(slot) else {
            return;
        };
        // SAFETY: the owning UI thread holds this allocation through callback
        // exit or the run hold; the sidecar is disjoint from leased AppState.
        if let Some(shared) = unsafe { &*(*slot.as_ptr()).icon_retirement.get() } {
            shared.request_destroy_retire();
        }
    }
}

impl<T, R> CallbackStateLease<T, R> {
    fn state(&self) -> &T {
        // SAFETY: this lease is the only lease for `value`, and shared access is
        // bounded by this borrow of the lease.
        unsafe { &*(*self.slot.as_ptr()).value.get() }
    }

    fn state_mut(&mut self) -> &mut T {
        // SAFETY: this lease is the only lease for `value`, and mutable access is
        // bounded by this exclusive borrow of the lease.
        unsafe { &mut *(*self.slot.as_ptr()).value.get() }
    }
}

impl<T, R> Drop for CallbackStateLease<T, R> {
    fn drop(&mut self) {
        // SAFETY: the slot remains live for its sole lease; both Cells are
        // disjoint from the leased value and confined to this UI thread.
        let (status, held) = unsafe {
            (
                &*std::ptr::addr_of!((*self.slot.as_ptr()).status),
                &*std::ptr::addr_of!((*self.slot.as_ptr()).reclaim_held),
            )
        };
        let reclaim = match status.get() {
            CallbackStateStatus::Leased => {
                status.set(CallbackStateStatus::Available);
                false
            }
            CallbackStateStatus::ReclaimPendingLeased if held.get() => {
                status.set(CallbackStateStatus::ReclaimPendingIdle);
                false
            }
            CallbackStateStatus::ReclaimPendingLeased => true,
            CallbackStateStatus::Available | CallbackStateStatus::ReclaimPendingIdle => false,
        };
        if reclaim {
            // SAFETY: reclamation was requested after publication was cleared,
            // and both the hold and sole lease ended, so exactly one owner remains.
            unsafe { drop(Box::from_raw(self.slot.as_ptr())) };
        }
    }
}

fn run_after_callback_state_release<T, R, O>(
    lease: CallbackStateLease<T, R>,
    action: impl FnOnce() -> O,
) -> O {
    drop(lease);
    action()
}

type AppStateSlot = CallbackState<AppState, DropTargetRegistrations>;

/// Carries an HWND through COM storage without authorizing access outside its UI apartment.
struct ApartmentWindow {
    address: usize,
    thread: thread::ThreadId,
}

impl ApartmentWindow {
    fn new(window: HWND) -> Self {
        Self {
            address: window.expose_provenance(),
            thread: thread::current().id(),
        }
    }

    fn get(&self) -> ::windows::core::Result<HWND> {
        if thread::current().id() != self.thread {
            return Err(::windows::Win32::Foundation::RPC_E_WRONG_THREAD.into());
        }
        Ok(std::ptr::with_exposed_provenance_mut(self.address))
    }
}

fn app_state_slot(window: HWND) -> *mut AppStateSlot {
    if window.is_null() {
        return null_mut();
    }
    // SAFETY: this value query reads only the slot pointer published for this
    // exact window and creates no Rust reference.
    unsafe { GetWindowLongPtrW(window, GWLP_USERDATA) as *mut AppStateSlot }
}

fn try_app_state(window: HWND) -> Option<CallbackStateLease<AppState, DropTargetRegistrations>> {
    // SAFETY: GWLP_USERDATA is cleared before reclamation, and all callbacks
    // accessing it are confined to the owning UI thread.
    unsafe { CallbackState::try_lease(app_state_slot(window)) }
}

/// UI-thread-only diagnostic latches. A zero tick means no matching event yet.
struct GuiAcceptanceClock {
    frequency: u64,
    import_feedback: u64,
    apply_command: u64,
    confirmation: u64,
    cancellation: u64,
    cancellation_kind: u8,
    revision: u64,
    last_tick: u64,
    valid: bool,
}

impl GuiAcceptanceClock {
    fn new() -> Self {
        let mut frequency = 0_i64;
        // SAFETY: the writable scalar remains live for this synchronous API call.
        let available = unsafe { QueryPerformanceFrequency(&mut frequency) } != 0;
        Self::with_frequency(if available && frequency > 0 {
            frequency as u64
        } else {
            0
        })
    }

    const fn with_frequency(frequency: u64) -> Self {
        Self {
            frequency,
            import_feedback: 0,
            apply_command: 0,
            confirmation: 0,
            cancellation: 0,
            cancellation_kind: 0,
            revision: 0,
            last_tick: 0,
            valid: frequency > 0,
        }
    }

    fn read_tick() -> Option<u64> {
        let mut tick = 0_i64;
        // SAFETY: the writable scalar remains live for this synchronous API call.
        (unsafe { QueryPerformanceCounter(&mut tick) } != 0 && tick > 0).then_some(tick as u64)
    }

    fn advance(&mut self, tick: Option<u64>) -> Option<u64> {
        let Some(tick) = tick.filter(|tick| self.valid && *tick > self.last_tick) else {
            self.valid = false;
            return None;
        };
        let Some(revision) = self.revision.checked_add(1) else {
            self.valid = false;
            return None;
        };
        self.last_tick = tick;
        self.revision = revision;
        Some(tick)
    }

    fn record_apply_at(&mut self, tick: Option<u64>) {
        if let Some(tick) = self.advance(tick) {
            self.apply_command = tick;
            self.confirmation = 0;
            self.cancellation = 0;
            self.cancellation_kind = 0;
        }
    }

    fn record_import_feedback_at(&mut self, tick: Option<u64>) {
        if let Some(tick) = self.advance(tick) {
            self.import_feedback = tick;
        }
    }

    fn record_confirmation_at(&mut self, tick: Option<u64>) {
        if self.apply_command == 0 {
            self.valid = false;
            return;
        }
        if let Some(tick) = self.advance(tick) {
            self.confirmation = tick;
            self.cancellation = 0;
            self.cancellation_kind = 0;
        }
    }

    fn record_cancellation_at(&mut self, kind: u8, tick: Option<u64>) {
        if !(1..=4).contains(&kind) || (kind == 4 && self.confirmation == 0) {
            self.valid = false;
            return;
        }
        if let Some(tick) = self.advance(tick) {
            self.cancellation = tick;
            self.cancellation_kind = kind;
        }
    }

    fn selector_value(&self, selector: usize) -> Option<LRESULT> {
        if !self.valid {
            return None;
        }
        let value = match selector {
            23 => (self.frequency as u32) as LRESULT,
            24 => ((self.frequency >> 32) as u32) as LRESULT,
            25 => (self.apply_command as u32) as LRESULT,
            26 => ((self.apply_command >> 32) as u32) as LRESULT,
            27 => (self.confirmation as u32) as LRESULT,
            28 => ((self.confirmation >> 32) as u32) as LRESULT,
            29 => (self.cancellation as u32) as LRESULT,
            30 => ((self.cancellation >> 32) as u32) as LRESULT,
            31 => (self.revision as u32) as LRESULT,
            32 => ((self.revision >> 32) as u32) as LRESULT,
            33 => self.cancellation_kind as LRESULT,
            35 => (self.import_feedback as u32) as LRESULT,
            36 => ((self.import_feedback >> 32) as u32) as LRESULT,
            _ => return None,
        };
        Some(value)
    }
}

#[derive(Clone, Copy)]
enum ImportFeedbackPhase {
    Reading {
        session_id: u64,
        revision: ModelRevision,
    },
    Admitting {
        revision: ModelRevision,
        worker_id: std::thread::ThreadId,
    },
}

struct AppState {
    list_window: HWND,
    status_message: HWND,
    status_count: HWND,
    cancel_worker: HWND,
    empty_instruction: HWND,
    empty_safety: HWND,
    empty_add: HWND,
    drop_overlay: HWND,
    menu: HMENU,
    menu_owner_data: OwnerMenuDataStore,
    owner_draw_menu: bool,
    pending_menu: Option<OwnedMenu>,
    pending_popup_menu_requests: PendingPopupMenuRequests,
    font: OwnedFont,
    menu_bar_font: OwnedFont,
    status_font: OwnedFont,
    left_rail: Option<CommandRail>,
    right_rail: Option<CommandRail>,
    model: LegacyList,
    append_index: LegacyAppendIndex<fn(&LegacyText, &LegacyText) -> std::cmp::Ordering>,
    shown_columns: [bool; 4],
    sort_mode: Option<LegacySortMode>,
    proposal_history: ProposalHistory,
    column_states: [ColumnState; 7],
    status_column_width_dip: i32,
    appearance: UiAppearance,
    dpi: u32,
    command_states: [bool; COMMAND_UI_SPECS.len()],
    model_revision: u64,
    mutation_locked: bool,
    recovery_locked: bool,
    column_preferences_path: PathBuf,
    appearance_preferences_path: PathBuf,
    column_preferences_authorized: bool,
    appearance_preferences_authorized: bool,
    language_preferences_path: PathBuf,
    language_preferences_authorized: bool,
    language_preference: crate::i18n::LanguagePreference,
    journal_root: JournalRoot,
    active_journal: Option<FileJournal>,
    staged_journal: Option<FileJournal>,
    blocked_journals: Vec<StartupJournalBlock>,
    collision_observed: bool,
    apply_worker: Option<ApplyWorker>,
    plan_worker: Option<PlanWorker>,
    admission_worker: Option<AdmissionWorker>,
    import_worker: Option<ImportWorker>,
    preference_persistence: PreferencePersistence,
    acceptance_clock: GuiAcceptanceClock,
    import_trace: ImportCompletionTrace,
    import_feedback_phase: Option<ImportFeedbackPhase>,
    close_pending: bool,
    confirmation_pending: bool,
    active_prompt: Option<u64>,
    next_prompt_id: u64,
    font_metrics: MeasuredFontMetrics,
    focus: FocusState,
    rails_visible: bool,
    ui_status: UiStatus,
    preview_count_cache: PreviewCountCache,
    preview_issue_cache: PreviewIssueCache,
    preview_synchronization: PreviewSynchronization,
    status_layout_input: StatusLayoutInput,
    status_chrome: StatusChromeGeometry,
    workspace_chrome: WorkspaceChromeGeometry,
    forced_colors: ForcedColorsState,
    system_theme: Option<ResolvedTheme>,
    appearance_resources: Option<AppearanceResources>,
    menu_fallback_resources: Vec<AppearanceResources>,
    appearance_dialog: Option<AppearanceDialogSession>,
    next_appearance_dialog_id: u32,
    dwm_dark_frame_requested: bool,
    icon_cache: HashMap<IconCacheKey, i32>,
    icon_shared: Option<Arc<IconShared>>,
    icon_image_list: Option<BorrowedSystemImageList>,
    icon_unresolved_rows: usize,
    icon_scan_cursor: usize,
    icon_reconcile_remaining: usize,
    icon_demand_scan_remaining: usize,
    icon_delivery_batch: Vec<(IconCacheKey, i32)>,
    icon_delivery_ack_count: usize,
    icon_continue_posted: bool,
    rendered_rows: Rc<RefCell<Vec<RenderedRow>>>,
    // Fields drop in declaration order. Keep the instance lock last so workers
    // and every retained journal capability close before another launch.
    runtime_lock: crate::rename::storage::RuntimeLocks,
}

impl Drop for AppState {
    fn drop(&mut self) {
        // Defensive teardown can bypass WM_CLOSE (for example, direct window
        // destruction). A live import may still be blocked in provider I/O.
        // End the process rather than release the runtime lock before that
        // thread is terminal or detach a worker retaining application state.
        if self
            .import_worker
            .as_ref()
            .is_some_and(|worker| !worker.handle.is_finished())
        {
            std::process::abort();
        }
    }
}

impl AppState {
    #[cfg(test)]
    fn new(runtime: SafeRuntime) -> Self {
        Self::new_with_language(runtime, None)
    }

    fn new_with_language(runtime: SafeRuntime, startup: Option<language::StartupLanguage>) -> Self {
        let preferences_root = runtime.runtime_lock.preferences_root();
        let column_preferences_path = path_for_journal_root(preferences_root);
        let appearance_preferences_path = appearance_path_for_journal_root(preferences_root);
        let loaded_columns =
            load_column_preferences(&column_preferences_path, default_column_states());
        let loaded_appearance = load_appearance_or_default(&appearance_preferences_path);
        let startup = startup.unwrap_or_else(|| language::StartupLanguage {
            loaded: crate::preferences::load_language_or_default(preferences_root),
            system_failure: None,
        });
        let language_preferences_path =
            crate::preferences::language_path_for_journal_root(preferences_root);
        let language_preferences_authorized = startup.loaded.failure.is_none();
        let language_preference = startup.loaded.preference;
        let mut ui_status = runtime
            .status
            .clone()
            .map_or_else(UiStatus::default, |status| {
                if runtime.recovery_locked {
                    UiStatus::with_recovery(status)
                } else {
                    UiStatus::with_transient(status)
                }
            });
        let column_preferences_authorized = loaded_columns.failure.is_none();
        let appearance_preferences_authorized = loaded_appearance.failure.is_none();
        if let Some(error) = loaded_columns.failure {
            ui_status.set_transient(crate::i18n::common::column_read_failed(&(error)));
        }
        if let Some(error) = loaded_appearance.failure {
            ui_status.set_transient(crate::i18n::common::appearance_read_failed(&(error)));
        }
        if let Some(error) = startup.loaded.failure {
            ui_status.set_transient(crate::i18n::common::language_read_failed(&(error)));
        }
        if let Some(error) = startup.system_failure {
            ui_status.set_transient(crate::i18n::common::system_languages_read_failed(&(error)));
        }
        // Commit a missing System/legacy default before other settings can turn
        // a new installation into an apparent Korean legacy installation.
        if startup.loaded.missing
            && startup.loaded.migration_failure.is_none()
            && language_preferences_authorized
            && let Err(error) =
                crate::preferences::save_language(&language_preferences_path, language_preference)
        {
            ui_status.set_transient(crate::i18n::common::default_language_save_failed(&(error)));
        }
        if let Some(error) = startup.loaded.migration_failure {
            ui_status.set_transient(crate::i18n::common::language_migration_pending(&error));
        }
        let column_states = loaded_columns.columns;
        let appearance = loaded_appearance.appearance;
        let acceptance_clock = GuiAcceptanceClock::new();
        Self {
            list_window: null_mut(),
            status_message: null_mut(),
            status_count: null_mut(),
            cancel_worker: null_mut(),
            empty_instruction: null_mut(),
            empty_safety: null_mut(),
            empty_add: null_mut(),
            drop_overlay: null_mut(),
            menu: null_mut(),
            menu_owner_data: Vec::new(),
            owner_draw_menu: false,
            pending_menu: None,
            pending_popup_menu_requests: PendingPopupMenuRequests::default(),
            font: OwnedFont::default(),
            menu_bar_font: OwnedFont::default(),
            status_font: OwnedFont::default(),
            left_rail: None,
            right_rail: None,
            model: LegacyList::new(),
            append_index: LegacyAppendIndex::new(
                compare_windows as fn(&LegacyText, &LegacyText) -> std::cmp::Ordering,
            ),
            shown_columns: shown_columns(&column_states),
            sort_mode: None,
            proposal_history: ProposalHistory::default(),
            column_states,
            status_column_width_dip: NATIVE_STATUS_COLUMN_WIDTH_DIP,
            appearance,
            dpi: BASE_DPI,
            command_states: [false; COMMAND_UI_SPECS.len()],
            model_revision: 0,
            mutation_locked: false,
            recovery_locked: runtime.recovery_locked,
            column_preferences_path,
            appearance_preferences_path,
            column_preferences_authorized,
            appearance_preferences_authorized,
            language_preferences_path,
            language_preferences_authorized,
            language_preference,
            journal_root: runtime.root,
            runtime_lock: runtime.runtime_lock,
            active_journal: runtime.active_journal,
            staged_journal: runtime.staged_journal,
            blocked_journals: runtime.blocked_journals,
            collision_observed: runtime.collision_observed,
            apply_worker: None,
            plan_worker: None,
            admission_worker: None,
            import_worker: None,
            preference_persistence: PreferencePersistence::default(),
            import_trace: ImportCompletionTrace::new(acceptance_clock.frequency),
            acceptance_clock,
            import_feedback_phase: None,
            close_pending: false,
            confirmation_pending: false,
            active_prompt: None,
            next_prompt_id: 0,
            font_metrics: MeasuredFontMetrics::default(),
            focus: FocusState::default(),
            rails_visible: true,
            ui_status,
            preview_count_cache: PreviewCountCache::default(),
            preview_issue_cache: PreviewIssueCache::default(),
            preview_synchronization: PreviewSynchronization::default(),
            status_layout_input: StatusLayoutInput::default(),
            status_chrome: StatusChromeGeometry::default(),
            workspace_chrome: WorkspaceChromeGeometry::default(),
            forced_colors: ForcedColorsState::default(),
            system_theme: None,
            appearance_resources: None,
            menu_fallback_resources: Vec::new(),
            appearance_dialog: None,
            next_appearance_dialog_id: 0,
            dwm_dark_frame_requested: false,
            icon_cache: HashMap::new(),
            icon_shared: None,
            icon_image_list: None,
            icon_unresolved_rows: 0,
            icon_scan_cursor: 0,
            icon_reconcile_remaining: 0,
            icon_demand_scan_remaining: 0,
            icon_delivery_batch: Vec::new(),
            icon_delivery_ack_count: 0,
            icon_continue_posted: false,
            rendered_rows: Rc::default(),
        }
    }

    fn revision(&self) -> ModelRevision {
        ModelRevision::new(self.model_revision)
    }

    fn record_icon_settlement_if_ready(&mut self) {
        if self.import_trace.event(IMPORT_COMMAND_READY) == 0
            || self.import_trace.event(ICONS_SETTLED) != 0
            || self.close_pending
            || self.model_revision != self.import_trace.final_revision()
            || !self.preview_synchronization.is_synchronized()
        {
            return;
        }
        let shared = self.icon_shared.as_deref();
        let (queued, in_flight, completed) = shared.map_or((0, 0, 0), IconShared::status_counts);
        let bootstrap_settled =
            self.icon_image_list.is_some() || shared.is_none_or(IconShared::is_unavailable);
        if bootstrap_settled
            && self.icon_unresolved_rows == 0
            && self.icon_reconcile_remaining == 0
            && self.icon_delivery_ack_count == 0
            && queued + in_flight + completed == 0
        {
            let session_id = self.import_trace.session_id();
            let start_revision = self.import_trace.start_revision();
            self.import_trace.record(
                session_id,
                start_revision,
                ICONS_SETTLED,
                GuiAcceptanceClock::read_tick(),
            );
        }
    }

    /// Pointer-free, O(1) observation on the UI thread. Selectors and version
    /// are fixed for the source-bound native observer, not product controls.
    fn icon_status_value(&self, selector: usize) -> Option<LRESULT> {
        let shared = self.icon_shared.as_deref();
        let revision_before = shared.map_or(0, IconShared::status_revision);
        if revision_before & 1 != 0 {
            return None;
        }
        let (queued, in_flight, completed) = shared.map_or((0, 0, 0), IconShared::status_counts);
        let session = shared.map_or(0, IconShared::session);
        let generation = shared.map_or(0, IconShared::generation);
        let bootstrap = if self.icon_image_list.is_some() {
            1
        } else if shared.is_none_or(IconShared::is_unavailable) {
            2
        } else {
            0
        };
        let settled = bootstrap != 0
            && self.icon_unresolved_rows == 0
            && self.icon_reconcile_remaining == 0
            && self.icon_delivery_ack_count == 0
            && queued + in_flight + completed == 0;
        let value = match selector {
            0 => 1,
            1 => (session as u32) as LRESULT,
            2 => ((session >> 32) as u32) as LRESULT,
            3 => (generation as u32) as LRESULT,
            4 => ((generation >> 32) as u32) as LRESULT,
            5 => bootstrap,
            6 => queued as LRESULT,
            7 => in_flight as LRESULT,
            8 => completed as LRESULT,
            9 => self.icon_unresolved_rows as LRESULT,
            10 => self.icon_scan_cursor as LRESULT,
            11 => isize::from(u8::from(settled)),
            12 => isize::from(u8::from(shared.is_some_and(IconShared::is_joined))),
            13 => self.icon_reconcile_remaining as LRESULT,
            14 => self.icon_delivery_ack_count as LRESULT,
            15 => (revision_before as u32) as LRESULT,
            16 => ((revision_before >> 32) as u32) as LRESULT,
            17 => isize::from(u8::from(
                self.icon_unresolved_rows == 0 || self.icon_demand_scan_remaining == 0,
            )),
            18 => self.icon_demand_scan_remaining as LRESULT,
            19 => (self.model_revision as u32) as LRESULT,
            20 => ((self.model_revision >> 32) as u32) as LRESULT,
            21 => isize::from(u8::from(shared.is_none_or(IconShared::is_unavailable))),
            22 => {
                // Idle-close preconditions: no foreground worker, settled
                // icons, drained preference acks, no prompt, no close request.
                let no_foreground_worker = self.admission_worker.is_none()
                    && self.import_worker.is_none()
                    && self.plan_worker.is_none()
                    && self.apply_worker.is_none();
                let no_prompt = !self.confirmation_pending
                    && self.active_prompt.is_none()
                    && self.appearance_dialog.is_none();
                isize::from(u8::from(no_foreground_worker))
                    | (isize::from(u8::from(settled)) << 1)
                    | (isize::from(u8::from(
                        self.preference_persistence
                            .required_acknowledgments_complete(),
                    )) << 2)
                    | (isize::from(u8::from(no_prompt)) << 3)
                    | (isize::from(u8::from(!self.close_pending)) << 4)
            }
            23..=33 | 35..=36 => self.acceptance_clock.selector_value(selector)?,
            40..=83 => self.import_trace.selector_value(selector)?,
            90..=107 => self
                .preference_persistence
                .language_diagnostic_selector(selector)?,
            // The final Apply result is not native-row-ready after a failed
            // incremental update and failed fallback rebuild.
            34 => isize::from(u8::from(self.preview_synchronization.is_synchronized())),
            _ => return None,
        };
        (shared.map_or(0, IconShared::status_revision) == revision_before).then_some(value)
    }

    fn resolved_appearance(&self) -> ResolvedUiAppearance {
        self.appearance
            .resolve(self.forced_colors, self.system_theme)
    }

    fn prompt_appearance(&self) -> PromptAppearance {
        PromptAppearance {
            preference: self.appearance,
            forced_colors: self.forced_colors,
            system_theme: self.system_theme,
        }
    }

    fn commit_known_model_change(&mut self, changed: bool) {
        self.model_revision = next_model_revision(self.model_revision, changed);
    }

    const fn apply_locked(&self) -> bool {
        self.mutation_locked
            || self.recovery_locked
            || self.active_journal.is_some()
            || self.staged_journal.is_some()
            || !self.blocked_journals.is_empty()
            || self.apply_worker.is_some()
            || self.plan_worker.is_some()
            || self.admission_worker.is_some()
            || self.import_worker.is_some()
    }

    fn preview_counts(&self, selected: usize) -> PreviewCounts {
        self.preview_count_cache.with_selected(selected)
    }

    fn presentation(&self, selected: usize) -> UiPresentation {
        let activity = self.worker_activity();
        let worker_active =
            activity.admission || activity.plan || activity.apply || activity.import;
        UiPresentation::derive(
            self.preview_counts(selected),
            PresentationLocks {
                // ApplyPresentation::Ready is intentionally non-authorizing:
                // dispatch still enters apply_changes and its apply_locked gate.
                apply_locked: self.apply_locked()
                    || self.preview_issue_cache.has_blocker()
                    || !self.preview_synchronization.is_synchronized(),
                empty_locked: self.read_only_locked() || self.mutation_locked,
                worker_active,
            },
        )
    }

    const fn read_only_locked(&self) -> bool {
        self.recovery_locked
    }

    const fn drop_locked(&self) -> bool {
        self.apply_locked() || self.read_only_locked()
    }

    fn can_discard_staged_intent(&self) -> bool {
        self.recovery_locked
            && !self.collision_observed
            && self.active_journal.is_none()
            && self.blocked_journals.is_empty()
            && self
                .staged_journal
                .as_ref()
                .is_some_and(FileJournal::is_complete_intent_candidate)
    }

    fn can_confirm_active_recovery(&self) -> bool {
        self.recovery_locked
            && !self.mutation_locked
            && !self.confirmation_pending
            && !self.close_pending
            && !self.collision_observed
            && self.active_journal.is_some()
            && self.staged_journal.is_none()
            && self.blocked_journals.is_empty()
            && self.apply_worker.is_none()
            && self.plan_worker.is_none()
            && self.admission_worker.is_none()
            && self.import_worker.is_none()
    }

    fn can_export_recovery_journal(&self) -> bool {
        self.active_journal.is_some()
            || self.staged_journal.is_some()
            || self
                .blocked_journals
                .iter()
                .any(|blocked| blocked.evidence().is_some())
    }

    fn render_status(&self) {
        // Status mutations often occur while a window callback owns the sole
        // AppState lease. A same-HWND/ID timer coalesces repeated requests and
        // generates WM_TIMER only when no higher-priority message is queued,
        // keeping SetWindowTextW outside the mutation callback's lease.
        // SAFETY: status_message is either a live UI-thread child or null. A
        // null/retired child has no parent and deliberately installs no timer.
        let owner = unsafe { GetParent(self.status_message) };
        if !owner.is_null() {
            // SAFETY: owner is the copied parent HWND. Reusing this HWND/ID
            // replaces the existing UI-thread timer without a payload; failure
            // leaves no sticky app state, so a later mutation can retry.
            unsafe { SetTimer(owner, STATUS_RENDER_TIMER_ID, USER_TIMER_MINIMUM, None) };
        }
    }

    fn worker_activity(&self) -> WorkerActivity {
        WorkerActivity {
            admission: self.admission_worker.is_some(),
            import: self.import_worker.is_some(),
            plan: self.plan_worker.is_some(),
            apply: self.apply_worker.is_some(),
            apply_finishing: self
                .apply_worker
                .as_ref()
                .is_some_and(ApplyWorker::is_finishing),
            cancellation_requested: self
                .admission_worker
                .as_ref()
                .is_some_and(AdmissionWorker::cancellation_requested)
                || self
                    .import_worker
                    .as_ref()
                    .is_some_and(ImportWorker::cancellation_requested)
                || self
                    .plan_worker
                    .as_ref()
                    .is_some_and(PlanWorker::cancellation_requested)
                || self
                    .apply_worker
                    .as_ref()
                    .is_some_and(ApplyWorker::cancellation_requested),
        }
    }

    fn set_status_item_count(&mut self) {
        let selected = selected_indices(self.list_window).len();
        self.ui_status
            .set_preview_counts(self.preview_counts(selected));
        self.render_status();
    }

    fn preview_details_available(&self, selected_count: usize) -> bool {
        selected_count == 1
            && !self.apply_locked()
            && !self.close_pending
            && !self.confirmation_pending
            && self.preview_synchronization.is_synchronized()
    }

    fn set_transient_status(&mut self, message: impl Into<String>) {
        self.ui_status.set_transient(message);
        self.render_status();
    }

    fn set_result_status(&mut self, message: impl Into<String>) {
        self.ui_status.set_result(message);
        self.render_status();
    }

    fn mark_preview_synchronized(&mut self) {
        self.preview_synchronization.mark_synchronized();
        self.ui_status.set_preview_sync_failed(false);
    }

    fn mark_preview_sync_failed(&mut self) {
        self.preview_synchronization.mark_failed();
        self.ui_status.set_preview_sync_failed(true);
    }

    fn persist_column_preferences(&mut self) {
        if !self.column_preferences_authorized {
            self.set_transient_status(
                crate::i18n::common::Text::ColumnWriteBlocked
                    .get()
                    .to_owned(),
            );
            return;
        }
        let result = self
            .preference_persistence
            .submit_columns(self.column_states);
        if let Err(error) = result {
            self.set_transient_status(crate::i18n::common::column_save_failed(&(error)));
        }
    }

    fn persist_appearance_preferences(&mut self) {
        if !self.appearance_preferences_authorized {
            self.set_transient_status(
                crate::i18n::common::Text::AppearanceWriteBlocked
                    .get()
                    .to_owned(),
            );
            return;
        }
        let result = self
            .preference_persistence
            .submit_appearance(self.appearance);
        if let Err(error) = result {
            self.set_transient_status(crate::i18n::common::appearance_save_failed(&(error)));
        }
    }

    fn start_language_writer(&mut self, window: HWND) {
        if !self.language_preferences_authorized {
            return;
        }
        let window_value = window as usize;
        match crate::preferences::LanguagePreferencesWriter::spawn(
            self.language_preferences_path.clone(),
            move || {
                // SAFETY: the scalar HWND carries no borrowed memory; normal close
                // joins this writer before destroying the owning application.
                unsafe { PostMessageW(window_value as HWND, WM_APP_PREFERENCES_WAKE, 0, 0) };
            },
        ) {
            Ok(writer) => self.preference_persistence.install_language_writer(writer),
            Err(error) => {
                self.set_transient_status(crate::i18n::common::language_writer_failed(&(error)));
                return;
            }
        }
        // SAFETY: this idempotent timer belongs to the live main window and
        // polls missed terminal notifications, including language-only writers.
        if unsafe { SetTimer(window, PREFERENCES_POLL_TIMER_ID, 250, None) } == 0 {
            self.set_transient_status(crate::i18n::common::language_monitor_failed(
                &(io::Error::last_os_error()),
            ));
        }
    }

    fn select_language_preference(&mut self, preference: crate::i18n::LanguagePreference) {
        if !self.language_preferences_authorized {
            self.set_transient_status(crate::i18n::common::Text::LanguageWriteBlocked.get());
            return;
        }
        match self.preference_persistence.submit_language(preference) {
            Ok(()) => {
                self.set_transient_status(crate::i18n::common::Text::LanguageSaving.get());
            }
            Err(error) => {
                self.set_transient_status(crate::i18n::common::language_queue_failed(&(error)))
            }
        }
    }

    fn set_progress_status(&mut self, message: impl Into<String>) {
        self.ui_status.set_progress(message);
        self.render_status();
    }

    fn set_recovery_status(&mut self, message: impl Into<String>) {
        self.ui_status.set_recovery(message);
        self.render_status();
    }

    fn clear_progress_status(&mut self) {
        self.ui_status.clear_progress();
        self.render_status();
    }

    fn clear_recovery_status(&mut self) {
        self.ui_status.clear_recovery();
        self.render_status();
    }
}

pub(crate) fn run() -> io::Result<()> {
    application::run()
}

struct DeferredMessage {
    owner: usize,
    text: String,
    caption: String,
}

thread_local! {
    static DEFERRED_MESSAGES: RefCell<VecDeque<DeferredMessage>> = const {
        RefCell::new(VecDeque::new())
    };
    static DRAINING_DEFERRED_MESSAGES: RefCell<HashSet<usize>> = RefCell::new(HashSet::new());
}

struct DeferredMessageDrainGuard {
    owner: usize,
}

impl DeferredMessageDrainGuard {
    fn begin(owner: HWND) -> Option<Self> {
        DRAINING_DEFERRED_MESSAGES.with(|owners| {
            let mut owners = owners.borrow_mut();
            if owners.insert(owner as usize) {
                Some(Self {
                    owner: owner as usize,
                })
            } else {
                None
            }
        })
    }
}

impl Drop for DeferredMessageDrainGuard {
    fn drop(&mut self) {
        DRAINING_DEFERRED_MESSAGES.with(|owners| {
            owners.borrow_mut().remove(&self.owner);
        });
    }
}

fn take_deferred_message(owner: HWND) -> Option<DeferredMessage> {
    DEFERRED_MESSAGES.with(|messages| {
        let mut messages = messages.borrow_mut();
        let index = messages
            .iter()
            .position(|message| message.owner == owner as usize)?;
        messages.remove(index)
    })
}

fn has_deferred_messages(owner: HWND) -> bool {
    DEFERRED_MESSAGES.with(|messages| {
        messages
            .borrow()
            .iter()
            .any(|message| message.owner == owner as usize)
    })
}

fn post_deferred_message_wake(owner: HWND) -> bool {
    // SAFETY: the message carries no pointer payload; the UI-thread queue owns
    // every presentation until the dedicated callback consumes it.
    unsafe { PostMessageW(owner, WM_APP_SHOW_DEFERRED_MESSAGE, 0, 0) != 0 }
}

fn set_deferred_message_timer(owner: HWND) -> bool {
    // SAFETY: this pointer-free fallback timer belongs to the live UI-thread
    // owner and remains armed only until delivery succeeds.
    unsafe { SetTimer(owner, DEFERRED_MESSAGE_TIMER_ID, 1, None) != 0 }
}

fn queue_deferred_message(owner: HWND, text: String, caption: String) {
    DEFERRED_MESSAGES.with(|messages| {
        messages.borrow_mut().push_back(DeferredMessage {
            owner: owner as usize,
            text,
            caption,
        });
    });
    let _scheduled = schedule_deferred_message_wake(
        owner,
        post_deferred_message_wake,
        set_deferred_message_timer,
    );
}

fn discard_deferred_messages(owner: HWND) {
    DEFERRED_MESSAGES.with(|messages| {
        messages
            .borrow_mut()
            .retain(|message| message.owner != owner as usize);
    });
}

fn show_message_now(owner: HWND, text: &str, caption: &str) {
    let text = wide(text);
    let caption = wide(caption);
    // SAFETY: owner is a live HWND and text/caption are owned NUL-terminated
    // UTF-16 buffers retained until the synchronous MessageBoxW call returns.
    unsafe { MessageBoxW(owner, text.as_ptr(), caption.as_ptr(), 0) };
}

pub(super) fn show_startup_error(message: &str) {
    let text = wide(message);
    let caption = wide(crate::i18n::common::Text::StartupCaption.get());
    // SAFETY: startup has no owner window or UI apartment. MessageBoxW accepts
    // a null owner and borrows both terminated buffers only for this call.
    unsafe {
        MessageBoxW(
            null_mut(),
            text.as_ptr(),
            caption.as_ptr(),
            windows_sys::Win32::UI::WindowsAndMessaging::MB_OK
                | windows_sys::Win32::UI::WindowsAndMessaging::MB_ICONERROR,
        )
    };
}

fn drain_deferred_messages_with(owner: HWND, mut show: impl FnMut(HWND, &str, &str)) -> bool {
    let Some(_guard) = DeferredMessageDrainGuard::begin(owner) else {
        return false;
    };
    while let Some(message) = take_deferred_message(owner) {
        show(owner, &message.text, &message.caption);
    }
    true
}

fn drain_deferred_messages_if_available(owner: HWND, show: impl FnMut(HWND, &str, &str)) -> bool {
    !app_callback_is_busy(owner)
        && has_deferred_messages(owner)
        && drain_deferred_messages_with(owner, show)
}

fn defer_message_if_callback_busy(
    owner: HWND,
    text: &str,
    caption: &str,
    post: impl FnOnce(HWND) -> bool,
) -> bool {
    if !app_callback_is_busy(owner) {
        return false;
    }
    DEFERRED_MESSAGES.with(|messages| {
        messages.borrow_mut().push_back(DeferredMessage {
            owner: owner as usize,
            text: text.to_owned(),
            caption: caption.to_owned(),
        });
    });
    // A failed wake must not discard safety-relevant text. A later callback
    // retries scheduling without entering a modal UI or borrowing AppState.
    let _posted = post(owner);
    true
}

fn schedule_deferred_message_wake(
    owner: HWND,
    post: impl FnOnce(HWND) -> bool,
    set_timer: impl FnOnce(HWND) -> bool,
) -> bool {
    post(owner) || set_timer(owner)
}

fn app_callback_is_busy(owner: HWND) -> bool {
    let slot = app_state_slot(owner);
    // SAFETY: the slot is the current UI-thread publication. This reads only
    // its status sidecar and never accesses a possibly leased AppState value.
    unsafe { CallbackState::is_busy(slot) }
}

pub(super) fn message(owner: HWND, text: &str, caption: &str) {
    let deferred = defer_message_if_callback_busy(owner, text, caption, |window| {
        schedule_deferred_message_wake(
            window,
            post_deferred_message_wake,
            set_deferred_message_timer,
        )
    });
    if !deferred {
        show_message_now(owner, text, caption);
    }
}

#[allow(
    clippy::manual_dangling_ptr,
    reason = "Win32 MAKEINTRESOURCEW encodes a numeric resource ID in a pointer value"
)]
const fn int_resource(id: u16) -> *const u16 {
    id as usize as *const u16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn acceptance_clock_latches_ordered_events_and_rejects_unstable_frames() {
        let high = 1_u64 << 32;
        let mut clock = GuiAcceptanceClock::with_frequency(high + 10);
        assert_eq!(clock.selector_value(23), Some(10));
        assert_eq!(clock.selector_value(24), Some(1));
        assert_eq!(clock.selector_value(25), Some(0));
        assert_eq!(clock.selector_value(27), Some(0));
        assert_eq!(clock.selector_value(29), Some(0));
        assert_eq!(clock.selector_value(31), Some(0));
        assert_eq!(clock.selector_value(33), Some(0));
        assert_eq!(clock.selector_value(35), Some(0));
        assert_eq!(clock.selector_value(36), Some(0));
        assert_eq!(clock.selector_value(34), None);

        clock.record_import_feedback_at(Some(high + 50));
        assert_eq!(clock.selector_value(35), Some(50));
        assert_eq!(clock.selector_value(36), Some(1));
        assert_eq!(clock.selector_value(31), Some(1));
        clock.record_import_feedback_at(Some(high + 75));
        assert_eq!(clock.selector_value(35), Some(75));
        assert_eq!(clock.selector_value(31), Some(2));

        clock.record_apply_at(Some(high + 100));
        assert_eq!(clock.selector_value(25), Some(100));
        assert_eq!(clock.selector_value(26), Some(1));
        assert_eq!(clock.selector_value(31), Some(3));
        clock.record_confirmation_at(Some(high + 200));
        assert_eq!(clock.selector_value(27), Some(200));
        assert_eq!(clock.selector_value(28), Some(1));
        assert_eq!(clock.selector_value(31), Some(4));
        clock.record_cancellation_at(4, Some(high + 300));
        assert_eq!(clock.selector_value(29), Some(300));
        assert_eq!(clock.selector_value(30), Some(1));
        assert_eq!(clock.selector_value(31), Some(5));
        assert_eq!(clock.selector_value(33), Some(4));

        clock.record_apply_at(Some(high + 400));
        assert_eq!(clock.selector_value(25), Some(400));
        assert_eq!(clock.selector_value(27), Some(0));
        assert_eq!(clock.selector_value(29), Some(0));
        assert_eq!(clock.selector_value(33), Some(0));
        assert_eq!(clock.selector_value(31), Some(6));
        clock.record_confirmation_at(Some(high + 399));
        assert_eq!(clock.selector_value(23), None);
        assert_eq!(clock.selector_value(31), None);
        assert_eq!(clock.selector_value(35), None);

        let mut missing = GuiAcceptanceClock::with_frequency(10);
        missing.record_import_feedback_at(None);
        assert_eq!(missing.selector_value(35), None);
        let mut nonmonotonic = GuiAcceptanceClock::with_frequency(10);
        nonmonotonic.record_import_feedback_at(Some(10));
        nonmonotonic.record_import_feedback_at(Some(10));
        assert_eq!(nonmonotonic.selector_value(36), None);

        let mut saturated = GuiAcceptanceClock::with_frequency(10);
        saturated.revision = u64::MAX;
        saturated.record_apply_at(Some(1));
        assert_eq!(saturated.selector_value(25), None);
        let mut unavailable = GuiAcceptanceClock::with_frequency(0);
        unavailable.record_apply_at(None);
        assert_eq!(unavailable.selector_value(23), None);
        let mut orphan = GuiAcceptanceClock::with_frequency(10);
        orphan.record_confirmation_at(Some(1));
        assert_eq!(orphan.selector_value(27), None);
        let mut premature_cancel = GuiAcceptanceClock::with_frequency(10);
        premature_cancel.record_apply_at(Some(1));
        premature_cancel.record_cancellation_at(4, Some(2));
        assert_eq!(premature_cancel.selector_value(29), None);
    }

    #[test]
    fn cancel_without_active_worker_does_not_latch_acceptance()
    -> Result<(), Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        let mut state = AppState::new(initialize_safe_runtime_at(directory.path())?);
        state.acceptance_clock = GuiAcceptanceClock::with_frequency(10);
        request_active_worker_cancel(&mut state);
        assert_eq!(state.icon_status_value(29), Some(0));
        assert_eq!(state.icon_status_value(31), Some(0));
        assert_eq!(state.icon_status_value(33), Some(0));
        state.acceptance_clock = GuiAcceptanceClock::with_frequency(0);
        assert_eq!(state.icon_status_value(23), None);
        assert_eq!(state.icon_status_value(0), Some(1));
        assert_eq!(state.icon_status_value(22), Some(0b11011));
        Ok(())
    }

    #[test]
    fn preview_synchronization_status_tracks_failure_and_recovery()
    -> Result<(), Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        let mut state = AppState::new(initialize_safe_runtime_at(directory.path())?);
        assert_eq!(state.icon_status_value(0), Some(1));
        assert_eq!(state.icon_status_value(22), Some(0b11011));
        assert_eq!(state.icon_status_value(34), Some(0));

        state.mark_preview_synchronized();
        assert_eq!(state.icon_status_value(34), Some(1));
        state.mark_preview_sync_failed();
        assert_eq!(state.icon_status_value(34), Some(0));
        state.mark_preview_synchronized();
        assert_eq!(state.icon_status_value(34), Some(1));
        assert_eq!(state.icon_status_value(35), Some(0));
        assert_eq!(state.icon_status_value(36), Some(0));
        assert_eq!(state.icon_status_value(37), None);
        Ok(())
    }

    #[test]
    fn idle_close_selector_preserves_existing_status_and_rejects_unknown_selectors()
    -> Result<(), Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        let mut state = AppState::new(initialize_safe_runtime_at(directory.path())?);
        assert_eq!(state.icon_status_value(0), Some(1));
        assert_eq!(state.icon_status_value(11), Some(1));
        assert_eq!(state.icon_status_value(21), Some(1));
        assert_eq!(state.icon_status_value(22), Some(0b11011));
        assert_eq!(state.icon_status_value(34), Some(0));
        assert_eq!(state.icon_status_value(35), Some(0));
        assert_eq!(state.icon_status_value(36), Some(0));
        assert_eq!(state.icon_status_value(37), None);

        state.preference_persistence = PreferencePersistence::new(
            Some(PreferencesWriter::spawn(
                state.column_preferences_path.clone(),
                || {},
            )?),
            Some(AppearancePreferencesWriter::spawn(
                state.appearance_preferences_path.clone(),
                || {},
            )?),
        );
        state.preference_persistence.install_language_writer(
            crate::preferences::LanguagePreferencesWriter::spawn(
                state.language_preferences_path.clone(),
                || {},
            )?,
        );
        assert_eq!(state.icon_status_value(22), Some(0b11111));
        state.icon_unresolved_rows = 1;
        assert_eq!(state.icon_status_value(22), Some(0b11101));
        state.icon_unresolved_rows = 0;
        state.confirmation_pending = true;
        assert_eq!(state.icon_status_value(22), Some(0b10111));
        state.confirmation_pending = false;
        state.active_prompt = Some(1);
        assert_eq!(state.icon_status_value(22), Some(0b10111));
        state.active_prompt = None;
        state.close_pending = true;
        assert_eq!(state.icon_status_value(22), Some(0b01111));
        state
            .preference_persistence
            .shutdown_and_join(state.column_states, state.appearance);
        Ok(())
    }

    #[test]
    fn idle_close_selector_tracks_owned_appearance_dialog() -> Result<(), Box<dyn std::error::Error>>
    {
        let directory = tempfile::tempdir()?;
        application::with_production_popup_window_for_test(directory.path(), false, |window| {
            let (prepared, before) = {
                let mut lease = try_app_state(window)
                    .ok_or_else(|| io::Error::other("main window state is unavailable"))?;
                let state = lease.state_mut();
                let before = state
                    .icon_status_value(22)
                    .ok_or_else(|| io::Error::other("idle-close status is unavailable"))?;
                let prepared = prepare_appearance_dialog(window, state)
                    .ok_or_else(|| io::Error::other("appearance dialog was not prepared"))?;
                (prepared, before)
            };
            run_prepared_appearance_action(window, prepared, NativeAppearanceDialogPlatform);

            let mut lease = try_app_state(window)
                .ok_or_else(|| io::Error::other("main window state disappeared"))?;
            let state = lease.state_mut();
            let dialog_owned = state.appearance_dialog.is_some();
            let prompt_active = state.active_prompt.is_some();
            let during = state
                .icon_status_value(22)
                .ok_or_else(|| io::Error::other("idle-close status is unavailable"))?;
            let session = cancel_appearance_dialog(window, state)
                .ok_or_else(|| io::Error::other("owned appearance dialog disappeared"))?;
            let after = state
                .icon_status_value(22)
                .ok_or_else(|| io::Error::other("idle-close status is unavailable"))?;
            drop(lease);
            destroy_cancelled_appearance_dialog(session);

            assert_ne!(before & 0b01000, 0);
            assert!(dialog_owned);
            assert!(!prompt_active);
            assert_eq!(during & 0b01000, 0);
            assert_ne!(after & 0b01000, 0);
            Ok(())
        })?;
        Ok(())
    }

    #[test]
    fn unread_preferences_survive_message_loop_failure_shutdown()
    -> Result<(), Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        let runtime = initialize_safe_runtime_at(directory.path())?;
        let columns_path = path_for_journal_root(runtime.root.path());
        let appearance_path = appearance_path_for_journal_root(runtime.root.path());
        let language_path = crate::preferences::language_path_for_journal_root(runtime.root.path());
        drop(runtime);
        std::fs::write(&columns_path, b"invalid columns")?;
        std::fs::write(&appearance_path, b"invalid appearance")?;
        std::fs::write(&language_path, b"invalid language")?;
        let mut state = AppState::new(initialize_safe_runtime_at(directory.path())?);
        start_preferences_writers(null_mut(), &mut state);
        state.start_language_writer(null_mut());
        state.select_language_preference(crate::i18n::LanguagePreference::English);
        state.persist_column_preferences();
        state.persist_appearance_preferences();
        state
            .preference_persistence
            .shutdown_and_join(state.column_states, state.appearance);
        assert!(state.preference_persistence.is_joined());
        assert_eq!(std::fs::read(columns_path)?, b"invalid columns");
        assert_eq!(std::fs::read(appearance_path)?, b"invalid appearance");
        assert_eq!(std::fs::read(language_path)?, b"invalid language");
        Ok(())
    }

    #[test]
    fn startup_reloads_both_final_settings_after_writer_retirement()
    -> Result<(), Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        let mut state = AppState::new(initialize_safe_runtime_at(directory.path())?);
        let revision = state.model_revision;
        let locked = state.mutation_locked;
        state.preference_persistence = PreferencePersistence::new(
            Some(PreferencesWriter::spawn(
                state.column_preferences_path.clone(),
                || {},
            )?),
            Some(AppearancePreferencesWriter::spawn(
                state.appearance_preferences_path.clone(),
                || {},
            )?),
        );
        for width in [180, 210, 260] {
            state.column_states[0].record_user_resize(width, BASE_DPI);
            state.appearance.theme = AppThemeMode::Dark;
            state.persist_column_preferences();
            state.persist_appearance_preferences();
        }
        // Close supplies the current snapshots even if earlier requests are pending.
        state.column_states[0].record_user_resize(320, BASE_DPI);
        state.column_states[3].set_visible(true);
        state.appearance.theme = AppThemeMode::Light;
        state.appearance.emphasis = PreviewEmphasis::Strong;
        let final_columns = state.column_states;
        let final_appearance = state.appearance;
        state
            .preference_persistence
            .shutdown_and_join(final_columns, final_appearance);
        assert!(state.preference_persistence.is_joined());
        assert_eq!(state.model_revision, revision);
        assert_eq!(state.mutation_locked, locked);
        drop(state);

        // This exercises the real startup paths and decoders, in the test process.
        let reopened = AppState::new(initialize_safe_runtime_at(directory.path())?);
        assert_eq!(reopened.column_states, final_columns);
        assert_eq!(reopened.appearance, final_appearance);
        assert_eq!(reopened.model_revision, revision);
        assert_eq!(reopened.mutation_locked, locked);
        assert!(reopened.model.is_empty());
        Ok(())
    }

    #[test]
    fn destination_parent_errors_keep_the_model_unchanged_and_give_a_retry_action() {
        let budget = destination_parent_mutation_error_message(
            DestinationParentMutationError::ParentBudgetExceeded {
                requested_units: 33_000,
                maximum_units: 32_767,
            },
        );
        assert!(budget.contains("목록은 변경되지 않았습니다"));
        assert!(budget.contains("더 짧은 경로"));

        let aggregate = destination_parent_mutation_error_message(
            DestinationParentMutationError::PlannedPathAggregateBudgetExceeded {
                requested_units: 2_097_153,
                maximum_units: 2_097_152,
            },
        );
        assert!(aggregate.contains("목록은 변경되지 않았습니다"));
        assert!(aggregate.contains("더 짧은 경로"));

        let allocation = destination_parent_mutation_error_message(
            DestinationParentMutationError::AllocationFailed,
        );
        assert!(allocation.contains("목록은 변경되지 않았습니다"));
        assert!(allocation.contains("다른 프로그램을 닫고"));
    }

    const EMPTY_SAFETY_COPY_PROBE_SUBCLASS_ID: usize = 0xD4B2;
    static EMPTY_SAFETY_COPY_CALLBACKS: AtomicUsize = AtomicUsize::new(0);
    static EMPTY_SAFETY_COPY_BRUSH: AtomicUsize = AtomicUsize::new(0);
    static EMPTY_SAFETY_COPY_TEXT: AtomicUsize = AtomicUsize::new(0);
    static EMPTY_SAFETY_COPY_BACKGROUND: AtomicUsize = AtomicUsize::new(0);
    static EMPTY_SAFETY_COPY_FAILURES: AtomicUsize = AtomicUsize::new(0);
    const STATUS_RENDER_PROBE_SUBCLASS_ID: usize = 0xD4B3;
    static STATUS_RENDER_CALLBACKS: [AtomicUsize; 2] = [AtomicUsize::new(0), AtomicUsize::new(0)];
    static STATUS_RENDER_BRUSH: [AtomicUsize; 2] = [AtomicUsize::new(0), AtomicUsize::new(0)];
    static STATUS_RENDER_TEXT: [AtomicUsize; 2] = [AtomicUsize::new(0), AtomicUsize::new(0)];
    static STATUS_RENDER_BACKGROUND: [AtomicUsize; 2] = [AtomicUsize::new(0), AtomicUsize::new(0)];
    static STATUS_RENDER_FAILURES: [AtomicUsize; 2] = [AtomicUsize::new(0), AtomicUsize::new(0)];

    extern "system" fn empty_safety_copy_probe(
        window: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        subclass_id: usize,
        ref_data: usize,
    ) -> LRESULT {
        // SAFETY: the callback forwards its original message through the
        // system subclass chain exactly once. The empty-safety branch uses the
        // live child/parent pair and releases the exact child DC synchronously.
        unsafe {
            if subclass_id == EMPTY_SAFETY_COPY_PROBE_SUBCLASS_ID
                && message == windows_sys::Win32::UI::WindowsAndMessaging::WM_SETTEXT
            {
                let dc = GetDC(window);
                if !dc.is_null() {
                    let slot = ref_data as *mut AppStateSlot;
                    let brush = CallbackState::try_lease(slot).and_then(|lease| {
                        let state = lease.state();
                        let custom_colors = static_control_colors(state, window);
                        let instruction = state.empty_instruction;
                        let safety = state.empty_safety;
                        let status_message = state.status_message;
                        let status_count = state.status_count;
                        let brush = application::route_static_control_colors(
                            custom_colors,
                            instruction,
                            safety,
                            status_message,
                            status_count,
                            window,
                            dc,
                        );
                        drop(lease);
                        brush
                    });
                    EMPTY_SAFETY_COPY_CALLBACKS.fetch_add(1, Ordering::SeqCst);
                    EMPTY_SAFETY_COPY_BRUSH.store(
                        brush.map_or_else(
                            || {
                                EMPTY_SAFETY_COPY_FAILURES.fetch_add(1, Ordering::SeqCst);
                                usize::MAX
                            },
                            |brush| brush as usize,
                        ),
                        Ordering::SeqCst,
                    );
                    EMPTY_SAFETY_COPY_TEXT.store(GetTextColor(dc) as usize, Ordering::SeqCst);
                    EMPTY_SAFETY_COPY_BACKGROUND.store(GetBkColor(dc) as usize, Ordering::SeqCst);
                    ReleaseDC(window, dc);
                }
            }
            DefSubclassProc(window, message, wparam, lparam)
        }
    }

    extern "system" fn status_render_probe(
        window: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        subclass_id: usize,
        ref_data: usize,
    ) -> LRESULT {
        // SAFETY: the callback forwards its original message through the
        // system subclass chain exactly once. The status branch uses the live
        // child/parent pair and releases the exact child DC synchronously.
        unsafe {
            if subclass_id == STATUS_RENDER_PROBE_SUBCLASS_ID
                && message == windows_sys::Win32::UI::WindowsAndMessaging::WM_SETTEXT
            {
                let index = match GetDlgCtrlID(window) {
                    id if id == STATUS_MESSAGE_ID as i32 => Some(0),
                    id if id == STATUS_COUNT_ID as i32 => Some(1),
                    _ => None,
                };
                if let Some(index) = index {
                    let dc = GetDC(window);
                    if !dc.is_null() {
                        let slot = ref_data as *mut AppStateSlot;
                        let brush = CallbackState::try_lease(slot).and_then(|lease| {
                            let state = lease.state();
                            let custom_colors = static_control_colors(state, window);
                            let instruction = state.empty_instruction;
                            let safety = state.empty_safety;
                            let status_message = state.status_message;
                            let status_count = state.status_count;
                            let brush = application::route_static_control_colors(
                                custom_colors,
                                instruction,
                                safety,
                                status_message,
                                status_count,
                                window,
                                dc,
                            );
                            drop(lease);
                            brush
                        });
                        STATUS_RENDER_CALLBACKS[index].fetch_add(1, Ordering::SeqCst);
                        STATUS_RENDER_BRUSH[index].store(
                            brush.map_or_else(
                                || {
                                    STATUS_RENDER_FAILURES[index].fetch_add(1, Ordering::SeqCst);
                                    usize::MAX
                                },
                                |brush| brush as usize,
                            ),
                            Ordering::SeqCst,
                        );
                        STATUS_RENDER_TEXT[index]
                            .store(GetTextColor(dc) as usize, Ordering::SeqCst);
                        STATUS_RENDER_BACKGROUND[index]
                            .store(GetBkColor(dc) as usize, Ordering::SeqCst);
                        ReleaseDC(window, dc);
                    }
                }
            }
            DefSubclassProc(window, message, wparam, lparam)
        }
    }

    #[test]
    fn proposal_mutation_errors_keep_failure_copy_actionable_and_path_free() {
        assert_eq!(
            proposal_mutation_error_message(ProposalMutationError::NameBudgetExceeded {
                row: 7,
                requested_units: 256,
                maximum_units: 255,
            }),
            "변경 결과가 안전 한도를 초과했습니다. 목록은 변경되지 않았습니다. 입력 내용을 줄여 다시 시도하세요."
        );
        assert_eq!(
            proposal_mutation_error_message(ProposalMutationError::ParentBudgetExceeded {
                row: 7,
                requested_units: 32_768,
                maximum_units: 32_767,
            }),
            crate::i18n::common::Text::FolderLimit.get()
        );
        assert_eq!(
            proposal_mutation_error_message(ProposalMutationError::AllocationFailed),
            "변경 결과를 준비할 메모리가 부족합니다. 목록은 변경되지 않았습니다. 다른 프로그램을 닫고 다시 시도하세요."
        );
        assert_eq!(
            proposal_mutation_error_message(
                ProposalMutationError::PlannedPathAggregateBudgetExceeded {
                    requested_units: 2_097_153,
                    maximum_units: 2_097_152,
                }
            ),
            "변경 결과가 안전 한도를 초과했습니다. 목록은 변경되지 않았습니다. 입력 내용을 줄여 다시 시도하세요."
        );
    }

    #[test]
    fn apartment_window_rejects_other_threads() -> Result<(), Box<dyn std::error::Error>> {
        let window = ApartmentWindow::new(null_mut());
        assert!(window.get()?.is_null());
        let code = thread::spawn(move || window.get().err().map(|error| error.code()))
            .join()
            .map_err(|_| io::Error::other("window apartment check thread panicked"))?;
        assert_eq!(code, Some(::windows::Win32::Foundation::RPC_E_WRONG_THREAD));
        Ok(())
    }

    struct CallbackDropProbe(Rc<Cell<usize>>);

    impl Drop for CallbackDropProbe {
        fn drop(&mut self) {
            self.0.set(self.0.get() + 1);
        }
    }

    #[test]
    fn callback_state_rejects_nested_entry_and_defers_one_reclamation()
    -> Result<(), Box<dyn std::error::Error>> {
        let state_drops = Rc::new(Cell::new(0));
        let retirement_drops = Rc::new(Cell::new(0));
        let slot: *mut CallbackState<CallbackDropProbe, CallbackDropProbe> =
            CallbackState::into_raw(CallbackDropProbe(Rc::clone(&state_drops)));
        // SAFETY: the test owns the live, UI-thread-confined slot.
        let outer = unsafe { CallbackState::try_lease(slot) }
            .ok_or_else(|| io::Error::other("outer callback lease was rejected"))?;
        // SAFETY: installation touches only the sidecar disjoint from the
        // actively leased state value.
        unsafe {
            CallbackState::install_retirement(slot, CallbackDropProbe(Rc::clone(&retirement_drops)))
        }
        .map_err(|_retirement| io::Error::other("retirement sidecar was occupied"))?;

        // SAFETY: the slot remains live under `outer`; same-state nested entry
        // must inspect only the lease cell and reject value access.
        assert!(unsafe { CallbackState::try_lease(slot) }.is_none());
        // SAFETY: this models WM_NCDESTROY after publication has been cleared.
        let disposition = unsafe { CallbackState::request_reclaim(slot) };
        assert_eq!(disposition, ReclaimDisposition::Deferred);
        // SAFETY: reclaim-pending keeps the allocation live under `outer`; the
        // sidecar remains independently takeable without a state reference.
        let retirement = unsafe { CallbackState::take_retirement(slot) }
            .ok_or_else(|| io::Error::other("retirement sidecar was missing"))?;
        drop(retirement);
        // SAFETY: the first take cleared the live sidecar atomically on this UI thread.
        assert!(unsafe { CallbackState::take_retirement(slot) }.is_none());
        assert_eq!(retirement_drops.get(), 1);
        assert_eq!(state_drops.get(), 0);
        // A repeated defensive retirement while the slot is still lease-owned
        // cannot create a second reclamation path.
        // SAFETY: deferred reclamation keeps the slot live until `outer` drops.
        let disposition = unsafe { CallbackState::request_reclaim(slot) };
        assert_eq!(disposition, ReclaimDisposition::Deferred);
        assert_eq!(state_drops.get(), 0);

        drop(outer);
        assert_eq!(state_drops.get(), 1);
        assert_eq!(retirement_drops.get(), 1);
        Ok(())
    }

    #[test]
    fn callback_state_run_hold_reclaims_after_both_possible_lease_release_orders()
    -> Result<(), Box<dyn std::error::Error>> {
        // SAFETY: every slot below is test-owned on this UI thread. A slot is
        // unpublished before request_reclaim; the hold and sole lease retain
        // it until the corresponding release, and no raw pointer is used after
        // its final release.
        unsafe {
            for lease_first in [true, false] {
                let drops = Rc::new(Cell::new(0));
                let slot = CallbackState::<CallbackDropProbe>::into_raw(CallbackDropProbe(
                    Rc::clone(&drops),
                ));
                assert!(CallbackState::hold_reclaim(slot));
                let outer = CallbackState::try_lease(slot)
                    .ok_or_else(|| io::Error::other("held callback lease was rejected"))?;
                assert_eq!(
                    CallbackState::request_reclaim(slot),
                    ReclaimDisposition::Deferred
                );
                assert_eq!(
                    CallbackState::request_reclaim(slot),
                    ReclaimDisposition::Deferred
                );
                assert!(CallbackState::try_lease(slot).is_none());
                if lease_first {
                    drop(outer);
                    assert_eq!(drops.get(), 0);
                    assert!(CallbackState::try_lease(slot).is_none());
                    assert_eq!(
                        CallbackState::release_reclaim_hold(slot),
                        ReclaimDisposition::Reclaimed
                    );
                } else {
                    assert_eq!(
                        CallbackState::release_reclaim_hold(slot),
                        ReclaimDisposition::Deferred
                    );
                    assert_eq!(drops.get(), 0);
                    assert!(CallbackState::try_lease(slot).is_none());
                    drop(outer);
                }
                assert_eq!(drops.get(), 1);
            }

            let drops = Rc::new(Cell::new(0));
            let slot =
                CallbackState::<CallbackDropProbe>::into_raw(CallbackDropProbe(Rc::clone(&drops)));
            assert!(CallbackState::hold_reclaim(slot));
            assert_eq!(
                CallbackState::request_reclaim(slot),
                ReclaimDisposition::Deferred
            );
            assert_eq!(
                CallbackState::request_reclaim(slot),
                ReclaimDisposition::Deferred
            );
            assert!(CallbackState::try_lease(slot).is_none());
            assert_eq!(drops.get(), 0);
            assert_eq!(
                CallbackState::release_reclaim_hold(slot),
                ReclaimDisposition::Reclaimed
            );
            assert_eq!(drops.get(), 1);
        }
        Ok(())
    }

    #[test]
    fn callback_state_unused_run_hold_can_end_while_published()
    -> Result<(), Box<dyn std::error::Error>> {
        let drops = Rc::new(Cell::new(0));
        let slot =
            CallbackState::<CallbackDropProbe>::into_raw(CallbackDropProbe(Rc::clone(&drops)));
        // SAFETY: this test owns the live UI-thread slot. Releasing the unused
        // hold leaves it published; the sole lease ends before unpublication,
        // and no pointer access follows final reclamation.
        unsafe {
            assert!(CallbackState::hold_reclaim(slot));
            assert_eq!(
                CallbackState::release_reclaim_hold(slot),
                ReclaimDisposition::Deferred
            );
            assert_eq!(drops.get(), 0);
            let lease = CallbackState::try_lease(slot)
                .ok_or_else(|| io::Error::other("published slot was not leaseable"))?;
            drop(lease);
            assert_eq!(
                CallbackState::request_reclaim(slot),
                ReclaimDisposition::Reclaimed
            );
        }
        assert_eq!(drops.get(), 1);
        Ok(())
    }

    #[test]
    fn callback_state_menu_edge_color_is_disjoint_from_a_value_lease()
    -> Result<(), Box<dyn std::error::Error>> {
        let slot = CallbackState::<u32>::into_raw(41);
        // SAFETY: the test solely owns this live UI-thread slot. Sidecar calls
        // touch only their scalar Cell while the sole value lease stays live;
        // publication ends before the final unique reclamation.
        let (before, initial, updated, cleared, nested_rejected, after, disposition) = unsafe {
            let lease = match CallbackState::try_lease(slot) {
                Some(lease) => lease,
                None => {
                    let disposition = CallbackState::request_reclaim(slot);
                    assert_eq!(disposition, ReclaimDisposition::Reclaimed);
                    return Err(io::Error::other("menu-edge sidecar lease was rejected").into());
                }
            };
            let before = *lease.state();
            let initial = CallbackState::menu_edge_color(slot);
            CallbackState::set_menu_edge_color(slot, Some(GRAPHITE_DARK.surface_window));
            let updated = CallbackState::menu_edge_color(slot);
            CallbackState::set_menu_edge_color(slot, None);
            let cleared = CallbackState::menu_edge_color(slot);
            let nested_rejected = CallbackState::try_lease(slot).is_none();
            let after = *lease.state();
            drop(lease);
            let disposition = CallbackState::request_reclaim(slot);
            (
                before,
                initial,
                updated,
                cleared,
                nested_rejected,
                after,
                disposition,
            )
        };

        assert_eq!(before, 41);
        assert_eq!(initial, None);
        assert_eq!(updated, Some(GRAPHITE_DARK.surface_window));
        assert_eq!(cleared, None);
        assert!(nested_rejected);
        assert_eq!(after, 41);
        assert_eq!(disposition, ReclaimDisposition::Reclaimed);
        Ok(())
    }

    #[test]
    fn close_decision_is_applied_only_after_callback_lease_ends()
    -> Result<(), Box<dyn std::error::Error>> {
        let slot: *mut CallbackState<bool> = CallbackState::into_raw(true);
        // SAFETY: the test owns the live, UI-thread-confined slot.
        let lease = unsafe { CallbackState::try_lease(slot) }
            .ok_or_else(|| io::Error::other("close-decision lease was rejected"))?;
        let close = *lease.state();
        let action_probe = run_after_callback_state_release(lease, || {
            // Applying the copied decision can reacquire the slot, proving that
            // no state lease/reference survives into the external action.
            // SAFETY: the helper ended the original lease and the slot is live.
            unsafe { CallbackState::try_lease(slot) }
                .ok_or_else(|| io::Error::other("close action ran before lease release"))
        })?;
        assert!(close);
        drop(action_probe);
        // SAFETY: no lease remains and the test is retiring its unique slot.
        let disposition = unsafe { CallbackState::request_reclaim(slot) };
        assert_eq!(disposition, ReclaimDisposition::Reclaimed);
        Ok(())
    }

    #[test]
    fn empty_safety_copy_releases_state_before_nested_static_color_callback()
    -> Result<(), Box<dyn std::error::Error>> {
        EMPTY_SAFETY_COPY_CALLBACKS.store(0, Ordering::SeqCst);
        EMPTY_SAFETY_COPY_BRUSH.store(0, Ordering::SeqCst);
        EMPTY_SAFETY_COPY_TEXT.store(0, Ordering::SeqCst);
        EMPTY_SAFETY_COPY_BACKGROUND.store(0, Ordering::SeqCst);
        EMPTY_SAFETY_COPY_FAILURES.store(0, Ordering::SeqCst);

        let directory = tempfile::tempdir()?;
        let mut state = AppState::new(initialize_safe_runtime_at(directory.path())?);
        state.appearance_resources = Some(AppearanceResources::create(GRAPHITE_DARK)?);
        let class = wide("STATIC");
        // SAFETY: every HWND and state slot below is owned by this UI-thread
        // test. Publication is cleared and the subclass removed before the
        // owner destroys its child; the unpublished slot is then reclaimed.
        let (message_result, expected, text, disposition) = unsafe {
            let owner = CreateWindowExW(
                0,
                class.as_ptr(),
                null(),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                320,
                240,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                null_mut(),
            );
            if owner.is_null() {
                return Err(io::Error::last_os_error().into());
            }
            let safety = CreateWindowExW(
                0,
                class.as_ptr(),
                null(),
                WS_CHILD | WS_VISIBLE,
                0,
                0,
                240,
                32,
                owner,
                null_mut(),
                GetModuleHandleW(null()),
                null_mut(),
            );
            if safety.is_null() {
                DestroyWindow(owner);
                return Err(io::Error::last_os_error().into());
            }
            state.empty_safety = safety;
            let expected = static_control_colors(&state, safety)
                .ok_or_else(|| io::Error::other("empty safety semantic colors are missing"))?;
            let state_slot: *mut AppStateSlot = CallbackState::into_raw(state);
            SetWindowLongPtrW(owner, GWLP_USERDATA, state_slot as isize);
            if SetWindowSubclass(
                safety,
                Some(empty_safety_copy_probe),
                EMPTY_SAFETY_COPY_PROBE_SUBCLASS_ID,
                state_slot as usize,
            ) == 0
            {
                let error = io::Error::last_os_error();
                SetWindowLongPtrW(owner, GWLP_USERDATA, 0);
                DestroyWindow(owner);
                let disposition = CallbackState::request_reclaim(state_slot);
                assert_eq!(disposition, ReclaimDisposition::Reclaimed);
                return Err(error.into());
            }

            let state_lease = match CallbackState::try_lease(state_slot) {
                Some(lease) => lease,
                None => {
                    RemoveWindowSubclass(
                        safety,
                        Some(empty_safety_copy_probe),
                        EMPTY_SAFETY_COPY_PROBE_SUBCLASS_ID,
                    );
                    SetWindowLongPtrW(owner, GWLP_USERDATA, 0);
                    DestroyWindow(owner);
                    let disposition = CallbackState::request_reclaim(state_slot);
                    assert_eq!(disposition, ReclaimDisposition::Reclaimed);
                    return Err(io::Error::other("empty safety state lease is unavailable").into());
                }
            };
            let message_result = application::handle_empty_safety_copy(state_lease, 0);
            let text = window_text(safety);

            RemoveWindowSubclass(
                safety,
                Some(empty_safety_copy_probe),
                EMPTY_SAFETY_COPY_PROBE_SUBCLASS_ID,
            );
            SetWindowLongPtrW(owner, GWLP_USERDATA, 0);
            DestroyWindow(owner);
            let disposition = CallbackState::request_reclaim(state_slot);
            (message_result, expected, text, disposition)
        };
        let text = text?;

        assert_eq!(message_result, 0);
        assert_eq!(EMPTY_SAFETY_COPY_CALLBACKS.load(Ordering::SeqCst), 1);
        assert_eq!(EMPTY_SAFETY_COPY_FAILURES.load(Ordering::SeqCst), 0);
        assert_eq!(
            EMPTY_SAFETY_COPY_BRUSH.load(Ordering::SeqCst),
            expected.brush as usize
        );
        assert_eq!(
            EMPTY_SAFETY_COPY_TEXT.load(Ordering::SeqCst),
            expected.text as usize
        );
        assert_eq!(
            EMPTY_SAFETY_COPY_BACKGROUND.load(Ordering::SeqCst),
            expected.background as usize
        );
        assert_eq!(text, empty_state_safety_copy(RailMode::MenuOnly));
        assert_eq!(disposition, ReclaimDisposition::Reclaimed);
        Ok(())
    }

    #[test]
    fn status_render_timer_coalesces_and_survives_busy_callback()
    -> Result<(), Box<dyn std::error::Error>> {
        for index in 0..2 {
            STATUS_RENDER_CALLBACKS[index].store(0, Ordering::SeqCst);
            STATUS_RENDER_BRUSH[index].store(0, Ordering::SeqCst);
            STATUS_RENDER_TEXT[index].store(0, Ordering::SeqCst);
            STATUS_RENDER_BACKGROUND[index].store(0, Ordering::SeqCst);
            STATUS_RENDER_FAILURES[index].store(0, Ordering::SeqCst);
        }

        let directory = tempfile::tempdir()?;
        let mut state = AppState::new(initialize_safe_runtime_at(directory.path())?);
        state.appearance_resources = Some(AppearanceResources::create(GRAPHITE_DARK)?);
        state.ui_status = UiStatus::with_transient("이전 상태 표시");
        // A missing child parent installs no timer and leaves no sticky state;
        // the same state can install one after controls become available.
        state.render_status();
        state.render_status();
        let class = wide("STATIC");
        // SAFETY: every HWND and state slot below is owned by this UI-thread
        // test. Publication is cleared and both subclasses are removed before
        // the owner destroys its children; the unpublished slot is reclaimed.
        let (
            synchronous_callbacks,
            first_timer_installed,
            duplicate_timer_absent,
            nested_lease_rejected,
            busy_timer_message_suppressed,
            callbacks_while_busy,
            busy_timer_survived,
            handler_result,
            handler_timer_removed,
            expected,
            expected_text,
            actual_message_text,
            actual_count_text,
            disposition,
        ) = unsafe {
            let owner = CreateWindowExW(
                0,
                class.as_ptr(),
                null(),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                640,
                160,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                null_mut(),
            );
            if owner.is_null() {
                return Err(io::Error::last_os_error().into());
            }
            let (status_message, status_count, _cancel) = match create_status_controls(owner) {
                Ok(controls) => controls,
                Err(error) => {
                    DestroyWindow(owner);
                    return Err(error.into());
                }
            };
            state.status_message = status_message;
            state.status_count = status_count;
            let expected_message = match static_control_colors(&state, status_message) {
                Some(colors) => colors,
                None => {
                    DestroyWindow(owner);
                    return Err(
                        io::Error::other("message status semantic colors are missing").into(),
                    );
                }
            };
            let expected_count = match static_control_colors(&state, status_count) {
                Some(colors) => colors,
                None => {
                    DestroyWindow(owner);
                    return Err(io::Error::other("count status semantic colors are missing").into());
                }
            };
            let expected = [expected_message, expected_count];
            let expected_text = ["최신 상태 표시".to_owned(), state.ui_status.count_text()];
            let state_slot: *mut AppStateSlot = CallbackState::into_raw(state);
            SetWindowLongPtrW(owner, GWLP_USERDATA, state_slot as isize);
            for status in [status_message, status_count] {
                if SetWindowSubclass(
                    status,
                    Some(status_render_probe),
                    STATUS_RENDER_PROBE_SUBCLASS_ID,
                    state_slot as usize,
                ) == 0
                {
                    let error = io::Error::last_os_error();
                    SetWindowLongPtrW(owner, GWLP_USERDATA, 0);
                    DestroyWindow(owner);
                    let disposition = CallbackState::request_reclaim(state_slot);
                    assert_eq!(disposition, ReclaimDisposition::Reclaimed);
                    return Err(error.into());
                }
            }

            let mut state_lease = match CallbackState::try_lease(state_slot) {
                Some(lease) => lease,
                None => {
                    SetWindowLongPtrW(owner, GWLP_USERDATA, 0);
                    DestroyWindow(owner);
                    let disposition = CallbackState::request_reclaim(state_slot);
                    assert_eq!(disposition, ReclaimDisposition::Reclaimed);
                    return Err(io::Error::other("status render state lease is unavailable").into());
                }
            };
            state_lease.state().render_status();
            state_lease
                .state_mut()
                .ui_status
                .set_transient("최신 상태 표시");
            state_lease.state().render_status();
            state_lease.state().render_status();
            let synchronous_callbacks = [
                STATUS_RENDER_CALLBACKS[0].load(Ordering::SeqCst),
                STATUS_RENDER_CALLBACKS[1].load(Ordering::SeqCst),
            ];
            drop(state_lease);

            // Reusing one HWND/ID replaces the timer. One kill succeeds and a
            // second cannot find a duplicate timer instance.
            let first_timer_installed = KillTimer(owner, STATUS_RENDER_TIMER_ID) != 0;
            let duplicate_timer_absent = KillTimer(owner, STATUS_RENDER_TIMER_ID) == 0;

            let busy_lease = match CallbackState::try_lease(state_slot) {
                Some(lease) => lease,
                None => {
                    SetWindowLongPtrW(owner, GWLP_USERDATA, 0);
                    DestroyWindow(owner);
                    let disposition = CallbackState::request_reclaim(state_slot);
                    assert_eq!(disposition, ReclaimDisposition::Reclaimed);
                    return Err(io::Error::other("busy status lease is unavailable").into());
                }
            };
            busy_lease.state().render_status();
            let nested_lease_rejected = CallbackState::try_lease(state_slot).is_none();
            let busy_timer_message_suppressed =
                application::suppresses_busy_callback_message(WM_TIMER);
            let callbacks_while_busy = [
                STATUS_RENDER_CALLBACKS[0].load(Ordering::SeqCst),
                STATUS_RENDER_CALLBACKS[1].load(Ordering::SeqCst),
            ];
            drop(busy_lease);
            let busy_timer_survived = KillTimer(owner, STATUS_RENDER_TIMER_ID) != 0;

            let retry_lease = match CallbackState::try_lease(state_slot) {
                Some(lease) => {
                    lease.state().render_status();
                    lease
                }
                None => {
                    SetWindowLongPtrW(owner, GWLP_USERDATA, 0);
                    DestroyWindow(owner);
                    let disposition = CallbackState::request_reclaim(state_slot);
                    assert_eq!(disposition, ReclaimDisposition::Reclaimed);
                    return Err(io::Error::other("retry status lease is unavailable").into());
                }
            };
            let handler_result = application::handle_status_render_timer(owner, retry_lease);
            let handler_timer_removed = KillTimer(owner, STATUS_RENDER_TIMER_ID) == 0;
            let actual_message_text = window_text(status_message);
            let actual_count_text = window_text(status_count);

            for status in [status_message, status_count] {
                RemoveWindowSubclass(
                    status,
                    Some(status_render_probe),
                    STATUS_RENDER_PROBE_SUBCLASS_ID,
                );
            }
            SetWindowLongPtrW(owner, GWLP_USERDATA, 0);
            DestroyWindow(owner);
            let disposition = CallbackState::request_reclaim(state_slot);
            (
                synchronous_callbacks,
                first_timer_installed,
                duplicate_timer_absent,
                nested_lease_rejected,
                busy_timer_message_suppressed,
                callbacks_while_busy,
                busy_timer_survived,
                handler_result,
                handler_timer_removed,
                expected,
                expected_text,
                actual_message_text,
                actual_count_text,
                disposition,
            )
        };

        let actual_text = [actual_message_text?, actual_count_text?];
        assert_eq!(
            synchronous_callbacks,
            [0, 0],
            "render_status must not synchronously enter a status control"
        );
        assert!(first_timer_installed);
        assert!(
            duplicate_timer_absent,
            "repeated renders must share one timer"
        );
        assert!(nested_lease_rejected);
        assert!(busy_timer_message_suppressed);
        assert_eq!(callbacks_while_busy, [0, 0]);
        assert!(
            busy_timer_survived,
            "busy WM_TIMER handling must leave the retry timer installed"
        );
        assert_eq!(handler_result, 0);
        assert!(
            handler_timer_removed,
            "successful status rendering must stop the timer"
        );
        for index in 0..2 {
            assert_eq!(STATUS_RENDER_CALLBACKS[index].load(Ordering::SeqCst), 1);
            assert_eq!(STATUS_RENDER_FAILURES[index].load(Ordering::SeqCst), 0);
            assert_eq!(
                STATUS_RENDER_BRUSH[index].load(Ordering::SeqCst),
                expected[index].brush as usize
            );
            assert_eq!(
                STATUS_RENDER_TEXT[index].load(Ordering::SeqCst),
                expected[index].text as usize
            );
            assert_eq!(
                STATUS_RENDER_BACKGROUND[index].load(Ordering::SeqCst),
                expected[index].background as usize
            );
        }
        assert_eq!(actual_text, expected_text);
        assert_eq!(disposition, ReclaimDisposition::Reclaimed);
        Ok(())
    }

    #[test]
    fn import_status_trace_distinguishes_native_commit_from_coalesced_request()
    -> Result<(), Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        let mut state = AppState::new(initialize_safe_runtime_at(directory.path())?);
        let class = wide("STATIC");
        // SAFETY: the test owns the native parent and every child until cleanup.
        let owner = unsafe {
            CreateWindowExW(
                0,
                class.as_ptr(),
                null(),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                640,
                160,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                null_mut(),
            )
        };
        if owner.is_null() {
            return Err(io::Error::last_os_error().into());
        }
        let (status_message, status_count, _) = create_status_controls(owner)?;
        state.status_message = status_message;
        state.status_count = status_count;
        let start_revision = state.model_revision;
        state
            .import_trace
            .begin(7, start_revision, GuiAcceptanceClock::read_tick());
        assert!(state.import_trace.record(
            7,
            start_revision,
            import_trace::READING_STATUS_QUEUED,
            GuiAcceptanceClock::read_tick(),
        ));
        state
            .ui_status
            .set_progress(crate::i18n::runtime::Text::ImportReading.get());
        let slot = CallbackState::into_raw(state);
        // SAFETY: this live test HWND publishes only this test's callback slot.
        unsafe {
            SetWindowLongPtrW(owner, GWLP_USERDATA, slot as isize);
            ShowWindow(owner, SW_SHOW);
            ShowWindow(status_message, SW_SHOW);
            assert_ne!(
                SetWindowPos(status_message, null_mut(), 10, 20, 200, 25, SWP_NOACTIVATE),
                0,
            );
        }
        let result = (|| -> io::Result<()> {
            // SAFETY: this test owns the still-live published slot and holds
            // no other lease across the call.
            let lease = unsafe { CallbackState::try_lease(slot) }
                .ok_or_else(|| io::Error::other("import status lease unavailable"))?;
            assert_eq!(application::handle_status_render_timer(owner, lease), 0);
            // SAFETY: the render callback released its sole slot lease.
            let mut lease = unsafe { CallbackState::try_lease(slot) }
                .ok_or_else(|| io::Error::other("import trace read lease unavailable"))?;
            let trace = &lease.state().import_trace;
            assert_ne!(trace.event(import_trace::READING_STATUS_ATTEMPT_STARTED), 0);
            assert_ne!(trace.event(import_trace::READING_STATUS_COMMITTED), 0);
            assert_ne!(trace.event(import_trace::READING_STATUS_VISIBLE), 0);
            assert_eq!(trace.flags() & import_trace::STATUS_COALESCED, 0);
            let state = lease.state_mut();
            state
                .import_trace
                .begin(8, start_revision, GuiAcceptanceClock::read_tick());
            let accepted_tick = state
                .import_trace
                .event(import_trace::ACCEPTED_IMPORT_START);
            let queued_tick = GuiAcceptanceClock::read_tick();
            assert!(
                state.import_trace.record(
                    8,
                    start_revision,
                    import_trace::READING_STATUS_QUEUED,
                    queued_tick,
                ),
                "queued status rejected: accepted_tick={accepted_tick}, queued_tick={queued_tick:?}"
            );
            state.ui_status.clear_progress();
            state.ui_status.set_transient("subsequent status");
            drop(lease);
            // SAFETY: the prior test lease was dropped before reacquisition.
            let lease = unsafe { CallbackState::try_lease(slot) }
                .ok_or_else(|| io::Error::other("coalesced status lease unavailable"))?;
            assert_eq!(application::handle_status_render_timer(owner, lease), 0);
            // SAFETY: the render callback released its sole slot lease.
            let lease = unsafe { CallbackState::try_lease(slot) }
                .ok_or_else(|| io::Error::other("coalesced trace read lease unavailable"))?;
            let trace = &lease.state().import_trace;
            assert_eq!(trace.event(import_trace::READING_STATUS_ATTEMPT_STARTED), 0);
            assert_eq!(trace.event(import_trace::READING_STATUS_COMMITTED), 0);
            assert_ne!(
                trace.flags() & import_trace::STATUS_COALESCED,
                0,
                "coalescing missing: flags={:#x}, schema={:?}, queued={}, status_text={:?}",
                trace.flags(),
                trace.selector_value(40),
                trace.event(import_trace::READING_STATUS_QUEUED),
                lease.state().ui_status.message_text(),
            );
            Ok(())
        })();
        // SAFETY: the test's callback is no longer active; retire its exact
        // slot before destroying the parent-owned controls.
        unsafe { SetWindowLongPtrW(owner, GWLP_USERDATA, 0) };
        // SAFETY: publication was cleared, and the only test lease ended.
        let disposition = unsafe { CallbackState::request_reclaim(slot) };
        // SAFETY: the remaining HWNDs belong exclusively to this test.
        unsafe { DestroyWindow(owner) };
        assert_eq!(disposition, ReclaimDisposition::Reclaimed);
        result.map_err(Into::into)
    }

    #[test]
    fn import_trace_requires_the_attached_enabled_native_menu_command()
    -> Result<(), Box<dyn std::error::Error>> {
        let class = wide("STATIC");
        let label = wide("Import Paths");
        // SAFETY: every menu and HWND below is created, attached, detached and
        // destroyed by this test on its sole UI thread.
        unsafe {
            let owner = CreateWindowExW(
                0,
                class.as_ptr(),
                null(),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                640,
                160,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                null_mut(),
            );
            if owner.is_null() {
                return Err(io::Error::last_os_error().into());
            }
            let menu = windows_sys::Win32::UI::WindowsAndMessaging::CreateMenu();
            let file_popup = windows_sys::Win32::UI::WindowsAndMessaging::CreatePopupMenu();
            let foreign = windows_sys::Win32::UI::WindowsAndMessaging::CreateMenu();
            if menu.is_null() || file_popup.is_null() || foreign.is_null() {
                return Err(io::Error::last_os_error().into());
            }
            assert_ne!(SetMenu(owner, menu), 0);
            assert!(!worker::import_command_native_ready(owner, menu));
            assert!(!worker::import_command_native_ready(owner, foreign));
            assert_ne!(
                windows_sys::Win32::UI::WindowsAndMessaging::AppendMenuW(
                    menu,
                    windows_sys::Win32::UI::WindowsAndMessaging::MF_POPUP,
                    file_popup as usize,
                    label.as_ptr(),
                ),
                0,
            );
            assert_ne!(
                windows_sys::Win32::UI::WindowsAndMessaging::AppendMenuW(
                    file_popup,
                    windows_sys::Win32::UI::WindowsAndMessaging::MF_STRING,
                    usize::from(IMPORT_PATHS),
                    label.as_ptr(),
                ),
                0,
            );
            assert!(worker::import_command_native_ready(owner, menu));
            assert_ne!(
                EnableMenuItem(
                    file_popup,
                    u32::from(IMPORT_PATHS),
                    MF_BYCOMMAND | MF_GRAYED
                ),
                -1,
            );
            assert!(!worker::import_command_native_ready(owner, menu));
            assert_ne!(SetMenu(owner, null_mut()), 0);
            assert!(!worker::import_command_native_ready(owner, menu));
            DestroyMenu(foreign);
            DestroyMenu(menu);
            DestroyWindow(owner);
        }
        Ok(())
    }

    #[test]
    fn icon_settlement_trace_rejects_a_later_model_revision()
    -> Result<(), Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        let mut state = AppState::new(initialize_safe_runtime_at(directory.path())?);
        let now = GuiAcceptanceClock::read_tick()
            .and_then(|tick| tick.checked_sub(1_000))
            .ok_or_else(|| io::Error::other("QPC clock unavailable for icon trace test"))?;
        let trace = &mut state.import_trace;
        trace.begin(7, 0, Some(now));
        for (event, offset) in [
            (import_trace::READ_RESULT_PUBLISHED, 1),
            (import_trace::READ_OWNER_ACCEPTED, 2),
            (import_trace::ADMISSION_STARTED, 3),
            (import_trace::ADMISSION_RESULT_PUBLISHED, 4),
            (import_trace::ADMISSION_OWNER_ACCEPTED, 5),
            (import_trace::MODEL_COMMITTED, 6),
            (import_trace::NATIVE_SYNC_STARTED, 7),
            (import_trace::NATIVE_SYNC_COMPLETED, 8),
            (import_trace::IMPORT_COMMAND_READY, 9),
        ] {
            assert!(trace.record(7, 0, event, Some(now + offset)));
        }
        trace.set_final_model_revision(7, 0, 1);
        state.mark_preview_synchronized();
        state.model_revision = 2;
        state.record_icon_settlement_if_ready();
        assert_eq!(state.import_trace.event(import_trace::ICONS_SETTLED), 0);
        state.model_revision = 1;
        state.mark_preview_sync_failed();
        state.record_icon_settlement_if_ready();
        assert_eq!(state.import_trace.event(import_trace::ICONS_SETTLED), 0);
        state.mark_preview_synchronized();
        state.record_icon_settlement_if_ready();
        assert_ne!(state.import_trace.event(import_trace::ICONS_SETTLED), 0);
        Ok(())
    }

    use std::process::Command;

    use crate::rename::{
        BackendError, BackendOperation, EntryId, EntryIdentity, EntryKind, MutationCertainty,
        PathKey, PathSnapshot, PlanRequest, RenameBackend, RenameIntent, RenameOperation,
        ResolvedSource,
    };

    fn create_startup_journal_directory(
        local_app_data: &Path,
    ) -> Result<PathBuf, Box<dyn std::error::Error>> {
        let root = JournalRoot::open_private(local_app_data)?;
        Ok(root.path().to_path_buf())
    }

    fn create_startup_journal_file(
        local_app_data: &Path,
        leaf: &str,
        bytes: &[u8],
    ) -> Result<PathBuf, Box<dyn std::error::Error>> {
        let root = JournalRoot::open_private(local_app_data)?;
        let journal = if leaf == ACTIVE_JOURNAL_LEAF {
            FileJournal::create_new(&root, leaf)?
        } else if leaf == CANDIDATE_JOURNAL_LEAF {
            FileJournal::create_candidate(&root, leaf, ACTIVE_JOURNAL_LEAF)?
        } else {
            return Err(io::Error::other("unexpected startup journal fixture leaf").into());
        };
        let path = journal.path().to_path_buf();
        drop(journal);
        drop(root);
        fs::write(&path, bytes)?;
        Ok(path)
    }

    #[test]
    fn apply_worker_payloads_and_capabilities_are_send() {
        fn assert_send<T: Send>() {}
        assert_send::<JournalRoot>();
        assert_send::<FileJournal>();
        assert_send::<crate::rename::ConfirmedPlan>();
        assert_send::<ApplyWorkerResult>();
        assert_send::<PlanWorkerResult>();
        assert_send::<AdmissionWorkerResult>();
    }

    #[derive(Clone, Copy, Debug)]
    enum CrashGraph {
        Swap,
        CrossParentSwap,
        ThreeCycle,
        CaseOnly,
    }

    impl CrashGraph {
        const ALL: [Self; 4] = [
            Self::Swap,
            Self::CrossParentSwap,
            Self::ThreeCycle,
            Self::CaseOnly,
        ];

        const fn name(self) -> &'static str {
            match self {
                Self::Swap => "swap",
                Self::CrossParentSwap => "cross-parent-swap",
                Self::ThreeCycle => "three-cycle",
                Self::CaseOnly => "case-only",
            }
        }

        const fn primitive_steps(self) -> usize {
            match self {
                Self::Swap | Self::CrossParentSwap => 3,
                Self::ThreeCycle => 4,
                Self::CaseOnly => 2,
            }
        }

        fn parse(value: &str) -> Result<Self, io::Error> {
            Self::ALL
                .into_iter()
                .find(|graph| graph.name() == value)
                .ok_or_else(|| io::Error::other(format!("unknown crash graph: {value}")))
        }
    }

    #[derive(Clone, Copy)]
    struct CrashFile {
        relative: &'static str,
        content: &'static [u8],
    }

    const SWAP_ORIGINAL: &[CrashFile] = &[
        CrashFile {
            relative: "work\\a.txt",
            content: b"entry-a",
        },
        CrashFile {
            relative: "work\\b.txt",
            content: b"entry-b",
        },
        CrashFile {
            relative: "work\\sentinel.txt",
            content: b"sentinel-work",
        },
    ];
    const SWAP_COMMITTED: &[CrashFile] = &[
        CrashFile {
            relative: "work\\a.txt",
            content: b"entry-b",
        },
        CrashFile {
            relative: "work\\b.txt",
            content: b"entry-a",
        },
        CrashFile {
            relative: "work\\sentinel.txt",
            content: b"sentinel-work",
        },
    ];
    const CROSS_PARENT_ORIGINAL: &[CrashFile] = &[
        CrashFile {
            relative: "left\\a.txt",
            content: b"entry-left",
        },
        CrashFile {
            relative: "left\\sentinel.txt",
            content: b"sentinel-left",
        },
        CrashFile {
            relative: "right\\b.txt",
            content: b"entry-right",
        },
        CrashFile {
            relative: "right\\sentinel.txt",
            content: b"sentinel-right",
        },
    ];
    const CROSS_PARENT_COMMITTED: &[CrashFile] = &[
        CrashFile {
            relative: "left\\a.txt",
            content: b"entry-right",
        },
        CrashFile {
            relative: "left\\sentinel.txt",
            content: b"sentinel-left",
        },
        CrashFile {
            relative: "right\\b.txt",
            content: b"entry-left",
        },
        CrashFile {
            relative: "right\\sentinel.txt",
            content: b"sentinel-right",
        },
    ];
    const CYCLE_ORIGINAL: &[CrashFile] = &[
        CrashFile {
            relative: "work\\a.txt",
            content: b"entry-a",
        },
        CrashFile {
            relative: "work\\b.txt",
            content: b"entry-b",
        },
        CrashFile {
            relative: "work\\c.txt",
            content: b"entry-c",
        },
        CrashFile {
            relative: "work\\sentinel.txt",
            content: b"sentinel-work",
        },
    ];
    const CYCLE_COMMITTED: &[CrashFile] = &[
        CrashFile {
            relative: "work\\a.txt",
            content: b"entry-c",
        },
        CrashFile {
            relative: "work\\b.txt",
            content: b"entry-a",
        },
        CrashFile {
            relative: "work\\c.txt",
            content: b"entry-b",
        },
        CrashFile {
            relative: "work\\sentinel.txt",
            content: b"sentinel-work",
        },
    ];
    const CASE_ORIGINAL: &[CrashFile] = &[
        CrashFile {
            relative: "work\\mixed.txt",
            content: b"entry-case",
        },
        CrashFile {
            relative: "work\\sentinel.txt",
            content: b"sentinel-work",
        },
    ];
    const CASE_COMMITTED: &[CrashFile] = &[
        CrashFile {
            relative: "work\\MIXED.TXT",
            content: b"entry-case",
        },
        CrashFile {
            relative: "work\\sentinel.txt",
            content: b"sentinel-work",
        },
    ];

    impl CrashGraph {
        const fn original(self) -> &'static [CrashFile] {
            match self {
                Self::Swap => SWAP_ORIGINAL,
                Self::CrossParentSwap => CROSS_PARENT_ORIGINAL,
                Self::ThreeCycle => CYCLE_ORIGINAL,
                Self::CaseOnly => CASE_ORIGINAL,
            }
        }

        const fn committed(self) -> &'static [CrashFile] {
            match self {
                Self::Swap => SWAP_COMMITTED,
                Self::CrossParentSwap => CROSS_PARENT_COMMITTED,
                Self::ThreeCycle => CYCLE_COMMITTED,
                Self::CaseOnly => CASE_COMMITTED,
            }
        }
    }

    struct RollbackAfterForward {
        requested: AtomicBool,
    }

    impl ExecutionControl for RollbackAfterForward {
        fn cancellation_requested(&self) -> bool {
            self.requested.load(Ordering::Acquire)
        }

        fn begin_transaction(&self) -> bool {
            true
        }

        fn progress(&self, progress: ExecutionProgress) {
            if progress.phase == ExecutionPhase::Forward && progress.completed == progress.total {
                self.requested.store(true, Ordering::Release);
            }
        }
    }

    struct FailSecondPrimitive {
        inner: WindowsRenameBackend,
        attempts: usize,
    }

    impl RenameBackend for FailSecondPrimitive {
        fn validate_path_environment(&self, path: &LegacyText) -> Result<(), BackendError> {
            self.inner.validate_path_environment(path)
        }

        fn path_key(&self, path: &LegacyText) -> PathKey {
            self.inner.path_key(path)
        }

        fn resolve_source(&self, path: &LegacyText) -> Result<ResolvedSource, BackendError> {
            self.inner.resolve_source(path)
        }

        fn planned_entry_key(
            &self,
            parent: EntryIdentity,
            leaf: &LegacyText,
        ) -> Result<PathKey, BackendError> {
            self.inner.planned_entry_key(parent, leaf)
        }

        fn observe(&self, path: &LegacyText) -> Result<PathSnapshot, BackendError> {
            self.inner.observe(path)
        }

        fn is_same_or_descendant(
            &self,
            ancestor: &LegacyText,
            candidate: &LegacyText,
        ) -> Result<bool, BackendError> {
            self.inner.is_same_or_descendant(ancestor, candidate)
        }

        fn next_transaction_nonce(&mut self) -> Result<u128, BackendError> {
            self.inner.next_transaction_nonce()
        }

        fn rename_no_replace(&mut self, operation: &RenameOperation) -> Result<(), BackendError> {
            self.attempts = self.attempts.saturating_add(1);
            if self.attempts == 2 {
                return Err(BackendError {
                    operation: BackendOperation::Rename,
                    code: 123,
                    certainty: MutationCertainty::NotApplied,
                });
            }
            self.inner.rename_no_replace(operation)
        }
    }

    fn crash_plan(
        data: &Path,
        graph: CrashGraph,
        backend: &dyn RenameBackend,
    ) -> Result<crate::rename::ConfirmedPlan, Box<dyn std::error::Error>> {
        let work = data.join("work");
        let left = data.join("left");
        let right = data.join("right");
        let intents = match graph {
            CrashGraph::Swap => vec![
                RenameIntent::new(
                    EntryId::new(0),
                    legacy_path(&work.join("a.txt")),
                    legacy_path(&work),
                    "b.txt",
                    EntryKind::File,
                ),
                RenameIntent::new(
                    EntryId::new(1),
                    legacy_path(&work.join("b.txt")),
                    legacy_path(&work),
                    "a.txt",
                    EntryKind::File,
                ),
            ],
            CrashGraph::CrossParentSwap => vec![
                RenameIntent::new(
                    EntryId::new(0),
                    legacy_path(&left.join("a.txt")),
                    legacy_path(&right),
                    "b.txt",
                    EntryKind::File,
                ),
                RenameIntent::new(
                    EntryId::new(1),
                    legacy_path(&right.join("b.txt")),
                    legacy_path(&left),
                    "a.txt",
                    EntryKind::File,
                ),
            ],
            CrashGraph::ThreeCycle => vec![
                RenameIntent::new(
                    EntryId::new(0),
                    legacy_path(&work.join("a.txt")),
                    legacy_path(&work),
                    "b.txt",
                    EntryKind::File,
                ),
                RenameIntent::new(
                    EntryId::new(1),
                    legacy_path(&work.join("b.txt")),
                    legacy_path(&work),
                    "c.txt",
                    EntryKind::File,
                ),
                RenameIntent::new(
                    EntryId::new(2),
                    legacy_path(&work.join("c.txt")),
                    legacy_path(&work),
                    "a.txt",
                    EntryKind::File,
                ),
            ],
            CrashGraph::CaseOnly => vec![RenameIntent::new(
                EntryId::new(0),
                legacy_path(&work.join("mixed.txt")),
                legacy_path(&work),
                "MIXED.TXT",
                EntryKind::File,
            )],
        };
        let request = if matches!(graph, CrashGraph::CrossParentSwap) {
            PlanRequest::with_scope(
                ModelRevision::new(1),
                intents,
                crate::rename::MoveScope::SameVolumeFilesOnly,
            )
        } else {
            PlanRequest::new(ModelRevision::new(1), intents)
        };
        let plan = RenamePlanner::new(backend).plan(request)?;
        let id = plan.id();
        let revision = plan.revision();
        Ok(plan.confirm_presented(id, revision)?)
    }

    #[test]
    fn crash_recovery_child() -> Result<(), Box<dyn std::error::Error>> {
        if env::var("DARKRENAMER_TEST_CHILD_MODE").as_deref() != Ok("1") {
            return Ok(());
        }
        let Some(local_app_data) = env::var_os("DARKRENAMER_TEST_CHILD_ROOT") else {
            return Err(io::Error::other("crash child root missing").into());
        };
        let local_app_data = PathBuf::from(local_app_data);
        let nonce = env::var("DARKRENAMER_TEST_FIXTURE_NONCE")?;
        let marker = fs::read_to_string(local_app_data.join("fixture-nonce.txt"))?;
        let canonical_root = fs::canonicalize(&local_app_data)?;
        let canonical_temp = fs::canonicalize(env::temp_dir())?;
        if marker != nonce
            || !local_app_data.is_absolute()
            || !canonical_root.starts_with(&canonical_temp)
        {
            return Err(io::Error::other("crash fixture authority mismatch").into());
        }
        if env::var_os("DARKRENAMER_TEST_RECOVERY_MODE").is_some() {
            let runtime = initialize_safe_runtime_at(&local_app_data)?;
            if !runtime.recovery_locked || runtime.active_journal.is_none() {
                return Err(
                    io::Error::other("recovery child did not retain active evidence").into(),
                );
            }
            let mut state = AppState::new(runtime);
            let presentation = recover_confirmed_active_journal(&mut state);
            return Err(io::Error::other(format!(
                "configured recovery crash point was not reached: {presentation:?}"
            ))
            .into());
        }
        let data = local_app_data.join("data");
        let graph = CrashGraph::parse(&env::var("DARKRENAMER_TEST_GRAPH")?)?;
        let root = JournalRoot::open_private(&local_app_data)?;
        let mut journal =
            FileJournal::create_candidate(&root, CANDIDATE_JOURNAL_LEAF, ACTIVE_JOURNAL_LEAF)?;
        if env::var_os("DARKRENAMER_TEST_FAILURE_ROLLBACK").is_some() {
            if !matches!(graph, CrashGraph::Swap) {
                return Err(
                    io::Error::other("failure rollback is limited to the swap graph").into(),
                );
            }
            let mut backend = FailSecondPrimitive {
                inner: WindowsRenameBackend,
                attempts: 0,
            };
            let confirmed = crash_plan(&data, graph, &backend)?;
            let _report = RenameExecutor::new(&mut backend, &mut journal).execute(confirmed)?;
        } else if env::var_os("DARKRENAMER_TEST_FORCE_ROLLBACK").is_some() {
            let mut backend = WindowsRenameBackend;
            let confirmed = crash_plan(&data, graph, &backend)?;
            let control = RollbackAfterForward {
                requested: AtomicBool::new(false),
            };
            let _report = RenameExecutor::new(&mut backend, &mut journal)
                .execute_with_control(confirmed, &control)?;
        } else {
            let mut backend = WindowsRenameBackend;
            let confirmed = crash_plan(&data, graph, &backend)?;
            let _report = RenameExecutor::new(&mut backend, &mut journal).execute(confirmed)?;
        }
        Err(io::Error::other("configured crash point was not reached").into())
    }

    #[derive(Clone, Debug, Eq, PartialEq)]
    struct CrashObservedFile {
        relative: String,
        content: Vec<u8>,
        identity: EntryIdentity,
        parent: EntryIdentity,
    }

    fn collect_crash_files(
        data: &Path,
        directory: &Path,
        files: &mut Vec<PathBuf>,
    ) -> io::Result<()> {
        for entry in fs::read_dir(directory)? {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                collect_crash_files(data, &entry.path(), files)?;
            } else {
                let path = entry.path();
                if !path.starts_with(data) {
                    return Err(io::Error::other("crash fixture escaped its data root"));
                }
                files.push(path);
            }
        }
        Ok(())
    }

    fn observe_crash_files(
        data: &Path,
    ) -> Result<Vec<CrashObservedFile>, Box<dyn std::error::Error>> {
        let mut paths = Vec::new();
        collect_crash_files(data, data, &mut paths)?;
        let backend = WindowsRenameBackend;
        let mut observed = paths
            .into_iter()
            .map(|path| {
                let snapshot = backend.observe(&legacy_path(&path))?;
                let entry = snapshot
                    .entry
                    .ok_or_else(|| io::Error::other("enumerated crash fixture disappeared"))?;
                Ok(CrashObservedFile {
                    relative: path.strip_prefix(data)?.to_string_lossy().into_owned(),
                    content: fs::read(path)?,
                    identity: entry.identity,
                    parent: snapshot.parent,
                })
            })
            .collect::<Result<Vec<_>, Box<dyn std::error::Error>>>()?;
        observed.sort_by(|left, right| left.relative.cmp(&right.relative));
        Ok(observed)
    }

    fn prepare_crash_fixture(
        root: &Path,
        graph: CrashGraph,
    ) -> Result<PathBuf, Box<dyn std::error::Error>> {
        let data = root.join("data");
        for file in graph.original().iter().chain(graph.committed()) {
            let path = data.join(file.relative);
            fs::create_dir_all(
                path.parent()
                    .ok_or_else(|| io::Error::other("crash fixture file has no parent"))?,
            )?;
        }
        for file in graph.original() {
            fs::write(data.join(file.relative), file.content)?;
        }
        Ok(data)
    }

    fn assert_crash_oracle(
        data: &Path,
        expected: &[CrashFile],
        original: &[CrashObservedFile],
    ) -> Result<(), Box<dyn std::error::Error>> {
        let observed = observe_crash_files(data)?;
        assert_eq!(
            observed.len(),
            expected.len(),
            "unexpected or missing files"
        );
        for expected_file in expected {
            let actual = observed
                .iter()
                .find(|file| file.relative == expected_file.relative)
                .ok_or_else(|| {
                    io::Error::other(format!("missing exact leaf {}", expected_file.relative))
                })?;
            assert_eq!(actual.content, expected_file.content);
            let original_file = original
                .iter()
                .find(|file| file.content == expected_file.content)
                .ok_or_else(|| io::Error::other("oracle content has no original identity"))?;
            assert_eq!(
                actual.identity, original_file.identity,
                "file identity changed for {}",
                expected_file.relative
            );
            let expected_parent = original
                .iter()
                .find(|file| {
                    Path::new(&file.relative).parent() == Path::new(expected_file.relative).parent()
                })
                .ok_or_else(|| io::Error::other("oracle parent has no captured identity"))?;
            assert_eq!(
                actual.parent, expected_parent.parent,
                "parent identity mismatch for {}",
                expected_file.relative
            );
        }
        assert!(
            observed
                .iter()
                .all(|file| !file.relative.contains(".__darknamer_")),
            "temporary rename endpoint remained after recovery"
        );
        Ok(())
    }

    fn crash_child_command(
        root: &Path,
        nonce: &str,
        graph: CrashGraph,
        point: &str,
        force_rollback: bool,
        failure_rollback: bool,
        recovery_mode: bool,
    ) -> Result<std::process::ExitStatus, Box<dyn std::error::Error>> {
        let mut command = Command::new(std::env::current_exe()?);
        command
            .arg("--exact")
            .arg("windows::tests::crash_recovery_child")
            .arg("--nocapture")
            .arg("--test-threads=1")
            .env("DARKRENAMER_TEST_CHILD_MODE", "1")
            .env("DARKRENAMER_TEST_CHILD_ROOT", root)
            .env("DARKRENAMER_TEST_FIXTURE_NONCE", nonce)
            .env("DARKRENAMER_TEST_GRAPH", graph.name())
            .env("DARKRENAMER_TEST_CRASH_POINT", point)
            .env_remove("DARKRENAMER_TEST_FORCE_ROLLBACK")
            .env_remove("DARKRENAMER_TEST_FAILURE_ROLLBACK")
            .env_remove("DARKRENAMER_TEST_RECOVERY_MODE");
        if force_rollback {
            command.env("DARKRENAMER_TEST_FORCE_ROLLBACK", "1");
        }
        if failure_rollback {
            command.env("DARKRENAMER_TEST_FAILURE_ROLLBACK", "1");
        }
        if recovery_mode {
            command.env("DARKRENAMER_TEST_RECOVERY_MODE", "1");
        }
        Ok(command.status()?)
    }

    fn run_crash_recovery_case(
        graph: CrashGraph,
        point: &str,
        force_rollback: bool,
        failure_rollback: bool,
        expect_staged_lock: bool,
        recovery_crash_point: Option<&str>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        let data = prepare_crash_fixture(directory.path(), graph)?;
        let original = observe_crash_files(&data)?;
        assert_eq!(original.len(), graph.original().len());
        let nonce = format!("{}-{}-{point}", std::process::id(), graph.name());
        fs::write(directory.path().join("fixture-nonce.txt"), &nonce)?;
        let status = crash_child_command(
            directory.path(),
            &nonce,
            graph,
            point,
            force_rollback,
            failure_rollback,
            false,
        )?;
        if status.code() != Some(86) {
            return Err(io::Error::other(format!(
                "{} child did not stop at {point}: {status}",
                graph.name()
            ))
            .into());
        }

        let before_startup = observe_crash_files(&data)?;
        let mut runtime = initialize_safe_runtime_at(directory.path())?;
        if expect_staged_lock {
            assert!(runtime.recovery_locked);
            assert!(runtime.staged_journal.is_some());
        } else {
            assert!(runtime.recovery_locked);
            assert!(runtime.active_journal.is_some());
        }
        let after_startup = observe_crash_files(&data)?;
        assert_eq!(
            before_startup, after_startup,
            "startup discovery mutated files before explicit recovery confirmation"
        );

        if let Some(recovery_point) = recovery_crash_point {
            assert!(!expect_staged_lock);
            drop(runtime);
            let recovery_status = crash_child_command(
                directory.path(),
                &nonce,
                graph,
                recovery_point,
                false,
                false,
                true,
            )?;
            if recovery_status.code() != Some(86) {
                return Err(io::Error::other(format!(
                    "recovery child did not stop at {recovery_point}: {recovery_status}"
                ))
                .into());
            }
            let before_resume_startup = observe_crash_files(&data)?;
            runtime = initialize_safe_runtime_at(directory.path())?;
            assert!(runtime.recovery_locked);
            assert!(runtime.active_journal.is_some());
            assert_eq!(
                observe_crash_files(&data)?,
                before_resume_startup,
                "startup after interrupted recovery mutated files before confirmation"
            );
        }

        let mut state = AppState::new(runtime);
        if expect_staged_lock {
            assert!(!state.can_confirm_active_recovery());
        } else {
            assert!(state.can_confirm_active_recovery());
            let presentation = recover_confirmed_active_journal(&mut state);
            assert!(presentation.completed, "{}", presentation.status);
            assert!(state.active_journal.is_none());
            assert!(state.staged_journal.is_none());
            assert!(!state.recovery_locked);
        }
        drop(state);

        let expected = if point == "terminal-committed" {
            graph.committed()
        } else {
            graph.original()
        };
        assert_crash_oracle(&data, expected, &original)?;
        let journal_directory = directory.path().join("DarkReNamer").join("journal");
        if expect_staged_lock {
            assert!(journal_directory.join(CANDIDATE_JOURNAL_LEAF).exists());
            assert!(!journal_directory.join(ACTIVE_JOURNAL_LEAF).exists());
        } else {
            assert!(!journal_directory.join(CANDIDATE_JOURNAL_LEAF).exists());
            assert!(!journal_directory.join(ACTIVE_JOURNAL_LEAF).exists());
        }
        Ok(())
    }

    #[test]
    fn crash_recovery_matrix_uses_real_windows_backend_and_file_journal()
    -> Result<(), Box<dyn std::error::Error>> {
        for graph in CrashGraph::ALL {
            for point in ["staged-intent-synced", "active-intent-promoted"] {
                run_crash_recovery_case(
                    graph,
                    point,
                    false,
                    false,
                    point == "staged-intent-synced",
                    None,
                )?;
            }
            for step in 0..graph.primitive_steps() {
                for boundary in ["prepared", "rename", "completed"] {
                    run_crash_recovery_case(
                        graph,
                        &format!("forward-{boundary}-{step}"),
                        false,
                        false,
                        false,
                        None,
                    )?;
                    run_crash_recovery_case(
                        graph,
                        &format!("rollback-{boundary}-{step}"),
                        true,
                        false,
                        false,
                        None,
                    )?;
                }
            }
            run_crash_recovery_case(graph, "terminal-committed", false, false, false, None)?;
            run_crash_recovery_case(graph, "terminal-rolled-back", true, false, false, None)?;
        }
        for point in [
            "rollback-prepared-0",
            "rollback-rename-0",
            "rollback-completed-0",
            "terminal-rolled-back",
        ] {
            run_crash_recovery_case(CrashGraph::Swap, point, false, true, false, None)?;
        }
        Ok(())
    }

    #[test]
    fn interrupted_recovery_resumes_across_every_durable_and_mutation_boundary()
    -> Result<(), Box<dyn std::error::Error>> {
        for graph in CrashGraph::ALL {
            let last_step = graph.primitive_steps() - 1;
            run_crash_recovery_case(
                graph,
                &format!("forward-prepared-{last_step}"),
                false,
                false,
                false,
                Some(&format!("recovery-reconciled-not-applied-{last_step}")),
            )?;

            let execution_point = format!("forward-rename-{last_step}");
            let mut recovery_points = vec![format!("recovery-reconciled-completed-{last_step}")];
            for step in (0..graph.primitive_steps()).rev() {
                for boundary in ["prepared", "rename", "completed"] {
                    recovery_points.push(format!("recovery-rollback-{boundary}-{step}"));
                }
            }
            recovery_points.push("recovery-terminal-rolled-back".to_owned());
            for recovery_point in recovery_points {
                run_crash_recovery_case(
                    graph,
                    &execution_point,
                    false,
                    false,
                    false,
                    Some(&recovery_point),
                )?;
            }
        }
        Ok(())
    }

    #[test]
    fn legacy_text_files_round_trip_utf16le_bom() -> Result<(), Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("names.txt");
        let expected = LegacyText::from("첫째.txt\r\n둘째.txt\r\n");
        write_legacy_text(&path, &expected)?;
        let shorter = LegacyText::from("이름.txt\r\n");
        let second = directory.path().join("shorter.txt");
        write_legacy_text(&second, &shorter)?;
        let bytes = fs::read(&path)?;
        assert!(bytes.starts_with(&[0xFF, 0xFE]));
        assert_eq!(read_legacy_text(&path)?, expected);
        assert_eq!(read_legacy_text(&second)?, shorter);
        Ok(())
    }

    #[test]
    fn text_export_rejects_existing_file_without_changing_contents_or_streams()
    -> Result<(), Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        let destination = directory.path().join("names.txt");
        let stream = std::path::PathBuf::from(format!("{}:metadata", destination.display()));
        let alias = directory.path().join("alias.txt");
        fs::write(&destination, b"original contents")?;
        fs::write(&stream, b"preserved stream")?;
        fs::hard_link(&destination, &alias)?;
        let identity =
            crate::rename::windows_native::file_identity(&fs::File::open(&destination)?)?;
        let error = write_legacy_text(&destination, &LegacyText::from("new output"))
            .err()
            .ok_or_else(|| io::Error::other("existing export target was overwritten"))?;
        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&destination)?, b"original contents");
        assert_eq!(fs::read(&alias)?, b"original contents");
        assert_eq!(fs::read(&stream)?, b"preserved stream");
        assert_eq!(
            crate::rename::windows_native::file_identity(&fs::File::open(&destination)?)?,
            identity
        );
        assert_eq!(directory.path().read_dir()?.count(), 2);
        Ok(())
    }

    #[test]
    fn text_export_accepts_new_targets_with_long_paths() -> Result<(), Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        let mut parent = directory.path().to_path_buf();
        for index in 0..8 {
            parent.push(format!("segment-{index}"));
        }
        fs::create_dir_all(&parent)?;
        let destination = parent.join("names.txt");
        assert!(destination.to_string_lossy().encode_utf16().count() > 64);
        write_legacy_text(&destination, &LegacyText::from("long path output"))?;
        assert_eq!(
            read_legacy_text(&destination)?,
            LegacyText::from("long path output")
        );
        Ok(())
    }

    #[test]
    fn prepared_missing_text_export_target_does_not_replace_a_later_occupant()
    -> Result<(), Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        let destination = directory.path().join("names.txt");
        let target = crate::rename::windows_native::prepare_text_export_target(&destination)?;
        let sentinel = b"later occupant remains intact";
        fs::write(&destination, sentinel)?;
        assert!(
            crate::rename::windows_native::write_text_export_target(target, b"replacement")
                .is_err()
        );
        assert_eq!(fs::read(&destination)?, sentinel);
        assert_eq!(directory.path().read_dir()?.count(), 1);
        Ok(())
    }

    #[test]
    fn text_export_final_commit_rejects_late_occupant_and_preserves_its_alias()
    -> Result<(), Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        let destination = directory.path().join("names.txt");
        let alias = directory.path().join("alias.txt");
        let target = crate::rename::windows_native::prepare_text_export_target(&destination)?;
        let result = crate::rename::windows_native::write_text_export_target_with_before_commit(
            target,
            b"accepted output",
            || {
                fs::write(&destination, b"final-boundary occupant")?;
                fs::hard_link(&destination, &alias)
            },
        );
        assert!(result.is_err());
        assert_eq!(fs::read(&destination)?, b"final-boundary occupant");
        assert_eq!(fs::read(&alias)?, b"final-boundary occupant");
        assert_eq!(directory.path().read_dir()?.count(), 2);
        Ok(())
    }

    #[test]
    fn text_export_stage_remains_exclusive_until_final_commit()
    -> Result<(), Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        let destination = directory.path().join("names.txt");
        let target = crate::rename::windows_native::prepare_text_export_target(&destination)?;
        crate::rename::windows_native::write_text_export_target_with_before_commit(
            target,
            b"complete output",
            || {
                let entries = directory
                    .path()
                    .read_dir()?
                    .collect::<Result<Vec<_>, _>>()?;
                assert_eq!(entries.len(), 1);
                let stage = entries[0].path();
                let read = fs::File::open(&stage)
                    .err()
                    .ok_or_else(|| io::Error::other("exclusive staging bytes were readable"))?;
                assert_eq!(read.raw_os_error(), Some(32));
                let write = fs::OpenOptions::new()
                    .write(true)
                    .open(&stage)
                    .err()
                    .ok_or_else(|| io::Error::other("exclusive staging bytes were writable"))?;
                assert_eq!(write.raw_os_error(), Some(32));
                assert!(fs::rename(&stage, directory.path().join("substitute.txt")).is_err());
                Ok(())
            },
        )?;
        assert_eq!(fs::read(&destination)?, b"complete output");
        assert_eq!(directory.path().read_dir()?.count(), 1);
        Ok(())
    }

    #[test]
    fn text_export_failed_final_hook_cleans_only_its_owned_stage()
    -> Result<(), Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        let destination = directory.path().join("names.txt");
        let sentinel = directory.path().join("sentinel.txt");
        fs::write(&sentinel, b"unrelated contents")?;
        let target = crate::rename::windows_native::prepare_text_export_target(&destination)?;
        let error = crate::rename::windows_native::write_text_export_target_with_before_commit(
            target,
            b"never published",
            || Err(io::Error::from_raw_os_error(5)),
        )
        .err()
        .ok_or_else(|| io::Error::other("injected commit failure was ignored"))?;
        assert_eq!(error.raw_os_error(), Some(5));
        assert!(!destination.exists());
        assert_eq!(fs::read(&sentinel)?, b"unrelated contents");
        assert_eq!(directory.path().read_dir()?.count(), 1);
        Ok(())
    }

    #[test]
    fn prepared_text_export_target_pins_the_selected_parent_before_file_creation()
    -> Result<(), Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        let selected_parent = directory.path().join("selected");
        let replacement_parent = directory.path().join("replacement");
        let nested_parent = selected_parent.join("nested");
        fs::create_dir_all(&nested_parent)?;
        let destination = nested_parent.join("names.txt");
        let target = crate::rename::windows_native::prepare_text_export_target(&destination)?;

        assert!(fs::rename(&selected_parent, &replacement_parent).is_err());
        crate::rename::windows_native::write_text_export_target(target, b"selected output")?;

        assert_eq!(fs::read(&destination)?, b"selected output");
        assert!(!replacement_parent.exists());
        Ok(())
    }

    #[test]
    fn text_export_rejects_final_symlink_without_modifying_its_target()
    -> Result<(), Box<dyn std::error::Error>> {
        use std::os::windows::fs::symlink_file;

        let directory = tempfile::tempdir()?;
        let target = directory.path().join("target.txt");
        let destination = directory.path().join("names.txt");
        let sentinel = b"symlink target remains intact";
        fs::write(&target, sentinel)?;
        symlink_file(&target, &destination)?;

        let Err(error) = write_legacy_text(&destination, &LegacyText::from("replacement")) else {
            return Err(io::Error::other("final reparse point was accepted").into());
        };

        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&target)?, sentinel);
        Ok(())
    }

    #[test]
    fn utf16le_import_rejects_an_incomplete_trailing_code_unit()
    -> Result<(), Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("odd-utf16.txt");
        fs::write(&path, [0xFF, 0xFE, b'A', 0, b'B'])?;

        let Err(error) = read_legacy_text(&path) else {
            return Err(io::Error::other("odd UTF-16LE payload was accepted").into());
        };
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);

        fs::write(&path, [0xFF, 0xFE, 0x00, 0xD8])?;
        assert_eq!(
            read_legacy_text(&path)?,
            LegacyText::from_units(vec![0xD800])
        );
        Ok(())
    }

    #[test]
    fn ttoi_compatibility_accepts_numeric_prefixes() {
        assert_eq!(legacy_atoi(&LegacyText::from("  -12suffix")), -12);
        assert_eq!(legacy_atoi(&LegacyText::from("3abc")), 3);
        assert_eq!(legacy_atoi(&LegacyText::from("abc3")), 0);
    }

    #[test]
    fn corrupt_active_journal_starts_recovery_locked_with_retained_evidence()
    -> Result<(), Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        let corrupt = vec![0_u8; 24];
        let active = create_startup_journal_file(directory.path(), ACTIVE_JOURNAL_LEAF, &corrupt)?;

        let runtime = initialize_safe_runtime_at(directory.path())?;

        assert!(runtime.recovery_locked);
        assert!(runtime.active_journal.is_none());
        assert_eq!(runtime.blocked_journals.len(), 1);
        assert!(matches!(
            runtime.blocked_journals[0],
            StartupJournalBlock::Evidence { .. }
        ));
        let status = runtime.status.as_deref().unwrap_or_default();
        assert!(status.contains("원본 핸들을 보존"));
        assert!(status.contains(&active.display().to_string()));
        assert!(fs::read(&active).is_err());
        drop(runtime);
        assert_eq!(fs::read(active)?, corrupt);
        Ok(())
    }

    fn startup_intent_bytes() -> Result<Vec<u8>, Box<dyn std::error::Error>> {
        let step = crate::rename::JournalStep::new(
            crate::rename::EntryId::new(0),
            LegacyText::from("C:\\work\\a.txt"),
            LegacyText::from("C:\\work\\b.txt"),
            crate::rename::EntryIdentity::new(7, 10),
            crate::rename::EntryIdentity::new(7, 1),
            crate::rename::EntryIdentity::new(7, 1),
            crate::rename::TemporaryPhase::None,
        );
        Ok(crate::rename::encode_journal_records(&[
            crate::rename::JournalRecord::Intent {
                plan: crate::rename::PlanId::from_fingerprint(77),
                steps: vec![step].into_boxed_slice(),
            },
        ])?)
    }

    #[test]
    fn terminal_active_journal_with_torn_payload_stays_locked_retained_and_undeleted()
    -> Result<(), Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        let mut bytes = crate::rename::encode_journal_records(&[
            crate::rename::JournalRecord::Intent {
                plan: crate::rename::PlanId::from_fingerprint(78),
                steps: Vec::new().into_boxed_slice(),
            },
            crate::rename::JournalRecord::Terminal(crate::rename::JournalTerminal::Committed),
            crate::rename::JournalRecord::Prepared {
                step: 0,
                direction: crate::rename::JournalDirection::Forward,
            },
        ])?;
        bytes
            .pop()
            .ok_or_else(|| io::Error::other("startup torn-payload fixture was empty"))?;
        let active = create_startup_journal_file(directory.path(), ACTIVE_JOURNAL_LEAF, &bytes)?;

        let runtime = initialize_safe_runtime_at(directory.path())?;

        assert!(runtime.recovery_locked);
        let retained = runtime
            .active_journal
            .as_ref()
            .ok_or_else(|| io::Error::other("torn terminal journal was not retained"))?;
        assert_eq!(
            retained.tail_issue(),
            Some(crate::rename::JournalTailIssue::TruncatedPayload)
        );
        assert!(
            runtime
                .status
                .as_deref()
                .unwrap_or_default()
                .contains("명시적인 복구 확인이 필요")
        );
        let mut state = AppState::new(runtime);
        assert!(state.can_confirm_active_recovery());
        let presentation = recover_confirmed_active_journal(&mut state);
        assert!(!presentation.completed);
        assert!(
            presentation
                .status
                .contains("저널 삭제 실패: file journal error: UnsafeCleanupState")
        );
        assert!(state.recovery_locked);
        assert!(state.active_journal.is_some());
        drop(state);
        assert_eq!(fs::read(active)?, bytes);
        Ok(())
    }

    #[test]
    fn physically_empty_candidate_is_deleted_and_startup_unlocks()
    -> Result<(), Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        let journal_directory = create_startup_journal_directory(directory.path())?;
        let root = JournalRoot::open_private(directory.path())?;
        let candidate =
            FileJournal::create_candidate(&root, CANDIDATE_JOURNAL_LEAF, ACTIVE_JOURNAL_LEAF)?;
        drop(candidate);
        drop(root);

        let runtime = initialize_safe_runtime_at(directory.path())?;

        assert!(!runtime.recovery_locked);
        assert!(runtime.staged_journal.is_none());
        assert!(!journal_directory.join(CANDIDATE_JOURNAL_LEAF).exists());
        Ok(())
    }

    #[test]
    fn app_state_loads_appearance_independently_from_columns()
    -> Result<(), Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        let runtime = initialize_safe_runtime_at(directory.path())?;
        let path = appearance_path_for_journal_root(runtime.root.path());
        let appearance = UiAppearance {
            theme: AppThemeMode::Light,
            density: RailDensityPreference::Compact,
            emphasis: PreviewEmphasis::Subtle,
            show_separators: false,
            show_preview_tint: false,
            show_empty_safety: true,
        };
        crate::preferences::save_appearance(&path, appearance)?;

        let state = AppState::new(runtime);

        assert_eq!(state.appearance, appearance);
        assert_eq!(state.column_states, default_column_states());
        assert_eq!(state.appearance_preferences_path, path);
        Ok(())
    }

    #[test]
    fn changed_subitem_custom_draw_commits_and_contains_semantic_colors()
    -> Result<(), Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        let mut state = AppState::new(initialize_safe_runtime_at(directory.path())?);
        state.appearance.theme = AppThemeMode::Light;
        state.forced_colors = ForcedColorsState::Inactive;
        assert_eq!(
            state
                .model
                .append(LegacyListItem::new(r"C:\work\photo01.jpg", false, 4, 0, 0,)),
            Ok(true)
        );
        assert_eq!(state.model.clear_name_changed().as_ref(), &[0]);

        let mut custom = NMLVCUSTOMDRAW::default();
        custom.nmcd.hdr.hwndFrom = state.list_window;
        custom.nmcd.hdr.code = NM_CUSTOMDRAW;
        custom.nmcd.dwDrawStage = CDDS_ITEMPREPAINT | CDDS_SUBITEM;
        custom.nmcd.dwItemSpec = 0;
        // LVS_SHOWSELALWAYS custom draw can report stale CDIS flags. The live
        // ListView item state is authoritative and this null test HWND reports
        // no LVIS selection or focus.
        custom.nmcd.uItemState = CDIS_SELECTED | CDIS_FOCUS;
        custom.iSubItem = 1;

        let result =
            handle_list_custom_draw(&state, (&raw mut custom as *mut NMLVCUSTOMDRAW) as LPARAM);
        let palette = semantic_palette(ResolvedTheme::Light)
            .ok_or_else(|| io::Error::other("Light semantic palette is missing"))?;
        assert_eq!(result, Some(CDRF_NEWFONT as LRESULT));
        assert_eq!(custom.clrText, palette.changed_standard);
        assert_eq!(custom.clrTextBk, palette.preview_tint);

        custom.iSubItem = 2;
        let result =
            handle_list_custom_draw(&state, (&raw mut custom as *mut NMLVCUSTOMDRAW) as LPARAM);
        assert_eq!(result, Some(CDRF_NEWFONT as LRESULT));
        assert_eq!(custom.clrText, palette.text_primary);
        assert_eq!(custom.clrTextBk, palette.surface_workspace);
        Ok(())
    }

    #[test]
    fn intent_only_candidate_exports_discards_and_unlocks_after_rediscovery()
    -> Result<(), Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        create_startup_journal_file(
            directory.path(),
            CANDIDATE_JOURNAL_LEAF,
            &startup_intent_bytes()?,
        )?;

        let mut state = AppState::new(initialize_safe_runtime_at(directory.path())?);

        assert!(state.recovery_locked);
        assert!(state.can_export_recovery_journal());
        assert!(state.can_discard_staged_intent());
        let mut staged = state
            .staged_journal
            .take()
            .ok_or_else(|| io::Error::other("staged journal missing"))?;
        staged.mark_unactivated_intent_delete()?;
        drop(staged);
        rediscover_after_staged_discard(&mut state);
        assert!(!state.recovery_locked);
        assert!(state.active_journal.is_none());
        assert!(state.staged_journal.is_none());
        assert!(state.blocked_journals.is_empty());
        assert!(!state.can_export_recovery_journal());
        assert!(!state.can_discard_staged_intent());
        Ok(())
    }

    #[test]
    fn active_candidate_collision_preserves_both_without_running_recovery()
    -> Result<(), Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        let bytes = startup_intent_bytes()?;
        let active = create_startup_journal_file(directory.path(), ACTIVE_JOURNAL_LEAF, &bytes)?;
        let candidate =
            create_startup_journal_file(directory.path(), CANDIDATE_JOURNAL_LEAF, &bytes)?;

        let state = AppState::new(initialize_safe_runtime_at(directory.path())?);

        assert!(state.recovery_locked);
        assert!(state.collision_observed);
        assert!(state.active_journal.is_some());
        assert!(state.staged_journal.is_some());
        assert!(state.can_export_recovery_journal());
        assert!(!state.can_discard_staged_intent());
        drop(state);
        assert_eq!(fs::read(active)?, bytes);
        assert_eq!(fs::read(candidate)?, bytes);
        Ok(())
    }

    #[test]
    fn runtime_lock_rejects_a_second_instance_until_the_first_closes()
    -> Result<(), Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        let first = initialize_safe_runtime_at(directory.path())?;

        let second = initialize_safe_runtime_at(directory.path());
        assert!(second.is_err());

        drop(first);
        let reopened = initialize_safe_runtime_at(directory.path())?;
        drop(reopened);
        Ok(())
    }

    #[test]
    fn unavailable_active_journal_starts_locked_without_reopening_for_copy()
    -> Result<(), Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        let journal_directory = create_startup_journal_directory(directory.path())?;
        let root = JournalRoot::open_private(directory.path())?;
        let mut held = FileJournal::create_new(&root, ACTIVE_JOURNAL_LEAF)?;
        drop(root);

        let runtime = initialize_safe_runtime_at(directory.path())?;

        assert!(runtime.recovery_locked);
        assert_eq!(runtime.blocked_journals.len(), 1);
        assert!(matches!(
            runtime.blocked_journals[0],
            StartupJournalBlock::Unavailable { .. }
        ));
        assert!(
            runtime
                .status
                .as_deref()
                .unwrap_or_default()
                .contains("경로를 다시 열어 복사하지 않")
        );
        drop(runtime);
        held.mark_delete_if_safe()?;
        drop(held);
        assert!(!journal_directory.join(ACTIVE_JOURNAL_LEAF).exists());
        Ok(())
    }

    #[test]
    fn corrupt_active_and_candidate_retain_two_exportable_handles()
    -> Result<(), Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        let active =
            create_startup_journal_file(directory.path(), ACTIVE_JOURNAL_LEAF, &[0_u8; 24])?;
        let candidate =
            create_startup_journal_file(directory.path(), CANDIDATE_JOURNAL_LEAF, &[1_u8; 24])?;

        let runtime = initialize_safe_runtime_at(directory.path())?;

        assert!(runtime.recovery_locked);
        assert_eq!(runtime.blocked_journals.len(), 2);
        assert!(
            runtime
                .blocked_journals
                .iter()
                .all(|blocked| matches!(blocked, StartupJournalBlock::Evidence { .. }))
        );
        let status = runtime.status.as_deref().unwrap_or_default();
        assert!(status.contains(&active.display().to_string()));
        assert!(status.contains(&candidate.display().to_string()));
        drop(runtime);
        assert!(active.exists());
        assert!(candidate.exists());
        Ok(())
    }

    #[test]
    fn recovery_lock_allows_diagnostics_appearance_about_and_exit() {
        assert!(recovery_command_allowed(EXPORT_RECOVERY_JOURNAL));
        assert!(recovery_command_allowed(DISCARD_STAGED_JOURNAL));
        assert!(recovery_command_allowed(SHOW_RECOVERY_STATUS));
        assert!(recovery_command_allowed(VERSION));
        assert!(recovery_command_allowed(2));
        for command in [THEME_SYSTEM, THEME_LIGHT, THEME_DARK, APPEARANCE_ADVANCED] {
            assert!(recovery_command_allowed(command));
        }
        for command in [APPLY, ADD_FILES, IMPORT_PATHS, REPLACE, RESET, 0xFFFF] {
            assert!(!recovery_command_allowed(command));
        }
    }

    #[test]
    fn native_modal_guard_restores_the_owner_enabled_state() -> io::Result<()> {
        let class = wide("STATIC");
        // SAFETY: the system STATIC class and null optional handles remain valid for this hidden owner.
        let owner = unsafe {
            CreateWindowExW(
                0,
                class.as_ptr(),
                null(),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                320,
                240,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                null_mut(),
            )
        };
        if owner.is_null() {
            return Err(io::Error::last_os_error());
        }

        // SAFETY: owner is the live hidden test HWND.
        assert_ne!(unsafe { IsWindowEnabled(owner) }, 0);
        let disabled_during_modal = modal_native_dialog(owner, || {
            // SAFETY: owner remains live throughout this synchronous closure.
            unsafe { IsWindowEnabled(owner) == 0 }
        });
        assert!(disabled_during_modal);
        // SAFETY: owner remains live after the synchronous guard drops.
        assert_ne!(unsafe { IsWindowEnabled(owner) }, 0);

        // SAFETY: owner is live and remains intentionally disabled after the second guard drops.
        unsafe { EnableWindow(owner, 0) };
        let remained_disabled = modal_native_dialog(owner, || {
            // SAFETY: owner remains live throughout this synchronous closure.
            unsafe { IsWindowEnabled(owner) == 0 }
        });
        assert!(remained_disabled);
        // SAFETY: owner remains live and intentionally disabled.
        assert_eq!(unsafe { IsWindowEnabled(owner) }, 0);
        // SAFETY: owner is the hidden test HWND created above and is destroyed once.
        unsafe { DestroyWindow(owner) };
        Ok(())
    }

    #[test]
    fn native_command_rails_create_every_visible_button_with_expected_layout()
    -> Result<(), Box<dyn std::error::Error>> {
        let controls = INITCOMMONCONTROLSEX {
            dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_WIN95_CLASSES,
        };
        // SAFETY: controls has its exact structure size and remains readable for
        // the synchronous common-controls initialization call.
        unsafe { InitCommonControlsEx(&controls) };
        // SAFETY: null requests the current process module.
        let instance = unsafe { GetModuleHandleW(null()) };
        for dpi in [96, 120, 144, 192] {
            verify_native_command_rails_at_dpi(instance, dpi)?;
        }
        Ok(())
    }

    #[test]
    fn native_owner_draw_rail_button_bm_click_sends_one_command_notification()
    -> Result<(), Box<dyn std::error::Error>> {
        static COMMAND_COUNT: AtomicUsize = AtomicUsize::new(0);
        static COMMAND_WPARAM: AtomicUsize = AtomicUsize::new(0);
        static COMMAND_SOURCE: AtomicUsize = AtomicUsize::new(0);

        unsafe extern "system" fn command_probe(
            window: HWND,
            message: u32,
            wparam: WPARAM,
            lparam: LPARAM,
            _subclass_id: usize,
            _ref_data: usize,
        ) -> LRESULT {
            if message == WM_COMMAND {
                COMMAND_COUNT.fetch_add(1, Ordering::SeqCst);
                COMMAND_WPARAM.store(wparam, Ordering::SeqCst);
                COMMAND_SOURCE.store(lparam as usize, Ordering::SeqCst);
            }
            // SAFETY: the original message and scalar parameters are forwarded
            // unchanged through the system subclass chain exactly once.
            unsafe { DefSubclassProc(window, message, wparam, lparam) }
        }

        COMMAND_COUNT.store(0, Ordering::SeqCst);
        COMMAND_WPARAM.store(0, Ordering::SeqCst);
        COMMAND_SOURCE.store(0, Ordering::SeqCst);
        let controls = INITCOMMONCONTROLSEX {
            dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_WIN95_CLASSES,
        };
        // SAFETY: controls has its exact structure size for initialization.
        unsafe { InitCommonControlsEx(&controls) };
        // SAFETY: the system STATIC class and current module are process-global.
        let parent = unsafe {
            CreateWindowExW(
                0,
                wide("STATIC").as_ptr(),
                null(),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                640,
                480,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                null_mut(),
            )
        };
        if parent.is_null() {
            return Err(io::Error::last_os_error().into());
        }
        // SAFETY: parent is a live UI-thread test window and the callback uses
        // the documented SUBCLASSPROC ABI without retaining borrowed storage.
        if unsafe { SetWindowSubclass(parent, Some(command_probe), 0xD4B1, 0) } == 0 {
            // SAFETY: parent is the test-owned hidden HWND.
            unsafe { DestroyWindow(parent) };
            return Err(io::Error::last_os_error().into());
        }
        let rail = match CommandRail::create(parent, &LEFT_RAIL) {
            Ok(rail) => rail,
            Err(error) => {
                // SAFETY: removes the exact callback and ID installed above.
                unsafe { RemoveWindowSubclass(parent, Some(command_probe), 0xD4B1) };
                // SAFETY: parent is the test-owned hidden HWND.
                unsafe { DestroyWindow(parent) };
                return Err(error.into());
            }
        };
        let button = rail
            .command_hwnd(APPLY)
            .ok_or_else(|| io::Error::other("Apply rail button is missing"))?;

        let placements = calculate_command_rail_layout(
            &LEFT_RAIL,
            800,
            RailDensity::Comfortable.metrics(BASE_DPI),
        )
        .map_err(|error| io::Error::other(format!("rail layout failed: {error:?}")))?;
        rail.arrange(0, &placements, BASE_DPI);
        // SAFETY: parent/button are live test-owned windows. Giving the standard
        // button focus before BM_CLICK matches its documented interactive path;
        // the counters are reset afterward so BN_SETFOCUS is not mistaken for
        // the click notification under test.
        unsafe {
            ShowWindow(parent, SW_SHOW);
            UpdateWindow(parent);
            SetFocus(button);
        }
        COMMAND_COUNT.store(0, Ordering::SeqCst);
        COMMAND_WPARAM.store(0, Ordering::SeqCst);
        COMMAND_SOURCE.store(0, Ordering::SeqCst);

        // SAFETY: button is the live standard owner-draw BUTTON created by the
        // production rail and BM_CLICK synchronously follows native semantics.
        unsafe { SendMessageW(button, BM_CLICK, 0, 0) };

        assert_eq!(COMMAND_COUNT.load(Ordering::SeqCst), 1);
        let notification = COMMAND_WPARAM.load(Ordering::SeqCst);
        assert_eq!(notification & 0xFFFF, usize::from(APPLY));
        assert_eq!((notification >> 16) & 0xFFFF, BN_CLICKED as usize);
        assert_eq!(COMMAND_SOURCE.load(Ordering::SeqCst), button as usize);
        rail.destroy();
        // SAFETY: removes the exact callback and ID installed above.
        unsafe { RemoveWindowSubclass(parent, Some(command_probe), 0xD4B1) };
        // SAFETY: parent is the test-owned hidden HWND and is destroyed once.
        unsafe { DestroyWindow(parent) };
        Ok(())
    }

    #[test]
    fn native_apply_readiness_targets_the_existing_button_and_menu_only_hides_it()
    -> Result<(), Box<dyn std::error::Error>> {
        let controls = INITCOMMONCONTROLSEX {
            dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_WIN95_CLASSES,
        };
        // SAFETY: controls has its exact size for synchronous initialization.
        unsafe { InitCommonControlsEx(&controls) };
        // SAFETY: null requests the current process module.
        let instance = unsafe { GetModuleHandleW(null()) };
        let class = wide("STATIC");
        // SAFETY: the system class and current module remain valid during this
        // hidden test-window creation.
        let parent = unsafe {
            CreateWindowExW(
                0,
                class.as_ptr(),
                null(),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                640,
                480,
                null_mut(),
                null_mut(),
                instance,
                null_mut(),
            )
        };
        if parent.is_null() {
            return Err(io::Error::last_os_error().into());
        }
        let rail = match CommandRail::create(parent, &LEFT_RAIL) {
            Ok(rail) => rail,
            Err(error) => {
                // SAFETY: parent is the hidden test window created above.
                unsafe { DestroyWindow(parent) };
                return Err(error.into());
            }
        };
        let apply = rail
            .command_hwnd(APPLY)
            .ok_or_else(|| io::Error::other("Apply button is missing"))?;
        assert_eq!(rail.active_apply_readiness_button(), None);
        rail.set_apply_readiness_visible(true);
        assert_eq!(rail.active_apply_readiness_button(), Some(apply));
        rail.set_visible(false);
        assert_eq!(rail.active_apply_readiness_button(), None);
        rail.set_visible(true);
        assert_eq!(rail.active_apply_readiness_button(), Some(apply));
        rail.set_apply_readiness_visible(false);
        assert_eq!(rail.active_apply_readiness_button(), None);

        let mut child_count = 0;
        // SAFETY: parent is live; GetWindow walks its direct-child Z-order
        // without retaining any handle beyond this synchronous count.
        let mut child = unsafe { GetWindow(parent, GW_CHILD) };
        while !child.is_null() {
            child_count += 1;
            // SAFETY: child remains live and GW_HWNDNEXT advances the same
            // direct-child chain.
            child = unsafe { GetWindow(child, GW_HWNDNEXT) };
        }
        assert_eq!(
            child_count,
            rail.button_count() + rail.separator_windows().len()
        );
        rail.destroy();
        // SAFETY: parent remains the test-owned hidden HWND.
        unsafe { DestroyWindow(parent) };
        Ok(())
    }

    #[test]
    fn owner_draw_apply_readiness_uses_custom_palette_without_replacing_focus_or_default()
    -> Result<(), Box<dyn std::error::Error>> {
        // SAFETY: the system STATIC class and current module are process-global.
        let parent = unsafe {
            CreateWindowExW(
                0,
                wide("STATIC").as_ptr(),
                null(),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                640,
                480,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                null_mut(),
            )
        };
        if parent.is_null() {
            return Err(io::Error::last_os_error().into());
        }
        let rail = match CommandRail::create(parent, &LEFT_RAIL) {
            Ok(rail) => rail,
            Err(error) => {
                // SAFETY: parent is the test-owned hidden HWND.
                unsafe { DestroyWindow(parent) };
                return Err(error.into());
            }
        };
        let result = (|| -> io::Result<()> {
            struct MemoryPaintSurface {
                dc: HDC,
                bitmap: HBITMAP,
                previous: HGDIOBJ,
            }

            impl MemoryPaintSurface {
                fn create(window: HWND, width: i32, height: i32) -> io::Result<Self> {
                    // SAFETY: window is live. The display DC is released before
                    // returning, while successful compatible objects transfer
                    // to this RAII owner.
                    unsafe {
                        let reference = GetDC(window);
                        if reference.is_null() {
                            return Err(io::Error::last_os_error());
                        }
                        let dc = CreateCompatibleDC(reference);
                        let bitmap = if dc.is_null() {
                            null_mut()
                        } else {
                            CreateCompatibleBitmap(reference, width, height)
                        };
                        ReleaseDC(window, reference);
                        if dc.is_null() || bitmap.is_null() {
                            if !bitmap.is_null() {
                                DeleteObject(bitmap);
                            }
                            if !dc.is_null() {
                                DeleteDC(dc);
                            }
                            return Err(io::Error::last_os_error());
                        }
                        let previous = SelectObject(dc, bitmap);
                        if previous.is_null() {
                            DeleteObject(bitmap);
                            DeleteDC(dc);
                            return Err(io::Error::last_os_error());
                        }
                        Ok(Self {
                            dc,
                            bitmap,
                            previous,
                        })
                    }
                }

                const fn dc(&self) -> HDC {
                    self.dc
                }
            }

            impl Drop for MemoryPaintSurface {
                fn drop(&mut self) {
                    // SAFETY: restore the exact original object before deleting
                    // the compatible bitmap and DC on every unwind/return path.
                    unsafe {
                        SelectObject(self.dc, self.previous);
                        DeleteObject(self.bitmap);
                        DeleteDC(self.dc);
                    }
                    self.dc = null_mut();
                    self.bitmap = null_mut();
                    self.previous = null_mut();
                }
            }

            fn checked_pixel(dc: HDC, x: i32, y: i32) -> u32 {
                // SAFETY: callers pass the live memory DC and a bounded point.
                let pixel = unsafe { GetPixel(dc, x, y) };
                assert_ne!(pixel, u32::MAX, "memory-surface GetPixel failed");
                pixel
            }

            fn focus_perimeter(dc: HDC, rect: RECT) -> Vec<u32> {
                let left = rect.left.saturating_add(3);
                let top = rect.top.saturating_add(3);
                let right = rect.right.saturating_sub(4);
                let bottom = rect.bottom.saturating_sub(4);
                let mut pixels = Vec::new();
                for x in left..=right {
                    pixels.push(checked_pixel(dc, x, top));
                    pixels.push(checked_pixel(dc, x, bottom));
                }
                for y in top.saturating_add(1)..bottom {
                    pixels.push(checked_pixel(dc, left, y));
                    pixels.push(checked_pixel(dc, right, y));
                }
                pixels
            }

            let dpi = BASE_DPI;
            let placements = calculate_command_rail_layout(
                &LEFT_RAIL,
                800,
                RailDensity::Comfortable.metrics(dpi),
            )
            .map_err(|error| io::Error::other(format!("rail layout failed: {error:?}")))?;
            rail.arrange(0, &placements, dpi);
            let apply = rail
                .command_hwnd(APPLY)
                .ok_or_else(|| io::Error::other("Apply button is missing"))?;
            // SAFETY: apply is a live child window created by the command rail.
            let apply_control_id = unsafe { GetDlgCtrlID(apply) };
            assert_eq!(apply_control_id, i32::from(APPLY));
            // SAFETY: apply is live and rect is writable for this query.
            let rect = unsafe {
                let mut rect = RECT::default();
                GetClientRect(apply, &mut rect);
                rect
            };
            let width = rect.right.saturating_sub(rect.left);
            let height = rect.bottom.saturating_sub(rect.top);
            let surface = MemoryPaintSurface::create(apply, width, height)?;
            let dc = surface.dc();
            let paint_result = (|| -> io::Result<()> {
                let sample_x = rect.left.saturating_add(4);
                let sample_y = rect.top.saturating_add(height / 2);
                let resources = AppearanceResources::create(GRAPHITE_DARK)?;
                let mut draw = DRAWITEMSTRUCT {
                    CtlType: ODT_BUTTON,
                    CtlID: apply_control_id as u32,
                    itemState: 0,
                    hwndItem: apply,
                    hDC: dc,
                    rcItem: rect,
                    ..DRAWITEMSTRUCT::default()
                };
                assert!(draw_owner_rail_button(
                    Some(&resources),
                    None,
                    dpi,
                    (&raw mut draw) as LPARAM,
                ));
                assert_eq!(checked_pixel(dc, 1, 1), GRAPHITE_DARK.control_normal);
                assert_eq!(checked_pixel(dc, 0, 1), GRAPHITE_DARK.control_outline);
                for (flags, outline) in [
                    (
                        windows_sys::Win32::UI::Controls::ODS_DISABLED,
                        GRAPHITE_DARK.disabled_outline,
                    ),
                    (ODS_DEFAULT, GRAPHITE_DARK.primary_normal),
                ] {
                    draw.itemState = flags;
                    assert!(draw_owner_rail_button(
                        Some(&resources),
                        None,
                        dpi,
                        (&raw mut draw) as LPARAM,
                    ));
                    assert_eq!(checked_pixel(dc, 0, 1), outline);
                }
                assert_eq!(checked_pixel(dc, 1, 1), GRAPHITE_DARK.primary_normal);
                let focus_before = focus_perimeter(dc, rect);

                draw.itemState = ODS_DEFAULT | ODS_FOCUS;
                assert!(draw_owner_rail_button(
                    Some(&resources),
                    None,
                    dpi,
                    (&raw mut draw) as LPARAM,
                ));
                let focus_after = focus_perimeter(dc, rect);
                assert_ne!(focus_after, focus_before, "focus perimeter was not drawn");
                assert!(
                    focus_after
                        .iter()
                        .all(|&pixel| pixel == GRAPHITE_DARK.changed_strong)
                );

                assert!(draw_owner_rail_button(
                    Some(&resources),
                    Some(apply),
                    dpi,
                    (&raw mut draw) as LPARAM,
                ));
                assert!(
                    focus_perimeter(dc, rect)
                        .iter()
                        .all(|&pixel| pixel == GRAPHITE_DARK.primary_text)
                );
                let primary_pixel = checked_pixel(dc, sample_x, sample_y);
                assert_eq!(primary_pixel, GRAPHITE_DARK.primary_normal);

                draw.itemState = ODS_DEFAULT | ODS_FOCUS | ODS_SELECTED;
                assert!(draw_owner_rail_button(
                    Some(&resources),
                    Some(apply),
                    dpi,
                    (&raw mut draw) as LPARAM,
                ));
                let pressed_pixel = checked_pixel(dc, sample_x, sample_y);
                assert_eq!(pressed_pixel, GRAPHITE_DARK.primary_pressed);

                draw.itemState = ODS_DEFAULT | ODS_FOCUS;
                assert!(draw_owner_rail_button(
                    Some(&resources),
                    None,
                    dpi,
                    (&raw mut draw) as LPARAM,
                ));
                let untargeted_pixel = checked_pixel(dc, sample_x, sample_y);
                assert_eq!(untargeted_pixel, GRAPHITE_DARK.control_normal);

                assert!(draw_owner_rail_button(
                    None,
                    Some(apply),
                    dpi,
                    (&raw mut draw) as LPARAM,
                ));
                let system_pixel = checked_pixel(dc, sample_x, sample_y);
                // SAFETY: COLOR_BTNFACE is the process-global system color used
                // by the system/Forced Colors button surface path.
                assert_eq!(system_pixel, unsafe { GetSysColor(COLOR_BTNFACE) });
                Ok(())
            })();
            drop(surface);
            paint_result
        })();
        rail.destroy();
        // SAFETY: parent is the test-owned hidden HWND after rail teardown.
        unsafe { DestroyWindow(parent) };
        result.map_err(Into::into)
    }

    #[test]
    fn native_status_controls_use_ellipsized_statics_and_accessible_cancel_button()
    -> Result<(), Box<dyn std::error::Error>> {
        // SAFETY: null requests the current process module.
        let instance = unsafe { GetModuleHandleW(null()) };
        let class = wide("STATIC");
        // SAFETY: the system STATIC class and current module remain valid for
        // this hidden top-level test window.
        let parent = unsafe {
            CreateWindowExW(
                0,
                class.as_ptr(),
                null(),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                640,
                480,
                null_mut(),
                null_mut(),
                instance,
                null_mut(),
            )
        };
        if parent.is_null() {
            return Err(io::Error::last_os_error().into());
        }
        let result = (|| -> io::Result<()> {
            let (status_message, status_count, cancel) = create_status_controls(parent)?;
            for status in [status_message, status_count] {
                // SAFETY: status is a live native STATIC and GWL_STYLE is a
                // pointer-free value query.
                let style = unsafe { GetWindowLongPtrW(status, GWL_STYLE) } as u32;
                assert_eq!(style & SS_NOPREFIX, SS_NOPREFIX);
                assert_eq!(style & SS_ENDELLIPSIS, SS_ENDELLIPSIS);
                assert_eq!(style & SS_SUNKEN, 0);
            }
            // SAFETY: cancel is a live standard BUTTON and GWL_STYLE is a
            // pointer-free value query.
            let cancel_style = unsafe { GetWindowLongPtrW(cancel, GWL_STYLE) } as u32;
            assert_ne!(cancel_style & WS_TABSTOP, 0);
            assert_eq!(cancel_style & WS_VISIBLE, 0);
            assert_eq!(window_text(cancel)?, STATUS_CANCEL_LABEL);
            // SAFETY: cancel remains live and the enabled query has no pointers.
            assert_eq!(unsafe { IsWindowEnabled(cancel) }, 0);
            assert!(!worker::import_cancel_control_ready(parent, cancel));
            assert!(worker::import_status_control_owned(parent, status_message));
            assert!(!worker::import_status_control_owned(parent, status_count));
            assert!(!worker::import_status_control_visible(
                parent,
                status_message
            ));
            // SAFETY: these test-owned HWNDs remain live until the enclosing
            // scope destroys their parent; a visible parent is needed for the
            // same effective visibility query used by the production latch.
            unsafe {
                ShowWindow(parent, SW_SHOW);
                ShowWindow(status_message, SW_SHOW);
                EnableWindow(cancel, 1);
                ShowWindow(cancel, SW_SHOW);
            }
            assert!(!worker::import_status_control_visible(
                parent,
                status_message
            ));
            // SAFETY: this owned status child is placed inside the visible
            // client before it can qualify native text feedback.
            assert_ne!(
                // SAFETY: status_message is a live child owned by this test.
                unsafe {
                    SetWindowPos(status_message, null_mut(), 10, 50, 200, 25, SWP_NOACTIVATE)
                },
                0
            );
            assert!(worker::import_status_control_visible(
                parent,
                status_message
            ));
            assert!(!worker::import_cancel_control_ready(parent, cancel));
            // SAFETY: the test-owned child gets its first actionable rectangle,
            // as the production layout does after its posted callback.
            assert_ne!(
                // SAFETY: cancel is a live child HWND and this call only places
                // its test-owned rectangle inside the visible parent.
                unsafe { SetWindowPos(cancel, null_mut(), 10, 10, 70, 30, SWP_NOACTIVATE) },
                0
            );
            assert!(worker::import_cancel_control_ready(parent, cancel));
            let directory = tempfile::tempdir()?;
            let mut state = AppState::new(initialize_safe_runtime_at(directory.path())?);
            state.cancel_worker = cancel;
            state.import_feedback_phase = Some(ImportFeedbackPhase::Reading {
                session_id: 1,
                revision: state.revision(),
            });
            worker::record_import_feedback_after_layout(parent, &mut state);
            assert_eq!(state.icon_status_value(35), Some(0));
            state.import_feedback_phase = Some(ImportFeedbackPhase::Admitting {
                revision: state.revision(),
                worker_id: std::thread::current().id(),
            });
            worker::record_import_feedback_after_layout(parent, &mut state);
            assert_eq!(state.icon_status_value(35), Some(0));
            let release = install_controlled_admission_worker(
                &mut state,
                AdmissionProgressPhase::SelectingMode,
            );
            let worker_id = state
                .admission_worker
                .as_ref()
                .ok_or_else(|| io::Error::other("controlled admission worker missing"))?
                .handle
                .thread()
                .id();
            worker::record_import_feedback_after_layout(parent, &mut state);
            assert_eq!(state.icon_status_value(35), Some(0));
            state.import_feedback_phase = Some(ImportFeedbackPhase::Admitting {
                revision: state.revision(),
                worker_id,
            });
            worker::record_import_feedback_after_layout(parent, &mut state);
            assert!(state.icon_status_value(35).is_some_and(|tick| tick > 0));
            assert!(state.import_feedback_phase.is_none());
            release
                .send(())
                .map_err(|_| io::Error::other("controlled admission worker release failed"))?;
            state
                .admission_worker
                .take()
                .ok_or_else(|| io::Error::other("controlled admission worker missing"))?
                .handle
                .join()
                .map_err(|_| io::Error::other("controlled admission worker join failed"))?;
            assert!(!worker::import_cancel_control_ready(parent, status_message));
            assert!(!worker::import_cancel_control_ready(status_message, cancel));
            assert!(!worker::import_cancel_control_ready(null_mut(), cancel));
            // SAFETY: a positive but off-client rectangle cannot be clicked
            // through the owner and must not qualify as available feedback.
            assert_ne!(
                // SAFETY: cancel remains a live child HWND and its new rectangle
                // is used only for this off-client visibility test.
                unsafe { SetWindowPos(cancel, null_mut(), 700, 10, 70, 30, SWP_NOACTIVATE) },
                0
            );
            assert!(!worker::import_cancel_control_ready(parent, cancel));
            assert_ne!(
                // SAFETY: cancel remains a live child HWND and is restored to
                // its test-owned rectangle inside the visible parent.
                unsafe { SetWindowPos(cancel, null_mut(), 10, 10, 70, 30, SWP_NOACTIVATE) },
                0
            );
            // SAFETY: the live test button remains owned through both state
            // changes and is restored to hidden/disabled before teardown.
            unsafe { EnableWindow(cancel, 0) };
            assert!(!worker::import_cancel_control_ready(parent, cancel));
            // SAFETY: cancel is still a live test-owned child HWND; the test
            // checks visibility after hiding it and then disables it again.
            unsafe {
                EnableWindow(cancel, 1);
                ShowWindow(cancel, SW_HIDE);
            }
            assert!(!worker::import_cancel_control_ready(parent, cancel));
            // SAFETY: cancel remains a live test-owned child HWND until the
            // parent is destroyed after this closure returns.
            unsafe { EnableWindow(cancel, 0) };
            Ok(())
        })();
        // SAFETY: parent is the test-owned HWND and destroys all child controls.
        unsafe { DestroyWindow(parent) };
        result.map_err(Into::into)
    }

    #[test]
    fn owner_draw_menu_restores_the_callers_dc_state() -> Result<(), Box<dyn std::error::Error>> {
        struct TestMemoryDc(HDC);

        impl TestMemoryDc {
            fn create() -> io::Result<Self> {
                // SAFETY: a null reference creates a display-compatible memory
                // DC whose ownership transfers directly into this wrapper.
                let dc = unsafe { CreateCompatibleDC(null_mut()) };
                (!dc.is_null())
                    .then_some(Self(dc))
                    .ok_or_else(io::Error::last_os_error)
            }

            const fn as_raw(&self) -> HDC {
                self.0
            }
        }

        impl Drop for TestMemoryDc {
            fn drop(&mut self) {
                // SAFETY: this is the exact unselected memory DC owned by the
                // wrapper, and DeleteDC is called once on every exit path.
                unsafe { DeleteDC(self.0) };
                self.0 = null_mut();
            }
        }

        let menu = create_owner_draw_menu_for_test()?;
        let mut item = MENUITEMINFOW {
            cbSize: size_of::<MENUITEMINFOW>() as u32,
            fMask: MIIM_DATA,
            ..MENUITEMINFOW::default()
        };
        // SAFETY: menu is the live production owner-draw tree, position zero
        // exists, and item remains writable for this synchronous metadata query.
        if unsafe { GetMenuItemInfoW(menu.as_raw(), 0, 1, &mut item) } == 0 {
            return Err(io::Error::last_os_error().into());
        }
        assert_ne!(item.dwItemData, 0);

        let surface = TestMemoryDc::create()?;
        let dc = surface.as_raw();
        const SENTINEL_TEXT_COLOR: u32 = 0x0012_3456;
        // SAFETY: dc is the live test-owned memory DC. Both setters return the
        // previous state but the regression asserts the new sentinels.
        unsafe {
            SetTextColor(dc, SENTINEL_TEXT_COLOR);
            SetBkMode(dc, OPAQUE as i32);
        }
        // SAFETY: both queries read pointer-free attributes from the same live DC.
        let (text_color, background_mode) = unsafe { (GetTextColor(dc), GetBkMode(dc)) };
        assert_eq!(text_color, SENTINEL_TEXT_COLOR);
        assert_eq!(background_mode, OPAQUE as i32);

        let mut draw = DRAWITEMSTRUCT {
            CtlType: ODT_MENU,
            hDC: dc,
            rcItem: RECT {
                left: 0,
                top: 0,
                right: 240,
                bottom: 32,
            },
            itemData: item.dwItemData,
            ..DRAWITEMSTRUCT::default()
        };
        assert!(draw_owner_menu(
            None,
            null_mut(),
            null_mut(),
            BASE_DPI,
            (&raw mut draw) as LPARAM,
        ));
        // SAFETY: WM_DRAWITEM returned while the caller-owned DC remains live.
        let (text_color, background_mode) = unsafe { (GetTextColor(dc), GetBkMode(dc)) };
        assert_eq!(text_color, SENTINEL_TEXT_COLOR);
        assert_eq!(background_mode, OPAQUE as i32);
        Ok(())
    }

    fn verify_owner_menu_metadata_tree(menu: HMENU) -> io::Result<usize> {
        // SAFETY: menu is a live application-owned menu tree and this query
        // returns only its current item count.
        let count = unsafe { GetMenuItemCount(menu) };
        if count < 0 {
            return Err(io::Error::last_os_error());
        }
        let mut verified = 0_usize;
        for position in 0..count {
            let mut info = MENUITEMINFOW {
                cbSize: size_of::<MENUITEMINFOW>() as u32,
                fMask: MIIM_DATA | MIIM_FTYPE | MIIM_SUBMENU,
                ..MENUITEMINFOW::default()
            };
            // SAFETY: position is bounded by the queried count and info remains
            // writable for this synchronous menu metadata query.
            if unsafe {
                GetMenuItemInfoW(
                    menu,
                    u32::try_from(position).unwrap_or_default(),
                    1,
                    &mut info,
                )
            } == 0
            {
                return Err(io::Error::last_os_error());
            }
            if info.fType & MF_SEPARATOR != 0 {
                assert_ne!(info.fType & MF_OWNERDRAW, 0);
                assert!(owner_menu_is_separator(info.dwItemData));
                assert_eq!(
                    owner_menu_accessibility_label(info.dwItemData).as_deref(),
                    Some("")
                );
                verified = verified.saturating_add(1);
            } else {
                assert_ne!(info.fType & MF_OWNERDRAW, 0);
                let rendered = owner_menu_label(info.dwItemData)
                    .ok_or_else(|| io::Error::other("owner-draw item tag is invalid"))?;
                let accessible = owner_menu_accessibility_label(info.dwItemData)
                    .ok_or_else(|| io::Error::other("owner-draw accessibility text is invalid"))?;
                assert_eq!(accessible, rendered);
                verified = verified.saturating_add(1);
            }
            if !info.hSubMenu.is_null() {
                verified = verified.saturating_add(verify_owner_menu_metadata_tree(info.hSubMenu)?);
            }
        }
        Ok(verified)
    }

    #[test]
    fn owner_draw_accessibility_metadata_covers_the_complete_menu_tree()
    -> Result<(), Box<dyn std::error::Error>> {
        let menu = create_owner_draw_menu_for_test()?;
        let verified = verify_owner_menu_metadata_tree(menu.as_raw())?;
        assert_eq!(verified, menu.owner_data_len());
        assert!(verified > COMMAND_UI_SPECS.len());
        Ok(())
    }

    #[test]
    fn owner_draw_menu_exposes_msaa_names() -> Result<(), Box<dyn std::error::Error>> {
        struct TestOle;

        impl Drop for TestOle {
            fn drop(&mut self) {
                // SAFETY: this guard exists only after successful OleInitialize
                // and drops on the same native test thread.
                unsafe { OleUninitialize() };
            }
        }

        struct AccessibleMenuItemSnapshot {
            name: String,
            shortcut: String,
            role: i32,
            state: i32,
        }

        struct AccessibleMenuSnapshot {
            child_count: i32,
            items: Vec<AccessibleMenuItemSnapshot>,
        }

        fn menu_child(id: i32) -> VARIANT {
            VARIANT {
                Anonymous: VARIANT_0 {
                    Anonymous: std::mem::ManuallyDrop::new(VARIANT_0_0 {
                        vt: VT_I4,
                        Anonymous: VARIANT_0_0_0 { lVal: id },
                        ..VARIANT_0_0::default()
                    }),
                },
            }
        }

        // SAFETY: null is required and the same-thread TestOle guard balances
        // every successful OLE initialization result.
        let ole_status = unsafe { OleInitialize(null()) };
        if ole_status < 0 {
            return Err(io::Error::other(format!(
                "test OLE initialization failed: 0x{:08X}",
                ole_status as u32
            ))
            .into());
        }
        let _ole = TestOle;

        // SAFETY: the system STATIC class/current module remain live for this
        // hidden, process-owned accessibility test window.
        let owner = unsafe {
            CreateWindowExW(
                0,
                wide("STATIC").as_ptr(),
                null(),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                800,
                600,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                null_mut(),
            )
        };
        if owner.is_null() {
            return Err(io::Error::last_os_error().into());
        }
        let menu = create_owner_draw_menu_for_test()?;
        // Deliberately vary two top-level states so the MSAA proxy must expose
        // more than owner-draw text. These changes affect only the hidden test.
        // SAFETY: menu is the live unattached test tree and both positions are
        // bounded by its six known root items.
        let state_results = unsafe {
            (
                EnableMenuItem(menu.as_raw(), 0, MF_BYPOSITION | MF_GRAYED),
                CheckMenuItem(menu.as_raw(), 1, MF_BYPOSITION | MF_CHECKED),
            )
        };
        assert_ne!(state_results.0, -1);
        assert_ne!(state_results.1, u32::MAX);
        let attached = menu.attach(owner)?;
        let result = (|| -> Result<AccessibleMenuSnapshot, Box<dyn std::error::Error>> {
            let mut raw = null_mut();
            // SAFETY: owner has a live attached menu; the requested interface
            // IID and output slot follow AccessibleObjectFromWindow's contract.
            let accessible = unsafe {
                AccessibleObjectFromWindow(
                    ::windows::Win32::Foundation::HWND(owner),
                    OBJID_MENU as u32,
                    &IAccessible::IID,
                    &mut raw,
                )?;
                IAccessible::from_raw(raw)
            };
            // SAFETY: accessible is the live in-process standard menu object
            // and each scalar CHILDID is bounded by its reported child count.
            let snapshot = unsafe {
                let child_count = accessible.accChildCount()?;
                let mut items = Vec::with_capacity(usize::try_from(child_count)?);
                for id in 1..=child_count {
                    let child = menu_child(id);
                    let role = accessible.get_accRole(&child)?;
                    let state = accessible.get_accState(&child)?;
                    items.push(AccessibleMenuItemSnapshot {
                        name: accessible.get_accName(&child)?.display().to_string(),
                        shortcut: accessible
                            .get_accKeyboardShortcut(&child)?
                            .display()
                            .to_string(),
                        role: role.Anonymous.Anonymous.Anonymous.lVal,
                        state: state.Anonymous.Anonymous.Anonymous.lVal,
                    });
                }
                AccessibleMenuSnapshot { child_count, items }
            };
            Ok(snapshot)
        })();
        // SAFETY: detach the exact attached menu before destroying both the
        // native handle and its test window. Metadata remains live until then.
        unsafe {
            SetMenu(owner, null_mut());
            DestroyMenu(attached.handle);
            DestroyWindow(owner);
        }
        drop(attached.owner_data);
        let snapshot = result?;
        assert_eq!(snapshot.child_count, 6);
        let expected = [
            ("파일(F)", "Alt+f"),
            ("편집(E)", "Alt+e"),
            ("보기(V)", "Alt+v"),
            ("변환(T)", "Alt+t"),
            ("복구(R)", "Alt+r"),
            ("도움말(H)", "Alt+h"),
        ];
        for (item, (name, shortcut)) in snapshot.items.iter().zip(expected) {
            assert_eq!(item.name, name);
            assert_eq!(item.shortcut, shortcut);
            assert_eq!(item.role, ROLE_SYSTEM_MENUITEM as i32);
            assert_ne!(item.state & STATE_SYSTEM_HASPOPUP as i32, 0);
        }
        assert_ne!(snapshot.items[0].state & STATE_SYSTEM_UNAVAILABLE as i32, 0);
        assert_ne!(snapshot.items[1].state & STATE_SYSTEM_CHECKED as i32, 0);
        Ok(())
    }

    #[derive(Debug, Eq, PartialEq)]
    struct AccessiblePopupLeafSnapshot {
        name: String,
        role: i32,
        state: i32,
    }

    #[derive(Debug, Eq, PartialEq)]
    struct UiAutomationElementSnapshot {
        name: String,
        control_type: i32,
        is_enabled: bool,
        is_control_element: bool,
        is_content_element: bool,
        is_offscreen: bool,
    }

    #[derive(Debug, Eq, PartialEq)]
    struct UiAutomationPopupLeafSnapshot {
        element: UiAutomationElementSnapshot,
        has_invoke_pattern: bool,
        toggle_state: Option<i32>,
        selection_item_selected: Option<bool>,
    }

    #[derive(Debug)]
    struct AccessiblePopupSnapshot {
        popup_role: i32,
        child_count: i32,
        leaf: AccessiblePopupLeafSnapshot,
        uia_root: UiAutomationElementSnapshot,
        uia_leaf: UiAutomationPopupLeafSnapshot,
    }

    fn accessible_child_variant(id: i32) -> VARIANT {
        VARIANT {
            Anonymous: VARIANT_0 {
                Anonymous: std::mem::ManuallyDrop::new(VARIANT_0_0 {
                    vt: VT_I4,
                    Anonymous: VARIANT_0_0_0 { lVal: id },
                    ..VARIANT_0_0::default()
                }),
            },
        }
    }

    fn accessible_popup_snapshot(
        owner_value: usize,
        ui_thread_id: u32,
        process_id: u32,
        popup_context: &'static str,
        expected_leaf_name: String,
    ) -> io::Result<AccessiblePopupSnapshot> {
        use std::time::{Duration, Instant};

        struct ClientCom;

        impl Drop for ClientCom {
            fn drop(&mut self) {
                // SAFETY: this guard exists only after successful CoInitializeEx
                // and drops on the same dedicated MTA client thread.
                unsafe { CoUninitialize() };
            }
        }

        struct CancelPopupOnDrop {
            owner: HWND,
            armed: bool,
        }

        impl CancelPopupOnDrop {
            fn cancel(&mut self) -> io::Result<()> {
                // SAFETY: this carries no pointers and targets only the exact
                // source-bound production owner supplied by the UI thread.
                if unsafe { PostMessageW(self.owner, WM_CANCELMODE, 0, 0) } == 0 {
                    return Err(io::Error::last_os_error());
                }
                self.armed = false;
                Ok(())
            }
        }

        impl Drop for CancelPopupOnDrop {
            fn drop(&mut self) {
                if !self.armed {
                    return;
                }
                // SAFETY: this carries no pointers and targets only the exact
                // source-bound production owner supplied by the UI thread.
                unsafe { PostMessageW(self.owner, WM_CANCELMODE, 0, 0) };
            }
        }

        let owner = owner_value as HWND;
        let mut cancel = CancelPopupOnDrop { owner, armed: true };
        // SAFETY: None is the required reserved value and ClientCom balances
        // every successful result on this same dedicated client thread.
        let com_status = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if com_status.is_err() {
            return Err(io::Error::other(format!(
                "accessibility-client MTA initialization failed: 0x{:08X}",
                com_status.0 as u32
            )));
        }
        let com = ClientCom;
        let popup_class = wide("#32768");
        // Each of the six owner/native popup probes has independent bounded
        // discovery and UIA-materialization phases inside the outer watchdog.
        let popup_deadline = Instant::now() + Duration::from_secs(3);
        let popup = loop {
            let mut previous = null_mut();
            let mut matched = None;
            loop {
                // SAFETY: null parent searches top-level windows, previous is
                // either null or the prior result, and class is terminated.
                let candidate =
                    unsafe { FindWindowExW(null_mut(), previous, popup_class.as_ptr(), null()) };
                if candidate.is_null() {
                    break;
                }
                let mut candidate_process = 0_u32;
                // SAFETY: candidate is the system-enumerated HWND and the
                // process output remains writable for this scalar query.
                let candidate_thread =
                    unsafe { GetWindowThreadProcessId(candidate, &mut candidate_process) };
                // SAFETY: candidate is the live system-enumerated HWND and this
                // scalar visibility query retains no handle or caller storage.
                let candidate_visible = unsafe { IsWindowVisible(candidate) } != 0;
                if candidate_thread == ui_thread_id
                    && candidate_process == process_id
                    && candidate_visible
                {
                    matched = Some(candidate);
                    break;
                }
                previous = candidate;
            }
            if let Some(popup) = matched {
                break popup;
            }
            if Instant::now() >= popup_deadline {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    format!(
                        "the exact UI-thread #32768 {popup_context} popup did not appear before the deadline"
                    ),
                ));
            }
            thread::sleep(Duration::from_millis(10));
        };

        let snapshot = (|| -> io::Result<AccessiblePopupSnapshot> {
            let mut raw = null_mut();
            // SAFETY: popup is the exact live #32768 HWND owned by the
            // source-bound UI thread. IID/output storage follow
            // AccessibleObjectFromWindow.
            let accessible = unsafe {
                AccessibleObjectFromWindow(
                    ::windows::Win32::Foundation::HWND(popup),
                    OBJID_CLIENT as u32,
                    &IAccessible::IID,
                    &mut raw,
                )
                .map_err(io::Error::other)?;
                IAccessible::from_raw(raw)
            };
            // SAFETY: the popup remains live until the checked cancellation
            // after this closure. MSAA scalar CHILDIDs are bounded by its
            // reported count. UIA is created in this MTA, reads the exact popup
            // HWND, and only inspects current properties and pattern presence.
            unsafe {
                let self_child = accessible_child_variant(CHILDID_SELF as i32);
                let popup_role = accessible
                    .get_accRole(&self_child)
                    .map_err(io::Error::other)?
                    .Anonymous
                    .Anonymous
                    .Anonymous
                    .lVal;
                let child_count = accessible.accChildCount().map_err(io::Error::other)?;
                let mut exposed_names = Vec::new();
                let mut matched_msaa = None;
                for id in 1..=child_count {
                    let child = accessible_child_variant(id);
                    let Ok(name) = accessible.get_accName(&child) else {
                        continue;
                    };
                    let name = name.display().to_string();
                    exposed_names.push(name.clone());
                    if name != expected_leaf_name {
                        continue;
                    }
                    let role = accessible
                        .get_accRole(&child)
                        .map_err(io::Error::other)?
                        .Anonymous
                        .Anonymous
                        .Anonymous
                        .lVal;
                    let state = accessible
                        .get_accState(&child)
                        .map_err(io::Error::other)?
                        .Anonymous
                        .Anonymous
                        .Anonymous
                        .lVal;
                    matched_msaa = Some(AccessiblePopupLeafSnapshot { name, role, state });
                    break;
                }
                let leaf = matched_msaa.ok_or_else(|| {
                    io::Error::other(format!(
                        "the live {popup_context} popup exposed no {expected_leaf_name:?} MSAA leaf; role={popup_role}, child_count={child_count}, names={exposed_names:?}"
                    ))
                })?;

                let uia: IUIAutomation =
                    CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)
                        .map_err(io::Error::other)?;
                let snapshot_element = |element: &IUIAutomationElement| -> io::Result<_> {
                    Ok(UiAutomationElementSnapshot {
                        name: element
                            .CurrentName()
                            .map_err(io::Error::other)?
                            .display()
                            .to_string(),
                        control_type: element.CurrentControlType().map_err(io::Error::other)?.0,
                        is_enabled: element
                            .CurrentIsEnabled()
                            .map_err(io::Error::other)?
                            .as_bool(),
                        is_control_element: element
                            .CurrentIsControlElement()
                            .map_err(io::Error::other)?
                            .as_bool(),
                        is_content_element: element
                            .CurrentIsContentElement()
                            .map_err(io::Error::other)?
                            .as_bool(),
                        is_offscreen: element
                            .CurrentIsOffscreen()
                            .map_err(io::Error::other)?
                            .as_bool(),
                    })
                };
                let control_view = uia.ControlViewCondition().map_err(io::Error::other)?;
                let name_value = VARIANT::from(expected_leaf_name.as_str());
                let name_condition = uia
                    .CreatePropertyCondition(UIA_NamePropertyId, &name_value)
                    .map_err(io::Error::other)?;
                let type_value = VARIANT::from(UIA_MenuItemControlTypeId.0);
                let type_condition = uia
                    .CreatePropertyCondition(UIA_ControlTypePropertyId, &type_value)
                    .map_err(io::Error::other)?;
                let named_menu_item = uia
                    .CreateAndCondition(&name_condition, &type_condition)
                    .map_err(io::Error::other)?;
                let control_view_menu_item = uia
                    .CreateAndCondition(&control_view, &named_menu_item)
                    .map_err(io::Error::other)?;
                let uia_deadline = Instant::now() + Duration::from_secs(3);
                let (uia_root_snapshot, uia_leaf) = loop {
                    let observation = (|| -> io::Result<_> {
                        let root = uia
                            .ElementFromHandle(::windows::Win32::Foundation::HWND(popup))
                            .map_err(io::Error::other)?;
                        let root_snapshot = snapshot_element(&root)?;
                        if root_snapshot.control_type != UIA_MenuControlTypeId.0 {
                            return Ok((root_snapshot, 0, None));
                        }
                        let matches = root
                            .FindAll(TreeScope_Descendants, &control_view_menu_item)
                            .map_err(io::Error::other)?;
                        let match_count = matches.Length().map_err(io::Error::other)?;
                        let leaf = if match_count == 1 {
                            Some(matches.GetElement(0).map_err(io::Error::other)?)
                        } else {
                            None
                        };
                        Ok((root_snapshot, match_count, leaf))
                    })();
                    let last_uia_observation = match observation {
                        Ok((root_snapshot, 1, Some(leaf))) => break (root_snapshot, leaf),
                        Ok((root_snapshot, match_count, None)) => {
                            format!("root={root_snapshot:?}, matching_menu_items={match_count}")
                        }
                        Ok((root_snapshot, match_count, Some(_))) => format!(
                            "root={root_snapshot:?}, unexpected_matching_menu_items={match_count}"
                        ),
                        Err(error) => format!("query_error={error}"),
                    };
                    if Instant::now() >= uia_deadline {
                        return Err(io::Error::new(
                            io::ErrorKind::TimedOut,
                            format!(
                                "the live {popup_context} popup control view did not expose exactly one UIA MenuItem named {expected_leaf_name:?} before the deadline; last_observation={last_uia_observation}"
                            ),
                        ));
                    }
                    thread::sleep(Duration::from_millis(10));
                };
                let uia_leaf_element = snapshot_element(&uia_leaf)?;
                // GetCurrentPatternAs may succeed with a null interface for an
                // unsupported conditional pattern. windows-rs represents that
                // null conversion as Error(S_OK); only that case and the
                // documented UIA_E_NOTSUPPORTED mean pattern absence.
                let invoke_pattern = match uia_leaf
                    .GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
                {
                    Ok(pattern) => Some(pattern),
                    Err(error)
                        if error.code().is_ok() || error.code().0 == UIA_E_NOTSUPPORTED as i32 =>
                    {
                        None
                    }
                    Err(error) => return Err(io::Error::other(error)),
                };
                let toggle_pattern = match uia_leaf
                    .GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)
                {
                    Ok(pattern) => Some(pattern),
                    Err(error)
                        if error.code().is_ok() || error.code().0 == UIA_E_NOTSUPPORTED as i32 =>
                    {
                        None
                    }
                    Err(error) => return Err(io::Error::other(error)),
                };
                let selection_item_pattern = match uia_leaf
                    .GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(
                        UIA_SelectionItemPatternId,
                    ) {
                    Ok(pattern) => Some(pattern),
                    Err(error)
                        if error.code().is_ok() || error.code().0 == UIA_E_NOTSUPPORTED as i32 =>
                    {
                        None
                    }
                    Err(error) => return Err(io::Error::other(error)),
                };
                let toggle_state = toggle_pattern
                    .as_ref()
                    .map(|pattern| pattern.CurrentToggleState().map(|state| state.0))
                    .transpose()
                    .map_err(io::Error::other)?;
                let selection_item_selected = selection_item_pattern
                    .as_ref()
                    .map(|pattern| {
                        pattern
                            .CurrentIsSelected()
                            .map(|selected| selected.as_bool())
                    })
                    .transpose()
                    .map_err(io::Error::other)?;

                Ok(AccessiblePopupSnapshot {
                    popup_role,
                    child_count,
                    leaf,
                    uia_root: uia_root_snapshot,
                    uia_leaf: UiAutomationPopupLeafSnapshot {
                        element: uia_leaf_element,
                        has_invoke_pattern: invoke_pattern.is_some(),
                        toggle_state,
                        selection_item_selected,
                    },
                })
            }
        })();
        // Every MSAA/UIA interface, condition, element, and pattern was scoped
        // to the closure above and drops on this same MTA thread before COM is
        // uninitialized and the checked cancellation reaches the UI thread.
        drop(com);
        cancel.cancel()?;
        snapshot
    }

    fn track_accessible_popup(
        owner: HWND,
        popup: HMENU,
        owner_rect: RECT,
        ui_thread_id: u32,
        process_id: u32,
        popup_context: &'static str,
        expected_leaf_name: String,
    ) -> io::Result<AccessiblePopupSnapshot> {
        let owner_value = owner as usize;
        let client = thread::spawn(move || {
            accessible_popup_snapshot(
                owner_value,
                ui_thread_id,
                process_id,
                popup_context,
                expected_leaf_name,
            )
        });
        // SAFETY: popup and owner are live UI-thread-owned handles. The client
        // drops its IAccessible first and then closes this modal loop through a
        // checked WM_CANCELMODE post to the exact owner.
        let selected = unsafe {
            SetForegroundWindow(owner);
            TrackPopupMenuEx(
                popup,
                // Keep production menu notifications enabled so this probe
                // exercises deferred popup subclass installation. RETURNCMD
                // still prevents the popup from dispatching WM_COMMAND.
                TPM_LEFTALIGN | TPM_TOPALIGN | TPM_LEFTBUTTON | TPM_RETURNCMD,
                owner_rect.left.saturating_add(16),
                owner_rect.top.saturating_add(48),
                owner,
                null(),
            )
        };
        let snapshot = client
            .join()
            .map_err(|_| io::Error::other("accessibility-client thread panicked"))??;
        if selected != 0 {
            return Err(io::Error::other(format!(
                "{popup_context} popup accessibility probe selected command {selected} instead of cancelling"
            )));
        }
        Ok(snapshot)
    }

    #[derive(Debug)]
    struct ProductionPopupSnapshots {
        owner_value: usize,
        file: AccessiblePopupSnapshot,
        view: AccessiblePopupSnapshot,
        theme: AccessiblePopupSnapshot,
    }

    fn capture_production_popup_snapshots(
        journal_root: &Path,
        owner_draw: bool,
        expected_apply_name: &str,
        expected_full_path_name: &str,
    ) -> io::Result<ProductionPopupSnapshots> {
        application::with_production_popup_window_for_test(journal_root, owner_draw, |owner| {
            // SAFETY: owner is the live production test window. Its menu tree
            // remains UI-thread-owned through sequential tracking.
            let root_menu = unsafe { GetMenu(owner) };
            // SAFETY: root_menu is the live production menu and positions zero
            // and two are its File and View popup items.
            let (file_popup, view_popup) =
                unsafe { (GetSubMenu(root_menu, 0), GetSubMenu(root_menu, 2)) };
            let render_context = if owner_draw {
                "owner-draw"
            } else {
                "native-system"
            };
            if file_popup.is_null() || view_popup.is_null() {
                return Err(io::Error::other(format!(
                    "production {render_context} File or View popup is unavailable"
                )));
            }
            // SAFETY: view_popup and its child menus are retained by the live
            // production window. Scalar queries find the theme command group
            // independently of other View commands' positions.
            let theme_popup = unsafe {
                (0..GetMenuItemCount(view_popup))
                    .map(|index| GetSubMenu(view_popup, index))
                    .find(|popup| {
                        !popup.is_null()
                            && windows_sys::Win32::UI::WindowsAndMessaging::GetMenuState(
                                *popup,
                                u32::from(THEME_DARK),
                                MF_BYCOMMAND,
                            ) != u32::MAX
                    })
                    .unwrap_or(null_mut())
            };
            if theme_popup.is_null() {
                return Err(io::Error::other(format!(
                    "production {render_context} Theme submenu is unavailable"
                )));
            }
            let mut process_id = 0_u32;
            // SAFETY: owner is live and process_id is writable scalar storage.
            let ui_thread_id = unsafe { GetWindowThreadProcessId(owner, &mut process_id) };
            if ui_thread_id == 0 || process_id == 0 {
                return Err(io::Error::last_os_error());
            }
            let mut owner_rect = RECT::default();
            // SAFETY: owner is live and owner_rect is writable. No AppState
            // lease exists across foregrounding or popup tracking.
            if unsafe { GetWindowRect(owner, &mut owner_rect) } == 0 {
                return Err(io::Error::last_os_error());
            }
            let file = track_accessible_popup(
                owner,
                file_popup,
                owner_rect,
                ui_thread_id,
                process_id,
                "File",
                expected_apply_name.to_owned(),
            )?;
            let view = track_accessible_popup(
                owner,
                view_popup,
                owner_rect,
                ui_thread_id,
                process_id,
                "View",
                expected_full_path_name.to_owned(),
            )?;
            let theme = track_accessible_popup(
                owner,
                theme_popup,
                owner_rect,
                ui_thread_id,
                process_id,
                "Theme",
                "어둡게(D)".to_owned(),
            )?;
            Ok(ProductionPopupSnapshots {
                owner_value: owner as usize,
                file,
                view,
                theme,
            })
        })
    }

    fn verify_production_owner_draw_popups(
        journal_root: PathBuf,
    ) -> Result<(), Box<dyn std::error::Error>> {
        reset_popup_menu_test_counters();
        let expected_apply_name = command_menu_label(
            command_ui_spec(APPLY)
                .ok_or_else(|| io::Error::other("APPLY is absent from the command catalog"))?,
        );
        let expected_full_path_name =
            command_menu_label(command_ui_spec(SHOW_FULL_PATH).ok_or_else(|| {
                io::Error::other("SHOW_FULL_PATH is absent from the command catalog")
            })?);
        let ui = thread::spawn(move || {
            let owner_draw = capture_production_popup_snapshots(
                &journal_root,
                true,
                &expected_apply_name,
                &expected_full_path_name,
            )?;
            let native_system = capture_production_popup_snapshots(
                &journal_root,
                false,
                &expected_apply_name,
                &expected_full_path_name,
            )?;
            Ok::<_, io::Error>((owner_draw, native_system))
        });
        let (owner_draw, native_system) = ui
            .join()
            .map_err(|_| io::Error::other("popup UI thread panicked"))??;
        let (
            live_contexts,
            installed_contexts,
            destroyed_contexts,
            successful_paints,
            accepted_notifications,
        ) = popup_menu_test_counters();
        assert!(
            accepted_notifications >= 3,
            "accepted_notifications={accepted_notifications}"
        );
        assert_eq!(live_contexts, 0);
        assert_eq!(destroyed_contexts, installed_contexts);
        assert!(installed_contexts >= 2, "installed={installed_contexts}");
        assert!(
            successful_paints >= installed_contexts,
            "painted={successful_paints}, installed={installed_contexts}"
        );
        // SAFETY: the dedicated UI thread completed both production teardowns.
        // Neither exact returned HWND may still name a live window.
        let (owner_draw_live, native_system_live) = unsafe {
            (
                IsWindow(owner_draw.owner_value as HWND),
                IsWindow(native_system.owner_value as HWND),
            )
        };
        assert_eq!(owner_draw_live, 0);
        assert_eq!(native_system_live, 0);

        for (context, snapshot, native) in [
            ("File", &owner_draw.file, &native_system.file),
            ("View", &owner_draw.view, &native_system.view),
            ("Theme", &owner_draw.theme, &native_system.theme),
        ] {
            assert_eq!(snapshot.popup_role, ROLE_SYSTEM_MENUPOPUP as i32);
            assert!(snapshot.child_count > 0);
            assert_eq!(snapshot.leaf.role, ROLE_SYSTEM_MENUITEM as i32);
            assert_eq!(snapshot.uia_root.control_type, UIA_MenuControlTypeId.0);
            assert!(snapshot.uia_root.is_enabled, "{snapshot:#?}");
            assert!(snapshot.uia_root.is_control_element, "{snapshot:#?}");
            assert!(snapshot.uia_root.is_content_element, "{snapshot:#?}");
            assert!(!snapshot.uia_root.is_offscreen, "{snapshot:#?}");
            assert_eq!(
                snapshot.uia_leaf.element.control_type,
                UIA_MenuItemControlTypeId.0
            );
            assert!(
                snapshot.uia_leaf.element.is_control_element,
                "{snapshot:#?}"
            );
            assert!(
                snapshot.uia_leaf.element.is_content_element,
                "{snapshot:#?}"
            );
            assert!(!snapshot.uia_leaf.element.is_offscreen, "{snapshot:#?}");
            assert!(snapshot.uia_leaf.has_invoke_pattern, "{snapshot:#?}");
            assert_eq!(snapshot.leaf.name, snapshot.uia_leaf.element.name);
            assert_eq!(
                snapshot.leaf, native.leaf,
                "{context} owner-draw MSAA leaf diverged from the native-system baseline"
            );
            assert_eq!(
                snapshot.uia_root, native.uia_root,
                "{context} owner-draw UIA root diverged from the native-system baseline"
            );
            assert_eq!(
                snapshot.uia_leaf, native.uia_leaf,
                "{context} owner-draw UIA leaf or pattern availability diverged from the native-system baseline"
            );
        }
        let file = &owner_draw.file;
        assert_eq!(file.leaf.name, "변경 적용\tCtrl+S");
        assert_ne!(file.leaf.state & STATE_SYSTEM_UNAVAILABLE as i32, 0);
        assert!(!file.uia_leaf.element.is_enabled, "{file:#?}");

        for (name, snapshot) in [
            ("현재 전체 경로", &owner_draw.view),
            ("어둡게(D)", &owner_draw.theme),
        ] {
            assert_eq!(snapshot.leaf.name, name);
            assert_ne!(snapshot.leaf.state & STATE_SYSTEM_CHECKED as i32, 0);
            assert!(snapshot.uia_leaf.element.is_enabled, "{snapshot:#?}");
            if let Some(toggle_state) = snapshot.uia_leaf.toggle_state {
                assert_eq!(toggle_state, ToggleState_On.0, "{snapshot:#?}");
            }
            if let Some(selected) = snapshot.uia_leaf.selection_item_selected {
                assert!(selected, "{snapshot:#?}");
            }
        }
        Ok(())
    }

    #[test]
    fn production_owner_draw_popups_expose_command_states_through_msaa_and_uia()
    -> Result<(), Box<dyn std::error::Error>> {
        use std::time::{Duration, Instant};

        struct PopupTestChild(std::process::Child);

        impl Drop for PopupTestChild {
            fn drop(&mut self) {
                if !matches!(self.0.try_wait(), Ok(Some(_))) {
                    let _killed = self.0.kill();
                    let _waited = self.0.wait();
                }
            }
        }

        const CHILD_MODE: &str = "DARKRENAMER_TEST_POPUP_ACCESSIBILITY_CHILD";
        const CHILD_ROOT: &str = "DARKRENAMER_TEST_POPUP_ACCESSIBILITY_ROOT";
        if env::var_os(CHILD_MODE).is_some() {
            let root = PathBuf::from(
                env::var_os(CHILD_ROOT)
                    .ok_or_else(|| io::Error::other("popup test child root is missing"))?,
            );
            let canonical_root = fs::canonicalize(&root)?;
            let canonical_temp = fs::canonicalize(env::temp_dir())?;
            if !canonical_root.starts_with(canonical_temp) {
                return Err(io::Error::other("popup test child root is outside temp").into());
            }
            return verify_production_owner_draw_popups(root);
        }

        let directory = tempfile::tempdir()?;
        let mut child = PopupTestChild(
            Command::new(std::env::current_exe()?)
                .arg("--exact")
                .arg("windows::tests::production_owner_draw_popups_expose_command_states_through_msaa_and_uia")
                .arg("--nocapture")
                .arg("--test-threads=1")
                .env(CHILD_MODE, "1")
                .env(CHILD_ROOT, directory.path())
                .spawn()?,
        );
        let deadline = Instant::now() + Duration::from_secs(45);
        loop {
            if let Some(status) = child.0.try_wait()? {
                if status.success() {
                    return Ok(());
                }
                return Err(io::Error::other(format!(
                    "popup accessibility child failed: {status}"
                ))
                .into());
            }
            if Instant::now() >= deadline {
                child.0.kill()?;
                let _status = child.0.wait()?;
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "popup accessibility child exceeded the 45-second deadline",
                )
                .into());
            }
            thread::sleep(Duration::from_millis(25));
        }
    }

    #[test]
    fn pending_menu_teardown_keeps_unattached_and_attached_ownership_distinct()
    -> Result<(), Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        let mut state = AppState::new(initialize_safe_runtime_at(directory.path())?);
        let pending = create_owner_draw_menu_for_test()?;
        let handle = pending.as_raw();
        state.pending_menu = Some(pending);

        let (attached, owner_data) = take_attached_menu_for_destroy(&mut state);
        assert!(attached.is_null());
        assert!(owner_data.is_empty());
        assert!(state.menu.is_null());
        assert_eq!(
            state.pending_menu.as_ref().map(OwnedMenu::as_raw),
            Some(handle)
        );

        drop(state);
        application::with_production_popup_window_for_test(directory.path(), true, |window| {
            let mut lease = try_app_state(window)
                .ok_or_else(|| io::Error::other("production menu state unavailable"))?;
            let state = lease.state_mut();
            let expected_attached = state.menu;
            let expected_metadata = state.menu_owner_data.len();
            assert!(!expected_attached.is_null());
            assert!(expected_metadata > 0);
            let pending = create_owner_draw_menu_for_test()?;
            let expected_pending = pending.as_raw();
            state.pending_menu = Some(pending);

            let (attached, metadata) = take_attached_menu_for_destroy(state);
            assert_eq!(attached, expected_attached);
            assert_eq!(metadata.len(), expected_metadata);
            assert!(state.menu.is_null());
            assert!(state.menu_owner_data.is_empty());
            assert_eq!(
                state.pending_menu.as_ref().map(OwnedMenu::as_raw),
                Some(expected_pending),
            );
            // Restore the extracted ownership for the production window guard's
            // normal teardown, keeping metadata live until native destruction.
            state.menu = attached;
            state.menu_owner_data = metadata;
            Ok(())
        })?;
        Ok(())
    }

    #[test]
    fn production_menu_tracks_custom_and_native_theme_transitions()
    -> Result<(), Box<dyn std::error::Error>> {
        fn assert_menu_mode(window: HWND, owner_draw: bool) -> io::Result<HMENU> {
            // SAFETY: window is the live production test owner and these calls
            // synchronously query its attached root menu and first item type.
            let menu = unsafe { GetMenu(window) };
            if menu.is_null() {
                return Err(io::Error::other("production menu is not attached"));
            }
            let mut info = MENUITEMINFOW {
                cbSize: size_of::<MENUITEMINFOW>() as u32,
                fMask: MIIM_FTYPE,
                ..MENUITEMINFOW::default()
            };
            // SAFETY: position zero is bounded by the production root menu and
            // info remains writable for the complete synchronous query.
            if unsafe { GetMenuItemInfoW(menu, 0, 1, &mut info) } == 0 {
                return Err(io::Error::last_os_error());
            }
            assert_eq!(info.fType & MF_OWNERDRAW != 0, owner_draw);
            let state = try_app_state(window)
                .ok_or_else(|| io::Error::other("production menu state is unavailable"))?;
            assert_eq!(state.state().owner_draw_menu, owner_draw);
            assert!(state.state().pending_menu.is_none());
            Ok(menu)
        }

        fn apply_test_appearance(
            window: HWND,
            appearance: UiAppearance,
            forced_colors: ForcedColorsState,
            system_theme: Option<ResolvedTheme>,
        ) -> io::Result<bool> {
            let mut state = try_app_state(window)
                .ok_or_else(|| io::Error::other("production menu state is unavailable"))?;
            state.state_mut().appearance = appearance;
            state.state_mut().forced_colors = forced_colors;
            state.state_mut().system_theme = system_theme;
            apply_native_appearance(window, state.state_mut())?;
            let pending = state.state().pending_menu.is_some();
            drop(state);
            if pending {
                // SAFETY: the production window is live and this pointer-free
                // private message completes the queued lease-free transition.
                unsafe { SendMessageW(window, WM_APP_MENU_REDRAW, 0, 0) };
            }
            Ok(pending)
        }

        let directory = tempfile::tempdir()?;
        application::with_production_popup_window_for_test(directory.path(), true, |window| {
            let dark_menu = assert_menu_mode(window, true)?;

            let light = UiAppearance {
                theme: AppThemeMode::Light,
                ..UiAppearance::default()
            };
            assert!(!apply_test_appearance(
                window,
                light,
                ForcedColorsState::Inactive,
                None,
            )?);
            assert_eq!(assert_menu_mode(window, true)?, dark_menu);

            assert!(apply_test_appearance(
                window,
                light,
                ForcedColorsState::ActiveOrUnknown,
                None,
            )?);
            let native_menu = assert_menu_mode(window, false)?;
            assert_ne!(native_menu, dark_menu);

            let system = UiAppearance::default();
            assert!(!apply_test_appearance(
                window,
                system,
                ForcedColorsState::Inactive,
                None,
            )?);
            assert_eq!(assert_menu_mode(window, false)?, native_menu);

            let dark = UiAppearance {
                theme: AppThemeMode::Dark,
                ..UiAppearance::default()
            };
            assert!(apply_test_appearance(
                window,
                dark,
                ForcedColorsState::Inactive,
                None,
            )?);
            assert_ne!(assert_menu_mode(window, true)?, native_menu);
            Ok(())
        })?;
        Ok(())
    }

    #[test]
    fn owner_draw_top_level_menu_fits_the_parity_width_at_two_hundred_percent()
    -> Result<(), Box<dyn std::error::Error>> {
        const DPI: u32 = 192;
        let class = wide("STATIC");
        // SAFETY: the system class/current module remain live for this hidden
        // measurement owner.
        let owner = unsafe {
            CreateWindowExW(
                0,
                class.as_ptr(),
                null(),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                scale_dip(INITIAL_WIDTH, DPI),
                scale_dip(INITIAL_HEIGHT, DPI),
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                null_mut(),
            )
        };
        if owner.is_null() {
            return Err(io::Error::last_os_error().into());
        }
        let menu = create_owner_draw_menu_for_test()?;
        let mut font = OwnedFont::default();
        let message_font = create_message_font(DPI);
        if message_font.is_null() {
            // SAFETY: owner is the test-owned hidden HWND.
            unsafe { DestroyWindow(owner) };
            return Err(io::Error::last_os_error().into());
        }
        font.replace(message_font);
        let mut total_width = 0_u32;
        let root_items = [
            "파일(&F)",
            "편집(&E)",
            "보기(&V)",
            "변환(&T)",
            "복구(&R)",
            "도움말(&H)",
        ];
        for position in 0..6_u32 {
            let mut info = MENUITEMINFOW {
                cbSize: size_of::<MENUITEMINFOW>() as u32,
                fMask: MIIM_DATA,
                ..MENUITEMINFOW::default()
            };
            // SAFETY: menu is live, position is one of its six root items, and
            // info remains writable for the synchronous query.
            if unsafe { GetMenuItemInfoW(menu.as_raw(), position, 1, &mut info) } == 0 {
                // SAFETY: owner is the test-owned hidden HWND.
                unsafe { DestroyWindow(owner) };
                return Err(io::Error::last_os_error().into());
            }
            let expected = root_items[usize::try_from(position).unwrap_or_default()];
            assert_eq!(owner_menu_label(info.dwItemData).as_deref(), Some(expected));
            assert_eq!(
                owner_menu_accessibility_label(info.dwItemData).as_deref(),
                Some(expected),
            );
            let mut measure = MEASUREITEMSTRUCT {
                CtlType: ODT_MENU,
                itemData: info.dwItemData,
                ..MEASUREITEMSTRUCT::default()
            };
            assert!(measure_owner_menu(
                owner,
                font.as_raw(),
                null_mut(),
                DPI,
                (&raw mut measure) as LPARAM,
            ));
            total_width = total_width.saturating_add(measure.itemWidth);
        }
        // SAFETY: owner is the test-owned hidden HWND.
        unsafe { DestroyWindow(owner) };
        let menu_budget = scale_dip(INITIAL_WIDTH.saturating_sub(80), DPI);
        assert!(
            total_width <= u32::try_from(menu_budget).unwrap_or(u32::MAX),
            "top-level menu measured {total_width}px for a {menu_budget}px content budget",
        );
        Ok(())
    }

    #[test]
    fn native_list_view_clips_siblings_and_is_placed_at_the_sibling_bottom()
    -> Result<(), Box<dyn std::error::Error>> {
        let controls = INITCOMMONCONTROLSEX {
            dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_LISTVIEW_CLASSES | ICC_WIN95_CLASSES,
        };
        // SAFETY: controls has its exact structure size and remains readable for
        // the synchronous common-controls initialization call.
        unsafe { InitCommonControlsEx(&controls) };
        let directory = tempfile::tempdir()?;
        let state = AppState::new(initialize_safe_runtime_at(directory.path())?);
        let class = wide("STATIC");
        // SAFETY: the system STATIC class and current module remain valid for
        // this hidden test owner.
        let parent = unsafe {
            CreateWindowExW(
                0,
                class.as_ptr(),
                null(),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                640,
                480,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                null_mut(),
            )
        };
        if parent.is_null() {
            return Err(io::Error::last_os_error().into());
        }
        let state_slot: *mut AppStateSlot = CallbackState::into_raw(state);
        // SAFETY: the hidden owner and UI-thread slot remain live until cleanup
        // clears publication and reclaims the slot below.
        unsafe { SetWindowLongPtrW(parent, GWLP_USERDATA, state_slot as isize) };
        let result = (|| -> io::Result<(u32, bool, bool)> {
            // SAFETY: the test owns the published slot and no callback lease is active.
            let mut state_lease = unsafe { CallbackState::try_lease(state_slot) }
                .ok_or_else(|| io::Error::other("test AppState lease is unavailable"))?;
            create_children(parent, state_lease.state_mut())?;
            let list_window = state_lease.state().list_window;
            // SAFETY: list_window is a live native control and the style query
            // retains no caller storage.
            let style = unsafe { GetWindowLongPtrW(list_window, GWL_STYLE) } as u32;
            drop(state_lease);

            // Put the ListView at the top first so creation order cannot make
            // the production z-order repair pass accidentally.
            // SAFETY: list_window is a live direct child and the flags alter
            // only sibling z-order without moving, resizing, or activating it.
            if unsafe {
                SetWindowPos(
                    list_window,
                    HWND_TOP,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                )
            } == 0
            {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: list_window is live and this non-owning query returns the
            // current bottom sibling without retaining state.
            let was_bottom = unsafe { GetWindow(list_window, GW_HWNDLAST) } == list_window;
            place_list_view_below_siblings(list_window)?;
            // SAFETY: same live-child z-order query after the repair.
            let is_bottom = unsafe { GetWindow(list_window, GW_HWNDLAST) } == list_window;
            Ok((style, was_bottom, is_bottom))
        })();
        // SAFETY: publication is cleared before parent teardown so child
        // callbacks cannot reach AppState during destruction.
        unsafe {
            SetWindowLongPtrW(parent, GWLP_USERDATA, 0);
            DestroyWindow(parent);
        }
        // SAFETY: no lease remains and publication has been cleared.
        let disposition = unsafe { CallbackState::request_reclaim(state_slot) };
        assert_eq!(disposition, ReclaimDisposition::Reclaimed);
        let (style, was_bottom, is_bottom) = result?;
        assert_ne!(style & WS_CLIPSIBLINGS, 0);
        assert_eq!(style & WS_BORDER, 0);
        assert!(
            !was_bottom,
            "test precondition must put the ListView above a sibling"
        );
        assert!(
            is_bottom,
            "ListView must remain behind every direct sibling"
        );
        Ok(())
    }

    #[test]
    fn empty_native_list_cancels_marquee_but_one_native_item_allows_it()
    -> Result<(), Box<dyn std::error::Error>> {
        let controls = INITCOMMONCONTROLSEX {
            dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_LISTVIEW_CLASSES | ICC_WIN95_CLASSES,
        };
        // SAFETY: controls has its exact structure size and remains readable for
        // the synchronous common-controls initialization call.
        unsafe { InitCommonControlsEx(&controls) };
        let class = wide("STATIC");
        // SAFETY: the system STATIC class and current module remain valid for
        // this hidden test owner.
        let parent = unsafe {
            CreateWindowExW(
                0,
                class.as_ptr(),
                null(),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                640,
                480,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                null_mut(),
            )
        };
        if parent.is_null() {
            return Err(io::Error::last_os_error().into());
        }
        let list_window = match child(parent, "SysListView32", "", LIST_ID as u16, LVS_REPORT) {
            Ok(list_window) => list_window,
            Err(error) => {
                // SAFETY: parent is the test-owned hidden HWND.
                unsafe { DestroyWindow(parent) };
                return Err(error.into());
            }
        };
        let mut notification = NMHDR {
            hwndFrom: list_window,
            idFrom: LIST_ID,
            code: LVN_MARQUEEBEGIN,
        };
        let mut row_text = wide("row");
        let mut row = LVITEMW {
            mask: LVIF_TEXT,
            iItem: 0,
            pszText: row_text.as_mut_ptr(),
            ..LVITEMW::default()
        };
        // SAFETY: list_window and both callback payloads stay live throughout
        // these synchronous messages; the inserted text buffer is writable and
        // terminated for the complete insertion call.
        let (empty_result, inserted, one_item_result, other_source_result) = unsafe {
            let empty_result = application::handle_list_marquee_begin(
                list_window,
                (&raw mut notification) as LPARAM,
            );
            let inserted = SendMessageW(list_window, LVM_INSERTITEMW, 0, (&raw mut row) as LPARAM);
            let one_item_result = application::handle_list_marquee_begin(
                list_window,
                (&raw mut notification) as LPARAM,
            );
            notification.hwndFrom = parent;
            let other_source_result = application::handle_list_marquee_begin(
                list_window,
                (&raw mut notification) as LPARAM,
            );
            (empty_result, inserted, one_item_result, other_source_result)
        };

        // SAFETY: parent is the test-owned hidden HWND and destroys its ListView.
        unsafe { DestroyWindow(parent) };
        assert_eq!(inserted, 0, "native fixture must contain exactly one item");
        assert_eq!(
            empty_result,
            Some(1),
            "empty ListView must reject marquee selection"
        );
        assert_eq!(
            one_item_result,
            Some(0),
            "nonempty ListView must retain marquee selection"
        );
        assert_eq!(
            other_source_result, None,
            "unrelated senders must not be intercepted"
        );
        Ok(())
    }

    #[test]
    fn list_view_routes_header_custom_draw_at_its_actual_notification_parent()
    -> Result<(), Box<dyn std::error::Error>> {
        let controls = INITCOMMONCONTROLSEX {
            dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_LISTVIEW_CLASSES | ICC_WIN95_CLASSES,
        };
        // SAFETY: controls has its exact structure size and remains readable for
        // the synchronous common-controls initialization call.
        unsafe { InitCommonControlsEx(&controls) };
        let directory = tempfile::tempdir()?;
        let state = AppState::new(initialize_safe_runtime_at(directory.path())?);
        let class = wide("STATIC");
        // SAFETY: the system STATIC class and current module remain valid for
        // this hidden test owner.
        let parent = unsafe {
            CreateWindowExW(
                0,
                class.as_ptr(),
                null(),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                640,
                480,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                null_mut(),
            )
        };
        if parent.is_null() {
            return Err(io::Error::last_os_error().into());
        }
        let state_slot: *mut AppStateSlot = CallbackState::into_raw(state);
        // SAFETY: the hidden owner and UI-thread slot remain live until the
        // paired cleanup below clears publication and reclaims the slot.
        unsafe { SetWindowLongPtrW(parent, GWLP_USERDATA, state_slot as isize) };
        let result = (|| -> io::Result<()> {
            // SAFETY: the test owns the published slot and no callback lease is active.
            let mut state_lease = unsafe { CallbackState::try_lease(state_slot) }
                .ok_or_else(|| io::Error::other("test AppState lease is unavailable"))?;
            let state = state_lease.state_mut();
            state.appearance.theme = AppThemeMode::Dark;
            state.forced_colors = ForcedColorsState::Inactive;
            state.system_theme = Some(ResolvedTheme::Dark);
            create_children(parent, state)?;
            let list_window = state.list_window;
            drop(state_lease);
            // SAFETY: the live report ListView owns one header child and returns
            // its borrowed HWND without retaining caller memory.
            let header = unsafe { SendMessageW(list_window, LVM_GETHEADER, 0, 0) } as HWND;
            if header.is_null() {
                return Err(io::Error::other("native ListView header is missing"));
            }
            // SAFETY: the live header owns a drawable client DC released below.
            let dc = unsafe { GetDC(header) };
            if dc.is_null() {
                return Err(io::Error::last_os_error());
            }
            let mut custom = NMCUSTOMDRAW::default();
            custom.hdr.hwndFrom = header;
            custom.hdr.code = NM_CUSTOMDRAW;
            custom.dwDrawStage = CDDS_PREPAINT;
            custom.hdc = dc;
            // SAFETY: list_window is the header's actual notification parent and
            // custom remains writable for the complete synchronous dispatch.
            let routed =
                unsafe { SendMessageW(list_window, WM_NOTIFY, 0, (&raw mut custom) as LPARAM) };
            assert_eq!(
                routed,
                (CDRF_NOTIFYITEMDRAW | CDRF_NOTIFYPOSTPAINT) as LRESULT
            );
            let guarded = {
                let _list_update = ProgrammaticListUpdateGuard::begin();
                // SAFETY: same live notification parent/payload. The guard must
                // delegate instead of constructing a shared AppState reference
                // during a synchronous programmatic update.
                unsafe { SendMessageW(list_window, WM_NOTIFY, 0, (&raw mut custom) as LPARAM) }
            };
            assert_eq!(guarded, 0);
            custom.dwDrawStage = CDDS_POSTPAINT;
            // SAFETY: same live notification parent and header DC for the
            // postpaint gutter pass.
            let postpaint =
                unsafe { SendMessageW(list_window, WM_NOTIFY, 0, (&raw mut custom) as LPARAM) };
            assert_eq!(postpaint, CDRF_DODEFAULT as LRESULT);
            // SAFETY: release the exact DC acquired from header above after all
            // synchronous paint-stage probes have completed.
            unsafe { ReleaseDC(header, dc) };
            Ok(())
        })();
        // SAFETY: publication is cleared before the hidden owner and its child
        // subclass are destroyed, preventing callbacks from reaching stale state.
        unsafe { SetWindowLongPtrW(parent, GWLP_USERDATA, 0) };
        // SAFETY: parent is the test-owned top-level HWND and destroys every
        // child after the state publication above was cleared.
        unsafe { DestroyWindow(parent) };
        // SAFETY: no lease remains and the test has cleared the slot publication.
        let disposition = unsafe { CallbackState::request_reclaim(state_slot) };
        assert_eq!(disposition, ReclaimDisposition::Reclaimed);
        result.map_err(Into::into)
    }

    #[test]
    fn native_input_prompt_preserves_standard_controls_ids_and_default_button()
    -> Result<(), Box<dyn std::error::Error>> {
        fn class_name(window: HWND) -> io::Result<String> {
            let mut buffer = [0_u16; 32];
            // SAFETY: window is live and buffer is writable for its full capacity.
            let copied = unsafe {
                GetClassNameW(
                    window,
                    buffer.as_mut_ptr(),
                    i32::try_from(buffer.len()).unwrap_or(i32::MAX),
                )
            };
            if copied == 0 {
                Err(io::Error::last_os_error())
            } else {
                Ok(String::from_utf16_lossy(&buffer[..copied as usize]))
            }
        }

        // SAFETY: the system STATIC class/current module remain live for this hidden owner.
        let parent = unsafe {
            CreateWindowExW(
                0,
                wide("STATIC").as_ptr(),
                null(),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                640,
                480,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                null_mut(),
            )
        };
        if parent.is_null() {
            return Err(io::Error::last_os_error().into());
        }
        let result = (|| -> io::Result<()> {
            let mut state = PromptState {
                read_only: false,
                spec: prompt_spec(
                    "테스트 입력",
                    "입력",
                    "첫째",
                    "둘째",
                    LegacyText::default(),
                    LegacyText::default(),
                    Some(PromptChoices {
                        label: "선택 방식",
                        items: vec!["선택"],
                    }),
                ),
                result: None,
                done: false,
                owner: parent,
                title: null_mut(),
                label_one: null_mut(),
                label_two: null_mut(),
                edit_one: null_mut(),
                edit_two: null_mut(),
                choice_label: null_mut(),
                combo: null_mut(),
                preview: null_mut(),
                preview_tone: crate::prompt_preview::PromptPreviewTone::Unchanged,
                preview_text: String::new(),
                preview_width: 0,
                separator: null_mut(),
                ok: null_mut(),
                cancel: null_mut(),
                font: OwnedFont::default(),
                appearance: PromptAppearance {
                    preference: UiAppearance::default(),
                    forced_colors: ForcedColorsState::Inactive,
                    system_theme: Some(ResolvedTheme::Light),
                },
                appearance_resources: None,
                creation_error: None,
                dpi: BASE_DPI,
            };
            create_prompt_children(parent, &mut state)?;

            for (control, expected_class, expected_id) in [
                (state.edit_one, "EDIT", 1004),
                (state.edit_two, "EDIT", 1005),
                (state.combo, "COMBOBOX", 1006),
                (state.ok, "BUTTON", IDOK),
                (state.cancel, "BUTTON", IDCANCEL),
            ] {
                assert!(class_name(control)?.eq_ignore_ascii_case(expected_class));
                // SAFETY: control is live and the integral ID query retains nothing.
                assert_eq!(unsafe { GetDlgCtrlID(control) }, expected_id);
            }
            for (control, expected_id) in [
                (state.title, 1001),
                (state.label_one, 1002),
                (state.label_two, 1003),
                (state.choice_label, 1007),
                (state.separator, 1010),
            ] {
                assert!(class_name(control)?.eq_ignore_ascii_case("STATIC"));
                // SAFETY: control is live and the integral ID query retains nothing.
                assert_eq!(unsafe { GetDlgCtrlID(control) }, expected_id);
            }

            assert_eq!(window_text(state.choice_label)?, "선택 방식");
            for (label, input) in [
                (state.label_one, state.edit_one),
                (state.label_two, state.edit_two),
                (state.choice_label, state.combo),
            ] {
                // SAFETY: both live siblings belong to this test's prompt.
                assert_eq!(unsafe { GetWindow(label, GW_HWNDNEXT) }, input);
            }

            // SAFETY: these live controls expose integral style values only.
            let edit_style = unsafe { GetWindowLongPtrW(state.edit_one, GWL_STYLE) } as u32;
            // SAFETY: same live style query for the standard combo box.
            let combo_style = unsafe { GetWindowLongPtrW(state.combo, GWL_STYLE) } as u32;
            // SAFETY: same live style query for the default push button.
            let ok_style = unsafe { GetWindowLongPtrW(state.ok, GWL_STYLE) } as u32;
            // SAFETY: same live style query for the ordinary cancel button.
            let cancel_style = unsafe { GetWindowLongPtrW(state.cancel, GWL_STYLE) } as u32;
            // SAFETY: same live style query for the owner-drawn footer separator.
            let separator_style = unsafe { GetWindowLongPtrW(state.separator, GWL_STYLE) } as u32;
            assert_ne!(edit_style & WS_TABSTOP, 0);
            assert_ne!(edit_style & ES_AUTOHSCROLL as u32, 0);
            assert_eq!(combo_style & 0b11, CBS_DROPDOWNLIST as u32);
            assert_ne!(combo_style & WS_TABSTOP, 0);
            assert_eq!(ok_style & BS_TYPEMASK as u32, BS_DEFPUSHBUTTON as u32);
            assert_ne!(ok_style & WS_TABSTOP, 0);
            assert_eq!(cancel_style & BS_TYPEMASK as u32, BS_PUSHBUTTON as u32);
            assert_ne!(cancel_style & WS_TABSTOP, 0);
            assert_eq!(separator_style & SS_TYPEMASK, SS_OWNERDRAW);

            assert_eq!(draw_custom_button(None, state.ok, state.dpi, 0), None);
            let invalid_separator = DRAWITEMSTRUCT {
                CtlType: ODT_BUTTON,
                hwndItem: state.separator,
                ..DRAWITEMSTRUCT::default()
            };
            assert!(!draw_owner_separator(
                None,
                state.separator,
                SeparatorSurface::Dialog,
                (&raw const invalid_separator) as LPARAM,
            ));
            Ok(())
        })();
        // SAFETY: parent is test-owned and destroys every prompt child.
        unsafe { DestroyWindow(parent) };
        result.map_err(Into::into)
    }

    #[test]
    fn native_empty_state_uses_direct_standard_controls_and_only_cta_is_focusable()
    -> Result<(), Box<dyn std::error::Error>> {
        // SAFETY: null requests the current process module.
        let instance = unsafe { GetModuleHandleW(null()) };
        let class = wide("STATIC");
        // SAFETY: the system class and current module remain valid for this
        // hidden top-level test window.
        let parent = unsafe {
            CreateWindowExW(
                0,
                class.as_ptr(),
                null(),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                640,
                480,
                null_mut(),
                null_mut(),
                instance,
                null_mut(),
            )
        };
        if parent.is_null() {
            return Err(io::Error::last_os_error().into());
        }
        let result = (|| -> io::Result<()> {
            let query = query_high_contrast_active();
            let forced_colors = ForcedColorsState::from_high_contrast_query(query);
            assert_eq!(
                forced_colors.custom_colors_enabled(),
                matches!(query, Some(false))
            );
            let (instruction, safety, add) = create_empty_state_controls(parent)?;
            for control in [instruction, safety, add] {
                // SAFETY: each control is a live direct child created above.
                assert_eq!(unsafe { GetParent(control) }, parent);
            }
            for text in [
                (instruction, EMPTY_STATE_INSTRUCTION),
                (
                    safety,
                    "‘변경 적용’을 누르기 전에는\r\n실제 파일을 수정하지 않습니다.",
                ),
                (add, EMPTY_STATE_ADD_LABEL),
            ] {
                assert_eq!(window_text(text.0)?, text.1);
            }
            // SAFETY: each HWND is live and GWL_STYLE is a pointer-free query.
            let instruction_style = unsafe { GetWindowLongPtrW(instruction, GWL_STYLE) } as u32;
            // SAFETY: same as above for the second STATIC.
            let safety_style = unsafe { GetWindowLongPtrW(safety, GWL_STYLE) } as u32;
            // SAFETY: same as above for the standard CTA BUTTON.
            let add_style = unsafe { GetWindowLongPtrW(add, GWL_STYLE) } as u32;
            assert_eq!(instruction_style & WS_TABSTOP, 0);
            assert_eq!(safety_style & WS_TABSTOP, 0);
            assert_eq!(instruction_style & SS_CENTERIMAGE, 0);
            assert_eq!(safety_style & SS_CENTERIMAGE, 0);
            assert_ne!(add_style & WS_TABSTOP, 0);
            assert_eq!(add_style & BS_FLAT as u32, 0);

            set_empty_state_controls(
                instruction,
                safety,
                add,
                EmptyStatePresentation::Unavailable,
                true,
            );
            for control in [instruction, safety, add] {
                // SAFETY: each HWND remains live and this reads integral style.
                let style = unsafe { GetWindowLongPtrW(control, GWL_STYLE) } as u32;
                assert_eq!(style & WS_VISIBLE, 0);
            }
            // SAFETY: add remains a live standard BUTTON.
            assert_eq!(unsafe { IsWindowEnabled(add) }, 0);

            set_empty_state_controls(
                instruction,
                safety,
                add,
                EmptyStatePresentation::ReadyToAdd,
                true,
            );
            for control in [instruction, safety, add] {
                // SAFETY: each HWND remains live and this reads integral style.
                let style = unsafe { GetWindowLongPtrW(control, GWL_STYLE) } as u32;
                assert_ne!(style & WS_VISIBLE, 0);
            }
            // SAFETY: add remains a live standard BUTTON.
            assert_ne!(unsafe { IsWindowEnabled(add) }, 0);

            set_empty_state_controls(
                instruction,
                safety,
                add,
                EmptyStatePresentation::ReadyToAdd,
                false,
            );
            // SAFETY: these live HWND style queries verify presentation only.
            let instruction_style = unsafe { GetWindowLongPtrW(instruction, GWL_STYLE) } as u32;
            // SAFETY: same live safety STATIC, intentionally hidden by preference.
            let safety_style = unsafe { GetWindowLongPtrW(safety, GWL_STYLE) } as u32;
            // SAFETY: same live CTA BUTTON, unaffected by the safety-copy toggle.
            let add_style = unsafe { GetWindowLongPtrW(add, GWL_STYLE) } as u32;
            assert_ne!(instruction_style & WS_VISIBLE, 0);
            assert_eq!(safety_style & WS_VISIBLE, 0);
            assert_ne!(add_style & WS_VISIBLE, 0);
            Ok(())
        })();
        // SAFETY: parent is the hidden test HWND and destroys all children.
        unsafe { DestroyWindow(parent) };
        result.map_err(Into::into)
    }

    #[test]
    fn native_drop_overlay_is_noninteractive_and_visible_only_during_drag()
    -> Result<(), Box<dyn std::error::Error>> {
        // SAFETY: null requests the current process module.
        let instance = unsafe { GetModuleHandleW(null()) };
        let class = wide("STATIC");
        // SAFETY: the system STATIC class/current module remain live.
        let parent = unsafe {
            CreateWindowExW(
                0,
                class.as_ptr(),
                null(),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                640,
                480,
                null_mut(),
                null_mut(),
                instance,
                null_mut(),
            )
        };
        if parent.is_null() {
            return Err(io::Error::last_os_error().into());
        }
        let result = (|| -> io::Result<()> {
            let overlay = create_drop_overlay(parent)?;
            // SAFETY: overlay is the live direct child created above.
            assert_eq!(unsafe { GetParent(overlay) }, parent);
            // SAFETY: style and ID queries carry no pointers.
            let style = unsafe { GetWindowLongPtrW(overlay, GWL_STYLE) } as u32;
            assert_eq!(style & WS_TABSTOP, 0);
            assert_eq!(style & SS_NOTIFY, 0);
            assert_eq!(style & SS_CENTERIMAGE, 0);
            // SAFETY: overlay was deliberately created without an ID.
            assert_eq!(unsafe { GetDlgCtrlID(overlay) }, 0);
            assert_eq!(style & WS_VISIBLE, 0);

            for (presentation, text) in [
                (DropPresentation::Accepting, DROP_ACCEPTING_TEXT),
                (DropPresentation::Locked, DROP_LOCKED_TEXT),
                (DropPresentation::Unsupported, DROP_UNSUPPORTED_TEXT),
                (DropPresentation::Full, DROP_FULL_TEXT),
            ] {
                set_drop_overlay_control(overlay, presentation);
                assert_eq!(window_text(overlay)?, text);
                // SAFETY: overlay remains live and this reads integral style.
                let style = unsafe { GetWindowLongPtrW(overlay, GWL_STYLE) } as u32;
                assert_ne!(style & WS_VISIBLE, 0);
            }
            set_drop_overlay_control(overlay, DropPresentation::Inactive);
            assert_eq!(window_text(overlay)?, "");
            // SAFETY: overlay remains live and this reads integral style.
            let style = unsafe { GetWindowLongPtrW(overlay, GWL_STYLE) } as u32;
            assert_eq!(style & WS_VISIBLE, 0);
            Ok(())
        })();
        // SAFETY: parent destroys its overlay child.
        unsafe { DestroyWindow(parent) };
        result.map_err(Into::into)
    }

    #[test]
    fn native_empty_state_color_routing_uses_workspace_system_colors_only()
    -> Result<(), Box<dyn std::error::Error>> {
        let controls = INITCOMMONCONTROLSEX {
            dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_WIN95_CLASSES,
        };
        // SAFETY: controls has its exact size for synchronous initialization.
        unsafe { InitCommonControlsEx(&controls) };
        // SAFETY: null requests the current process module.
        let instance = unsafe { GetModuleHandleW(null()) };
        let class = wide("STATIC");
        // SAFETY: the system class/current module remain live for this hidden window.
        let parent = unsafe {
            CreateWindowExW(
                0,
                class.as_ptr(),
                null(),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                640,
                480,
                null_mut(),
                null_mut(),
                instance,
                null_mut(),
            )
        };
        if parent.is_null() {
            return Err(io::Error::last_os_error().into());
        }
        let rail = match CommandRail::create(parent, &LEFT_RAIL) {
            Ok(rail) => rail,
            Err(error) => {
                // SAFETY: parent is the hidden test window created above.
                unsafe { DestroyWindow(parent) };
                return Err(error.into());
            }
        };
        let result = (|| -> io::Result<()> {
            let (instruction, safety, _add) = create_empty_state_controls(parent)?;
            let (status, count, _cancel) = create_status_controls(parent)?;
            let drop_overlay = create_drop_overlay(parent)?;
            // SAFETY: parent is live and the returned DC is released below.
            let dc = unsafe { GetDC(parent) };
            if dc.is_null() {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: dc is live; sentinel colors make accidental mutation visible.
            unsafe {
                SetTextColor(dc, 0x0012_3456);
                SetBkColor(dc, 0x0065_4321);
            }
            for empty in [instruction, safety] {
                assert_eq!(
                    application::route_static_control_colors(
                        None,
                        instruction,
                        safety,
                        status,
                        count,
                        empty,
                        dc,
                    ),
                    // SAFETY: this is the cached system-owned workspace brush.
                    Some(unsafe { GetSysColorBrush(COLOR_WINDOW) })
                );
                // SAFETY: route wrote current system colors to the live DC.
                assert_eq!(unsafe { GetTextColor(dc) }, unsafe {
                    GetSysColor(COLOR_WINDOWTEXT)
                });
                // SAFETY: same live DC and current workspace background color.
                assert_eq!(unsafe { GetBkColor(dc) }, unsafe {
                    GetSysColor(COLOR_WINDOW)
                });
            }

            // SAFETY: this cached system brush is process-global and stays
            // live for the complete synchronous routing test.
            let custom_brush = unsafe { GetSysColorBrush(COLOR_WINDOW) };
            let custom = StaticControlColors {
                brush: custom_brush,
                text: GRAPHITE_DARK.text_primary,
                background: GRAPHITE_DARK.surface_status,
            };
            assert_eq!(
                application::route_static_control_colors(
                    Some(custom),
                    instruction,
                    safety,
                    status,
                    count,
                    status,
                    dc,
                ),
                Some(custom_brush)
            );
            // SAFETY: custom route wrote semantic values to the live DC.
            assert_eq!(unsafe { GetTextColor(dc) }, custom.text);
            // SAFETY: same live DC and semantic background.
            assert_eq!(unsafe { GetBkColor(dc) }, custom.background);

            for system_status in [status, count] {
                assert_eq!(
                    application::route_static_control_colors(
                        None,
                        instruction,
                        safety,
                        status,
                        count,
                        system_status,
                        dc,
                    ),
                    // SAFETY: this is the cached system-owned status brush.
                    Some(unsafe { GetSysColorBrush(COLOR_WINDOW) })
                );
                // SAFETY: route wrote current system colors to the live DC.
                assert_eq!(unsafe { GetTextColor(dc) }, unsafe {
                    GetSysColor(COLOR_WINDOWTEXT)
                });
                // SAFETY: same live DC and system status background color.
                assert_eq!(unsafe { GetBkColor(dc) }, unsafe {
                    GetSysColor(COLOR_WINDOW)
                });
            }

            for unrelated in [drop_overlay, rail.separator_windows()[0]] {
                assert_eq!(
                    application::route_static_control_colors(
                        None,
                        instruction,
                        safety,
                        status,
                        count,
                        unrelated,
                        dc,
                    ),
                    None
                );
            }
            // SAFETY: dc came from this exact parent and is released once.
            unsafe { ReleaseDC(parent, dc) };
            Ok(())
        })();
        rail.destroy();
        // SAFETY: parent is the hidden test HWND and destroys remaining children.
        unsafe { DestroyWindow(parent) };
        result.map_err(Into::into)
    }

    fn verify_native_command_rails_at_dpi(
        instance: windows_sys::Win32::Foundation::HINSTANCE,
        dpi: u32,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let class = wide("STATIC");
        // SAFETY: the system STATIC class, current module, and null creation
        // parameter remain valid for this hidden top-level test window.
        let parent = unsafe {
            CreateWindowExW(
                0,
                class.as_ptr(),
                null(),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                1_000,
                1_000,
                null_mut(),
                null_mut(),
                instance,
                null_mut(),
            )
        };
        if parent.is_null() {
            return Err(io::Error::last_os_error().into());
        }

        let left = CommandRail::create(parent, &LEFT_RAIL)?;
        let right = match CommandRail::create(parent, &RIGHT_RAIL) {
            Ok(rail) => rail,
            Err(error) => {
                left.destroy();
                // SAFETY: parent is the hidden test window created above.
                unsafe { DestroyWindow(parent) };
                return Err(error.into());
            }
        };
        let message_font = create_message_font(dpi);
        let status_font = create_status_font(dpi);
        if message_font.is_null() || status_font.is_null() {
            left.destroy();
            right.destroy();
            // SAFETY: any non-null fonts and parent were created in this test.
            unsafe {
                if !message_font.is_null() {
                    DeleteObject(message_font);
                }
                if !status_font.is_null() {
                    DeleteObject(status_font);
                }
                DestroyWindow(parent);
            }
            return Err(io::Error::other("could not create native system fonts").into());
        }
        let measured = measure_font_metrics(parent, message_font, status_font, dpi);
        assert!(measured.button_text_width > 0);
        assert!(measured.button_text_height > 0);
        assert!(measured.status_text_height > 0);
        assert!(measured.empty_instruction_text_width > 0);
        assert!(measured.empty_instruction_text_height > 0);
        assert!(measured.empty_safety_text_width > 0);
        assert!(measured.empty_safety_text_height > 0);
        assert!(measured.empty_add_text_width > 0);
        assert!(measured.empty_add_text_height > 0);
        assert!(measured.drop_overlay_text_width > 0);
        assert!(measured.drop_overlay_text_height > 0);
        let metrics = measured.rail_metrics(RailDensity::Compact, dpi);
        let available_height =
            minimum_main_client_height(dpi, measured, RailDensityPreference::Automatic)
                .saturating_sub(measured.status_height(dpi));
        let left_placements = calculate_command_rail_layout(&LEFT_RAIL, available_height, metrics)
            .map_err(|error| io::Error::other(format!("test layout failed: {error:?}")))?;
        let right_placements =
            calculate_command_rail_layout(&RIGHT_RAIL, available_height, metrics)
                .map_err(|error| io::Error::other(format!("test layout failed: {error:?}")))?;
        assert_eq!(left.button_count(), 10);
        assert_eq!(right.button_count(), 9);
        assert_eq!(left.separator_windows().len(), 3);
        assert_eq!(right.separator_windows().len(), 3);

        let right_origin = metrics.rail_width + scale_dip(20, dpi);
        left.apply_font(message_font);
        right.apply_font(message_font);
        left.set_tab_stop(Some(0));
        right.set_tab_stop(Some(0));
        left.arrange(0, &left_placements, dpi);
        right.arrange(right_origin, &right_placements, dpi);

        let result = (|| -> io::Result<()> {
            let palette = semantic_palette(ResolvedTheme::Dark)
                .ok_or_else(|| io::Error::other("dark tooltip palette is missing"))?;
            apply_tooltip_appearance(left.tooltip_window(), Some(palette));
            // SAFETY: the rail-owned Tooltip remains live and both messages
            // return scalar colors without caller-owned pointer payloads.
            let (tooltip_background, tooltip_text) = unsafe {
                (
                    SendMessageW(left.tooltip_window(), TTM_GETTIPBKCOLOR, 0, 0) as u32,
                    SendMessageW(left.tooltip_window(), TTM_GETTIPTEXTCOLOR, 0, 0) as u32,
                )
            };
            assert_eq!(tooltip_background, palette.surface_panel);
            assert_eq!(tooltip_text, palette.text_primary);
            apply_tooltip_appearance(left.tooltip_window(), None);
            // SAFETY: the rail-owned Tooltip remains live and system color
            // queries plus TTM getters return only scalar COLORREF values.
            let (tooltip_background, tooltip_text, system_background, system_text) = unsafe {
                (
                    SendMessageW(left.tooltip_window(), TTM_GETTIPBKCOLOR, 0, 0) as u32,
                    SendMessageW(left.tooltip_window(), TTM_GETTIPTEXTCOLOR, 0, 0) as u32,
                    GetSysColor(COLOR_INFOBK),
                    GetSysColor(COLOR_INFOTEXT),
                )
            };
            assert_eq!(tooltip_background, system_background);
            assert_eq!(tooltip_text, system_text);

            let apply_rect = left.command_rect(APPLY)?;
            let apply_button = left
                .command_hwnd(APPLY)
                .ok_or_else(|| io::Error::other("Apply button is missing"))?;
            assert_eq!(apply_rect.left, 0);
            assert_eq!(apply_rect.right - apply_rect.left, metrics.rail_width);
            assert_eq!(left.active_apply_readiness_button(), None);
            assert_eq!(right.active_apply_readiness_button(), None);
            left.set_apply_readiness_visible(true);
            right.set_apply_readiness_visible(true);
            assert_eq!(left.active_apply_readiness_button(), Some(apply_button));
            assert_eq!(right.active_apply_readiness_button(), None);
            left.set_visible(false);
            assert_eq!(left.active_apply_readiness_button(), None);
            left.set_visible(true);
            assert_eq!(left.active_apply_readiness_button(), Some(apply_button));
            left.set_apply_readiness_visible(false);
            right.set_apply_readiness_visible(false);

            let mut actual_ids = Vec::with_capacity(19);
            for (rail, expected, origin_x) in [
                (&left, left_placements.as_slice(), 0),
                (&right, right_placements.as_slice(), right_origin),
            ] {
                for (index, placement) in expected.iter().enumerate() {
                    let button = rail
                        .command_hwnd(placement.command)
                        .ok_or_else(|| io::Error::other("native command button is missing"))?;
                    actual_ids.push(placement.command);
                    let tool = rail_tool_spec(placement.command)
                        .ok_or_else(|| io::Error::other("native command label is missing"))?;
                    assert_eq!(
                        window_text(button)?,
                        command_ui_spec(tool.id)
                            .map(|spec| spec.menu_label)
                            .unwrap_or_default()
                    );
                    let rect = rail.command_rect(placement.command)?;
                    assert_eq!(rect.left, origin_x + placement.x);
                    assert_eq!(rect.top, placement.y);
                    assert_eq!(rect.right - rect.left, placement.width);
                    assert_eq!(rect.bottom - rect.top, placement.height);
                    assert!(placement.width > measured.button_text_width);
                    assert!(placement.height > measured.button_text_height);
                    // SAFETY: button is live and GWL_STYLE is a value query.
                    let style = unsafe { GetWindowLongPtrW(button, GWL_STYLE) } as u32;
                    assert_ne!(style & BS_MULTILINE as u32, 0);
                    assert_eq!(style & BS_FLAT as u32, 0);
                    assert_eq!(style & BS_TYPEMASK as u32, BS_OWNERDRAW as u32);
                    assert_eq!(style & WS_TABSTOP != 0, index == 0);
                    // SAFETY: button is live and the query has no pointers.
                    assert_ne!(unsafe { IsWindowEnabled(button) }, 0);
                    rail.set_enabled(placement.command, false);
                    // SAFETY: button remains live after EnableWindow.
                    assert_eq!(unsafe { IsWindowEnabled(button) }, 0);
                    rail.set_enabled(placement.command, true);
                }
                let separator_layout = calculate_command_rail_separator_layout(expected, dpi);
                for (index, (separator, expected_rect)) in rail
                    .separator_windows()
                    .iter()
                    .zip(separator_layout)
                    .enumerate()
                {
                    // SAFETY: separator is live and GWL_STYLE is a value query.
                    let style = unsafe { GetWindowLongPtrW(*separator, GWL_STYLE) } as u32;
                    assert_eq!(style & WS_TABSTOP, 0);
                    assert_eq!(style & SS_TYPEMASK, SS_OWNERDRAW);
                    let rect = rail.separator_rect(index)?;
                    assert_eq!(rect.left, origin_x + expected_rect.x);
                    assert_eq!(rect.top, expected_rect.y);
                    assert_eq!(rect.right - rect.left, expected_rect.width);
                    assert_eq!(rect.bottom - rect.top, expected_rect.height);
                }
                rail.set_visible(false);
                for separator in rail.separator_windows() {
                    // SAFETY: separator remains live and this reads integral style.
                    let style = unsafe { GetWindowLongPtrW(*separator, GWL_STYLE) } as u32;
                    assert_eq!(style & WS_VISIBLE, 0);
                }
                rail.set_visible(true);
                for separator in rail.separator_windows() {
                    // SAFETY: separator remains live and this reads integral style.
                    let style = unsafe { GetWindowLongPtrW(*separator, GWL_STYLE) } as u32;
                    assert_ne!(style & WS_VISIBLE, 0);
                }
                rail.set_tab_stop(Some(2));
                for (index, placement) in expected.iter().enumerate() {
                    let button = rail
                        .command_hwnd(placement.command)
                        .ok_or_else(|| io::Error::other("native command button is missing"))?;
                    // SAFETY: button remains live and GWL_STYLE is a value query.
                    let style = unsafe { GetWindowLongPtrW(button, GWL_STYLE) } as u32;
                    assert_eq!(style & WS_TABSTOP != 0, index == 2);
                }
            }
            actual_ids.sort_unstable();
            actual_ids.dedup();
            assert_eq!(actual_ids.len(), 19);
            assert!(!actual_ids.contains(&UNIFY_PATH));
            Ok(())
        })();
        left.destroy();
        right.destroy();
        // SAFETY: all command-rail controls and tooltip text relationships have
        // been torn down; their fonts and parent remain owned by this test.
        unsafe {
            DeleteObject(message_font);
            DeleteObject(status_font);
            DestroyWindow(parent);
        }
        result.map_err(Into::into)
    }

    fn window_text(window: HWND) -> io::Result<String> {
        // SAFETY: window is live and this query has no pointer payload.
        let length = unsafe { GetWindowTextLengthW(window) };
        let capacity = usize::try_from(length)
            .map_err(|_| io::Error::other("invalid native button text length"))?
            .saturating_add(1);
        let mut buffer = vec![0_u16; capacity];
        // SAFETY: buffer is writable for its checked length and retained through
        // the synchronous text copy from the live child window.
        let copied = unsafe {
            GetWindowTextW(
                window,
                buffer.as_mut_ptr(),
                i32::try_from(buffer.len())
                    .map_err(|_| io::Error::other("native button text is too long"))?,
            )
        };
        if copied < 0 {
            return Err(io::Error::last_os_error());
        }
        buffer.truncate(usize::try_from(copied).unwrap_or_default());
        Ok(String::from_utf16_lossy(&buffer))
    }

    #[test]
    fn move_file_supports_cross_parent_file_and_directory_moves()
    -> Result<(), Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        let source_root = directory.path().join("source");
        let target_root = directory.path().join("target");
        fs::create_dir_all(&source_root)?;
        fs::create_dir_all(&target_root)?;
        let source_file = source_root.join("old.txt");
        let target_file = target_root.join("new.txt");
        fs::write(&source_file, b"legacy")?;
        assert_ne!(
            // SAFETY: Both disposable-test paths are owned terminated UTF-16 buffers retained through MoveFileW.
            unsafe {
                MoveFileW(
                    path_wide(&source_file).as_ptr(),
                    path_wide(&target_file).as_ptr(),
                )
            },
            0
        );
        assert_eq!(fs::read(&target_file)?, b"legacy");

        let source_directory = source_root.join("old-folder");
        let target_directory = target_root.join("new-folder");
        fs::create_dir(&source_directory)?;
        assert_ne!(
            // SAFETY: Both disposable-test paths are owned terminated UTF-16 buffers retained through MoveFileW.
            unsafe {
                MoveFileW(
                    path_wide(&source_directory).as_ptr(),
                    path_wide(&target_directory).as_ptr(),
                )
            },
            0
        );
        assert!(target_directory.is_dir());
        Ok(())
    }

    #[test]
    fn context_menu_handles_do_not_leak_and_sparse_undo_redo_updates_proposals()
    -> Result<(), Box<dyn std::error::Error>> {
        if env::var("DARKRENAMER_TEST_ISOLATED_GUI_RESOURCES").as_deref() != Ok("1") {
            let output = Command::new(env::current_exe()?)
                .arg("--exact")
                .arg("windows::tests::context_menu_handles_do_not_leak_and_sparse_undo_redo_updates_proposals")
                .arg("--test-threads=1")
                .env("DARKRENAMER_TEST_ISOLATED_GUI_RESOURCES", "1")
                .output()?;
            if !output.status.success() {
                return Err(io::Error::other(format!(
                    "isolated GUI resource test failed ({}): stdout={} stderr={}",
                    output.status,
                    String::from_utf8_lossy(&output.stdout),
                    String::from_utf8_lossy(&output.stderr),
                ))
                .into());
            }
            return Ok(());
        }
        // SAFETY: the system STATIC class and current module are process-global.
        let parent = unsafe {
            CreateWindowExW(
                0,
                wide("STATIC").as_ptr(),
                null(),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                640,
                480,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                null_mut(),
            )
        };
        if parent.is_null() {
            return Err(io::Error::last_os_error().into());
        }
        let directory = tempfile::tempdir()?;
        let result = (|| -> io::Result<()> {
            let mut state = AppState::new(initialize_safe_runtime_at(directory.path())?);
            create_children(parent, &mut state)?;
            let menu = create_owner_draw_menu_for_test()?;
            let attached = menu.attach(parent)?;
            state.menu = attached.handle;
            state.menu_owner_data = attached.owner_data;
            state.owner_draw_menu = attached.owner_draw;

            let rows = vec![
                LegacyListItem::new_with_actual_size(r"C:\items\c.txt", false, 300, 300, 10, 20),
                LegacyListItem::new_with_actual_size(r"C:\items\a.txt", false, 100, 100, 30, 40),
                LegacyListItem::new_with_actual_size(r"C:\items\b.txt", false, 200, 200, 20, 10),
            ];
            assert_eq!(state.model.append_batch(rows), Ok(3));
            refresh(&mut state);
            select_rows(state.list_window, &[0]);
            update_controls(&mut state);

            // 1. Transient context menu builds, honors guards, and leaks zero handles.
            let mouse_lparam = ((120_u32 as usize) | ((180_u32 as usize) << 16)) as LPARAM;
            let prepared_mouse = prepare_list_context_menu(&state, mouse_lparam)
                .ok_or_else(|| io::Error::other("mouse context menu was not prepared"))?;
            assert_eq!((prepared_mouse.x, prepared_mouse.y), (120, 180));
            drop(prepared_mouse);
            let keyboard_lparam =
                (-1_i16 as u16 as usize | ((-1_i16 as u16 as usize) << 16)) as LPARAM;
            let prepared_kb = prepare_list_context_menu(&state, keyboard_lparam)
                .ok_or_else(|| io::Error::other("keyboard context menu was not prepared"))?;
            drop(prepared_kb);
            assert!(context_menu_command_allowed(&state, crate::MANUAL_CHANGE));
            assert!(context_menu_command_allowed(
                &state,
                crate::DELETE_SELECTED_COMMAND
            ));
            state.mutation_locked = true;
            assert!(!context_menu_command_allowed(&state, crate::MANUAL_CHANGE));
            state.mutation_locked = false;

            let current_process =
                // SAFETY: GetCurrentProcess returns a pseudo-handle requiring no close.
                unsafe { windows_sys::Win32::System::Threading::GetCurrentProcess() };
            // SAFETY: current_process is the live process pseudo-handle.
            let gdi_before = unsafe {
                windows_sys::Win32::System::Threading::GetGuiResources(
                    current_process,
                    windows_sys::Win32::System::Threading::GR_GDIOBJECTS,
                )
            };
            // SAFETY: current_process is the live process pseudo-handle.
            let user_before = unsafe {
                windows_sys::Win32::System::Threading::GetGuiResources(
                    current_process,
                    windows_sys::Win32::System::Threading::GR_USEROBJECTS,
                )
            };
            for _ in 0..40 {
                let transient = prepare_list_context_menu(&state, mouse_lparam)
                    .ok_or_else(|| io::Error::other("transient context menu failed"))?;
                drop(transient);
            }
            // SAFETY: current_process is the live process pseudo-handle.
            let gdi_after = unsafe {
                windows_sys::Win32::System::Threading::GetGuiResources(
                    current_process,
                    windows_sys::Win32::System::Threading::GR_GDIOBJECTS,
                )
            };
            // SAFETY: current_process is the live process pseudo-handle.
            let user_after = unsafe {
                windows_sys::Win32::System::Threading::GetGuiResources(
                    current_process,
                    windows_sys::Win32::System::Threading::GR_USEROBJECTS,
                )
            };
            assert_eq!(gdi_before, gdi_after);
            assert_eq!(user_before, user_after);

            // 2. Sparse-diff Proposal Undo & Redo via dispatch_command.
            assert!(!state.proposal_history.can_undo());
            assert!(dispatch_command(parent, &mut state, crate::EXT_DELETE).is_none());
            assert_eq!(
                state.model.items()[0].proposed_name(),
                &LegacyText::from("a")
            );
            assert!(state.proposal_history.can_undo());
            assert!(!state.proposal_history.can_redo());

            assert!(dispatch_command(parent, &mut state, crate::UNDO_PROPOSAL).is_none());
            assert_eq!(
                state.model.items()[0].proposed_name(),
                &LegacyText::from("a.txt")
            );
            assert!(!state.proposal_history.can_undo());
            assert!(state.proposal_history.can_redo());

            assert!(dispatch_command(parent, &mut state, crate::REDO_PROPOSAL).is_none());
            assert_eq!(
                state.model.items()[0].proposed_name(),
                &LegacyText::from("a")
            );
            assert!(state.proposal_history.can_undo());
            assert!(!state.proposal_history.can_redo());

            // Structural edit clears proposal history.
            assert!(dispatch_command(parent, &mut state, crate::CLEAR_LIST).is_none());
            assert!(!state.proposal_history.can_undo());
            assert!(!state.proposal_history.can_redo());
            Ok(())
        })();
        // SAFETY: parent is the hidden test window created above.
        unsafe { DestroyWindow(parent) };
        result.map_err(Into::into)
    }
}
