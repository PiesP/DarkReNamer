use super::GuiAcceptanceClock;
use super::command_dispatch::handle_column_click_sort;
use super::import_trace::{
    READING_STATUS_COMMITTED, READING_STATUS_QUEUED, READING_STATUS_VISIBLE,
};
use super::worker::{
    import_status_control_owned, import_status_control_visible, import_status_native_text_matches,
};
use super::{
    APPLY_POLL_TIMER_ID, AcceleratorTable, AppState, AppStateSlot, AppearanceDialogPlatform,
    CANCEL_WORKER_ID, CallbackReclaimHold, CallbackState, CallbackStateLease, CommandRail,
    DEFERRED_MESSAGE_TIMER_ID, DropTargetRegistrations, ICON_POLL_TIMER_ID,
    NativeAppearanceDialogPlatform, OwnerMenuDataStore, PREFERENCES_POLL_TIMER_ID,
    PopupMenuPalette, PopupMenuRequest, PopupMenuUpdate, PreparedCommandAction,
    PreparedFileDialogKind, PreparedFileDialogSelection, PreparedTaskDialogSpec,
    PreparedWorkerTaskDialog, STATUS_RENDER_TIMER_ID, StaticControlColors,
    WM_APP_ADMISSION_COMPLETE, WM_APP_ADMISSION_STARTED, WM_APP_APPEARANCE_FINISH,
    WM_APP_APPEARANCE_PREVIEW, WM_APP_APPLY_COMPLETE, WM_APP_APPLY_PROGRESS,
    WM_APP_EMPTY_SAFETY_COPY, WM_APP_FINISH_CLOSE, WM_APP_ICON_CONTINUE, WM_APP_ICON_STATUS,
    WM_APP_ICON_WAKE, WM_APP_IMPORT_COMPLETE, WM_APP_LAYOUT, WM_APP_MENU_REDRAW,
    WM_APP_PLAN_COMPLETE, WM_APP_POPUP_MENU_UPDATE, WM_APP_PREFERENCES_WAKE, WM_APP_RESTORE_FOCUS,
    WM_APP_SHOW_DEFERRED_MESSAGE, WinRtGuard, active_appearance_dialog, app_callback_is_busy,
    app_state_slot, apply_command_states, apply_native_appearance_nonblocking, arrange,
    cancel_appearance_dialog, confirm_startup_recovery, context_menu_command_allowed,
    create_children, destroy_cancelled_appearance_dialog, discard_deferred_messages,
    dispatch_command, drain_deferred_messages_if_available, draw_owner_main_button,
    draw_owner_menu, erase_themed_background, finalize_admission_start, finish_appearance_dialog,
    finish_apply_after_message_loop_failure, handle_admission_completion,
    handle_admission_progress, handle_appearance_preview, handle_apply_completion,
    handle_apply_progress, handle_focus_navigation, handle_header_end_track,
    handle_import_completion, handle_list_custom_draw, handle_list_infotip, handle_owner_menu_char,
    handle_plan_completion, handle_preferences_wake, has_deferred_messages, icon_worker,
    initialize_safe_runtime, int_resource, list_view, measure_owner_menu, menu_belongs_to_root,
    message, native_status_column_minimum_px, notify_appearance_dialog_accessibility,
    paint_menu_bottom_edge, place_list_view_below_siblings, poll_icon_work,
    prepare_list_context_menu, prepare_window_close, programmatic_list_update_active,
    record_child_focus, record_import_feedback_after_layout, refresh_forced_colors,
    refresh_installed_popup_menus, refresh_system_fonts, refresh_system_theme,
    register_drop_targets, remove_list_view_notification_subclass, request_active_worker_cancel,
    request_window_close, request_worker_shutdown_after_message_loop_failure, resource_ids,
    restore_child_focus, run_after_callback_state_release, run_prepared_command_action,
    run_prepared_worker_task_dialog, schedule_deferred_message_wake, select_prepared_file_dialog,
    select_prepared_task_dialog, selected_indices, set_drop_overlay_control, set_status,
    show_message_now, start_preferences_writers, static_control_colors, try_app_state,
    try_finish_window_close, update_controls, update_dpi_metrics, update_popup_menu, wide,
};
use crate::rename::process_is_elevated;
use crate::{
    BASE_DPI, DropPresentation, INITIAL_HEIGHT, INITIAL_WIDTH, MANUAL_CHANGE, RailMode,
    WindowOrigin, WindowPlacement, WindowTrackSize, WorkAreaBounds,
    constrain_minimum_track_size_to_work_area, empty_state_safety_copy,
    fit_widened_window_to_work_area, fit_window_to_work_area,
    minimum_main_client_height_with_safety, minimum_main_client_width,
    recommended_main_client_height_with_safety, scale_dip, selection_command_state_changed,
};
use std::ffi::c_void;
use std::io;
use std::mem::size_of;
use std::ptr::{null, null_mut};
use std::sync::Arc;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    COLOR_WINDOW, COLOR_WINDOWTEXT, GetMonitorInfoW, GetSysColor, GetSysColorBrush, HBRUSH, HDC,
    MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow, SetBkColor, SetTextColor,
    UpdateWindow,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Ole::{OleInitialize, OleUninitialize};
use windows_sys::Win32::UI::Controls::{
    HDN_ITEMCHANGEDW, HDN_ITEMCHANGINGW, ICC_LISTVIEW_CLASSES, ICC_WIN95_CLASSES,
    INITCOMMONCONTROLSEX, InitCommonControlsEx, LVM_GETITEMCOUNT, LVM_GETTOOLTIPS, LVN_COLUMNCLICK,
    LVN_ITEMCHANGED, LVN_MARQUEEBEGIN, LVN_ODSTATECHANGED, NM_DBLCLK, NM_SETFOCUS, NMHDR,
    NMLISTVIEW, TTM_ACTIVATE, TTM_POP,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{IsWindowEnabled, SetFocus};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    BN_CLICKED, BN_SETFOCUS, CREATESTRUCTW, CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT, CreateWindowExW,
    DefWindowProcW, DestroyMenu, DestroyWindow, DispatchMessageW, DrawMenuBar, GWLP_USERDATA,
    GetClientRect, GetMessageW, GetParent, GetSubMenu, GetWindowRect, HMENU, IDC_ARROW,
    IsDialogMessageW, IsWindow, IsWindowVisible, KillTimer, LoadCursorW, LoadIconW, MF_POPUP,
    MINMAXINFO, MSG, PostMessageW, PostQuitMessage, RegisterClassExW, SW_SHOW, SWP_NOACTIVATE,
    SWP_NOZORDER, SendMessageW, SetMenu, SetTimer, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    TranslateMessage, WM_APP, WM_CLOSE, WM_COMMAND, WM_CONTEXTMENU, WM_CREATE, WM_CTLCOLORSTATIC,
    WM_DESTROY, WM_DPICHANGED, WM_DRAWITEM, WM_ERASEBKGND, WM_FONTCHANGE, WM_GETMINMAXINFO,
    WM_INITMENUPOPUP, WM_MEASUREITEM, WM_MENUCHAR, WM_MENUSELECT, WM_NCACTIVATE, WM_NCCREATE,
    WM_NCDESTROY, WM_NCPAINT, WM_NOTIFY, WM_SETFOCUS, WM_SETTINGCHANGE, WM_SIZE, WM_SYSCOLORCHANGE,
    WM_THEMECHANGED, WM_TIMER, WNDCLASSEXW, WS_CLIPCHILDREN, WS_EX_APPWINDOW, WS_MAXIMIZEBOX,
    WS_MINIMIZEBOX, WS_OVERLAPPEDWINDOW,
};

#[cfg(test)]
use super::{
    apply_native_appearance, initialize_safe_runtime_at, record_popup_menu_notification, refresh,
};
#[cfg(test)]
use crate::preferences::shown_columns;
#[cfg(test)]
use crate::{AppThemeMode, ForcedColorsState};
#[cfg(test)]
use std::path::Path;
#[cfg(test)]
use std::sync::atomic::{AtomicUsize, Ordering};
#[cfg(test)]
use std::thread;
#[cfg(test)]
use windows_sys::Win32::UI::WindowsAndMessaging::UnregisterClassW;

struct WindowInit {
    state: *mut AppStateSlot,
    adopted: *mut bool,
}

struct OleGuard;

impl Drop for OleGuard {
    fn drop(&mut self) {
        // SAFETY: OleGuard exists only after successful OleInitialize and drops
        // on the same UI thread after the window revoked its drop target.
        unsafe { OleUninitialize() };
    }
}

pub(super) fn take_attached_menu_for_destroy(state: &mut AppState) -> (HMENU, OwnerMenuDataStore) {
    // pending_menu owns only the unattached replacement. During a live theme
    // transition, menu and menu_owner_data still own the currently attached
    // tree and must follow the normal explicit destruction path.
    (
        std::mem::replace(&mut state.menu, null_mut()),
        std::mem::take(&mut state.menu_owner_data),
    )
}

pub(super) fn run() -> io::Result<()> {
    run_unsafe()
}

#[cfg(test)]
struct ProductionOwnerDrawTestWindow {
    window: HWND,
    instance: *mut c_void,
    class_name: Vec<u16>,
}

#[cfg(test)]
static PRODUCTION_TEST_WINDOW_SEQUENCE: AtomicUsize = AtomicUsize::new(0);

#[cfg(test)]
impl Drop for ProductionOwnerDrawTestWindow {
    fn drop(&mut self) {
        // SAFETY: this guard is created and dropped on the same UI thread. The
        // production WndProc owns every child, OLE registration, menu, and
        // AppState resource until this exact top-level window is destroyed.
        unsafe {
            if IsWindow(self.window) != 0 {
                DestroyWindow(self.window);
            }
            // A controlled icon test may still have an owned image list
            // attached to this window. An unwind would drop that list next;
            // abort if native teardown left the owner alive instead of
            // releasing an image list still reachable by its ListView.
            if IsWindow(self.window) != 0 {
                std::process::abort();
            }
            UnregisterClassW(self.class_name.as_ptr(), self.instance);
        }
    }
}

#[cfg(test)]
fn install_menu_mode_for_test(window: HWND, owner_draw: bool) -> io::Result<()> {
    let Some(mut state_lease) = try_app_state(window) else {
        return Err(io::Error::other(
            "production test window state is unavailable",
        ));
    };
    let state = state_lease.state_mut();
    // Keep the selected preference identical across the accessibility
    // comparison; forced colors chooses the native renderer independently.
    state.appearance.theme = AppThemeMode::Dark;
    state.forced_colors = if owner_draw {
        ForcedColorsState::Inactive
    } else {
        ForcedColorsState::ActiveOrUnknown
    };
    apply_native_appearance(window, state)?;
    drop(state_lease);

    // Complete the production transition after every AppState reference ends.
    // SAFETY: window remains live and the private message carries no pointers.
    unsafe { SendMessageW(window, WM_APP_MENU_REDRAW, 0, 0) };
    // SAFETY: the handle value belongs to the test-created window and this
    // scalar query dereferences no caller storage.
    if unsafe { IsWindow(window) } == 0 {
        return Err(io::Error::other(
            "owner-draw test menu attachment destroyed the window",
        ));
    }
    let Some(state_lease) = try_app_state(window) else {
        return Err(io::Error::other(
            "owner-draw production test window state was not retained",
        ));
    };
    if state_lease.state().pending_menu.is_some()
        || state_lease.state().owner_draw_menu != owner_draw
    {
        return Err(io::Error::other(
            "requested production test menu mode was not attached",
        ));
    }
    apply_command_states(state_lease.state());
    drop(state_lease);
    // apply_command_states posts a redraw because menu measurement may reenter.
    // Execute it now, again with no AppState lease.
    // SAFETY: window is live and the private message has no pointer payload.
    unsafe { SendMessageW(window, WM_APP_MENU_REDRAW, 0, 0) };
    Ok(())
}

#[cfg(test)]
pub(super) fn with_production_popup_window_for_test<R>(
    journal_root: &Path,
    owner_draw: bool,
    action: impl FnOnce(HWND) -> io::Result<R>,
) -> io::Result<R> {
    with_production_test_window(journal_root, owner_draw, true, action)
}

#[cfg(test)]
fn with_production_test_window<R>(
    journal_root: &Path,
    owner_draw: bool,
    customize: bool,
    action: impl FnOnce(HWND) -> io::Result<R>,
) -> io::Result<R> {
    // SAFETY: null is the required reserved value and OleGuard balances every
    // successful initialization on this same dedicated UI test thread.
    let ole_status = unsafe { OleInitialize(null()) };
    if ole_status < 0 {
        return Err(io::Error::other(format!(
            "test OLE initialization failed: 0x{:08X}",
            ole_status as u32
        )));
    }
    let _ole = OleGuard;
    let controls = INITCOMMONCONTROLSEX {
        dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
        dwICC: ICC_LISTVIEW_CLASSES | ICC_WIN95_CLASSES,
    };
    // SAFETY: controls has its exact ABI size and remains live through this
    // synchronous process-wide common-controls initialization.
    unsafe { InitCommonControlsEx(&controls) };
    // SAFETY: null requests the current process module.
    let instance = unsafe { GetModuleHandleW(null()) };
    if instance.is_null() {
        return Err(io::Error::last_os_error());
    }
    let runtime = initialize_safe_runtime_at(journal_root)?;
    let sequence = PRODUCTION_TEST_WINDOW_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let class_name = wide(&format!(
        "DarkReNamerPopupAccessibilityTestWindow{sequence}"
    ));
    let window_class = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(window_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: instance,
        hIcon: null_mut(),
        // SAFETY: a null instance plus IDC_ARROW requests the predefined cursor.
        hCursor: unsafe { LoadCursorW(null_mut(), IDC_ARROW) },
        hbrBackground: (COLOR_WINDOW + 1) as *mut c_void,
        lpszMenuName: null(),
        lpszClassName: class_name.as_ptr(),
        hIconSm: null_mut(),
    };
    // SAFETY: the class storage remains live through window destruction and
    // unregistration, and window_proc is the production callback.
    if unsafe { RegisterClassExW(&window_class) } == 0 {
        return Err(io::Error::last_os_error());
    }

    let mut state = AppState::new(runtime);
    if customize {
        state.column_states[3].set_visible(true);
        state.shown_columns = shown_columns(&state.column_states);
        state.appearance.theme = AppThemeMode::Dark;
    }
    let state: *mut AppStateSlot = CallbackState::into_raw(state);
    let mut adopted = false;
    let mut init = WindowInit {
        state,
        adopted: &mut adopted,
    };
    // SAFETY: all pointers remain live through synchronous creation. WM_CREATE
    // uses the real production AppState/window_proc path.
    let window = unsafe {
        CreateWindowExW(
            WS_EX_APPWINDOW,
            class_name.as_ptr(),
            wide("DarkReNamer popup accessibility test").as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            INITIAL_WIDTH,
            INITIAL_HEIGHT,
            null_mut(),
            null_mut(),
            instance,
            (&mut init as *mut WindowInit).cast(),
        )
    };
    if window.is_null() {
        if !adopted {
            // SAFETY: WM_NCCREATE did not adopt the unique Box allocation.
            unsafe { drop(Box::from_raw(state)) };
        }
        // SAFETY: registration succeeded but no window retained the class.
        unsafe { UnregisterClassW(class_name.as_ptr(), instance) };
        return Err(io::Error::last_os_error());
    }
    let guard = ProductionOwnerDrawTestWindow {
        window,
        instance,
        class_name,
    };
    // Attach the startup menu before selecting the requested production mode.
    // SAFETY: the live owner handles this pointer-free private message.
    unsafe { SendMessageW(window, WM_APP_MENU_REDRAW, 0, 0) };
    if customize {
        install_menu_mode_for_test(window, owner_draw)?;
    }
    // SAFETY: the window is live, owned by this UI thread, and made visible so
    // TrackPopupMenuEx creates a genuine system #32768 popup window.
    unsafe {
        ShowWindow(window, SW_SHOW);
        UpdateWindow(window);
    }
    let result = action(window);
    drop(guard);
    result
}

fn minimum_track_width(window: HWND, state: &AppState) -> i32 {
    let mut outer = RECT::default();
    let mut client = RECT::default();
    // SAFETY: window is the live top-level HWND and outer remains writable for
    // the duration of this synchronous query.
    let got_outer = unsafe { GetWindowRect(window, &mut outer) } != 0;
    // SAFETY: window is the live top-level HWND and client remains writable for
    // the duration of this synchronous query.
    let got_client = unsafe { GetClientRect(window, &mut client) } != 0;
    let nonclient_width = if got_outer && got_client {
        ((outer.right - outer.left) - (client.right - client.left)).max(0)
    } else {
        0
    };
    let density = state.resolved_appearance().appearance.density;
    let measured_content_width = minimum_main_client_width(
        state.dpi,
        state.font_metrics,
        density,
        native_status_column_minimum_px(state),
    );
    scale_dip(INITIAL_WIDTH, state.dpi).max(measured_content_width.saturating_add(nonclient_width))
}

fn nonclient_height(window: HWND) -> i32 {
    let mut outer = RECT::default();
    let mut client = RECT::default();
    // SAFETY: window is live and outer is writable for this synchronous query.
    let got_outer = unsafe { GetWindowRect(window, &mut outer) } != 0;
    // SAFETY: window is live and client is writable for this synchronous query.
    let got_client = unsafe { GetClientRect(window, &mut client) } != 0;
    if !got_outer || !got_client {
        return 0;
    }
    ((outer.bottom - outer.top) - (client.bottom - client.top)).max(0)
}

fn minimum_track_height(window: HWND, state: &AppState) -> i32 {
    let appearance = state.resolved_appearance().appearance;
    minimum_main_client_height_with_safety(
        state.dpi,
        state.font_metrics,
        appearance.density,
        appearance.show_empty_safety,
    )
    .saturating_add(nonclient_height(window))
}

fn requested_minimum_track_size(window: HWND, state: &AppState) -> WindowTrackSize {
    WindowTrackSize {
        width: minimum_track_width(window, state),
        height: minimum_track_height(window, state),
    }
}

fn nearest_monitor_work_area(window: HWND) -> io::Result<RECT> {
    // SAFETY: window is live; the nearest-monitor query dereferences no caller
    // memory and returns a borrowed monitor identifier.
    let monitor = unsafe { MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST) };
    if monitor.is_null() {
        return Err(io::Error::last_os_error());
    }
    let mut monitor_info = MONITORINFO {
        cbSize: u32::try_from(size_of::<MONITORINFO>())
            .map_err(|_| io::Error::other("invalid monitor info size"))?,
        ..MONITORINFO::default()
    };
    // SAFETY: monitor is live and monitor_info has its exact structure size and
    // remains writable for this synchronous query.
    if unsafe { GetMonitorInfoW(monitor, &mut monitor_info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let work = monitor_info.rcWork;
    if work.right <= work.left || work.bottom <= work.top {
        return Err(io::Error::other("invalid monitor work area"));
    }
    Ok(work)
}

fn effective_minimum_track_size(window: HWND, state: &AppState) -> io::Result<WindowTrackSize> {
    let requested = requested_minimum_track_size(window, state);
    let work = nearest_monitor_work_area(window)?;
    constrain_minimum_track_size_to_work_area(
        requested.width,
        requested.height,
        work.right - work.left,
        work.bottom - work.top,
    )
    .ok_or_else(|| io::Error::other("invalid minimum track size"))
}

fn recommended_track_height(window: HWND, state: &AppState) -> i32 {
    let appearance = state.resolved_appearance().appearance;
    recommended_main_client_height_with_safety(
        state.dpi,
        state.font_metrics,
        appearance.density,
        appearance.show_empty_safety,
    )
    .saturating_add(nonclient_height(window))
}

fn window_rect(window: HWND) -> io::Result<RECT> {
    let mut rect = RECT::default();
    // SAFETY: callers provide a live top-level HWND and rect remains writable
    // for this synchronous value query.
    if unsafe { GetWindowRect(window, &mut rect) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(rect)
}

fn initial_dpi_placement(window: HWND, state: &AppState) -> io::Result<WindowPlacement> {
    let requested = WindowTrackSize {
        // Prefer a readable four-column workspace without raising the resize floor.
        width: crate::ui_layout::preferred_window_width(
            state.dpi,
            super::query_system_text_scale_factor(),
        )
        .max(minimum_track_width(window, state)),
        height: scale_dip(608, state.dpi).max(recommended_track_height(window, state)),
    };
    let current = window_rect(window)?;
    let work = nearest_monitor_work_area(window)?;
    fit_window_to_work_area(
        WindowOrigin {
            x: current.left,
            y: current.top,
        },
        requested,
        WorkAreaBounds {
            left: work.left,
            top: work.top,
            right: work.right,
            bottom: work.bottom,
        },
    )
    .ok_or_else(|| io::Error::other("invalid initial window placement"))
}

fn resize_to_initial_dpi(window: HWND, placement: WindowPlacement) -> io::Result<()> {
    // SAFETY: window is the newly created hidden top-level HWND. The placement
    // was bounded to its nearest monitor's work area. The flags preserve its
    // z-order and activation while applying physical pixels before ShowWindow.
    if unsafe {
        SetWindowPos(
            window,
            null_mut(),
            placement.x,
            placement.y,
            placement.width,
            placement.height,
            SWP_NOZORDER | SWP_NOACTIVATE,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn has_window_state(window: HWND) -> bool {
    !app_state_slot(window).is_null()
}

fn valid_focus_target(window: HWND, target: HWND) -> bool {
    if target.is_null() {
        return false;
    }
    // SAFETY: all calls are non-owning value queries. Requiring a live direct
    // child, enabled state, and effective visibility rejects stale HWNDs and
    // hidden menu-only rail buttons at the final action boundary.
    unsafe {
        IsWindow(target) != 0
            && GetParent(target) == window
            && IsWindowEnabled(target) != 0
            && IsWindowVisible(target) != 0
    }
}

fn navigation_focus_target(window: HWND, message: &MSG) -> Option<HWND> {
    let mut state_lease = try_app_state(window)?;
    let target = handle_focus_navigation(state_lease.state_mut(), message)?;
    drop(state_lease);
    valid_focus_target(window, target).then_some(target)
}

fn restored_focus_target(window: HWND, state: &mut AppState) -> Option<HWND> {
    let target = restore_child_focus(state)?;
    valid_focus_target(window, target).then_some(target)
}

fn apply_focus_target(target: HWND) {
    // SAFETY: callers validate target after releasing every AppState reference;
    // SetFocus may synchronously emit BN_SETFOCUS and reenter window_proc.
    unsafe { SetFocus(target) };
}

fn ensure_minimum_track_size(window: HWND, state: &AppState) -> io::Result<()> {
    let mut rect = RECT::default();
    // SAFETY: window is the live top-level HWND owned by this UI thread.
    if unsafe { GetWindowRect(window, &mut rect) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let work = nearest_monitor_work_area(window)?;
    let requested = requested_minimum_track_size(window, state);
    let minimum = constrain_minimum_track_size_to_work_area(
        requested.width,
        requested.height,
        work.right - work.left,
        work.bottom - work.top,
    )
    .ok_or_else(|| io::Error::other("invalid minimum track size"))?;
    let current_width = rect.right - rect.left;
    let current_height = rect.bottom - rect.top;
    if current_width >= minimum.width && current_height >= minimum.height {
        return Ok(());
    }
    let placement = fit_widened_window_to_work_area(
        rect.left,
        work.left,
        work.right,
        minimum.width.max(current_width),
    )
    .ok_or_else(|| io::Error::other("invalid monitor work area"))?;
    let work_height = work.bottom - work.top;
    let height = minimum.height.max(current_height).min(work_height);
    let latest_y = work.bottom - height;
    let y = rect.top.clamp(work.top, latest_y);
    // SAFETY: the live window is resized within the nearest monitor work area
    // without changing activation or z-order.
    if unsafe {
        SetWindowPos(
            window,
            null_mut(),
            placement.x,
            y,
            placement.width,
            height,
            SWP_NOZORDER | SWP_NOACTIVATE,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn run_unsafe() -> io::Result<()> {
    super::language::initialize_early_language();
    let storage = super::safe_runtime::StoragePlan::discover()?;
    let startup_language = storage
        .default_preferences()
        .as_deref()
        .map(super::language::initialize_startup_language)
        .transpose()?;
    if process_is_elevated()? {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            crate::i18n::common::Text::ElevationBlocked.get(),
        ));
    }
    // SAFETY: OleInitialize requires a null reserved pointer, initializes the
    // UI thread as STA, and is balanced by OleGuard on this same thread.
    let ole_status = unsafe { OleInitialize(null()) };
    if ole_status < 0 {
        return Err(io::Error::other(format!(
            "OLE initialization failed: 0x{:08X}",
            ole_status as u32
        )));
    }
    let _ole = OleGuard;
    // A failed WinRT initialization does not block the native workbench. System
    // theme resolution then falls back to the documented light/native path.
    let _winrt = WinRtGuard::initialize();
    let controls = INITCOMMONCONTROLSEX {
        dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
        dwICC: ICC_LISTVIEW_CLASSES | ICC_WIN95_CLASSES,
    };
    // SAFETY: controls is initialized with its exact structure size and lives through InitCommonControlsEx.
    unsafe { InitCommonControlsEx(&controls) };
    // SAFETY: A null module name requests the current process module and dereferences no caller memory.
    let instance = unsafe { GetModuleHandleW(null()) };
    if instance.is_null() {
        return Err(io::Error::last_os_error());
    }
    let class_name = wide("DarkReNamerWindow");
    // SAFETY: instance is the current live module and int_resource encodes the linked APP_ICON resource.
    let icon = unsafe { LoadIconW(instance, int_resource(resource_ids::APP_ICON)) };
    let window_class = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(window_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: instance,
        hIcon: icon,
        // SAFETY: A null instance plus IDC_ARROW is the documented predefined-cursor request.
        hCursor: unsafe { LoadCursorW(null_mut(), IDC_ARROW) },
        hbrBackground: (COLOR_WINDOW + 1) as *mut c_void,
        lpszMenuName: null(),
        lpszClassName: class_name.as_ptr(),
        hIconSm: icon,
    };
    // SAFETY: WNDCLASSEXW is initialized and its class name and callback remain valid during registration.
    if unsafe { RegisterClassExW(&window_class) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let title = wide("DarkReNamer");
    let opened = super::safe_runtime::open_storage(&storage)?;
    let startup_language = match startup_language {
        Some(language) => language,
        None => super::language::initialize_startup_language(opened.1.preferences_root())?,
    };
    let runtime = initialize_safe_runtime(opened)?;
    let startup_recovery_pending = runtime.recovery_locked
        && !runtime.collision_observed
        && runtime.active_journal.is_some()
        && runtime.staged_journal.is_none()
        && runtime.blocked_journals.is_empty();
    let startup_notice = (!startup_recovery_pending)
        .then(|| runtime.status.clone())
        .flatten();
    let state: *mut AppStateSlot =
        CallbackState::into_raw(AppState::new_with_language(runtime, Some(startup_language)));
    let mut adopted = false;
    let mut init = WindowInit {
        state,
        adopted: &mut adopted,
    };
    // SAFETY: instance is the current module; class_name/title and stack WindowInit
    // storage remain allocated throughout this synchronous CreateWindowExW call.
    let window = unsafe {
        CreateWindowExW(
            WS_EX_APPWINDOW,
            class_name.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            INITIAL_WIDTH,
            INITIAL_HEIGHT,
            null_mut(),
            null_mut(),
            instance,
            (&mut init as *mut WindowInit).cast(),
        )
    };
    if window.is_null() {
        if !adopted {
            // SAFETY: WM_NCCREATE did not adopt state, so this is the sole Box::from_raw for the still-owned Box::into_raw allocation.
            unsafe { drop(Box::from_raw(state)) };
        }
        return Err(io::Error::last_os_error());
    }
    // The menu was intentionally created but not attached during WM_CREATE.
    // Attach it now, outside that callback's AppState lease, so synchronous
    // owner-draw measurement can safely borrow the rendering state.
    // SAFETY: window is the live top-level HWND and the private message carries
    // no pointers or borrowed data.
    unsafe { SendMessageW(window, WM_APP_MENU_REDRAW, 0, 0) };
    let Some(state_lease) = try_app_state(window) else {
        // SAFETY: the created window did not retain its required AppState and
        // is destroyed before returning the initialization failure.
        unsafe { DestroyWindow(window) };
        return Err(io::Error::other("window state was not adopted"));
    };
    let initial_placement = initial_dpi_placement(window, state_lease.state());
    drop(state_lease);
    let initial_result =
        initial_placement.and_then(|placement| resize_to_initial_dpi(window, placement));
    if let Err(error) = initial_result {
        // SAFETY: window is still hidden and owns the adopted AppState. Its
        // normal teardown reclaims children, GDI resources, and the state.
        unsafe { DestroyWindow(window) };
        return Err(error);
    }
    let accelerators = match AcceleratorTable::create() {
        Ok(accelerators) => accelerators,
        Err(error) => {
            // SAFETY: window is still hidden and owns the adopted AppState. Its
            // normal teardown reclaims children, GDI resources, and the state.
            unsafe { DestroyWindow(window) };
            return Err(error);
        }
    };
    // SAFETY: the hidden live window still owns this exact AppStateSlot. Its
    // UI-thread hold retains AppState through WM_NCDESTROY until run returns;
    // future tracked work must join before this local is dropped.
    let Some(_run_reclaim_hold) = (unsafe { CallbackReclaimHold::new(state) }) else {
        // SAFETY: a failed hold leaves the hidden live window's ordinary
        // publication/reclamation contract unchanged.
        unsafe { DestroyWindow(window) };
        return Err(io::Error::other("window state retirement hold failed"));
    };
    // This run scope owns the only Shell JoinHandle. The callback sidecar can
    // revoke queued work during nested WM_DESTROY without borrowing AppState.
    let mut icon_guardian = icon_worker::IconRunGuardian::start(
        // SAFETY: this scalar identifies the UI thread that owns this run.
        unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() },
    )
    .ok();
    if let Some(guardian) = icon_guardian.as_ref() {
        // SAFETY: the hidden live owner still publishes this held slot.
        if !unsafe { CallbackState::install_icon_retirement(state, Arc::clone(&guardian.shared)) } {
            if let Some(guardian) = icon_guardian.as_mut() {
                guardian.retire_and_join_responsively();
            }
            // SAFETY: no worker remains and the hidden owner is still live.
            unsafe { DestroyWindow(window) };
            return Err(io::Error::other("icon worker retirement sidecar failed"));
        }
        let Some(mut state_lease) = try_app_state(window) else {
            if let Some(guardian) = icon_guardian.as_mut() {
                guardian.retire_and_join_responsively();
            }
            // SAFETY: no worker remains and the hidden owner is still live.
            unsafe { DestroyWindow(window) };
            return Err(io::Error::other("icon worker state adoption failed"));
        };
        state_lease.state_mut().icon_shared = Some(Arc::clone(&guardian.shared));
        list_view::schedule_icon_poll(state_lease.state());
    }
    // SAFETY: window is the non-null top-level HWND just created and remains owned by this UI thread.
    unsafe {
        ShowWindow(window, SW_SHOW);
        UpdateWindow(window);
    }
    if startup_recovery_pending {
        confirm_startup_recovery(window);
    } else if let Some(notice) = startup_notice {
        message(
            window,
            &notice,
            crate::i18n::common::Text::RecoveryCaption.get(),
        );
    }
    let mut message = MSG::default();
    loop {
        // SAFETY: message is writable MSG storage outliving GetMessageW; null HWND requests this thread queue.
        let result = unsafe { GetMessageW(&mut message, null_mut(), 0, 0) };
        if result == -1 {
            let error = io::Error::last_os_error();
            // A failed message pump cannot service a pending import. Preserve
            // the original error before the emergency teardown path, which
            // ends the process if provider I/O still has no terminal result.
            eprintln!("DarkReNamer message pump failed: {error}");
            request_worker_shutdown_after_message_loop_failure(window);
            if let Some(guardian) = icon_guardian.as_mut() {
                guardian.retire_and_join_responsively();
            }
            if let Some(mut state_lease) = try_app_state(window) {
                let cancelled = cancel_appearance_dialog(window, state_lease.state_mut());
                drop(state_lease);
                if let Some(cancelled) = cancelled {
                    destroy_cancelled_appearance_dialog(cancelled);
                }
            }
            finish_apply_after_message_loop_failure(window);
            // SAFETY: window is the live top-level HWND created above and this
            // path destroys it only after any worker reached terminal handoff.
            unsafe { DestroyWindow(window) };
            return Err(error);
        }
        if result == 0 {
            if has_window_state(window) {
                request_worker_shutdown_after_message_loop_failure(window);
            }
            if let Some(guardian) = icon_guardian.as_mut() {
                guardian.retire_and_join_responsively();
            }
            if has_window_state(window) {
                finish_apply_after_message_loop_failure(window);
                // SAFETY: the tracked worker is terminal and this UI-owned
                // window still publishes its exact callback slot.
                unsafe { DestroyWindow(window) };
            }
            break;
        }
        if message.message == WM_APP_ICON_WAKE
            || (message.message == WM_TIMER && message.wParam == ICON_POLL_TIMER_ID)
        {
            if let Some(guardian) = icon_guardian.as_mut() {
                guardian.poll_join();
            }
            if message.hwnd.is_null() && message.message == WM_APP_ICON_WAKE {
                if let Some(mut state_lease) = try_app_state(window) {
                    poll_icon_work(state_lease.state_mut());
                }
                continue;
            }
        }
        let state_is_live = has_window_state(window);
        let appearance_dialog = if state_is_live {
            try_app_state(window)
                .and_then(|state_lease| active_appearance_dialog(state_lease.state()))
        } else {
            None
        };
        // The owned appearance dialog gets native Tab/Shift+Tab/Esc/Enter
        // handling before owner accelerators can consume the key.
        if let Some(dialog) = appearance_dialog
            // SAFETY: dialog is a live owned top-level HWND and message is the
            // current thread-queue value populated by GetMessageW.
            && unsafe { IsDialogMessageW(dialog, &message) } != 0
        {
            continue;
        }
        if state_is_live && accelerators.translate(window, &message) {
            continue;
        }
        if state_is_live && let Some(target) = navigation_focus_target(window, &message) {
            apply_focus_target(target);
            continue;
        }
        // SAFETY: window is the live top-level owner and message was populated
        // by GetMessageW. Existing accelerators are handled first; dialog-style
        // navigation then provides Tab and Shift+Tab across direct children.
        if state_is_live && unsafe { IsDialogMessageW(window, &message) } != 0 {
            continue;
        }
        // SAFETY: message was initialized by GetMessageW and remains valid through synchronous translation and dispatch.
        unsafe {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    if let Some(guardian) = icon_guardian.as_mut() {
        guardian.retire_and_join_responsively();
    }
    Ok(())
}

pub(super) fn handle_list_marquee_begin(list_window: HWND, lparam: LPARAM) -> Option<LRESULT> {
    let header = lparam as *const NMHDR;
    if header.is_null()
        // SAFETY: WM_NOTIFY supplies a readable NMHDR prefix for this
        // synchronous callback; the null pointer was rejected above.
        || unsafe { (*header).hwndFrom } != list_window
    {
        return None;
    }
    // Read the notification code only after validating the exact source HWND.
    // SAFETY: same live NMHDR prefix and verified ListView sender as above.
    if unsafe { (*header).code } != LVN_MARQUEEBEGIN {
        return None;
    }
    // Query native state rather than the model: refresh can temporarily make
    // the two counts differ, while marquee selection acts on rendered rows.
    // SAFETY: list_window is the live sender verified from this synchronous
    // notification, and LVM_GETITEMCOUNT has no pointer payload.
    let item_count = unsafe { SendMessageW(list_window, LVM_GETITEMCOUNT, 0, 0) };
    Some(if item_count == 0 { 1 } else { 0 })
}

const fn repaints_menu_bottom_edge(message: u32) -> bool {
    matches!(message, WM_NCPAINT | WM_NCACTIVATE)
}

pub(super) const fn suppresses_busy_callback_message(message: u32) -> bool {
    matches!(message, WM_COMMAND | WM_NOTIFY | WM_CLOSE | WM_TIMER) || message >= WM_APP
}

fn queue_popup_menu_notifications(
    state: &mut AppState,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> bool {
    if !state.owner_draw_menu || state.menu.is_null() {
        return false;
    }
    let root = state.menu;
    if message == WM_INITMENUPOPUP {
        let target = wparam as HMENU;
        if !menu_belongs_to_root(root, target) {
            return false;
        }
        #[cfg(test)]
        record_popup_menu_notification();
        let _queued = state
            .pending_popup_menu_requests
            .push(PopupMenuRequest::new(root, target, true));
        return true;
    }
    if message != WM_MENUSELECT {
        return false;
    }
    let parent = lparam as HMENU;
    let flags = u32::try_from((wparam >> 16) & 0xFFFF).unwrap_or_default();
    if parent.is_null() || flags == 0xFFFF || !menu_belongs_to_root(root, parent) {
        return false;
    }
    #[cfg(test)]
    record_popup_menu_notification();
    let _queued_parent = state
        .pending_popup_menu_requests
        .push(PopupMenuRequest::new(root, parent, false));
    if flags & MF_POPUP != 0 {
        let position = i32::try_from(wparam & 0xFFFF).unwrap_or(i32::MAX);
        // SAFETY: parent is reachable from the current attached root and an
        // out-of-range or forged position returns a null child.
        let child = unsafe { GetSubMenu(parent, position) };
        if !menu_belongs_to_root(root, child) {
            return false;
        }
        // Do not prequeue the not-yet-visible child. WM_INITMENUPOPUP owns its
        // required request, so deduplication cannot discard retry semantics.
    }
    true
}

fn process_popup_menu_updates(
    window: HWND,
    mut state_lease: CallbackStateLease<AppState, DropTargetRegistrations>,
) {
    let state = state_lease.state_mut();
    let root = state.menu;
    let owner_draw = state.owner_draw_menu;
    let palette = state
        .appearance_resources
        .as_ref()
        .map(|resources| PopupMenuPalette::from_semantic(resources.palette()));
    let dpi = state.dpi;
    let requests = state.pending_popup_menu_requests.take();
    drop(state_lease);

    let Some(palette) = palette.filter(|_| owner_draw) else {
        return;
    };
    let mut retry = Vec::new();
    let _refreshed_existing = refresh_installed_popup_menus(window, root, palette, dpi);
    for request in requests {
        if request.root() != root {
            continue;
        }
        match update_popup_menu(window, root, request.target(), palette, dpi) {
            PopupMenuUpdate::Installed | PopupMenuUpdate::Refreshed | PopupMenuUpdate::Rejected => {
            }
            PopupMenuUpdate::Retry => {
                if request.required()
                    && let Some(request) = request.retry()
                {
                    retry.push(request);
                }
            }
            PopupMenuUpdate::Failed => {}
        }
    }
    if retry.is_empty() {
        return;
    }
    let Some(mut lease) = try_app_state(window) else {
        return;
    };
    if lease.state().menu != root || !lease.state().owner_draw_menu {
        return;
    }
    for request in retry {
        lease.state_mut().pending_popup_menu_requests.push(request);
    }
    drop(lease);
    // SAFETY: the private retry carries no pointer payload; retained handles
    // are revalidated against the current menu tree in the next callback.
    unsafe { PostMessageW(window, WM_APP_POPUP_MENU_UPDATE, 0, 0) };
}

pub(super) fn handle_empty_safety_copy(
    state_lease: CallbackStateLease<AppState, DropTargetRegistrations>,
    wparam: WPARAM,
) -> LRESULT {
    let safety = state_lease.state().empty_safety;
    let mode = if wparam == 0 {
        RailMode::MenuOnly
    } else {
        RailMode::Compact
    };
    let text = empty_state_safety_copy(mode);
    run_after_callback_state_release(state_lease, || set_status(safety, text));
    0
}

pub(super) fn handle_status_render_timer(
    window: HWND,
    mut state_lease: CallbackStateLease<AppState, DropTargetRegistrations>,
) -> LRESULT {
    // Stop the coalescing timer only after the caller acquired the state lease.
    // A busy nested WM_TIMER cannot call this helper and leaves it installed.
    // SAFETY: window owns this exact timer identifier; killing an absent timer
    // is harmless and carries no callback payload.
    unsafe { KillTimer(window, STATUS_RENDER_TIMER_ID) };
    let state = state_lease.state();
    let status_message = state.status_message;
    let status_count = state.status_count;
    let message_text = state.ui_status.message_text().to_owned();
    let count_text = state.ui_status.count_text();
    let session_id = state.import_trace.session_id();
    let start_revision = state.import_trace.start_revision();
    let generation = state.import_trace.generation();
    let is_reading = message_text == crate::i18n::runtime::Text::ImportReading.get();
    let reading_trace_active = is_reading
        && state.import_trace.matches(session_id, start_revision)
        && state.import_trace.event(READING_STATUS_QUEUED) != 0;
    let first_reading_attempt =
        reading_trace_active && state.import_trace.event(READING_STATUS_COMMITTED) == 0;
    if first_reading_attempt {
        state_lease.state_mut().import_trace.begin_status_attempt(
            session_id,
            start_revision,
            GuiAcceptanceClock::read_tick(),
        );
    }
    let (status_set, status_owned, native_text_matches, committed_at, visible_at) =
        run_after_callback_state_release(state_lease, || {
            let status_set = set_status(status_message, &message_text);
            let status_owned = status_set && import_status_control_owned(window, status_message);
            let native_text_matches = status_owned
                && is_reading
                && import_status_native_text_matches(window, status_message, &message_text);
            let committed_at = native_text_matches
                .then(GuiAcceptanceClock::read_tick)
                .flatten();
            let visible_at = (is_reading
                && native_text_matches
                && import_status_control_visible(window, status_message))
            .then(GuiAcceptanceClock::read_tick)
            .flatten();
            set_status(status_count, &count_text);
            (
                status_set,
                status_owned,
                native_text_matches,
                committed_at,
                visible_at,
            )
        });
    if let Some(mut lease) = try_app_state(window) {
        let state = lease.state_mut();
        let same_operation = state.status_message == status_message
            && state.import_trace.generation() == generation
            && state.import_trace.matches(session_id, start_revision)
            && state.ui_status.message_text() == message_text;
        if first_reading_attempt && state.import_trace.generation() == generation {
            state.import_trace.end_status_attempt(
                session_id,
                start_revision,
                same_operation && native_text_matches,
                status_set,
            );
        }
        if same_operation && status_set && status_owned {
            if reading_trace_active && native_text_matches {
                state.import_trace.record(
                    session_id,
                    start_revision,
                    READING_STATUS_COMMITTED,
                    committed_at,
                );
                if visible_at.is_some() {
                    state.import_trace.record(
                        session_id,
                        start_revision,
                        READING_STATUS_VISIBLE,
                        visible_at,
                    );
                }
            } else if !is_reading {
                state
                    .import_trace
                    .mark_status_coalesced(session_id, start_revision);
            }
        }
    }
    0
}

fn run_prepared_command_action_after_state_release<T, R>(
    state_lease: CallbackStateLease<T, R>,
    window: HWND,
    action: Option<PreparedCommandAction>,
    select_file_dialog: impl FnOnce(HWND, PreparedFileDialogKind) -> PreparedFileDialogSelection,
    select_task_dialog: impl FnOnce(HWND, &PreparedTaskDialogSpec) -> io::Result<i32>,
    appearance_platform: impl AppearanceDialogPlatform,
) -> Option<()> {
    run_after_callback_state_release(state_lease, || {
        action.map(|action| {
            run_prepared_command_action(
                window,
                action,
                select_file_dialog,
                select_task_dialog,
                appearance_platform,
            );
        })
    })
}

struct MainWindowListInfotipModalGuard {
    owner: HWND,
    list_window: HWND,
    tooltip: HWND,
    deactivated: bool,
}

impl MainWindowListInfotipModalGuard {
    fn inactive(owner: HWND) -> Self {
        Self {
            owner,
            list_window: null_mut(),
            tooltip: null_mut(),
            deactivated: false,
        }
    }

    fn new(owner: HWND) -> Self {
        // This constructor is private to the main-window dispatch path. Do not
        // use it with PromptState-backed dialog HWNDs: their GWLP_USERDATA has a
        // different type and lifetime.
        let Some(state_lease) = try_app_state(owner) else {
            return Self::inactive(owner);
        };
        let list_window = state_lease.state().list_window;
        // Tooltip messages can synchronously notify the owner. End the sole
        // AppState lease before entering that native reentrancy boundary.
        drop(state_lease);

        // SAFETY: owner and list_window are copied UI-thread HWND values from
        // the live main AppState. Validate their relationship before querying
        // the ListView-owned tooltip, then synchronously deactivate and remove
        // any displayed tip without retaining native caller storage.
        let tooltip = unsafe {
            if IsWindow(owner) == 0 || IsWindow(list_window) == 0 || GetParent(list_window) != owner
            {
                return Self::inactive(owner);
            }
            let tooltip = SendMessageW(list_window, LVM_GETTOOLTIPS, 0, 0) as HWND;
            if tooltip.is_null() || IsWindow(tooltip) == 0 {
                return Self::inactive(owner);
            }
            SendMessageW(tooltip, TTM_ACTIVATE, 0, 0);
            SendMessageW(tooltip, TTM_POP, 0, 0);
            tooltip
        };
        Self {
            owner,
            list_window,
            tooltip,
            deactivated: true,
        }
    }
}

impl Drop for MainWindowListInfotipModalGuard {
    fn drop(&mut self) {
        // SAFETY: the guard runs on the same UI thread as construction and
        // holds copied HWND values only. Revalidate the main owner, its exact
        // child ListView, and the currently attached tooltip before restoring
        // hover tips after every normal, Cancel, or error return.
        unsafe {
            if self.deactivated
                && IsWindow(self.owner) != 0
                && IsWindow(self.list_window) != 0
                && GetParent(self.list_window) == self.owner
                && IsWindow(self.tooltip) != 0
                && SendMessageW(self.list_window, LVM_GETTOOLTIPS, 0, 0) as HWND == self.tooltip
            {
                SendMessageW(self.tooltip, TTM_ACTIVATE, 1, 0);
            }
        }
    }
}

fn select_main_window_prepared_task_dialog(
    owner: HWND,
    prepared: &PreparedTaskDialogSpec,
) -> io::Result<i32> {
    let _infotip_guard = MainWindowListInfotipModalGuard::new(owner);
    select_prepared_task_dialog(owner, prepared)
}

fn run_prepared_worker_task_dialog_after_state_release<T, R>(
    state_lease: CallbackStateLease<T, R>,
    window: HWND,
    prepared: Option<PreparedWorkerTaskDialog>,
    select: impl FnOnce(HWND, &PreparedTaskDialogSpec) -> io::Result<i32>,
) {
    run_after_callback_state_release(state_lease, || {
        if let Some(prepared) = prepared {
            run_prepared_worker_task_dialog(window, prepared, select);
        }
    });
}

unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == WM_NCCREATE {
        let create = lparam as *const CREATESTRUCTW;
        if !create.is_null() {
            // SAFETY: For WM_NCCREATE, Windows supplies a non-null CREATESTRUCTW in lparam that remains readable for this callback.
            let init = unsafe { (*create).lpCreateParams as *mut WindowInit };
            if !init.is_null() {
                // SAFETY: lpCreateParams is the live WindowInit passed to CreateWindowExW; adopted and state remain valid for this synchronous callback.
                unsafe {
                    *(*init).adopted = true;
                    SetWindowLongPtrW(window, GWLP_USERDATA, (*init).state as isize);
                }
            }
        }
    }
    let state_slot = app_state_slot(window);
    if message == WM_APP_ICON_STATUS {
        // SAFETY: this exact UI-thread publication is leased only for an O(1)
        // scalar snapshot; busy or retired slots return the invalid sentinel.
        return unsafe { CallbackState::try_lease(state_slot) }
            .and_then(|lease| lease.state().icon_status_value(wparam))
            .unwrap_or(-1);
    }
    if message == WM_APP_SHOW_DEFERRED_MESSAGE {
        if app_callback_is_busy(window) {
            // The successful post may be consumed by a nested modal loop while
            // the originating callback still owns AppState. Keep retrying with
            // a pointer-free timer until that lease ends.
            // SAFETY: this exact timer belongs to the still-live owner.
            unsafe { SetTimer(window, DEFERRED_MESSAGE_TIMER_ID, 1, None) };
            return 0;
        }
        // Kill before MessageBoxW starts another modal loop; the HWND may be
        // destroyed or reused before that loop returns.
        // SAFETY: an absent fallback timer on this live callback owner is harmless.
        unsafe { KillTimer(window, DEFERRED_MESSAGE_TIMER_ID) };
        let _ = drain_deferred_messages_if_available(window, show_message_now);
        return 0;
    }
    if message == WM_TIMER && wparam == DEFERRED_MESSAGE_TIMER_ID {
        if app_callback_is_busy(window) {
            return 0;
        }
        // SAFETY: kill the live owner's timer before modal display can destroy
        // or recycle the numeric HWND.
        unsafe { KillTimer(window, DEFERRED_MESSAGE_TIMER_ID) };
        let _ = drain_deferred_messages_if_available(window, show_message_now);
        return 0;
    }
    if message != WM_NCDESTROY && !app_callback_is_busy(window) && has_deferred_messages(window) {
        // Scheduling is non-modal and pointer-free, so this callback may safely
        // continue with its already-copied state slot. Repeated ordinary
        // callbacks retry if both queue wake mechanisms previously failed.
        let _ = schedule_deferred_message_wake(
            window,
            |target| {
                // SAFETY: the private message carries no pointer payload.
                unsafe { PostMessageW(target, WM_APP_SHOW_DEFERRED_MESSAGE, 0, 0) != 0 }
            },
            |target| {
                // SAFETY: this pointer-free timer belongs to the live owner.
                unsafe { SetTimer(target, DEFERRED_MESSAGE_TIMER_ID, 1, None) != 0 }
            },
        );
    }
    if message == WM_NCDESTROY {
        // SAFETY: this sidecar is disjoint from an outer AppState lease and
        // stays allocated through the run-scope hold until worker join.
        unsafe { CallbackState::request_icon_retirement(state_slot) };
        discard_deferred_messages(window);
        if !state_slot.is_null() {
            // SAFETY: this final callback owns the publication slot. Clearing it
            // prevents any nested or queued callback from reaching the state.
            unsafe { SetWindowLongPtrW(window, GWLP_USERDATA, 0) };
            // SAFETY: all timer identifiers belong to this exact top-level window;
            // killing absent timers is harmless during defensive teardown.
            unsafe {
                KillTimer(window, APPLY_POLL_TIMER_ID);
                KillTimer(window, PREFERENCES_POLL_TIMER_ID);
                KillTimer(window, STATUS_RENDER_TIMER_ID);
                KillTimer(window, DEFERRED_MESSAGE_TIMER_ID);
                KillTimer(window, ICON_POLL_TIMER_ID);
            }
            // SAFETY: the slot is still live. Its sidecar is disjoint from a
            // possibly leased AppState value and is taken at most once.
            drop(unsafe { CallbackState::take_retirement(state_slot) });
            // SAFETY: publication was cleared above. An outer callback lease, if
            // present, defers the unique Box reclamation until its reference ends.
            unsafe { CallbackState::request_reclaim(state_slot) };
        }
        // SAFETY: arguments are unchanged values from the final callback.
        return unsafe { DefWindowProcW(window, message, wparam, lparam) };
    }
    if repaints_menu_bottom_edge(message) {
        // The scalar color sidecar is disjoint from AppState and remains
        // readable during a nested modal callback's value lease. Copy it
        // before default processing, which may synchronously destroy the HWND.
        // SAFETY: state_slot is either null or the live UI-thread publication;
        // this method touches only its scalar sidecar and never AppState.
        let color = unsafe { CallbackState::menu_edge_color(state_slot) };
        // SAFETY: arguments are unchanged copied values from this active
        // non-client callback. Its return value remains authoritative.
        let result = unsafe { DefWindowProcW(window, message, wparam, lparam) };
        if let Some(color) = color {
            // No state-slot access occurs after default processing; an HWND
            // destroyed during that call makes the best-effort GDI queries fail.
            paint_menu_bottom_edge(window, color);
        }
        return result;
    }
    if message == WM_DESTROY {
        // SAFETY: the copied live slot exposes only a disjoint atomic worker
        // retirement sidecar; this works even when an outer callback is leased.
        unsafe { CallbackState::request_icon_retirement(state_slot) };
    }
    // SAFETY: the slot is the current UI-thread publication and remains live
    // until this callback either releases or defers reclamation of its lease.
    let Some(mut state_lease) = (unsafe { CallbackState::try_lease(state_slot) }) else {
        if message == WM_DESTROY {
            // SAFETY: same-state reentry cannot access AppState, but the OLE
            // registration sidecar is disjoint and must be revoked now.
            drop(unsafe { CallbackState::take_retirement(state_slot) });
            // SAFETY: the window is being destroyed during another callback;
            // ending the UI loop requires no state reference.
            unsafe { PostQuitMessage(0) };
            return 0;
        }
        if suppresses_busy_callback_message(message) {
            return 0;
        }
        // SAFETY: a same-state nested entry must not construct another Rust
        // reference. Standard handling receives only copied callback arguments.
        return unsafe { DefWindowProcW(window, message, wparam, lparam) };
    };

    match message {
        WM_CREATE => {
            if create_children(window, state_lease.state_mut()).is_err() {
                return -1;
            }
            // Copy child hit surfaces in a tiny borrow, then release it before
            // RegisterDragDrop can enter OLE.
            let (list, overlay) = {
                let state = state_lease.state();
                (state.list_window, state.drop_overlay)
            };
            if register_drop_targets(list, overlay, window, &state_lease).is_err() {
                return -1;
            }
            // SAFETY: child creation succeeded and this callback retains the
            // allocation's sole AppState lease.
            start_preferences_writers(window, state_lease.state_mut());
            state_lease.state_mut().start_language_writer(window);
            // SetWindowPos can synchronously reenter the callback graph. The
            // copied ListView HWND is sufficient for the z-order repair, so end
            // the AppState lease before placing it behind every direct sibling.
            drop(state_lease);
            if place_list_view_below_siblings(list).is_err() {
                -1
            } else {
                0
            }
        }
        WM_SIZE => {
            arrange(window, state_lease.state_mut());
            0
        }
        WM_SETFOCUS => {
            // SAFETY: this callback owns the sole state lease.
            let target = restored_focus_target(window, state_lease.state_mut());
            drop(state_lease);
            if let Some(target) = target {
                apply_focus_target(target);
            }
            0
        }
        WM_APP_RESTORE_FOCUS => {
            let requested = wparam as HWND;
            let target = if requested.is_null() {
                // SAFETY: this callback owns the sole state lease.
                restored_focus_target(window, state_lease.state_mut())
            } else {
                valid_focus_target(window, requested).then_some(requested)
            };
            drop(state_lease);
            if let Some(target) = target {
                apply_focus_target(target);
            }
            0
        }
        WM_APP_FINISH_CLOSE => {
            // SAFETY: the callback owns the sole AppState lease. The boolean
            // decision contains no borrowed state.
            let close = prepare_window_close(window, state_lease.state_mut());
            drop(state_lease);
            if close {
                // SAFETY: the state lease and its AppState reference ended
                // before synchronous WM_DESTROY/WM_NCDESTROY reentry.
                unsafe { DestroyWindow(window) };
            }
            0
        }
        WM_APP_LAYOUT => {
            // SAFETY: this posted pointer-free callback begins after the
            // state mutation that requested it has returned.
            arrange(window, state_lease.state_mut());
            record_import_feedback_after_layout(window, state_lease.state_mut());
            0
        }
        WM_APP_MENU_REDRAW => {
            // DrawMenuBar synchronously sends owner-draw measurement and paint
            // callbacks. End the current state lease first so those nested
            // callbacks can acquire their own non-aliasing lease.
            // SAFETY: this callback owns the sole AppState lease. The pending
            // tree and the current tree's accessibility metadata transfer out
            // exactly once so SetMenu and old-tree destruction run lease-free.
            let (pending, attached, attached_owner_data) = {
                let state = state_lease.state_mut();
                let pending = state.pending_menu.take();
                if pending.is_some() {
                    (
                        pending,
                        std::mem::replace(&mut state.menu, null_mut()),
                        std::mem::take(&mut state.menu_owner_data),
                    )
                } else {
                    (pending, state.menu, OwnerMenuDataStore::new())
                }
            };
            drop(state_lease);
            let menu = if let Some(pending) = pending {
                match pending.attach(window) {
                    Ok(attached_menu) => {
                        if let Some(mut lease) = try_app_state(window) {
                            let state = lease.state_mut();
                            state.menu = attached_menu.handle;
                            state.menu_owner_data = attached_menu.owner_data;
                            state.owner_draw_menu = attached_menu.owner_draw;
                            state.pending_popup_menu_requests.clear();
                            apply_command_states(state);
                        }
                        if !attached.is_null() {
                            // SAFETY: successful SetMenu detached this exact
                            // previous tree; its metadata remains live locally.
                            unsafe { DestroyMenu(attached) };
                        }
                        drop(attached_owner_data);
                        if let Some(mut lease) = try_app_state(window) {
                            // Old menu brushes can be released only after its
                            // detached native tree has been destroyed.
                            lease.state_mut().menu_fallback_resources.clear();
                        }
                        attached_menu.handle
                    }
                    Err(error) => {
                        if attached.is_null() {
                            super::message(
                                window,
                                &crate::i18n::common::menu_display_failed(&(error)),
                                crate::i18n::common::Text::StartupCaption.get(),
                            );
                            drop(attached_owner_data);
                            // SAFETY: no state lease remains. Normal destruction
                            // owns child and AppState cleanup exactly once.
                            unsafe { DestroyWindow(window) };
                            return 0;
                        }
                        if let Some(mut lease) = try_app_state(window) {
                            let state = lease.state_mut();
                            state.menu = attached;
                            state.menu_owner_data = attached_owner_data;
                            state.set_transient_status(crate::i18n::common::menu_theme_failed(
                                &(error),
                            ));
                        }
                        attached
                    }
                }
            } else {
                attached
            };
            if !menu.is_null() {
                // SAFETY: window is the live top-level owner and menu is attached.
                unsafe { DrawMenuBar(window) };
            }
            0
        }
        WM_APP_POPUP_MENU_UPDATE => {
            // wparam/lparam are intentionally ignored. Only the bounded
            // internal request queue is consumed and revalidated.
            process_popup_menu_updates(window, state_lease);
            0
        }
        WM_APP_EMPTY_SAFETY_COPY => handle_empty_safety_copy(state_lease, wparam),
        WM_TIMER if wparam == STATUS_RENDER_TIMER_ID => {
            handle_status_render_timer(window, state_lease)
        }
        WM_GETMINMAXINFO => {
            let info = lparam as *mut MINMAXINFO;
            if !info.is_null() {
                // The leased state is the live AppState. Query failure leaves
                // the operating system's current tracking bounds unchanged.
                if let Ok(minimum) = effective_minimum_track_size(window, state_lease.state()) {
                    // SAFETY: WM_GETMINMAXINFO supplies writable MINMAXINFO
                    // storage for the duration of this callback.
                    unsafe {
                        (*info).ptMinTrackSize.x = minimum.width;
                        (*info).ptMinTrackSize.y = minimum.height;
                    }
                }
            }
            0
        }
        WM_DPICHANGED => {
            let state = state_lease.state_mut();
            let dpi = u32::try_from(wparam & 0xFFFF).unwrap_or(BASE_DPI);
            state.dpi = dpi.max(BASE_DPI);
            refresh_system_fonts(state);
            let suggested = lparam as *const RECT;
            if !suggested.is_null() {
                // SAFETY: WM_DPICHANGED supplies a readable suggested RECT for
                // this callback and SetWindowPos consumes copied coordinates.
                let suggested = unsafe { *suggested };
                // SAFETY: window is the live callback HWND and suggested is a
                // copied RECT supplied for this WM_DPICHANGED callback.
                unsafe {
                    SetWindowPos(
                        window,
                        null_mut(),
                        suggested.left,
                        suggested.top,
                        suggested.right - suggested.left,
                        suggested.bottom - suggested.top,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    )
                };
            }
            update_dpi_metrics(state);
            if let Err(error) = ensure_minimum_track_size(window, state) {
                super::message(
                    window,
                    &crate::i18n::common::dpi_minimum_failed(&(error)),
                    crate::i18n::common::Text::DisplayCaption.get(),
                );
            }
            arrange(window, state);
            0
        }
        WM_SETTINGCHANGE | WM_THEMECHANGED | WM_SYSCOLORCHANGE => {
            let state = state_lease.state_mut();
            refresh_forced_colors(state);
            refresh_system_theme(state);
            notify_appearance_dialog_accessibility(state);
            apply_native_appearance_nonblocking(window, state);
            refresh_system_fonts(state);
            update_dpi_metrics(state);
            if let Err(error) = ensure_minimum_track_size(window, state) {
                super::message(
                    window,
                    &crate::i18n::common::display_minimum_failed(&(error)),
                    crate::i18n::common::Text::DisplayCaption.get(),
                );
            }
            update_controls(state);
            arrange(window, state);
            0
        }
        WM_APP_APPEARANCE_PREVIEW => {
            // SAFETY: scalar payloads are validated before updating live state.
            let state = state_lease.state_mut();
            if handle_appearance_preview(state, wparam, lparam) {
                apply_native_appearance_nonblocking(window, state);
                update_controls(state);
                arrange(window, state);
            }
            0
        }
        WM_APP_APPEARANCE_FINISH => {
            let released_session = {
                // SAFETY: scalar payload/session ID are validated by the finish seam.
                let state = state_lease.state_mut();
                let released = finish_appearance_dialog(window, state, wparam, lparam);
                if released.is_some() {
                    if let Err(error) = ensure_minimum_track_size(window, state) {
                        state.set_transient_status(crate::i18n::common::appearance_minimum_failed(
                            &(error),
                        ));
                    }
                    arrange(window, state);
                }
                released
            };
            // Dropping may synchronously restore owner focus, so release the
            // complete callback-state lease, not only its temporary borrow.
            drop(state_lease);
            drop(released_session);
            0
        }
        WM_FONTCHANGE => {
            let state = state_lease.state_mut();
            refresh_system_fonts(state);
            update_dpi_metrics(state);
            if let Err(error) = ensure_minimum_track_size(window, state) {
                super::message(
                    window,
                    &crate::i18n::common::font_minimum_failed(&(error)),
                    crate::i18n::common::Text::FontCaption.get(),
                );
            }
            arrange(window, state);
            0
        }
        WM_APP_APPLY_PROGRESS => {
            handle_apply_progress(state_lease.state_mut());
            0
        }
        WM_APP_APPLY_COMPLETE => {
            handle_apply_completion(window, state_lease.state_mut());
            0
        }
        WM_APP_PLAN_COMPLETE => {
            let prepared = handle_plan_completion(window, state_lease.state_mut());
            run_prepared_worker_task_dialog_after_state_release(
                state_lease,
                window,
                prepared,
                select_main_window_prepared_task_dialog,
            );
            0
        }
        WM_APP_ADMISSION_COMPLETE => {
            let prepared = handle_admission_completion(window, state_lease.state_mut());
            run_prepared_worker_task_dialog_after_state_release(
                state_lease,
                window,
                prepared,
                select_main_window_prepared_task_dialog,
            );
            0
        }
        WM_APP_IMPORT_COMPLETE => {
            handle_import_completion(window, state_lease.state_mut());
            0
        }
        WM_APP_ADMISSION_STARTED => {
            // SAFETY: the posted handoff re-resolves live UI-thread state after
            // the OLE Drop callback and its AppState borrow have ended.
            finalize_admission_start(state_lease.state_mut());
            0
        }
        WM_APP_PREFERENCES_WAKE => {
            handle_preferences_wake(window, state_lease.state_mut());
            0
        }
        WM_TIMER if wparam == PREFERENCES_POLL_TIMER_ID => {
            handle_preferences_wake(window, state_lease.state_mut());
            0
        }
        WM_TIMER if wparam == ICON_POLL_TIMER_ID => {
            // SAFETY: this callback owns the sole AppState lease; reconciliation
            // applies only scalar image indices to the current live ListView.
            let state = state_lease.state_mut();
            poll_icon_work(state);
            if state.close_pending {
                try_finish_window_close(window, state);
            }
            0
        }
        WM_APP_ICON_CONTINUE => {
            // SAFETY: only the UI callback writes this coalescing flag and
            // reconciles at most one bounded row chunk per dispatch.
            let state = state_lease.state_mut();
            state.icon_continue_posted = false;
            poll_icon_work(state);
            0
        }
        WM_TIMER if wparam == APPLY_POLL_TIMER_ID => {
            let state = state_lease.state_mut();
            if state.import_worker.is_some() {
                handle_import_completion(window, state);
                return 0;
            }
            if state
                .admission_worker
                .as_ref()
                .is_some_and(|worker| worker.handle.is_finished())
            {
                let prepared = handle_admission_completion(window, state);
                run_prepared_worker_task_dialog_after_state_release(
                    state_lease,
                    window,
                    prepared,
                    select_main_window_prepared_task_dialog,
                );
                return 0;
            }
            handle_admission_progress(state);
            if state
                .plan_worker
                .as_ref()
                .is_some_and(|worker| worker.handle.is_finished())
            {
                let prepared = handle_plan_completion(window, state);
                run_prepared_worker_task_dialog_after_state_release(
                    state_lease,
                    window,
                    prepared,
                    select_main_window_prepared_task_dialog,
                );
                return 0;
            }
            handle_apply_progress(state);
            if state
                .apply_worker
                .as_ref()
                .is_some_and(|worker| worker.handle.is_finished())
            {
                handle_apply_completion(window, state);
            }
            0
        }
        WM_CLOSE => {
            let state = state_lease.state_mut();
            let cancelled = cancel_appearance_dialog(window, state);
            request_window_close(window, state);
            drop(state_lease);
            if let Some(cancelled) = cancelled {
                destroy_cancelled_appearance_dialog(cancelled);
            }
            0
        }
        WM_ERASEBKGND => {
            // The leased state is live UI-thread state and wparam is the
            // callback-owned paint DC for this exact top-level window.
            let (resources, status_chrome, workspace_chrome) = {
                let state = state_lease.state();
                (
                    state.appearance_resources.as_ref(),
                    state.status_chrome,
                    state.workspace_chrome,
                )
            };
            erase_themed_background(
                window,
                wparam as HDC,
                resources,
                status_chrome,
                workspace_chrome,
            );
            1
        }
        WM_DRAWITEM => {
            // The leased state is live UI-thread state and the renderer reads
            // only the synchronous WM_DRAWITEM payload.
            let state = state_lease.state();
            let resources = state.appearance_resources.as_ref();
            let apply_readiness_button = state
                .left_rail
                .as_ref()
                .and_then(CommandRail::active_apply_readiness_button)
                .or_else(|| {
                    state
                        .right_rail
                        .as_ref()
                        .and_then(CommandRail::active_apply_readiness_button)
                });
            let primary_cta_button = (!state.empty_add.is_null()).then_some(state.empty_add);
            if super::appearance::draw_status_count(state, lparam)
                || draw_owner_main_button(
                    resources,
                    apply_readiness_button,
                    primary_cta_button,
                    state.dpi,
                    lparam,
                )
                || state
                    .left_rail
                    .as_ref()
                    .is_some_and(|rail| rail.draw_separator(resources, lparam))
                || state
                    .right_rail
                    .as_ref()
                    .is_some_and(|rail| rail.draw_separator(resources, lparam))
                || draw_owner_menu(
                    resources,
                    state.font.as_raw(),
                    state.menu_bar_font.as_raw(),
                    state.dpi,
                    lparam,
                )
            {
                return 1;
            }
            // SAFETY: unrecognized owner-draw payloads retain system handling.
            unsafe { DefWindowProcW(window, message, wparam, lparam) }
        }
        WM_MEASUREITEM => {
            // The leased state is live UI-thread state and lparam is the
            // synchronous writable measurement payload.
            let state = state_lease.state();
            if measure_owner_menu(
                window,
                state.font.as_raw(),
                state.menu_bar_font.as_raw(),
                state.dpi,
                lparam,
            ) {
                1
            } else {
                // SAFETY: unrecognized measurement retains system handling.
                unsafe { DefWindowProcW(window, message, wparam, lparam) }
            }
        }
        WM_MENUCHAR => {
            // Native-system menus retain the default Windows mnemonic path.
            // The leased state is the live UI-thread AppState and only the
            // scalar rendering mode is copied before releasing the lease.
            let owner_draw = state_lease.state().owner_draw_menu;
            if owner_draw {
                handle_owner_menu_char(wparam, lparam)
            } else {
                drop(state_lease);
                // SAFETY: arguments are unchanged values from this callback.
                unsafe { DefWindowProcW(window, message, wparam, lparam) }
            }
        }
        WM_INITMENUPOPUP | WM_MENUSELECT => {
            // Store only handles that are currently reachable from the exact
            // attached root. Default processing and the pointer-free wake run
            // after the AppState lease has ended.
            // The leased state is exclusively leased for this callback and
            // the helper retains only validated scalar menu handles.
            let queued =
                queue_popup_menu_notifications(state_lease.state_mut(), message, wparam, lparam);
            drop(state_lease);
            if queued {
                // SAFETY: no caller pointer crosses the posted boundary. The
                // notification contract returns zero, so no default call can
                // destroy/recycle HWND before this post.
                unsafe { PostMessageW(window, WM_APP_POPUP_MENU_UPDATE, 0, 0) };
            }
            0
        }
        WM_CTLCOLORSTATIC => {
            let child = lparam as HWND;
            // Copy all routing values in a tiny borrow that ends before any GDI
            // call.
            let (custom_colors, instruction, safety, status_message, status_count) = {
                let state = state_lease.state();
                (
                    static_control_colors(state, child),
                    state.empty_instruction,
                    state.empty_safety,
                    state.status_message,
                    state.status_count,
                )
            };
            if let Some(brush) = route_static_control_colors(
                custom_colors,
                instruction,
                safety,
                status_message,
                status_count,
                child,
                wparam as HDC,
            ) {
                return brush as LRESULT;
            }
            // SAFETY: unrecognized STATIC children retain the system default
            // color handling with the original message arguments.
            unsafe { DefWindowProcW(window, message, wparam, lparam) }
        }
        WM_CONTEXTMENU => {
            if (wparam as HWND) != state_lease.state().list_window {
                drop(state_lease);
                // SAFETY: non-ListView context menu messages retain default handling.
                return unsafe { DefWindowProcW(window, message, wparam, lparam) };
            }
            let prepared = prepare_list_context_menu(state_lease.state(), lparam);
            // Release AppState lease before entering TrackPopupMenuEx's modal
            // loop so synchronous WM_MEASUREITEM/WM_DRAWITEM callbacks can lease.
            drop(state_lease);
            let Some(prepared) = prepared else {
                return 0;
            };
            // SAFETY: prepared.menu is a live transient OwnedMenu owned for this
            // synchronous modal call; window is the live top-level owner.
            let selected = unsafe {
                windows_sys::Win32::UI::WindowsAndMessaging::TrackPopupMenuEx(
                    prepared.menu.as_raw(),
                    windows_sys::Win32::UI::WindowsAndMessaging::TPM_LEFTALIGN
                        | windows_sys::Win32::UI::WindowsAndMessaging::TPM_TOPALIGN
                        | windows_sys::Win32::UI::WindowsAndMessaging::TPM_RIGHTBUTTON
                        | windows_sys::Win32::UI::WindowsAndMessaging::TPM_RETURNCMD
                        | windows_sys::Win32::UI::WindowsAndMessaging::TPM_NONOTIFY,
                    prepared.x,
                    prepared.y,
                    window,
                    null_mut(),
                )
            };
            // Destroy transient HMENU immediately before dispatching any action.
            drop(prepared);
            let Ok(command) = u16::try_from(selected) else {
                return 0;
            };
            if command == 0 {
                return 0;
            }
            let Some(mut state_lease) = try_app_state(window) else {
                return 0;
            };
            if !context_menu_command_allowed(state_lease.state(), command) {
                return 0;
            }
            let action = dispatch_command(window, state_lease.state_mut(), command);
            run_prepared_command_action_after_state_release(
                state_lease,
                window,
                action,
                select_prepared_file_dialog,
                select_main_window_prepared_task_dialog,
                NativeAppearanceDialogPlatform,
            );
            0
        }
        WM_COMMAND => {
            let command = (wparam & 0xFFFF) as u16;
            let notification = u32::try_from((wparam >> 16) & 0xFFFF).unwrap_or_default();
            let source = lparam as HWND;
            if command == CANCEL_WORKER_ID {
                // Intercept the dedicated control before the generic mutation
                // lock. It requests only the already-active worker token and
                // never enters command dispatch or an Apply authorization path.
                if source == state_lease.state().cancel_worker && notification == BN_CLICKED {
                    // The leased state is the live UI-thread AppState and the
                    // source was verified as its dedicated Cancel BUTTON.
                    request_active_worker_cancel(state_lease.state_mut());
                }
                return 0;
            }
            if !source.is_null() && notification == BN_SETFOCUS {
                // SAFETY: source is the live command button identified by this
                // synchronous notification and the lease is UI-thread confined.
                record_child_focus(state_lease.state_mut(), source);
                return 0;
            }
            if !source.is_null() && notification != BN_CLICKED {
                return 0;
            }
            // The leased state is the non-null, window-thread-confined AppState
            // installed in GWLP_USERDATA and is uniquely borrowed for dispatch.
            let action = dispatch_command(window, state_lease.state_mut(), command);
            run_prepared_command_action_after_state_release(
                state_lease,
                window,
                action,
                select_prepared_file_dialog,
                select_main_window_prepared_task_dialog,
                NativeAppearanceDialogPlatform,
            );
            0
        }
        WM_NOTIFY => {
            let header = lparam as *const NMHDR;
            if !header.is_null() && programmatic_list_update_active() {
                // SAFETY: WM_NOTIFY supplies a readable NMHDR prefix. This
                // guard runs before constructing any AppState reference, so
                // synchronous Common Controls re-entry cannot alias the
                // mutable state held by the programmatic sender.
                let code = unsafe { (*header).code };
                if matches!(
                    code,
                    LVN_ITEMCHANGED | LVN_ODSTATECHANGED | HDN_ITEMCHANGINGW | HDN_ITEMCHANGEDW
                ) {
                    return 0;
                }
            }
            // SAFETY: this callback owns the sole state lease; only the copied
            // ListView HWND is passed to the source-validating native query.
            let list_window = state_lease.state().list_window;
            if let Some(result) = handle_list_marquee_begin(list_window, lparam) {
                return result;
            }
            // The leased state is the live UI-thread AppState and the custom
            // draw helper validates the synchronous WM_NOTIFY payload/source.
            if let Some(result) = handle_list_custom_draw(state_lease.state(), lparam) {
                return result;
            }
            // Header controls are ListView children, so their resize
            // notifications identify the header HWND rather than list_window.
            // The leased state is the live UI-thread AppState and lparam is
            // inspected only for this synchronous WM_NOTIFY callback.
            if handle_header_end_track(state_lease.state_mut(), lparam) {
                return 0;
            }
            // SAFETY: same live callback-owned AppState and WM_NOTIFY payload.
            if handle_list_infotip(state_lease.state(), lparam) {
                return 0;
            }
            if !header.is_null()
                // SAFETY: For WM_NOTIFY, non-null lparam points to an NMHDR prefix that remains readable throughout this synchronous callback.
                && unsafe { (*header).hwndFrom } == state_lease.state().list_window
            {
                // SAFETY: header is the live NMHDR prefix supplied by the
                // ListView for this synchronous notification.
                if unsafe { (*header).code } == NM_SETFOCUS {
                    // The leased state is live UI-thread state and list_window
                    // is the notification source just validated above.
                    record_child_focus(state_lease.state_mut(), list_window);
                    return 0;
                }
                // SAFETY: For WM_NOTIFY, non-null lparam points to an NMHDR prefix that remains readable throughout this synchronous callback.
                if unsafe { (*header).code } == LVN_ODSTATECHANGED {
                    update_controls(state_lease.state_mut());
                // SAFETY: The same synchronous notification prefix remains live.
                } else if unsafe { (*header).code } == LVN_ITEMCHANGED {
                    let notification = lparam as *const NMLISTVIEW;
                    if !notification.is_null()
                        && selection_command_state_changed(
                            // SAFETY: For WM_NOTIFY, non-null lparam points to NMLISTVIEW storage owned by the sender for this synchronous callback.
                            unsafe { (*notification).uChanged },
                            // SAFETY: For WM_NOTIFY, non-null lparam points to NMLISTVIEW storage owned by the sender for this synchronous callback.
                            unsafe { (*notification).uOldState },
                            // SAFETY: For WM_NOTIFY, non-null lparam points to NMLISTVIEW storage owned by the sender for this synchronous callback.
                            unsafe { (*notification).uNewState },
                        )
                    {
                        // The leased state is non-null AppState storage owned by
                        // this callback thread and is uniquely borrowed here.
                        update_controls(state_lease.state_mut());
                    }
                // SAFETY: For WM_NOTIFY, non-null lparam points to an NMHDR prefix that remains readable throughout this synchronous callback.
                } else if unsafe { (*header).code } == LVN_COLUMNCLICK {
                    let notification = lparam as *const NMLISTVIEW;
                    // SAFETY: the source is the live ListView and LVN_COLUMNCLICK
                    // supplies an NMLISTVIEW for this synchronous callback.
                    if let Ok(column) = usize::try_from(unsafe { (*notification).iSubItem }) {
                        handle_column_click_sort(window, state_lease.state_mut(), column);
                    }
                    return 0;
                // SAFETY: The same synchronous notification prefix remains live.
                } else if unsafe { (*header).code } == NM_DBLCLK {
                    // The leased state is the non-null AppState installed for
                    // this HWND and remains exclusively callback-thread owned.
                    let state = state_lease.state_mut();
                    // A double-click is an alternate gesture for the same
                    // exact-one-selection command exposed by the menu and rail.
                    if selected_indices(state.list_window).len() != 1 {
                        return 0;
                    }
                    let action = dispatch_command(window, state, MANUAL_CHANGE);
                    run_prepared_command_action_after_state_release(
                        state_lease,
                        window,
                        action,
                        select_prepared_file_dialog,
                        select_main_window_prepared_task_dialog,
                        NativeAppearanceDialogPlatform,
                    );
                    return 0;
                }
            }
            0
        }
        WM_DESTROY => {
            let (cancelled_appearance, menu, menu_owner_data) = {
                // Stop the ListView from retaining AppState refdata before any
                // child teardown can reenter through common-controls messages.
                // The leased state is live and UI-thread confined here.
                remove_list_view_notification_subclass(state_lease.state().list_window);
                // SAFETY: defensive owner teardown removes any appearance
                // session now; native dialog destruction follows lease release.
                let cancelled_appearance =
                    cancel_appearance_dialog(window, state_lease.state_mut());
                // Copy overlay identity, then revoke the disjoint OLE sidecar
                // without extending the AppState reference into COM teardown.
                // SAFETY: this callback owns the sole AppState lease.
                let overlay = state_lease.state().drop_overlay;
                // SAFETY: the sidecar is UI-thread confined, disjoint from the
                // leased state value, and taken at most once.
                let registrations = unsafe { CallbackState::take_retirement(state_slot) };
                set_drop_overlay_control(overlay, DropPresentation::Inactive);
                drop(registrations);
                // Destroy tooltip windows before their CommandRail-owned text
                // buffers are released, then destroy the direct child buttons.
                // The leased state is the live window-thread AppState and this
                // message is its single deterministic command-rail teardown.
                if let Some(rail) = state_lease.state_mut().left_rail.take() {
                    rail.destroy();
                }
                // SAFETY: same exclusive AppState access as the left rail above.
                if let Some(rail) = state_lease.state_mut().right_rail.take() {
                    rail.destroy();
                }
                // Keep accessibility metadata alive until an attached tree is
                // explicitly destroyed. A pending tree stays OwnedMenu-owned.
                // SAFETY: this callback owns the sole AppState lease.
                let (menu, menu_owner_data) =
                    take_attached_menu_for_destroy(state_lease.state_mut());
                (cancelled_appearance, menu, menu_owner_data)
            };
            drop(state_lease);
            if let Some(cancelled) = cancelled_appearance {
                destroy_cancelled_appearance_dialog(cancelled);
            }
            if !menu.is_null() {
                // SAFETY: menu is the exact tree attached to this live owner;
                // metadata remains retained until both native calls complete.
                unsafe {
                    SetMenu(window, null_mut());
                    DestroyMenu(menu);
                }
            }
            drop(menu_owner_data);
            // SAFETY: PostQuitMessage targets the current thread queue and accepts no borrowed pointers.
            unsafe { PostQuitMessage(0) };
            0
        }
        _ => {
            // Default handling can synchronously enter native menu, focus, and
            // non-client callbacks. Release AppState before that reentry so the
            // nested callback can acquire its own lease without aliasing.
            drop(state_lease);
            // SAFETY: window, message, wparam, and lparam are unchanged copied
            // values from the active Windows callback.
            unsafe { DefWindowProcW(window, message, wparam, lparam) }
        }
    }
}

pub(super) fn route_static_control_colors(
    custom_colors: Option<StaticControlColors>,
    empty_instruction: HWND,
    empty_safety: HWND,
    status_message: HWND,
    status_count: HWND,
    child: HWND,
    dc: HDC,
) -> Option<HBRUSH> {
    if let Some(colors) = custom_colors {
        // SAFETY: WM_CTLCOLORSTATIC supplies a live HDC. AppState owns the
        // selected brush through this synchronous paint callback.
        unsafe {
            SetTextColor(dc, colors.text);
            SetBkColor(dc, colors.background);
        }
        return Some(colors.brush);
    }
    if child != empty_instruction
        && child != empty_safety
        && child != status_message
        && child != status_count
    {
        return None;
    }
    // SAFETY: WM_CTLCOLORSTATIC supplies a live HDC. System colors and the
    // cached system brush automatically follow high-contrast/theme changes.
    unsafe {
        SetTextColor(dc, GetSysColor(COLOR_WINDOWTEXT));
        SetBkColor(dc, GetSysColor(COLOR_WINDOW));
        Some(GetSysColorBrush(COLOR_WINDOW))
    }
}

#[cfg(test)]
mod tests {
    use super::super::{
        ACTIVE_JOURNAL_LEAF, AdmissionProgressPhase, AppearanceDialogSession,
        CANDIDATE_JOURNAL_LEAF, DEFERRED_MESSAGES, DISCARD_STAGED_JOURNAL, DeferredMessage,
        EXPORT_RECOVERY_JOURNAL, ImportKind, JournalRole, OwnerEnableGuard, StartupJournalBlock,
        TEXT_DETAILS_BUTTON_ID, admit_paths, apply_changes, clear_selection,
        defer_message_if_callback_busy, drain_deferred_messages_with,
        install_controlled_admission_worker, legacy_path,
        prepare_recovery_export_directory_for_test, publish_controlled_admission_progress,
        refresh_all_rows, run_prepared_file_dialog_with_destination_validation,
        run_prepared_preview_details, select_rows, start_import_worker_from, take_deferred_message,
        write_legacy_text,
    };
    use super::*;
    use crate::rename::{FileJournal, JournalOpenFailure};
    use crate::{
        ADD_FILES, APPEARANCE_ADVANCED, APPLY, APPLY_CONFIRM_BUTTON_ID, CancelControlState,
        DIRECTORY_DIRECT_BUTTON_ID, DISCARD_CONFIRM_BUTTON_ID, EXIT_COMMAND, IMPORT_NAMES,
        IMPORT_PATHS, NATIVE_STATUS_COLUMN_INDEX, PREVIEW_DETAILS, RESET, RESET_PATH,
        ResolvedTheme, SAVE_NAMES, SAVE_PATHS, UNIFY_PATH, UiAppearance, cancel_control_state,
    };
    use darknamer_core::{LegacyListItem, LegacyText, ProposalMutationError};
    use std::cell::{Cell, RefCell};
    use std::fs;
    use std::path::PathBuf;
    use std::sync::Mutex;
    use std::sync::atomic::AtomicBool;
    use std::sync::mpsc::{Sender, channel, sync_channel};
    use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
    use windows_sys::Win32::UI::WindowsAndMessaging::IDCANCEL;

    #[test]
    fn production_header_sort_tracks_order_selection_focus_and_native_flags() -> io::Result<()> {
        use super::super::LIST_ID;
        use super::super::command_dispatch::{focused_index, selected_indices};
        use windows_sys::Win32::UI::Controls::{
            HDF_SORTDOWN, HDF_SORTUP, HDI_FORMAT, HDITEMW, HDM_GETITEMW, HDS_BUTTONS, LVIS_FOCUSED,
            LVIS_SELECTED, LVITEMW, LVM_GETHEADER, LVM_SETITEMSTATE, LVS_NOSORTHEADER,
        };
        use windows_sys::Win32::UI::WindowsAndMessaging::{GWL_STYLE, GetWindowLongPtrW};

        for custom in [false, true] {
            let dir = tempfile::tempdir()?;
            with_production_test_window(dir.path(), custom, custom, |window| {
                let list = {
                    let mut lease =
                        try_app_state(window).ok_or_else(|| io::Error::other("missing state"))?;
                    let state = lease.state_mut();
                    for column in &mut state.column_states[3..] {
                        column.set_visible(true);
                    }
                    state.shown_columns = shown_columns(&state.column_states);
                    let rows = [
                        (r"C:\fixture\c.txt", 42, 2),
                        (r"C:\fixture\a.txt", u64::from(u32::MAX) + 2, 3),
                        (r"C:\fixture\b.txt", 2, 1),
                    ]
                    .map(|(path, size, created)| {
                        LegacyListItem::new_with_actual_size(
                            path,
                            false,
                            size as u32,
                            size,
                            created,
                            0,
                        )
                    });
                    for row in rows {
                        assert_eq!(state.model.append(row), Ok(true));
                    }
                    state.commit_known_model_change(true);
                    list_view::refresh(state);
                    arrange(window, state);
                    state.list_window
                };
                // SAFETY: the ListView is a live child of the test window and
                // returns its borrowed native Header control.
                let header = unsafe { SendMessageW(list, LVM_GETHEADER, 0, 0) } as HWND;
                assert!(!header.is_null());
                // SAFETY: both controls are live and GWL_STYLE returns scalar bits.
                let (list_style, header_style) = unsafe {
                    (
                        GetWindowLongPtrW(list, GWL_STYLE) as u32,
                        GetWindowLongPtrW(header, GWL_STYLE) as u32,
                    )
                };
                assert_eq!(list_style & LVS_NOSORTHEADER, 0);
                assert_ne!(header_style & HDS_BUTTONS, 0);
                list_view::assert_header_click_routing(header);
                let read_formats = || {
                    std::array::from_fn::<_, { crate::NATIVE_LIST_COLUMN_COUNT }, _>(|column| {
                        let mut item = HDITEMW {
                            mask: HDI_FORMAT,
                            ..HDITEMW::default()
                        };
                        // SAFETY: each item index is in the live report header and
                        // the format output stays writable for the call.
                        let loaded = unsafe {
                            SendMessageW(header, HDM_GETITEMW, column, (&raw mut item) as LPARAM)
                        };
                        assert_ne!(loaded, 0);
                        item.fmt
                    })
                };
                let baseline_formats = read_formats();
                let check_indicator = |expected| {
                    let formats = read_formats();
                    let mask = HDF_SORTUP | HDF_SORTDOWN;
                    let active = formats
                        .iter()
                        .copied()
                        .enumerate()
                        .filter_map(|(index, format)| {
                            (format & mask != 0).then_some((index, format & mask))
                        })
                        .collect::<Vec<_>>();
                    assert_eq!(
                        active,
                        Option::<(usize, i32)>::into_iter(expected).collect::<Vec<_>>()
                    );
                    assert_eq!(
                        formats.map(|format| format & !mask),
                        baseline_formats.map(|format| format & !mask)
                    );
                };
                let click = |source, column| {
                    let notification = NMLISTVIEW {
                        hdr: NMHDR {
                            hwndFrom: source,
                            idFrom: LIST_ID,
                            code: LVN_COLUMNCLICK,
                        },
                        iItem: -1,
                        iSubItem: column,
                        ..NMLISTVIEW::default()
                    };
                    // SAFETY: the synchronous production WndProc reads the live
                    // NMLISTVIEW. No AppState lease is held across this call.
                    unsafe {
                        SendMessageW(
                            window,
                            WM_NOTIFY,
                            LIST_ID,
                            (&raw const notification) as LPARAM,
                        )
                    };
                };
                let check_rows = |expected, selected: &[usize], focused| {
                    let lease =
                        try_app_state(window).ok_or_else(|| io::Error::other("missing state"))?;
                    let state = lease.state();
                    assert_eq!(
                        state
                            .model
                            .items()
                            .iter()
                            .map(|item| item.current_name().to_string_lossy())
                            .collect::<Vec<_>>(),
                        expected,
                    );
                    assert_eq!(selected_indices(list), selected);
                    assert_eq!(focused_index(list), focused);
                    Ok::<_, io::Error>(state.model_revision)
                };
                let item = LVITEMW {
                    stateMask: LVIS_SELECTED | LVIS_FOCUSED,
                    state: LVIS_SELECTED | LVIS_FOCUSED,
                    ..LVITEMW::default()
                };
                // SAFETY: the live row zero exists and the ListView reads the
                // stack item synchronously to set selection and focus.
                let selection_set =
                    unsafe { SendMessageW(list, LVM_SETITEMSTATE, 0, (&raw const item) as LPARAM) };
                assert_ne!(selection_set, 0);

                let revision = check_rows(["c.txt", "a.txt", "b.txt"], &[0], Some(0))?;
                click(header, 0);
                for unsupported in [-1, 1, 2, 7] {
                    click(list, unsupported);
                }
                {
                    let mut lease =
                        try_app_state(window).ok_or_else(|| io::Error::other("missing state"))?;
                    lease.state_mut().mutation_locked = true;
                }
                click(list, 0);
                {
                    let mut lease =
                        try_app_state(window).ok_or_else(|| io::Error::other("missing state"))?;
                    lease.state_mut().mutation_locked = false;
                }
                assert_eq!(
                    check_rows(["c.txt", "a.txt", "b.txt"], &[0], Some(0))?,
                    revision
                );
                check_indicator(None);

                click(list, 0);
                assert_ne!(
                    check_rows(["a.txt", "b.txt", "c.txt"], &[2], Some(2))?,
                    revision
                );
                check_indicator(Some((0, HDF_SORTUP)));
                click(list, 0);
                check_rows(["c.txt", "b.txt", "a.txt"], &[0], Some(0))?;
                check_indicator(Some((0, HDF_SORTDOWN)));
                click(list, 4);
                let sorted_revision = check_rows(["b.txt", "c.txt", "a.txt"], &[1], Some(1))?;
                check_indicator(Some((4, HDF_SORTUP)));
                click(list, 6);
                assert_eq!(
                    check_rows(["b.txt", "c.txt", "a.txt"], &[1], Some(1))?,
                    sorted_revision
                );
                check_indicator(Some((6, HDF_SORTUP)));

                // SAFETY: the pointer-free command goes through the live
                // production WndProc with no AppState lease held here.
                unsafe { SendMessageW(window, WM_COMMAND, usize::from(crate::MOVE_UP), 0) };
                check_rows(["c.txt", "b.txt", "a.txt"], &[0], Some(0))?;
                check_indicator(None);
                Ok(())
            })?;
        }
        Ok(())
    }

    #[test]
    fn native_divider_fit_survives_the_next_layout() -> io::Result<()> {
        use windows_sys::Win32::UI::Controls::{
            HDN_DIVIDERDBLCLICKW, LVM_GETCOLUMNWIDTH, LVM_GETHEADER, NMHEADERW,
        };
        let dir = tempfile::tempdir()?;
        with_production_test_window(dir.path(), false, false, |window| {
            let (list, original, revision) = {
                let mut lease =
                    try_app_state(window).ok_or_else(|| io::Error::other("missing state"))?;
                let state = lease.state_mut();
                assert_eq!(
                    state.model.append(LegacyListItem::new_with_actual_size(
                        r"C:\fixture\A much longer example filename.txt",
                        false,
                        7,
                        7,
                        0,
                        0,
                    )),
                    Ok(true)
                );
                state.commit_known_model_change(true);
                state.column_states[0].record_user_resize(60, BASE_DPI);
                list_view::refresh(state);
                arrange(window, state);
                (state.list_window, state.column_states, state.model_revision)
            };
            // SAFETY: the test owns the live list and borrows its header.
            let header = unsafe { SendMessageW(list, LVM_GETHEADER, 0, 0) } as HWND;
            assert!(!header.is_null());
            let width = || {
                // SAFETY: the live report list returns the width as a scalar.
                unsafe { SendMessageW(list, LVM_GETCOLUMNWIDTH, 0, 0) as i32 }
            };
            let before = width();
            let mut event = NMHEADERW {
                hdr: NMHDR {
                    hwndFrom: header,
                    idFrom: 0,
                    code: HDN_DIVIDERDBLCLICKW,
                },
                iItem: 0,
                ..NMHEADERW::default()
            };
            // SAFETY: this synchronous notification borrows the stack event.
            // No state lease spans the native ListView's content measurement.
            unsafe { SendMessageW(list, WM_NOTIFY, 0, (&raw mut event) as LPARAM) };
            let fitted = width();
            assert!(fitted > before, "native fit {before} -> {fitted}");
            let mut lease =
                try_app_state(window).ok_or_else(|| io::Error::other("missing state"))?;
            let state = lease.state_mut();
            let mut expected = original;
            expected[0].record_auto_fit(fitted, state.dpi);
            assert!(expected[0].width_px(state.dpi) >= fitted);
            assert_eq!(state.column_states, expected);
            assert_eq!(state.model_revision, revision);
            assert_eq!(state.sort_mode, None);
            arrange(window, state);
            assert_eq!(width(), expected[0].width_px(state.dpi));
            Ok(())
        })
    }

    #[test]
    fn preference_read_failure_preserves_original_on_production_close()
    -> Result<(), Box<dyn std::error::Error>> {
        use crate::preferences::{
            appearance_path_for_journal_root, language_path_for_journal_root,
            path_for_journal_root, save, save_appearance, save_language,
        };
        use std::os::windows::fs::OpenOptionsExt;
        use std::time::{Duration, Instant};
        use windows_sys::Win32::UI::WindowsAndMessaging::{PM_REMOVE, PeekMessageW};

        for (failed_preference, edit) in [
            (0, false),
            (1, false),
            (2, false),
            (0, true),
            (1, true),
            (2, true),
        ] {
            let dir = tempfile::tempdir()?;
            let runtime = initialize_safe_runtime_at(dir.path())?;
            let columns_path = path_for_journal_root(runtime.root.path());
            let appearance_path = appearance_path_for_journal_root(runtime.root.path());
            let language_path = language_path_for_journal_root(runtime.root.path());
            drop(runtime);
            let mut columns = crate::default_column_states();
            columns[0].record_user_resize(320, BASE_DPI);
            let appearance = UiAppearance {
                theme: AppThemeMode::Light,
                ..UiAppearance::default()
            };
            save(&columns_path, &columns)?;
            save_appearance(&appearance_path, appearance)?;
            save_language(&language_path, crate::i18n::LanguagePreference::Japanese)?;
            let path = match failed_preference {
                0 => &columns_path,
                1 => &appearance_path,
                _ => &language_path,
            };
            let original = fs::read(path)?;
            let obstruction = fs::OpenOptions::new().read(true).share_mode(0).open(path)?;
            with_production_test_window(dir.path(), false, false, |window| {
                let state =
                    try_app_state(window).ok_or_else(|| io::Error::other("missing state"))?;
                match failed_preference {
                    0 => assert_eq!(state.state().column_states, crate::default_column_states()),
                    1 => assert_eq!(state.state().appearance, UiAppearance::default()),
                    _ => assert!(!state.state().language_preferences_authorized),
                }
                drop(state);
                drop(obstruction);
                if edit {
                    let mut state =
                        try_app_state(window).ok_or_else(|| io::Error::other("missing state"))?;
                    let state = state.state_mut();
                    state.column_states[0].record_user_resize(210, BASE_DPI);
                    state.appearance.theme = AppThemeMode::Dark;
                    state.persist_column_preferences();
                    state.persist_appearance_preferences();
                    let revision = state.model_revision;
                    let locks = (state.mutation_locked, state.recovery_locked);
                    state.select_language_preference(crate::i18n::LanguagePreference::English);
                    assert_eq!(state.model_revision, revision);
                    assert_eq!((state.mutation_locked, state.recovery_locked), locks);
                    // Resetting the failed preference is an in-memory edit, not write authority.
                    match failed_preference {
                        0 => {
                            state.column_states = crate::default_column_states();
                            state.persist_column_preferences();
                        }
                        1 => {
                            state.appearance = UiAppearance::default();
                            state.persist_appearance_preferences();
                        }
                        _ => state
                            .select_language_preference(crate::i18n::LanguagePreference::System),
                    }
                }
                // SAFETY: the live test window receives the ordinary production close message.
                unsafe { SendMessageW(window, WM_CLOSE, 0, 0) };
                let deadline = Instant::now() + Duration::from_secs(10);
                // SAFETY: the message storage is initialized and belongs to this UI thread.
                while unsafe { IsWindow(window) } != 0 && Instant::now() < deadline {
                    let mut message = MSG::default();
                    // SAFETY: message is writable for this thread-owned queue read;
                    // a null HWND selects this test thread's messages.
                    while unsafe { PeekMessageW(&mut message, null_mut(), 0, 0, PM_REMOVE) } != 0 {
                        // SAFETY: PeekMessageW initialized message and both calls
                        // borrow it only for the duration of this dispatch.
                        unsafe {
                            TranslateMessage(&message);
                            DispatchMessageW(&message);
                        }
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
                // SAFETY: IsWindow accepts a possibly retired scalar HWND and
                // does not dereference Rust-owned memory.
                if unsafe { IsWindow(window) } != 0 {
                    return Err(io::Error::other("production close did not retire"));
                }
                Ok(())
            })?;
            let after = fs::read(path)?;
            println!(
                "failed file: {}; before: {:02x?}; after: {:02x?}",
                match failed_preference {
                    0 => "columns",
                    1 => "appearance",
                    _ => "language",
                },
                original,
                after
            );
            assert_eq!(after, original, "unread preferences must survive close");
            if edit {
                let reopened = AppState::new(initialize_safe_runtime_at(dir.path())?);
                if failed_preference == 0 {
                    assert_eq!(reopened.appearance.theme, AppThemeMode::Dark);
                } else {
                    let mut expected = crate::default_column_states();
                    expected[0].record_user_resize(210, BASE_DPI);
                    assert_eq!(reopened.column_states, expected);
                }
                assert_eq!(
                    reopened.language_preference,
                    if failed_preference == 2 {
                        crate::i18n::LanguagePreference::Japanese
                    } else {
                        crate::i18n::LanguagePreference::English
                    }
                );
                if failed_preference == 2 {
                    assert_eq!(reopened.appearance.theme, AppThemeMode::Dark);
                }
            }
        }
        Ok(())
    }

    const FILE_DIALOG_DRAWITEM_SUBCLASS_ID: usize = 0xD4B4;
    const LIST_INFOTIP_MODAL_SUBCLASS_ID: usize = 0xD4B5;
    static FILE_DIALOG_DRAWITEM_LEASED: AtomicBool = AtomicBool::new(false);
    static LIST_INFOTIP_DEACTIVATIONS: AtomicUsize = AtomicUsize::new(0);
    static LIST_INFOTIP_POPS: AtomicUsize = AtomicUsize::new(0);
    static LIST_INFOTIP_ACTIVATIONS: AtomicUsize = AtomicUsize::new(0);
    static FILE_DIALOG_TEST_SERIAL: Mutex<()> = Mutex::new(());
    static APPEARANCE_CREATE_REENTERED: AtomicBool = AtomicBool::new(false);
    static APPEARANCE_FOCUSED: AtomicBool = AtomicBool::new(false);
    static APPEARANCE_GUARD_CREATED: AtomicBool = AtomicBool::new(false);
    static APPEARANCE_WINDOW_DESTROYED: AtomicBool = AtomicBool::new(false);
    static APPEARANCE_TEST_SERIAL: Mutex<()> = Mutex::new(());

    fn recovery_export_selection(path: &Path) -> io::Result<PreparedFileDialogSelection> {
        Ok(PreparedFileDialogSelection::RecoveryExportDirectory(
            prepare_recovery_export_directory_for_test(path)?,
        ))
    }

    #[derive(Clone, Copy, Default)]
    enum AppearanceTestMutation {
        #[default]
        None,
        Revision,
        Close,
        Confirmation,
        Session,
        Worker,
        DestroyOwner,
    }

    struct TestAppearancePlatform {
        slot: *mut AppStateSlot,
        create_failure: bool,
        arm_failure: bool,
        mutation: AppearanceTestMutation,
    }

    impl AppearanceDialogPlatform for TestAppearancePlatform {
        fn create(
            &mut self,
            owner: HWND,
            session_id: u32,
            appearance: UiAppearance,
            forced_colors: ForcedColorsState,
            system_theme: Option<ResolvedTheme>,
        ) -> io::Result<HWND> {
            // SAFETY: the test owns the live publication and create must run
            // only after the command callback released its lease.
            if let Some(lease) = unsafe { CallbackState::try_lease(self.slot) } {
                APPEARANCE_CREATE_REENTERED.store(true, Ordering::SeqCst);
                drop(lease);
            }
            if self.create_failure {
                return Err(io::Error::other("injected appearance create failure"));
            }
            let mut native = NativeAppearanceDialogPlatform;
            let window =
                native.create(owner, session_id, appearance, forced_colors, system_theme)?;
            // SAFETY: mutation uses the same live test publication between
            // external creation and the runner's installation validation.
            if let Some(mut lease) = unsafe { CallbackState::try_lease(self.slot) } {
                let state = lease.state_mut();
                match self.mutation {
                    AppearanceTestMutation::None => {}
                    AppearanceTestMutation::Revision => state.model_revision += 1,
                    AppearanceTestMutation::Close => state.close_pending = true,
                    AppearanceTestMutation::Confirmation => state.confirmation_pending = true,
                    AppearanceTestMutation::Session => state.active_prompt = Some(999),
                    AppearanceTestMutation::Worker => {
                        let started = admit_paths(owner, state, Vec::new());
                        assert!(started.is_ok());
                        finalize_admission_start(state);
                    }
                    AppearanceTestMutation::DestroyOwner => {}
                }
                drop(lease);
            }
            if matches!(self.mutation, AppearanceTestMutation::DestroyOwner) {
                // SAFETY: owner is the live test-owned window and this case
                // deliberately exercises destruction during external create.
                unsafe { DestroyWindow(owner) };
            }
            Ok(window)
        }

        fn arm(&mut self, window: HWND, session_id: u32) -> bool {
            if self.arm_failure {
                false
            } else {
                NativeAppearanceDialogPlatform.arm(window, session_id)
            }
        }

        fn focus(&mut self, window: HWND) {
            APPEARANCE_FOCUSED.store(true, Ordering::SeqCst);
            NativeAppearanceDialogPlatform.focus(window);
        }

        fn owner_guard(&mut self, owner: HWND) -> OwnerEnableGuard {
            APPEARANCE_GUARD_CREATED.store(true, Ordering::SeqCst);
            NativeAppearanceDialogPlatform.owner_guard(owner)
        }

        fn destroy(&mut self, window: HWND) {
            APPEARANCE_WINDOW_DESTROYED.store(true, Ordering::SeqCst);
            NativeAppearanceDialogPlatform.destroy(window);
        }
    }

    fn send_synthetic_drawitem(owner: HWND) {
        // SAFETY: tests pass their live, test-owned top-level window and the
        // synchronous message contains no pointer payload.
        unsafe { SendMessageW(owner, WM_DRAWITEM, 0, 0) };
    }

    extern "system" fn file_dialog_drawitem_probe(
        window: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        subclass_id: usize,
        ref_data: usize,
    ) -> LRESULT {
        if subclass_id == FILE_DIALOG_DRAWITEM_SUBCLASS_ID && message == WM_DRAWITEM {
            let slot = ref_data as *mut AppStateSlot;
            // SAFETY: the subclass refdata is the live test-owned publication
            // slot and this synchronous callback does not outlive the owner.
            if let Some(lease) = unsafe { CallbackState::try_lease(slot) } {
                FILE_DIALOG_DRAWITEM_LEASED.store(true, Ordering::SeqCst);
                drop(lease);
                return 1;
            }
        }
        // SAFETY: unchanged callback arguments are forwarded exactly once to
        // the system-owned subclass chain.
        unsafe { DefSubclassProc(window, message, wparam, lparam) }
    }

    extern "system" fn list_infotip_modal_probe(
        window: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        subclass_id: usize,
        _ref_data: usize,
    ) -> LRESULT {
        if subclass_id == LIST_INFOTIP_MODAL_SUBCLASS_ID {
            if message == TTM_ACTIVATE {
                if wparam == 0 {
                    LIST_INFOTIP_DEACTIVATIONS.fetch_add(1, Ordering::SeqCst);
                } else {
                    LIST_INFOTIP_ACTIVATIONS.fetch_add(1, Ordering::SeqCst);
                }
            } else if message == TTM_POP {
                LIST_INFOTIP_POPS.fetch_add(1, Ordering::SeqCst);
            }
        }
        // SAFETY: unchanged callback arguments are forwarded exactly once to
        // the system-owned tooltip subclass chain.
        unsafe { DefSubclassProc(window, message, wparam, lparam) }
    }

    struct PublishedFileDialogTestApp {
        owner: HWND,
        slot: *mut AppStateSlot,
        _directory: tempfile::TempDir,
    }

    impl PublishedFileDialogTestApp {
        fn new() -> Result<Self, Box<dyn std::error::Error>> {
            let directory = tempfile::tempdir()?;
            let state = AppState::new(initialize_safe_runtime_at(directory.path())?);
            let controls = INITCOMMONCONTROLSEX {
                dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
                dwICC: ICC_LISTVIEW_CLASSES | ICC_WIN95_CLASSES,
            };
            // SAFETY: controls has the exact ABI size and remains live for the
            // synchronous process-wide common-controls initialization call.
            unsafe { InitCommonControlsEx(&controls) };
            let class = wide("STATIC");
            // SAFETY: the system STATIC class and current module remain live
            // for this hidden, test-owned top-level window.
            let owner = unsafe {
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
            if owner.is_null() {
                return Err(io::Error::last_os_error().into());
            }
            let slot: *mut AppStateSlot = CallbackState::into_raw(state);
            // SAFETY: owner and slot are test-owned and remain live until Drop.
            unsafe { SetWindowLongPtrW(owner, GWLP_USERDATA, slot as isize) };
            let app = Self {
                owner,
                slot,
                _directory: directory,
            };
            // SAFETY: owner and slot remain live through app Drop, which
            // removes this exact subclass before destroying the window.
            if unsafe {
                SetWindowSubclass(
                    owner,
                    Some(file_dialog_drawitem_probe),
                    FILE_DIALOG_DRAWITEM_SUBCLASS_ID,
                    slot as usize,
                )
            } == 0
            {
                return Err(io::Error::last_os_error().into());
            }
            app.with_state(|state| create_children(owner, state))??;
            Ok(app)
        }

        fn lease(&self) -> io::Result<CallbackStateLease<AppState, DropTargetRegistrations>> {
            // SAFETY: this test owns the published UI-thread slot and callers
            // never request another lease while the returned value is live.
            unsafe { CallbackState::try_lease(self.slot) }
                .ok_or_else(|| io::Error::other("test AppState lease is unavailable"))
        }

        fn with_state<R>(&self, action: impl FnOnce(&mut AppState) -> R) -> io::Result<R> {
            let mut lease = self.lease()?;
            let result = action(lease.state_mut());
            drop(lease);
            Ok(result)
        }

        fn prepare(&self, command: u16) -> io::Result<PreparedCommandAction> {
            self.with_state(|state| dispatch_command(self.owner, state, command))?
                .ok_or_else(|| io::Error::other("file command prepared no action"))
        }

        fn dispatch_with_selector(
            &self,
            command: u16,
            selector: impl FnOnce(HWND, PreparedFileDialogKind) -> PreparedFileDialogSelection,
        ) -> io::Result<()> {
            // SAFETY: this test owns the published UI-thread slot and ends this
            // dispatch lease through the production application seam.
            let mut lease = self.lease()?;
            let action = dispatch_command(self.owner, lease.state_mut(), command);
            run_prepared_command_action_after_state_release(
                lease,
                self.owner,
                action,
                selector,
                select_prepared_task_dialog,
                NativeAppearanceDialogPlatform,
            )
            .ok_or_else(|| io::Error::other("file command prepared no action"))?;
            Ok(())
        }

        fn dispatch_with_fallible_selector(
            &self,
            command: u16,
            selector: impl FnOnce(
                HWND,
                PreparedFileDialogKind,
            ) -> io::Result<PreparedFileDialogSelection>,
        ) -> io::Result<()> {
            let selection_error = std::cell::RefCell::new(None);
            self.dispatch_with_selector(command, |owner, kind| match selector(owner, kind) {
                Ok(selection) => selection,
                Err(error) => {
                    *selection_error.borrow_mut() = Some(error);
                    PreparedFileDialogSelection::Cancelled
                }
            })?;
            match selection_error.into_inner() {
                Some(error) => Err(error),
                None => Ok(()),
            }
        }

        fn dispatch_task_with_selector(
            &self,
            command: u16,
            selector: impl FnOnce(HWND, &PreparedTaskDialogSpec) -> io::Result<i32>,
        ) -> io::Result<()> {
            // SAFETY: this test owns the published UI-thread slot and ends this
            // dispatch lease through the production application seam.
            let mut lease = self.lease()?;
            let action = dispatch_command(self.owner, lease.state_mut(), command);
            run_prepared_command_action_after_state_release(
                lease,
                self.owner,
                action,
                select_prepared_file_dialog,
                selector,
                NativeAppearanceDialogPlatform,
            )
            .ok_or_else(|| io::Error::other("task-dialog command prepared no action"))?;
            Ok(())
        }

        fn dispatch_appearance_with_platform(
            &self,
            platform: impl AppearanceDialogPlatform,
        ) -> io::Result<()> {
            let mut lease = self.lease()?;
            let action = dispatch_command(self.owner, lease.state_mut(), APPEARANCE_ADVANCED);
            run_prepared_command_action_after_state_release(
                lease,
                self.owner,
                action,
                select_prepared_file_dialog,
                select_prepared_task_dialog,
                platform,
            )
            .ok_or_else(|| io::Error::other("appearance command prepared no action"))?;
            Ok(())
        }

        fn install_staged_intent(&self) -> Result<(PathBuf, Vec<u8>), Box<dyn std::error::Error>> {
            self.with_state(
                |state| -> Result<(PathBuf, Vec<u8>), Box<dyn std::error::Error>> {
                    let journal = FileJournal::create_candidate(
                        &state.journal_root,
                        CANDIDATE_JOURNAL_LEAF,
                        ACTIVE_JOURNAL_LEAF,
                    )?;
                    let step = crate::rename::JournalStep::new(
                        crate::rename::EntryId::new(1),
                        LegacyText::from(r"C:\fixture\before.txt"),
                        LegacyText::from(r"C:\fixture\after.txt"),
                        crate::rename::EntryIdentity::new(7, 11),
                        crate::rename::EntryIdentity::new(7, 1),
                        crate::rename::EntryIdentity::new(7, 1),
                        crate::rename::TemporaryPhase::None,
                    );
                    let path = journal.path().to_path_buf();
                    drop(journal);
                    let bytes = crate::rename::encode_journal_records(&[
                        crate::rename::JournalRecord::Intent {
                            plan: crate::rename::PlanId::from_fingerprint(7),
                            steps: vec![step].into_boxed_slice(),
                        },
                    ])?;
                    fs::write(&path, &bytes)?;
                    let journal = FileJournal::open_candidate_existing_retained(
                        &state.journal_root,
                        CANDIDATE_JOURNAL_LEAF,
                        ACTIVE_JOURNAL_LEAF,
                    )?;
                    state.staged_journal = Some(journal);
                    state.recovery_locked = true;
                    update_controls(state);
                    Ok((path, bytes))
                },
            )?
        }

        fn drain_admission(&self) -> io::Result<()> {
            for _ in 0..200 {
                let finished = self.with_state(|state| {
                    state
                        .admission_worker
                        .as_ref()
                        .is_some_and(|worker| worker.handle.is_finished())
                })?;
                if finished {
                    self.with_state(|state| handle_admission_completion(self.owner, state))?;
                    return Ok(());
                }
                if self.with_state(|state| state.admission_worker.is_none())? {
                    return Ok(());
                }
                thread::sleep(std::time::Duration::from_millis(10));
            }
            Err(io::Error::other("admission worker did not finish"))
        }

        fn drain_import(&self) -> io::Result<()> {
            for _ in 0..200 {
                let finished = self.with_state(|state| {
                    state
                        .import_worker
                        .as_ref()
                        .is_some_and(|worker| worker.handle.is_finished())
                })?;
                if finished {
                    self.with_state(|state| handle_import_completion(self.owner, state))?;
                    return Ok(());
                }
                thread::sleep(std::time::Duration::from_millis(10));
            }
            Err(io::Error::other("import worker did not finish"))
        }

        fn finish_directory_admission_with_selector(
            &self,
            selector: impl FnOnce(HWND, &PreparedTaskDialogSpec) -> io::Result<i32>,
        ) -> io::Result<()> {
            for _ in 0..200 {
                // SAFETY: the test owns the published UI-thread slot. The
                // production wrapper releases this lease before selection.
                let mut lease = self.lease()?;
                let finished = lease
                    .state()
                    .admission_worker
                    .as_ref()
                    .is_some_and(|worker| worker.handle.is_finished());
                if finished {
                    let prepared = handle_admission_completion(self.owner, lease.state_mut());
                    run_prepared_worker_task_dialog_after_state_release(
                        lease, self.owner, prepared, selector,
                    );
                    return Ok(());
                }
                drop(lease);
                thread::sleep(std::time::Duration::from_millis(10));
            }
            Err(io::Error::other(
                "directory admission worker did not finish",
            ))
        }

        fn finish_plan_with_selector(
            &self,
            selector: impl FnOnce(HWND, &PreparedTaskDialogSpec) -> io::Result<i32>,
        ) -> io::Result<()> {
            for _ in 0..400 {
                // SAFETY: the test owns the published UI-thread slot. The
                // production wrapper releases this lease before selection.
                let mut lease = self.lease()?;
                let finished = lease
                    .state()
                    .plan_worker
                    .as_ref()
                    .is_some_and(|worker| worker.handle.is_finished());
                if finished {
                    let prepared = handle_plan_completion(self.owner, lease.state_mut());
                    run_prepared_worker_task_dialog_after_state_release(
                        lease, self.owner, prepared, selector,
                    );
                    return Ok(());
                }
                drop(lease);
                thread::sleep(std::time::Duration::from_millis(10));
            }
            Err(io::Error::other("plan worker did not finish"))
        }

        fn drain_apply(&self) -> io::Result<()> {
            for _ in 0..400 {
                let finished = self.with_state(|state| {
                    state
                        .apply_worker
                        .as_ref()
                        .is_some_and(|worker| worker.handle.is_finished())
                })?;
                if finished {
                    self.with_state(|state| handle_apply_completion(self.owner, state))?;
                    return Ok(());
                }
                thread::sleep(std::time::Duration::from_millis(10));
            }
            Err(io::Error::other("apply worker did not finish"))
        }

        fn assert_session_cleared(&self) -> io::Result<()> {
            let active = self.with_state(|state| state.active_prompt)?;
            if active.is_some() {
                Err(io::Error::other("file-dialog session was not cleared"))
            } else {
                Ok(())
            }
        }
    }

    impl Drop for PublishedFileDialogTestApp {
        fn drop(&mut self) {
            // A failed assertion or timeout can leave a test admission worker
            // live. Join it while the owner HWND is still published so its
            // completion wake cannot target a later recycled test window.
            finish_apply_after_message_loop_failure(self.owner);
            let mut cancelled_appearance = None;
            // SAFETY: Drop owns the published slot and window. It mirrors the
            // production child cleanup order before unpublishing and reclaiming.
            unsafe {
                if let Some(mut lease) = CallbackState::try_lease(self.slot) {
                    let state = lease.state_mut();
                    cancelled_appearance = cancel_appearance_dialog(self.owner, state);
                    remove_list_view_notification_subclass(state.list_window);
                    if let Some(rail) = state.left_rail.take() {
                        rail.destroy();
                    }
                    if let Some(rail) = state.right_rail.take() {
                        rail.destroy();
                    }
                    drop(lease);
                }
                if let Some(cancelled) = cancelled_appearance {
                    destroy_cancelled_appearance_dialog(cancelled);
                }
                RemoveWindowSubclass(
                    self.owner,
                    Some(file_dialog_drawitem_probe),
                    FILE_DIALOG_DRAWITEM_SUBCLASS_ID,
                );
                SetWindowLongPtrW(self.owner, GWLP_USERDATA, 0);
                DestroyWindow(self.owner);
                discard_deferred_messages(self.owner);
                let _disposition = CallbackState::request_reclaim(self.slot);
            }
        }
    }

    struct ControlledImportRelease<'a> {
        app: &'a PublishedFileDialogTestApp,
        sender: Option<Sender<()>>,
        joined: bool,
    }

    impl ControlledImportRelease<'_> {
        fn release_and_join(&mut self) -> io::Result<()> {
            if self.joined {
                return Ok(());
            }
            if let Some(sender) = self.sender.take() {
                let _sent = sender.send(());
            }
            if self.app.with_state(|state| state.import_worker.is_some())? {
                self.app.drain_import()?;
            }
            self.joined = true;
            Ok(())
        }
    }

    impl Drop for ControlledImportRelease<'_> {
        fn drop(&mut self) {
            // Release a controlled read before the test app's Drop reaches its
            // process-fatal live-import check, including an assertion unwind
            // or a failed first retirement attempt after the sender was used.
            if let Err(error) = self.release_and_join() {
                eprintln!("controlled import retirement failed: {error}");
                std::process::abort();
            }
        }
    }

    #[test]
    fn main_window_modal_guard_suppresses_and_restores_the_list_infotip()
    -> Result<(), Box<dyn std::error::Error>> {
        let _serial = FILE_DIALOG_TEST_SERIAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let app = PublishedFileDialogTestApp::new()?;
        let list_window = app.with_state(|state| state.list_window)?;
        // SAFETY: list_window is the live test-owned production ListView; this
        // synchronous scalar query returns its borrowed tooltip HWND.
        let tooltip = unsafe { SendMessageW(list_window, LVM_GETTOOLTIPS, 0, 0) as HWND };
        if tooltip.is_null() {
            return Err(io::Error::other("production ListView has no infotip control").into());
        }
        LIST_INFOTIP_DEACTIVATIONS.store(0, Ordering::SeqCst);
        LIST_INFOTIP_POPS.store(0, Ordering::SeqCst);
        LIST_INFOTIP_ACTIVATIONS.store(0, Ordering::SeqCst);
        // SAFETY: tooltip remains owned by app's live ListView through the
        // balanced removal below, and the callback retains no borrowed data.
        if unsafe {
            SetWindowSubclass(
                tooltip,
                Some(list_infotip_modal_probe),
                LIST_INFOTIP_MODAL_SUBCLASS_ID,
                0,
            )
        } == 0
        {
            return Err(io::Error::last_os_error().into());
        }

        {
            let _guard = MainWindowListInfotipModalGuard::new(app.owner);
            assert_eq!(LIST_INFOTIP_DEACTIVATIONS.load(Ordering::SeqCst), 1);
            assert_eq!(LIST_INFOTIP_POPS.load(Ordering::SeqCst), 1);
            assert_eq!(LIST_INFOTIP_ACTIVATIONS.load(Ordering::SeqCst), 0);
        }
        assert_eq!(LIST_INFOTIP_ACTIVATIONS.load(Ordering::SeqCst), 1);

        // SAFETY: this removes the exact test callback installed on the same
        // still-live tooltip; removal is idempotent and carries no refdata.
        unsafe {
            RemoveWindowSubclass(
                tooltip,
                Some(list_infotip_modal_probe),
                LIST_INFOTIP_MODAL_SUBCLASS_ID,
            )
        };
        Ok(())
    }

    #[test]
    fn preview_details_are_read_only_and_require_one_synchronized_row()
    -> Result<(), Box<dyn std::error::Error>> {
        let _serial = FILE_DIALOG_TEST_SERIAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let app = PublishedFileDialogTestApp::new()?;
        let mut prepared_details = None;
        app.with_state(|state| {
            assert!(!state.preview_details_available(0));
            assert_eq!(
                state
                    .model
                    .append_batch(vec![LegacyListItem::new_with_actual_size(
                        r"C:\fixture\sample.txt",
                        false,
                        1,
                        1,
                        0,
                        0,
                    )]),
                Ok(1)
            );
            assert!(state.model.prefix_complete(&LegacyText::from("?")).is_ok());
            refresh(state);
            select_rows(state.list_window, &[0]);
            assert!(state.preview_details_available(1));
            assert!(!state.preview_details_available(2));
            let revision = state.model_revision;
            let names = state.model.export_names();
            prepared_details = dispatch_command(app.owner, state, PREVIEW_DETAILS);
            assert!(state.mutation_locked);
            assert_eq!(state.model_revision, revision);
            assert_eq!(state.model.export_names(), names);
            assert!(state.active_journal.is_none());
        })?;
        let mut shown = false;
        let Some(PreparedCommandAction::PreviewDetails(prepared)) = prepared_details else {
            return Err("selected details were not prepared".into());
        };
        run_prepared_preview_details(app.owner, prepared, |_, details| {
            let text = &details.text;
            let caption = &details.caption;
            shown = true;
            assert!(caption.contains("선택 항목 진단"));
            assert!(text.contains("Windows에서 금지된 문자"));
            assert!(text.contains("수정하세요"));
            assert!(text.contains("현재 이름: sample.txt"));
            assert!(text.contains("변경 후 이름: ?sample.txt"));
            assert!(text.contains(r"현재 전체 경로: C:\fixture\sample.txt"));
            assert!(text.contains(r"대상 전체 경로: C:\fixture\?sample.txt"));
            assert!(text.contains("파일 시스템 검사와 실행 확인은 변경 적용 시 별도"));
            Ok(())
        });
        assert!(shown);
        app.with_state(|state| {
            assert!(!state.mutation_locked);
            assert!(state.active_prompt.is_none());
            state.mark_preview_sync_failed();
            assert!(!state.preview_details_available(1));
            assert!(dispatch_command(app.owner, state, PREVIEW_DETAILS).is_none());
            state.mark_preview_synchronized();
            state.mutation_locked = true;
            assert!(!state.preview_details_available(1));
            state.mutation_locked = false;
        })?;
        assert!(!has_deferred_messages(app.owner));
        Ok(())
    }

    #[test]
    fn preview_details_snapshot_tracks_each_explicit_selection()
    -> Result<(), Box<dyn std::error::Error>> {
        let _serial = FILE_DIALOG_TEST_SERIAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let app = PublishedFileDialogTestApp::new()?;
        app.with_state(|state| {
            for parent in ["first", "second"] {
                state.model.append(LegacyListItem::new_with_actual_size(
                    format!(r"C:\fixture\{parent}\한글-𠮷.txt").as_str(),
                    false,
                    1,
                    1,
                    0,
                    0,
                ))?;
            }
            refresh(state);
            select_rows(state.list_window, &[0]);
            Ok::<_, darknamer_core::ProposalMutationError>(())
        })??;
        let first = app.prepare(PREVIEW_DETAILS)?;
        let PreparedCommandAction::PreviewDetails(first) = first else {
            return Err("first details were not prepared".into());
        };
        run_prepared_preview_details(app.owner, first, |_, details| {
            assert!(details.text.contains(r"C:\fixture\first\한글-𠮷.txt"));
            app.with_state(|state| {
                clear_selection(state.list_window);
                select_rows(state.list_window, &[1]);
            })?;
            assert!(!details.text.contains(r"C:\fixture\second\한글-𠮷.txt"));
            Ok(())
        });
        let second = app.prepare(PREVIEW_DETAILS)?;
        let PreparedCommandAction::PreviewDetails(second) = second else {
            return Err("second details were not prepared".into());
        };
        run_prepared_preview_details(app.owner, second, |_, details| {
            assert!(details.text.contains(r"C:\fixture\second\한글-𠮷.txt"));
            assert!(!details.text.contains(r"C:\fixture\first\한글-𠮷.txt"));
            Ok(())
        });
        app.assert_session_cleared()?;
        Ok(())
    }

    #[test]
    fn native_initial_resize_fits_an_edge_window_inside_its_work_area()
    -> Result<(), Box<dyn std::error::Error>> {
        let app = PublishedFileDialogTestApp::new()?;
        let original_work = nearest_monitor_work_area(app.owner)?;
        resize_to_initial_dpi(
            app.owner,
            WindowPlacement {
                x: original_work.right - 1,
                y: original_work.bottom - 1,
                width: 100,
                height: 100,
            },
        )?;

        let selected_work = nearest_monitor_work_area(app.owner)?;
        let lease = app.lease()?;
        let placement = initial_dpi_placement(app.owner, lease.state())?;
        drop(lease);
        resize_to_initial_dpi(app.owner, placement)?;
        let actual = window_rect(app.owner)?;

        assert_eq!(actual.left, placement.x);
        assert_eq!(actual.top, placement.y);
        assert_eq!(actual.right - actual.left, placement.width);
        assert_eq!(actual.bottom - actual.top, placement.height);
        assert!(actual.left >= selected_work.left);
        assert!(actual.top >= selected_work.top);
        assert!(actual.right <= selected_work.right);
        assert!(actual.bottom <= selected_work.bottom);
        Ok(())
    }

    #[test]
    fn real_file_dialog_pipeline_routes_all_commands_and_cleans_sessions()
    -> Result<(), Box<dyn std::error::Error>> {
        let _serial = FILE_DIALOG_TEST_SERIAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let app = PublishedFileDialogTestApp::new()?;
        FILE_DIALOG_DRAWITEM_LEASED.store(false, Ordering::SeqCst);
        app.dispatch_with_selector(ADD_FILES, |owner, kind| {
            assert!(matches!(kind, PreparedFileDialogKind::AddFiles { .. }));
            // SAFETY: owner is the live test window. The synchronous subclass
            // callback attempts the same AppState lease as production drawing.
            send_synthetic_drawitem(owner);
            PreparedFileDialogSelection::Cancelled
        })?;
        assert!(FILE_DIALOG_DRAWITEM_LEASED.load(Ordering::SeqCst));
        app.assert_session_cleared()?;

        app.dispatch_with_selector(ADD_FILES, |_, kind| {
            assert!(matches!(kind, PreparedFileDialogKind::AddFiles { .. }));
            PreparedFileDialogSelection::AddFiles(Vec::new())
        })?;
        app.assert_session_cleared()?;
        app.drain_admission()?;

        for (command, names, leaf) in [
            (SAVE_NAMES, true, "saved-names.txt"),
            (SAVE_PATHS, false, "saved-paths.txt"),
        ] {
            let output = app._directory.path().join(leaf);
            let target = crate::rename::windows_native::prepare_text_export_target(&output)?;
            app.dispatch_with_selector(command, |_, kind| match kind {
                PreparedFileDialogKind::SaveText {
                    text,
                    names: actual,
                } if actual == names => PreparedFileDialogSelection::SaveText { target, text },
                _ => PreparedFileDialogSelection::Cancelled,
            })?;
            assert!(output.is_file());
            app.assert_session_cleared()?;
        }

        let imported_names = app._directory.path().join("import-names.txt");
        write_legacy_text(&imported_names, &LegacyText::from("name.txt"))?;
        app.dispatch_with_selector(IMPORT_NAMES, |_, kind| {
            assert!(matches!(kind, PreparedFileDialogKind::ImportNames));
            PreparedFileDialogSelection::ImportNames(imported_names)
        })?;
        app.drain_import()?;
        app.assert_session_cleared()?;

        let imported_paths = app._directory.path().join("import-paths.txt");
        write_legacy_text(&imported_paths, &LegacyText::default())?;
        app.dispatch_with_selector(IMPORT_PATHS, |_, kind| {
            assert!(matches!(kind, PreparedFileDialogKind::ImportPaths));
            PreparedFileDialogSelection::ImportPaths(imported_paths)
        })?;
        let assert_cancel = |state: &AppState, active: bool| {
            use windows_sys::Win32::UI::WindowsAndMessaging::{
                GWL_STYLE, GetWindowLongW, WS_VISIBLE,
            };
            let cancel = state.cancel_worker;
            assert!(!cancel.is_null());
            // SAFETY: the test owns the live button. Query its own visibility
            // style because the test's top-level parent intentionally stays hidden.
            let (enabled, visible) = unsafe {
                (
                    IsWindowEnabled(cancel) != 0,
                    GetWindowLongW(cancel, GWL_STYLE) as u32 & WS_VISIBLE != 0,
                )
            };
            assert_eq!((enabled, visible), (active, active));
        };
        let assert_locked = |state: &mut AppState| {
            assert_cancel(state, true);
            assert!(state.mutation_locked);
            assert!(state.apply_locked());
            assert!(!state.command_states[usize::from(IMPORT_PATHS - APPLY)]);
            assert_eq!(
                cancel_control_state(state.worker_activity()),
                CancelControlState::Enabled
            );
        };
        app.with_state(assert_locked)?;
        app.drain_import()?;
        app.assert_session_cleared()?;
        app.with_state(|state| {
            assert!(state.import_worker.is_none());
            assert!(state.admission_worker.is_some());
            assert_locked(state);
        })?;
        app.drain_admission()?;
        app.with_state(|state| {
            assert_cancel(state, false);
            assert!(state.admission_worker.is_none());
            assert!(!state.mutation_locked);
            assert!(state.command_states[usize::from(IMPORT_PATHS - APPLY)]);
            assert_eq!(
                cancel_control_state(state.worker_activity()),
                CancelControlState::Hidden
            );
        })?;
        Ok(())
    }

    #[test]
    fn import_worker_retires_before_cancelled_or_stale_results_can_touch_model()
    -> Result<(), Box<dyn std::error::Error>> {
        let _serial = FILE_DIALOG_TEST_SERIAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let app = PublishedFileDialogTestApp::new()?;
        app.with_state(|state| {
            state.model.append(LegacyListItem::new_with_actual_size(
                r"C:\fixture\original.txt",
                false,
                1,
                1,
                0,
                0,
            ))
        })??;

        for phase in 0..4 {
            let (entered_sender, entered_receiver) = sync_channel(0);
            let (release_sender, release_receiver) = sync_channel(0);
            let session_id = u64::try_from(phase + 1)?;
            // The controlled read cannot finish before release. The UI start
            // call must return promptly even while that read is stalled.
            let start = std::time::Instant::now();
            app.with_state(|state| {
                state.active_prompt = Some(session_id);
                let revision = state.revision();
                start_import_worker_from(
                    app.owner,
                    state,
                    session_id,
                    revision,
                    ImportKind::Names,
                    move |_| {
                        entered_sender
                            .send(())
                            .map_err(|_| io::Error::other("test entry receiver closed"))?;
                        release_receiver
                            .recv()
                            .map_err(|_| io::Error::other("test release sender closed"))?;
                        Ok(LegacyText::from("changed.txt"))
                    },
                )
            })??;
            assert!(start.elapsed() < std::time::Duration::from_secs(2));
            entered_receiver.recv_timeout(std::time::Duration::from_secs(5))?;
            app.with_state(|state| {
                assert!(state.import_worker.is_some());
                assert!(state.mutation_locked);
                assert_eq!(state.active_prompt, Some(session_id));
                assert_eq!(
                    state.model.items()[0].proposed_name(),
                    &LegacyText::from("original.txt")
                );
                match phase {
                    0 => request_active_worker_cancel(state),
                    1 => state.commit_known_model_change(true),
                    2 => state.active_prompt = Some(99),
                    _ => (),
                }
            })?;
            release_sender.send(())?;
            app.drain_import()?;
            app.with_state(|state| {
                assert!(state.import_worker.is_none());
                assert!(!state.mutation_locked);
                assert_eq!(state.active_prompt, (phase == 2).then_some(99));
                let expected = if phase == 3 {
                    "changed.txt"
                } else {
                    "original.txt"
                };
                assert_eq!(
                    state.model.items()[0].proposed_name(),
                    &LegacyText::from(expected)
                );
                if phase == 2 {
                    state.active_prompt = None;
                }
            })?;
        }
        let (entered_sender, entered_receiver) = sync_channel(0);
        let (release_sender, release_receiver) = sync_channel(0);
        app.with_state(|state| {
            state.active_prompt = Some(5);
            let revision = state.revision();
            start_import_worker_from(
                app.owner,
                state,
                5,
                revision,
                ImportKind::Names,
                move |_| {
                    entered_sender
                        .send(())
                        .map_err(|_| io::Error::other("test entry receiver closed"))?;
                    release_receiver
                        .recv()
                        .map_err(|_| io::Error::other("test release sender closed"))?;
                    Ok(LegacyText::from("after-close.txt"))
                },
            )
        })??;
        entered_receiver.recv_timeout(std::time::Duration::from_secs(5))?;
        app.with_state(|state| {
            let _action = dispatch_command(app.owner, state, EXIT_COMMAND);
            assert!(state.close_pending);
            assert!(state.import_worker.is_some());
            assert_eq!(state.active_prompt, Some(5));
            assert!(state.mutation_locked);
        })?;
        let second = initialize_safe_runtime_at(app._directory.path());
        let error = second
            .err()
            .ok_or_else(|| io::Error::other("close-pending import released the runtime lock"))?;
        assert!(error.to_string().contains("runtime lock"));
        release_sender.send(())?;
        app.drain_import()?;
        app.with_state(|state| {
            assert!(state.import_worker.is_none());
            assert!(state.active_prompt.is_none());
            assert_eq!(
                state.model.items()[0].proposed_name(),
                &LegacyText::from("changed.txt")
            );
        })?;
        Ok(())
    }

    #[test]
    fn import_worker_controlled_provider_delay_observes_cancel_and_close()
    -> Result<(), Box<dyn std::error::Error>> {
        let _serial = FILE_DIALOG_TEST_SERIAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let app = PublishedFileDialogTestApp::new()?;
        app.with_state(|state| {
            state.model.append(LegacyListItem::new_with_actual_size(
                r"C:\fixture\original.txt",
                false,
                1,
                1,
                0,
                0,
            ))
        })??;

        let (unused_sender, unused_receiver) = channel();
        drop(unused_receiver);
        drop(ControlledImportRelease {
            app: &app,
            sender: Some(unused_sender),
            joined: false,
        });

        for (hold, close, session_id) in [
            (std::time::Duration::from_secs(2), false, 1),
            (std::time::Duration::from_secs(5), true, 2),
        ] {
            let (entered_sender, entered_receiver) = channel();
            let (release_sender, release_receiver) = channel();
            let mut release = ControlledImportRelease {
                app: &app,
                sender: Some(release_sender),
                joined: false,
            };
            app.with_state(|state| {
                state.active_prompt = Some(session_id);
                let revision = state.revision();
                start_import_worker_from(
                    app.owner,
                    state,
                    session_id,
                    revision,
                    ImportKind::Names,
                    move |_| {
                        entered_sender.send(()).map_err(|_| {
                            io::Error::other("controlled import entry receiver closed")
                        })?;
                        release_receiver.recv().map_err(|_| {
                            io::Error::other("controlled import release sender closed")
                        })?;
                        Ok(LegacyText::from("changed.txt"))
                    },
                )
            })??;
            entered_receiver.recv_timeout(std::time::Duration::from_secs(5))?;
            let held_at = std::time::Instant::now();
            let requested_at = std::time::Instant::now();
            let request_after_entry = requested_at.duration_since(held_at);
            app.with_state(|state| {
                if close {
                    let _action = dispatch_command(app.owner, state, EXIT_COMMAND);
                } else {
                    request_active_worker_cancel(state);
                }
            })?;
            let request_ack = requested_at.elapsed();
            app.with_state(|state| {
                assert!(state.import_worker.is_some());
                assert!(state.mutation_locked);
                assert_eq!(state.close_pending, close);
                assert_eq!(state.active_prompt, Some(session_id));
                assert_eq!(
                    state.model.items()[0].proposed_name(),
                    &LegacyText::from("original.txt")
                );
            })?;
            while let Some(remaining) = hold.checked_sub(held_at.elapsed()) {
                thread::sleep(remaining.min(std::time::Duration::from_millis(250)));
                app.with_state(|state| {
                    assert!(
                        state
                            .import_worker
                            .as_ref()
                            .is_some_and(|worker| !worker.handle.is_finished())
                    );
                    assert!(state.mutation_locked);
                    assert_eq!(
                        state.model.items()[0].proposed_name(),
                        &LegacyText::from("original.txt")
                    );
                })?;
            }
            let held_for = held_at.elapsed();
            let released_at = std::time::Instant::now();
            release.release_and_join()?;
            let retired_after_release = released_at.elapsed();
            release.release_and_join()?;
            app.with_state(|state| {
                assert!(state.import_worker.is_none());
                assert_eq!(state.active_prompt, None);
                assert_eq!(state.close_pending, close);
                assert_eq!(
                    state.model.items()[0].proposed_name(),
                    &LegacyText::from("original.txt")
                );
            })?;
            println!(
                "controlled-provider-observation {{\"case\":\"import-{}\",\"gate_target_ms\":{},\"gate_held_ms\":{},\"request_after_entry_ms\":{},\"direct_request_ack_ms\":{},\"joined_after_release_ms\":{},\"model_unchanged\":true}}",
                if close { "close" } else { "cancel" },
                hold.as_millis(),
                held_for.as_millis(),
                request_after_entry.as_millis(),
                request_ack.as_millis(),
                retired_after_release.as_millis(),
            );
            assert!(held_for >= hold);
            assert!(request_ack < std::time::Duration::from_millis(100));
            assert!(retired_after_release < std::time::Duration::from_secs(2));
        }
        Ok(())
    }

    #[test]
    fn reset_state_transitions_leave_a_deferred_repaint_after_model_updates()
    -> Result<(), Box<dyn std::error::Error>> {
        use windows_sys::Win32::Graphics::Gdi::{GetUpdateRect, ValidateRect};
        use windows_sys::Win32::UI::WindowsAndMessaging::IsWindowVisible;

        let _serial = FILE_DIALOG_TEST_SERIAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let directory = tempfile::tempdir()?;
        with_production_popup_window_for_test(directory.path(), false, |window| {
            // The shared popup fixture starts at the raw 464x408 CreateWindowExW
            // size. The application normally expands that size for its current
            // DPI before showing the window; without this step, 200% DPI selects
            // the menu-only layout and intentionally hides both command rails.
            let initial_placement = {
                let lease = try_app_state(window)
                    .ok_or_else(|| io::Error::other("test AppState is unavailable"))?;
                initial_dpi_placement(window, lease.state())?
            };
            resize_to_initial_dpi(window, initial_placement)?;

            let reset = {
                let mut lease = try_app_state(window)
                    .ok_or_else(|| io::Error::other("test AppState is unavailable"))?;
                let state = lease.state_mut();
                assert!(state.rails_visible);
                assert_eq!(
                    state.model.append(LegacyListItem::new(
                        r"C:\fixture\before.txt",
                        false,
                        1,
                        2,
                        3,
                    )),
                    Ok(true)
                );
                update_controls(state);
                state
                    .right_rail
                    .as_ref()
                    .and_then(|rail| rail.command_hwnd(RESET))
                    .ok_or_else(|| io::Error::other("reset button is missing"))?
            };
            // SAFETY: reset is the live test-owned command button.
            assert_ne!(unsafe { IsWindowVisible(reset) }, 0);

            for (name, enabled) in [("renamed.txt", true), ("before.txt", false)] {
                // SAFETY: reset is a live visible child. Clear prior damage so
                // this assertion observes only the next model transition.
                assert_ne!(unsafe { ValidateRect(reset, null()) }, 0);
                let mut lease = try_app_state(window)
                    .ok_or_else(|| io::Error::other("test AppState is unavailable"))?;
                assert_eq!(lease.state_mut().model.manual_change(0, name), Ok(true));
                update_controls(lease.state_mut());
                drop(lease);
                // SAFETY: both calls query the live child after every AppState
                // reference ended and do not force synchronous painting.
                let (is_enabled, has_pending_repaint) = unsafe {
                    (
                        IsWindowEnabled(reset) != 0,
                        GetUpdateRect(reset, null_mut(), 0) != 0,
                    )
                };
                assert_eq!(is_enabled, enabled);
                assert!(has_pending_repaint);
            }
            Ok(())
        })?;
        Ok(())
    }

    #[test]
    fn unify_path_dialog_is_atomic_revision_bound_and_resets_are_scoped()
    -> Result<(), Box<dyn std::error::Error>> {
        let _serial = FILE_DIALOG_TEST_SERIAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let app = PublishedFileDialogTestApp::new()?;
        app.with_state(|state| {
            assert_eq!(
                state.model.append(LegacyListItem::new(
                    r"C:\fixture\before.txt",
                    false,
                    1,
                    2,
                    3,
                )),
                Ok(true)
            );
            assert_eq!(state.model.manual_change(0, "renamed.txt"), Ok(true));
            state.commit_known_model_change(true);
            refresh_all_rows(state);
            update_controls(state);
        })?;
        let original_revision = app.with_state(|state| state.model_revision)?;

        app.dispatch_with_selector(UNIFY_PATH, |_, kind| {
            assert!(matches!(
                kind,
                PreparedFileDialogKind::UnifyDestinationParent
            ));
            PreparedFileDialogSelection::Cancelled
        })?;
        app.assert_session_cleared()?;
        assert_eq!(
            app.with_state(|state| state.model_revision)?,
            original_revision
        );

        let destination = app._directory.path().join("unified-target");
        fs::create_dir(&destination)?;
        let expected_destination = legacy_path(&destination);
        app.dispatch_with_selector(UNIFY_PATH, |owner, kind| {
            assert!(matches!(
                kind,
                PreparedFileDialogKind::UnifyDestinationParent
            ));
            send_synthetic_drawitem(owner);
            PreparedFileDialogSelection::UnifyDestinationParent(destination.clone())
        })?;
        app.assert_session_cleared()?;
        app.with_state(|state| {
            assert_eq!(state.model_revision, original_revision + 1);
            assert_eq!(state.model.items()[0].root_path(), &expected_destination);
            assert_eq!(
                state.model.items()[0].proposed_name(),
                &LegacyText::from("renamed.txt")
            );
            assert_eq!(
                state.rendered_rows.borrow()[0].values[2],
                expected_destination
            );
            assert_eq!(
                state.rendered_rows.borrow()[0].values[NATIVE_STATUS_COLUMN_INDEX],
                LegacyText::from("이동·이름 변경 예정")
            );
        })?;

        app.dispatch_with_selector(UNIFY_PATH, |_, _| {
            PreparedFileDialogSelection::UnifyDestinationParent(destination)
        })?;
        assert_eq!(
            app.with_state(|state| state.model_revision)?,
            original_revision + 1
        );

        app.with_state(|state| {
            assert!(dispatch_command(app.owner, state, RESET).is_none());
            assert_eq!(state.model_revision, original_revision + 2);
            assert_eq!(state.model.items()[0].root_path(), &expected_destination);
            assert_eq!(
                state.model.items()[0].proposed_name(),
                &LegacyText::from("before.txt")
            );
            assert_eq!(
                state.rendered_rows.borrow()[0].values[2],
                expected_destination
            );
            assert_eq!(
                state.rendered_rows.borrow()[0].values[NATIVE_STATUS_COLUMN_INDEX],
                LegacyText::from("이동 예정")
            );
        })?;

        app.with_state(|state| {
            assert!(dispatch_command(app.owner, state, RESET_PATH).is_none());
            assert_eq!(state.model_revision, original_revision + 3);
            assert_eq!(
                state.model.items()[0].root_path(),
                &LegacyText::from(r"C:\fixture")
            );
            assert_eq!(
                state.model.items()[0].proposed_name(),
                &LegacyText::from("before.txt")
            );
            assert_eq!(
                state.rendered_rows.borrow()[0].values[NATIVE_STATUS_COLUMN_INDEX],
                LegacyText::default()
            );
        })?;
        Ok(())
    }

    #[test]
    fn unify_path_dialog_rejects_stale_locked_and_directory_list_state()
    -> Result<(), Box<dyn std::error::Error>> {
        let _serial = FILE_DIALOG_TEST_SERIAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let app = PublishedFileDialogTestApp::new()?;
        app.with_state(|state| {
            assert_eq!(
                state.model.append(LegacyListItem::new(
                    r"C:\fixture\before.txt",
                    false,
                    1,
                    2,
                    3,
                )),
                Ok(true)
            );
            refresh_all_rows(state);
            update_controls(state);
        })?;
        let original_parent = LegacyText::from(r"C:\fixture");
        let destination = app._directory.path().join("stale-target");
        fs::create_dir(&destination)?;

        let action = app.prepare(UNIFY_PATH)?;
        app.with_state(|state| state.model_revision += 1)?;
        let selector_called = Cell::new(false);
        run_prepared_command_action(
            app.owner,
            action,
            |_, _| {
                selector_called.set(true);
                PreparedFileDialogSelection::UnifyDestinationParent(destination.clone())
            },
            select_prepared_task_dialog,
            NativeAppearanceDialogPlatform,
        );
        assert!(!selector_called.get());
        app.assert_session_cleared()?;
        app.with_state(|state| {
            state.model_revision -= 1;
            assert_eq!(state.model.items()[0].root_path(), &original_parent);
        })?;

        app.dispatch_with_selector(UNIFY_PATH, |_, kind| {
            assert!(matches!(
                kind,
                PreparedFileDialogKind::UnifyDestinationParent
            ));
            assert!(app.with_state(|state| state.recovery_locked = true).is_ok());
            PreparedFileDialogSelection::UnifyDestinationParent(destination)
        })?;
        app.assert_session_cleared()?;
        app.with_state(|state| {
            assert_eq!(state.model.items()[0].root_path(), &original_parent);
            state.recovery_locked = false;
        })?;

        let directory_app = PublishedFileDialogTestApp::new()?;
        directory_app.with_state(|state| {
            assert_eq!(
                state
                    .model
                    .append(LegacyListItem::new(r"C:\fixture\folder", true, 0, 2, 3,)),
                Ok(true)
            );
            refresh_all_rows(state);
            update_controls(state);
            assert!(!state.command_states[usize::from(UNIFY_PATH - APPLY)]);
        })?;
        let picker_called = Cell::new(false);
        assert!(
            directory_app
                .dispatch_with_selector(UNIFY_PATH, |_, _| {
                    picker_called.set(true);
                    PreparedFileDialogSelection::Cancelled
                })
                .is_err()
        );
        assert!(!picker_called.get());
        assert_eq!(directory_app.with_state(|state| state.model_revision)?, 0);
        Ok(())
    }

    #[test]
    fn unify_path_dialog_rejects_injected_case_sensitive_destination_before_model_change()
    -> Result<(), Box<dyn std::error::Error>> {
        let _serial = FILE_DIALOG_TEST_SERIAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let app = PublishedFileDialogTestApp::new()?;
        app.with_state(|state| {
            assert_eq!(
                state.model.append(LegacyListItem::new(
                    r"C:\fixture\before.txt",
                    false,
                    1,
                    2,
                    3,
                )),
                Ok(true)
            );
            refresh_all_rows(state);
            update_controls(state);
        })?;
        let original_model = app.with_state(|state| state.model.clone())?;
        let original_revision = app.with_state(|state| state.model_revision)?;
        let destination = app._directory.path().join("case-sensitive-target");
        fs::create_dir(&destination)?;
        let action = app.prepare(UNIFY_PATH)?;
        let PreparedCommandAction::FileDialog(dialog) = action else {
            return Err(io::Error::other("unify command did not prepare a file dialog").into());
        };

        run_prepared_file_dialog_with_destination_validation(
            app.owner,
            dialog,
            |_, kind| {
                assert!(matches!(
                    kind,
                    PreparedFileDialogKind::UnifyDestinationParent
                ));
                PreparedFileDialogSelection::UnifyDestinationParent(destination)
            },
            |_| {
                Err(crate::rename::BackendError {
                    operation: crate::rename::BackendOperation::Observe,
                    code: 50,
                    certainty: crate::rename::MutationCertainty::NotApplied,
                })
            },
            |_, message, caption| {
                assert!(message.contains("목록은 변경되지 않았습니다"));
                assert_eq!(caption, "DarkReNamer - 대상 폴더 지정");
            },
        );

        app.assert_session_cleared()?;
        app.with_state(|state| {
            assert_eq!(state.model, original_model);
            assert_eq!(state.model_revision, original_revision);
        })?;
        Ok(())
    }

    #[test]
    fn real_file_dialog_pipeline_rejects_stale_locked_and_mismatched_sessions()
    -> Result<(), Box<dyn std::error::Error>> {
        #[derive(Clone, Copy)]
        enum Blocker {
            StaleRevision,
            Close,
            ReadOnly,
            Mutation,
            Worker,
        }

        for blocker in [
            Blocker::StaleRevision,
            Blocker::Close,
            Blocker::ReadOnly,
            Blocker::Mutation,
            Blocker::Worker,
        ] {
            let app = PublishedFileDialogTestApp::new()?;
            let action = app.prepare(SAVE_PATHS)?;
            app.with_state(|state| match blocker {
                Blocker::StaleRevision => state.model_revision += 1,
                Blocker::Close => state.close_pending = true,
                Blocker::ReadOnly => state.recovery_locked = true,
                Blocker::Mutation => state.mutation_locked = true,
                Blocker::Worker => {
                    let started = admit_paths(app.owner, state, Vec::new());
                    assert!(started.is_ok());
                    finalize_admission_start(state);
                }
            })?;
            let selector_called = Cell::new(false);
            run_prepared_command_action(
                app.owner,
                action,
                |_, _| {
                    selector_called.set(true);
                    PreparedFileDialogSelection::Cancelled
                },
                select_prepared_task_dialog,
                NativeAppearanceDialogPlatform,
            );
            assert!(!selector_called.get());
            app.assert_session_cleared()?;
            if matches!(blocker, Blocker::Worker) {
                app.drain_admission()?;
            }
        }

        // Revalidate after the modal boundary as well as before it. Each
        // selector changes state only after the production runner has accepted
        // the prepared session, then returns an otherwise valid save result.
        for blocker in [
            Blocker::StaleRevision,
            Blocker::Close,
            Blocker::ReadOnly,
            Blocker::Mutation,
            Blocker::Worker,
        ] {
            let app = PublishedFileDialogTestApp::new()?;
            let output = app._directory.path().join("stale-modal-result.txt");
            let target = crate::rename::windows_native::prepare_text_export_target(&output)?;
            let expected_kind = Cell::new(false);
            app.dispatch_with_selector(SAVE_PATHS, |_, kind| {
                let text = match kind {
                    PreparedFileDialogKind::SaveText { text, names: false } => {
                        expected_kind.set(true);
                        text
                    }
                    _ => LegacyText::default(),
                };
                assert!(
                    app.with_state(|state| match blocker {
                        Blocker::StaleRevision => state.model_revision += 1,
                        Blocker::Close => state.close_pending = true,
                        Blocker::ReadOnly => state.recovery_locked = true,
                        Blocker::Mutation => state.mutation_locked = true,
                        Blocker::Worker => {
                            let started = admit_paths(app.owner, state, Vec::new());
                            assert!(started.is_ok());
                            finalize_admission_start(state);
                        }
                    })
                    .is_ok()
                );
                PreparedFileDialogSelection::SaveText { target, text }
            })?;
            assert!(expected_kind.get());
            assert!(!output.exists());
            app.assert_session_cleared()?;
            if matches!(blocker, Blocker::Close) {
                assert!(app.with_state(|state| state.close_pending)?);
            }
            if matches!(blocker, Blocker::Worker) {
                app.drain_admission()?;
            }
        }

        let app = PublishedFileDialogTestApp::new()?;
        let action = app.prepare(SAVE_PATHS)?;
        app.with_state(|state| state.active_prompt = Some(999))?;
        let selector_called = Cell::new(false);
        run_prepared_command_action(
            app.owner,
            action,
            |_, _| {
                selector_called.set(true);
                PreparedFileDialogSelection::Cancelled
            },
            select_prepared_task_dialog,
            NativeAppearanceDialogPlatform,
        );
        assert!(!selector_called.get());
        assert_eq!(app.with_state(|state| state.active_prompt)?, Some(999));

        let app = PublishedFileDialogTestApp::new()?;
        let action = app.prepare(SAVE_PATHS)?;
        let selector_called = Cell::new(false);
        run_prepared_command_action(
            null_mut(),
            action,
            |_, _| {
                selector_called.set(true);
                PreparedFileDialogSelection::Cancelled
            },
            select_prepared_task_dialog,
            NativeAppearanceDialogPlatform,
        );
        assert!(!selector_called.get());
        assert_eq!(app.with_state(|state| state.active_prompt)?, Some(1));
        Ok(())
    }

    #[test]
    fn real_discard_task_dialog_runs_after_release_and_revalidates_the_journal()
    -> Result<(), Box<dyn std::error::Error>> {
        let _serial = FILE_DIALOG_TEST_SERIAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let app = PublishedFileDialogTestApp::new()?;
        let (candidate, _) = app.install_staged_intent()?;
        FILE_DIALOG_DRAWITEM_LEASED.store(false, Ordering::SeqCst);
        app.dispatch_task_with_selector(DISCARD_STAGED_JOURNAL, |owner, spec| {
            assert_eq!(spec.buttons.len(), 1);
            // SAFETY: owner is the live test window. The synchronous callback
            // attempts the production AppState lease during the fake modal.
            send_synthetic_drawitem(owner);
            Ok(IDCANCEL)
        })?;
        assert!(FILE_DIALOG_DRAWITEM_LEASED.load(Ordering::SeqCst));
        app.assert_session_cleared()?;
        assert!(candidate.exists());

        app.dispatch_task_with_selector(DISCARD_STAGED_JOURNAL, |_, _| {
            Err(io::Error::other("injected TaskDialog failure"))
        })?;
        app.assert_session_cleared()?;
        assert!(candidate.exists());

        app.dispatch_task_with_selector(DISCARD_STAGED_JOURNAL, |_, _| {
            app.with_state(|state| state.model_revision += 1)
                .map_err(|error| io::Error::other(error.to_string()))?;
            Ok(DISCARD_CONFIRM_BUTTON_ID)
        })?;
        app.assert_session_cleared()?;
        assert!(candidate.exists());

        app.with_state(|state| state.model_revision -= 1)?;
        #[derive(Clone, Copy)]
        enum PostModalChange {
            Close,
            DialogLockLost,
            SessionChanged,
            WorkerStarted,
        }
        for change in [
            PostModalChange::Close,
            PostModalChange::DialogLockLost,
            PostModalChange::SessionChanged,
            PostModalChange::WorkerStarted,
        ] {
            app.dispatch_task_with_selector(DISCARD_STAGED_JOURNAL, |_, _| {
                app.with_state(|state| match change {
                    PostModalChange::Close => state.close_pending = true,
                    PostModalChange::DialogLockLost => state.mutation_locked = false,
                    PostModalChange::SessionChanged => state.active_prompt = Some(999),
                    PostModalChange::WorkerStarted => {
                        let started = admit_paths(app.owner, state, Vec::new());
                        assert!(started.is_ok());
                        finalize_admission_start(state);
                    }
                })
                .map_err(|error| io::Error::other(error.to_string()))?;
                Ok(DISCARD_CONFIRM_BUTTON_ID)
            })?;
            assert!(candidate.exists());
            if matches!(change, PostModalChange::SessionChanged) {
                assert_eq!(app.with_state(|state| state.active_prompt)?, Some(999));
            } else {
                app.assert_session_cleared()?;
            }
            app.with_state(|state| {
                state.close_pending = false;
                state.active_prompt = None;
                state.confirmation_pending = false;
                if state.admission_worker.is_none() {
                    state.mutation_locked = false;
                }
            })?;
            if matches!(change, PostModalChange::WorkerStarted) {
                app.drain_admission()?;
            }
        }

        app.dispatch_task_with_selector(DISCARD_STAGED_JOURNAL, |_, _| {
            Ok(DISCARD_CONFIRM_BUTTON_ID)
        })?;
        app.assert_session_cleared()?;
        assert!(!candidate.exists());
        Ok(())
    }

    #[test]
    fn real_recovery_export_pipeline_copies_retained_bytes_and_rejects_stale_state()
    -> Result<(), Box<dyn std::error::Error>> {
        let _serial = FILE_DIALOG_TEST_SERIAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let app = PublishedFileDialogTestApp::new()?;
        let (_candidate, expected_bytes) = app.install_staged_intent()?;
        let cancelled = app._directory.path().join("cancelled-export");
        fs::create_dir(&cancelled)?;
        app.dispatch_with_selector(EXPORT_RECOVERY_JOURNAL, |owner, kind| {
            assert!(matches!(
                kind,
                PreparedFileDialogKind::ExportRecoveryJournal
            ));
            send_synthetic_drawitem(owner);
            PreparedFileDialogSelection::Cancelled
        })?;
        app.assert_session_cleared()?;
        assert!(fs::read_dir(&cancelled)?.next().is_none());

        let exported = app._directory.path().join("successful-export");
        fs::create_dir(&exported)?;
        FILE_DIALOG_DRAWITEM_LEASED.store(false, Ordering::SeqCst);
        app.dispatch_with_fallible_selector(EXPORT_RECOVERY_JOURNAL, |owner, kind| {
            assert!(matches!(
                kind,
                PreparedFileDialogKind::ExportRecoveryJournal
            ));
            send_synthetic_drawitem(owner);
            recovery_export_selection(&exported)
        })?;
        assert!(FILE_DIALOG_DRAWITEM_LEASED.load(Ordering::SeqCst));
        app.assert_session_cleared()?;
        assert_eq!(
            fs::read(exported.join("candidate.drj.retained"))?,
            expected_bytes
        );
        let presentation = take_deferred_message(app.owner)
            .ok_or_else(|| io::Error::other("recovery export queued no presentation"))?;
        assert_eq!(presentation.caption, "DarkReNamer - 진단 내보내기 완료");

        app.with_state(|state| {
            state
                .blocked_journals
                .push(StartupJournalBlock::Unavailable {
                    role: JournalRole::Active,
                    path: app._directory.path().join("unavailable-active.drj"),
                    failure: JournalOpenFailure {
                        stage: crate::rename::JournalOpenStage::Open,
                        kind: crate::rename::FileJournalErrorKind::Io,
                        os_code: Some(5),
                        codec_frame: None,
                    },
                });
        })?;
        let mixed = app._directory.path().join("mixed-export");
        fs::create_dir(&mixed)?;
        app.dispatch_with_fallible_selector(EXPORT_RECOVERY_JOURNAL, |_, _| {
            recovery_export_selection(&mixed)
        })?;
        assert_eq!(
            fs::read(mixed.join("candidate.drj.retained"))?,
            expected_bytes
        );
        let presentation = take_deferred_message(app.owner)
            .ok_or_else(|| io::Error::other("mixed export queued no presentation"))?;
        assert_eq!(
            presentation.caption,
            "DarkReNamer - 진단 내보내기 일부 실패"
        );
        assert!(presentation.text.contains("건너뜀: Active"));

        let partial = app._directory.path().join("partial-export");
        fs::create_dir(&partial)?;
        fs::write(partial.join("candidate.drj.retained"), b"sentinel")?;
        app.dispatch_with_fallible_selector(EXPORT_RECOVERY_JOURNAL, |_, _| {
            recovery_export_selection(&partial)
        })?;
        assert_eq!(
            fs::read(partial.join("candidate.drj.retained"))?,
            b"sentinel"
        );
        let presentation = take_deferred_message(app.owner)
            .ok_or_else(|| io::Error::other("partial export queued no presentation"))?;
        assert_eq!(
            presentation.caption,
            "DarkReNamer - 진단 내보내기 일부 실패"
        );

        #[derive(Clone, Copy)]
        enum PostModalChange {
            Revision,
            Close,
            DialogLockLost,
            SessionChanged,
            WorkerStarted,
        }
        for (index, change) in [
            PostModalChange::Revision,
            PostModalChange::Close,
            PostModalChange::DialogLockLost,
            PostModalChange::SessionChanged,
            PostModalChange::WorkerStarted,
        ]
        .into_iter()
        .enumerate()
        {
            let destination = app._directory.path().join(format!("stale-export-{index}"));
            fs::create_dir(&destination)?;
            app.dispatch_with_fallible_selector(EXPORT_RECOVERY_JOURNAL, |_, _| {
                assert!(
                    app.with_state(|state| match change {
                        PostModalChange::Revision => state.model_revision += 1,
                        PostModalChange::Close => state.close_pending = true,
                        PostModalChange::DialogLockLost => state.mutation_locked = false,
                        PostModalChange::SessionChanged => state.active_prompt = Some(999),
                        PostModalChange::WorkerStarted => {
                            let started = admit_paths(app.owner, state, Vec::new());
                            assert!(started.is_ok());
                            finalize_admission_start(state);
                        }
                    })
                    .is_ok()
                );
                recovery_export_selection(&destination)
            })?;
            assert!(!destination.join("candidate.drj.retained").exists());
            app.with_state(|state| {
                if matches!(change, PostModalChange::Revision) {
                    state.model_revision -= 1;
                }
                state.close_pending = false;
                state.active_prompt = None;
                state.confirmation_pending = false;
                if state.admission_worker.is_none() {
                    state.mutation_locked = false;
                }
            })?;
            if matches!(change, PostModalChange::WorkerStarted) {
                app.drain_admission()?;
            }
        }

        let identity_app = PublishedFileDialogTestApp::new()?;
        let (_candidate, _) = identity_app.install_staged_intent()?;
        let destination = identity_app._directory.path().join("identity-changed");
        fs::create_dir(&destination)?;
        identity_app.dispatch_with_fallible_selector(EXPORT_RECOVERY_JOURNAL, |_, _| {
            assert!(
                identity_app
                    .with_state(|state| state.staged_journal = None)
                    .is_ok()
            );
            recovery_export_selection(&destination)
        })?;
        identity_app.assert_session_cleared()?;
        assert!(!destination.join("candidate.drj.retained").exists());
        Ok(())
    }

    #[test]
    fn real_directory_task_dialog_releases_state_and_restarts_current_admission()
    -> Result<(), Box<dyn std::error::Error>> {
        let _serial = FILE_DIALOG_TEST_SERIAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let app = PublishedFileDialogTestApp::new()?;
        let directory = app._directory.path().join("selected-directory");
        fs::create_dir(&directory)?;
        app.with_state(|state| {
            let started = admit_paths(app.owner, state, vec![directory]);
            assert!(started.is_ok());
            finalize_admission_start(state);
        })?;
        FILE_DIALOG_DRAWITEM_LEASED.store(false, Ordering::SeqCst);
        app.finish_directory_admission_with_selector(|owner, spec| {
            assert_eq!(spec.buttons.len(), 2);
            // SAFETY: owner is live and the synchronous test subclass probes
            // whether the modal runner released AppState.
            send_synthetic_drawitem(owner);
            Ok(DIRECTORY_DIRECT_BUTTON_ID)
        })?;
        assert!(FILE_DIALOG_DRAWITEM_LEASED.load(Ordering::SeqCst));
        app.assert_session_cleared()?;
        assert!(app.with_state(|state| state.admission_worker.is_some())?);
        app.drain_admission()?;

        let directory = app._directory.path().join("stale-directory");
        fs::create_dir(&directory)?;
        app.with_state(|state| {
            let started = admit_paths(app.owner, state, vec![directory]);
            assert!(started.is_ok());
            finalize_admission_start(state);
        })?;
        app.finish_directory_admission_with_selector(|_, _| {
            app.with_state(|state| state.recovery_locked = true)
                .map_err(|error| io::Error::other(error.to_string()))?;
            Ok(DIRECTORY_DIRECT_BUTTON_ID)
        })?;
        app.assert_session_cleared()?;
        assert!(app.with_state(|state| state.admission_worker.is_none())?);
        Ok(())
    }

    #[test]
    fn admission_progress_updates_only_on_ui_poll_and_preserves_cancelled_model()
    -> Result<(), Box<dyn std::error::Error>> {
        let _serial = FILE_DIALOG_TEST_SERIAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let app = PublishedFileDialogTestApp::new()?;
        let original_len = app.with_state(|state| state.model.len())?;
        let original_revision = app.with_state(|state| state.model_revision)?;
        let release = app.with_state(|state| {
            install_controlled_admission_worker(state, AdmissionProgressPhase::SelectingMode)
        })?;
        app.with_state(finalize_admission_start)?;
        let initial_status = app.with_state(|state| state.ui_status.message_text().to_owned())?;
        assert!(initial_status.contains("선택한 경로의 유형"));
        assert!(!initial_status.contains("7개"));

        app.with_state(|state| {
            publish_controlled_admission_progress(state, AdmissionProgressPhase::SelectingMode, 7);
            assert_eq!(state.ui_status.message_text(), initial_status);
            handle_admission_progress(state);
            assert!(state.ui_status.message_text().contains("7개 검사 시작됨"));
            assert!(
                state
                    .ui_status
                    .message_text()
                    .contains("선택한 경로의 유형")
            );

            publish_controlled_admission_progress(state, AdmissionProgressPhase::Collecting, 0);
            handle_admission_progress(state);
            assert!(state.ui_status.message_text().contains("경로를 확인"));
            assert!(!state.ui_status.message_text().contains("7개"));

            publish_controlled_admission_progress(state, AdmissionProgressPhase::Collecting, 3);
            handle_admission_progress(state);
            assert!(state.ui_status.message_text().contains("3개 검사 시작됨"));
            assert_eq!(state.model.len(), original_len);
            assert_eq!(state.model_revision, original_revision);

            request_active_worker_cancel(state);
            assert!(
                state
                    .ui_status
                    .message_text()
                    .contains("경로 확인 3개 검사 시작 후")
            );
        })?;
        app.with_state(|state| {
            assert_eq!(
                cancel_control_state(state.worker_activity()),
                CancelControlState::Requested
            );
        })?;

        let cancel_status = app.with_state(|state| state.ui_status.message_text().to_owned())?;
        app.with_state(|state| {
            publish_controlled_admission_progress(state, AdmissionProgressPhase::Collecting, 9);
            handle_admission_progress(state);
            assert_eq!(state.ui_status.message_text(), cancel_status);
            assert_eq!(state.model.len(), original_len);
            assert_eq!(state.model_revision, original_revision);
        })?;

        release.send(())?;
        app.drain_admission()?;
        app.with_state(|state| {
            assert_eq!(
                state.ui_status.message_text(),
                "경로 추가를 취소했습니다. 목록은 변경되지 않았습니다."
            );
            assert_eq!(state.model.len(), original_len);
            assert_eq!(state.model_revision, original_revision);
            assert!(state.admission_worker.is_none());
        })?;
        Ok(())
    }

    #[test]
    fn real_apply_task_dialog_releases_state_and_confirms_the_same_plan()
    -> Result<(), Box<dyn std::error::Error>> {
        let _serial = FILE_DIALOG_TEST_SERIAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let app = PublishedFileDialogTestApp::new()?;
        let source = app._directory.path().join("before.txt");
        let destination = app._directory.path().join("after.txt");
        let unselected = app._directory.path().join("unselected.txt");
        let unselected_destination = app._directory.path().join("also-changed.txt");
        let unchanged = app._directory.path().join("unchanged.txt");
        fs::write(&source, b"fixture")?;
        fs::write(&unselected, b"unselected fixture")?;
        fs::write(&unchanged, b"unchanged fixture")?;
        app.with_state(|state| -> Result<(), ProposalMutationError> {
            let appended =
                state
                    .model
                    .append(LegacyListItem::new(legacy_path(&source), false, 7, 0, 0))?;
            state.commit_known_model_change(appended);
            let changed = state
                .model
                .manual_change_changed(0, LegacyText::from("after.txt"))?;
            state.commit_known_model_change(changed);
            state.model.append(LegacyListItem::new(
                legacy_path(&unselected),
                false,
                18,
                0,
                0,
            ))?;
            state.model.append(LegacyListItem::new(
                legacy_path(&unchanged),
                false,
                17,
                0,
                0,
            ))?;
            state
                .model
                .manual_change_changed(1, LegacyText::from("also-changed.txt"))?;
            state.commit_known_model_change(true);
            refresh(state);
            select_rows(state.list_window, &[0]);
            update_controls(state);
            Ok(())
        })??;
        app.with_state(|state| apply_changes(app.owner, state))?;
        app.finish_plan_with_selector(|_, spec| {
            assert!(
                spec.content
                    .contains("목록 전체 3개 · 선택 1개 · 실제 변경 2개")
            );
            for name in [
                "before.txt",
                "after.txt",
                "unselected.txt",
                "also-changed.txt",
            ] {
                assert!(spec.content.contains(name));
            }
            let details = spec
                .text_details
                .as_ref()
                .ok_or_else(|| io::Error::other("missing full plan examples"))?;
            assert!(details.text.contains(&source.display().to_string()));
            assert!(
                details
                    .text
                    .contains(&unselected_destination.display().to_string())
            );
            assert!(
                !spec
                    .expanded_information
                    .as_ref()
                    .is_some_and(|text| text.contains("before.txt"))
            );
            Ok(IDCANCEL)
        })?;
        assert!(source.exists() && unselected.exists() && unchanged.exists());
        assert!(!destination.exists() && !unselected_destination.exists());
        app.with_state(|state| {
            assert!(state.apply_worker.is_none());
            assert!(state.active_journal.is_none());
            assert!(
                state
                    .ui_status
                    .message_text()
                    .contains("적용하지 않았습니다")
            );
            apply_changes(app.owner, state);
        })?;
        app.finish_plan_with_selector(|_, _| {
            // A separate actor occupies the destination after planning.
            fs::write(&destination, b"occupied fixture")?;
            Ok(APPLY_CONFIRM_BUTTON_ID)
        })?;
        app.drain_apply()?;
        assert!(source.exists() && unselected.exists());
        assert_eq!(fs::read(&destination)?, b"occupied fixture");
        assert!(!unselected_destination.exists());
        app.with_state(|state| {
            assert!(!state.apply_locked());
            assert!(state.ui_status.message_text().contains("파일 변경 없음"));
        })?;
        let refusal = take_deferred_message(app.owner)
            .ok_or_else(|| io::Error::other("pre-execution refusal was not presented"))?;
        assert_eq!(refusal.caption, "DarkReNamer - 실행 거부");
        fs::remove_file(&destination)?;
        app.with_state(|state| apply_changes(app.owner, state))?;
        FILE_DIALOG_DRAWITEM_LEASED.store(false, Ordering::SeqCst);
        app.finish_plan_with_selector(|owner, spec| {
            assert!(
                spec.buttons
                    .iter()
                    .any(|button| button.id == APPLY_CONFIRM_BUTTON_ID)
            );
            assert!(
                spec.buttons
                    .iter()
                    .any(|button| button.id == TEXT_DETAILS_BUTTON_ID)
            );
            // SAFETY: owner is live and the synchronous test subclass probes
            // whether the modal runner released AppState.
            send_synthetic_drawitem(owner);
            Ok(APPLY_CONFIRM_BUTTON_ID)
        })?;
        assert!(FILE_DIALOG_DRAWITEM_LEASED.load(Ordering::SeqCst));
        app.assert_session_cleared()?;
        assert!(app.with_state(|state| state.apply_worker.is_some())?);
        app.drain_apply()?;
        assert!(!source.exists());
        assert!(destination.exists());
        assert!(!unselected.exists());
        assert_eq!(fs::read(unselected_destination)?, b"unselected fixture");
        assert_eq!(fs::read(unchanged)?, b"unchanged fixture");
        app.with_state(|state| {
            assert!(state.ui_status.message_text().contains("2개 변경 완료"));
        })?;
        Ok(())
    }

    #[test]
    fn real_appearance_pipeline_installs_exact_guard_and_focuses_existing_dialog()
    -> Result<(), Box<dyn std::error::Error>> {
        let _serial = APPEARANCE_TEST_SERIAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let app = PublishedFileDialogTestApp::new()?;
        for flag in [
            &APPEARANCE_CREATE_REENTERED,
            &APPEARANCE_FOCUSED,
            &APPEARANCE_GUARD_CREATED,
            &APPEARANCE_WINDOW_DESTROYED,
        ] {
            flag.store(false, Ordering::SeqCst);
        }
        app.dispatch_appearance_with_platform(TestAppearancePlatform {
            slot: app.slot,
            create_failure: false,
            arm_failure: false,
            mutation: AppearanceTestMutation::None,
        })?;
        assert!(APPEARANCE_CREATE_REENTERED.load(Ordering::SeqCst));
        assert!(APPEARANCE_FOCUSED.load(Ordering::SeqCst));
        assert!(APPEARANCE_GUARD_CREATED.load(Ordering::SeqCst));
        assert!(!APPEARANCE_WINDOW_DESTROYED.load(Ordering::SeqCst));
        app.assert_session_cleared()?;
        let installed = app.with_state(|state| {
            state
                .appearance_dialog
                .as_ref()
                .is_some_and(AppearanceDialogSession::owns_owner_guard)
        })?;
        assert!(installed);

        APPEARANCE_CREATE_REENTERED.store(false, Ordering::SeqCst);
        APPEARANCE_FOCUSED.store(false, Ordering::SeqCst);
        app.dispatch_appearance_with_platform(TestAppearancePlatform {
            slot: app.slot,
            create_failure: true,
            arm_failure: true,
            mutation: AppearanceTestMutation::None,
        })?;
        assert!(!APPEARANCE_CREATE_REENTERED.load(Ordering::SeqCst));
        assert!(APPEARANCE_FOCUSED.load(Ordering::SeqCst));
        Ok(())
    }

    #[test]
    fn real_appearance_pipeline_cleans_create_arm_and_stale_failures()
    -> Result<(), Box<dyn std::error::Error>> {
        let _serial = APPEARANCE_TEST_SERIAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for (create_failure, arm_failure, mutation) in [
            (true, false, AppearanceTestMutation::None),
            (false, true, AppearanceTestMutation::None),
            (false, false, AppearanceTestMutation::Revision),
            (false, false, AppearanceTestMutation::Close),
            (false, false, AppearanceTestMutation::Confirmation),
            (false, false, AppearanceTestMutation::Session),
            (false, false, AppearanceTestMutation::Worker),
            (false, false, AppearanceTestMutation::DestroyOwner),
        ] {
            let app = PublishedFileDialogTestApp::new()?;
            APPEARANCE_WINDOW_DESTROYED.store(false, Ordering::SeqCst);
            app.dispatch_appearance_with_platform(TestAppearancePlatform {
                slot: app.slot,
                create_failure,
                arm_failure,
                mutation,
            })?;
            let active = app.with_state(|state| state.active_prompt).unwrap_or(None);
            if matches!(mutation, AppearanceTestMutation::Session) {
                assert_eq!(active, Some(999));
            } else if !matches!(mutation, AppearanceTestMutation::DestroyOwner) {
                assert_eq!(active, None);
            }
            if !create_failure {
                assert!(APPEARANCE_WINDOW_DESTROYED.load(Ordering::SeqCst));
            }
            if matches!(mutation, AppearanceTestMutation::Worker) {
                app.drain_admission()?;
            }
        }
        Ok(())
    }

    #[test]
    fn callback_busy_messages_are_owned_until_a_lease_free_callback()
    -> Result<(), Box<dyn std::error::Error>> {
        let app = PublishedFileDialogTestApp::new()?;
        // SAFETY: this test owns the published slot and releases its sole lease
        // before fixture teardown.
        let lease = unsafe { CallbackState::try_lease(app.slot) }
            .ok_or_else(|| io::Error::other("message test lease is unavailable"))?;
        let posted = Cell::new(false);
        assert!(defer_message_if_callback_busy(
            app.owner,
            "deferred text",
            "deferred caption",
            |_| {
                posted.set(true);
                true
            },
        ));
        assert!(posted.get());
        let deferred = take_deferred_message(app.owner)
            .ok_or_else(|| io::Error::other("deferred message was not retained"))?;
        assert_eq!(deferred.text, "deferred text");
        assert_eq!(deferred.caption, "deferred caption");

        assert!(defer_message_if_callback_busy(
            app.owner,
            "discarded text",
            "discarded caption",
            |_| false,
        ));
        assert!(!drain_deferred_messages_if_available(
            app.owner,
            |_, _, _| {}
        ));
        assert!(has_deferred_messages(app.owner));
        drop(lease);
        let recovered = RefCell::new(Vec::new());
        assert!(drain_deferred_messages_if_available(
            app.owner,
            |_, text, caption| recovered
                .borrow_mut()
                .push((text.to_owned(), caption.to_owned()))
        ));
        assert_eq!(
            recovered.into_inner(),
            vec![("discarded text".to_owned(), "discarded caption".to_owned())]
        );
        assert!(!defer_message_if_callback_busy(
            app.owner,
            "immediate text",
            "immediate caption",
            |_| true,
        ));
        Ok(())
    }

    #[test]
    fn deferred_messages_drain_fifo_without_nested_consumption() {
        let owner = null_mut();
        DEFERRED_MESSAGES.with(|messages| {
            let mut messages = messages.borrow_mut();
            messages.push_back(DeferredMessage {
                owner: owner as usize,
                text: "first".to_owned(),
                caption: "one".to_owned(),
            });
            messages.push_back(DeferredMessage {
                owner: owner as usize,
                text: "second".to_owned(),
                caption: "two".to_owned(),
            });
        });
        let shown = RefCell::new(Vec::new());
        assert!(drain_deferred_messages_with(
            owner,
            |nested_owner, text, caption| {
                shown
                    .borrow_mut()
                    .push((text.to_owned(), caption.to_owned()));
                assert!(!drain_deferred_messages_with(nested_owner, |_, _, _| {}));
            }
        ));
        assert_eq!(
            shown.into_inner(),
            vec![
                ("first".to_owned(), "one".to_owned()),
                ("second".to_owned(), "two".to_owned()),
            ]
        );
        assert!(take_deferred_message(owner).is_none());

        DEFERRED_MESSAGES.with(|messages| {
            messages.borrow_mut().push_back(DeferredMessage {
                owner: owner as usize,
                text: "destroyed".to_owned(),
                caption: "owner".to_owned(),
            });
        });
        discard_deferred_messages(owner);
        assert!(take_deferred_message(owner).is_none());
    }

    #[test]
    fn deferred_message_wake_retries_after_both_schedulers_fail() {
        let owner = null_mut();
        let attempts = Cell::new(0_u8);
        assert!(!schedule_deferred_message_wake(
            owner,
            |_| {
                attempts.set(attempts.get().saturating_add(1));
                false
            },
            |_| {
                attempts.set(attempts.get().saturating_add(1));
                false
            },
        ));
        assert_eq!(attempts.get(), 2);
        assert!(schedule_deferred_message_wake(
            owner,
            |_| {
                attempts.set(attempts.get().saturating_add(1));
                true
            },
            |_| false,
        ));
        assert_eq!(attempts.get(), 3);
    }

    #[test]
    fn menu_bottom_edge_repaints_for_paint_and_activation_messages() {
        assert!(repaints_menu_bottom_edge(WM_NCPAINT));
        assert!(repaints_menu_bottom_edge(WM_NCACTIVATE));
        assert!(!repaints_menu_bottom_edge(WM_ERASEBKGND));
    }
}
