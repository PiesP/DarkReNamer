use crate::APPEARANCE_ADVANCED;
use crate::APPLY;
use crate::ApplyPresentation;
use crate::BASE_DPI;
use crate::CLEAR_LIST;
use crate::COLUMNS;
use crate::COMMAND_UI_SPECS;
use crate::CommandId;
use crate::CommandRailSpec;
use crate::DELETE_SELECTED_COMMAND;
use crate::DELETE_SELECTED_UI_SPEC;
use crate::DropPresentation;
use crate::EXIT_COMMAND;
use crate::EmptyStatePresentation;
use crate::FocusAction;
use crate::FocusChild;
use crate::ForcedColorsState;
use crate::LAST_COMMAND;
use crate::LEFT_RAIL;
use crate::LayoutRect;
use crate::MANUAL_CHANGE;
use crate::MOVE_DOWN;
use crate::MOVE_UP;
use crate::MeasuredFontMetrics;
use crate::MenuGroup;
use crate::NATIVE_STATUS_COLUMN;
use crate::NATIVE_STATUS_COLUMN_INDEX;
use crate::NATIVE_STATUS_COLUMN_WIDTH_DIP;
use crate::PARENT_PREFIX;
use crate::PARENT_SUFFIX;
use crate::PREVIEW_DETAILS;
use crate::REDO_PROPOSAL;
use crate::RESET;
use crate::RESET_PATH;
use crate::RIGHT_RAIL;
use crate::RailMode;
use crate::ResolvedTheme;
use crate::SHOW_CREATED;
use crate::SHOW_FULL_PATH;
use crate::SHOW_MODIFIED;
use crate::SHOW_SIZE;
use crate::SORT;
use crate::StatusLayoutInput;
use crate::THEME_DARK;
use crate::THEME_LIGHT;
use crate::THEME_SYSTEM;
use crate::UNDO_PROPOSAL;
use crate::UNIFY_PATH;
use crate::VERSION;
use crate::advanced_appearance_available;
use crate::apply_readiness_indicator_visible;
use crate::calculate_main_layout_with_safety;
use crate::cancel_control_state;
use crate::command_enabled;
use crate::command_menu_label;
use crate::command_ui_spec;
use crate::empty_state_safety_copy;
use crate::i18n::common::Text as CommonText;
use crate::i18n::native_ui::Text;
use crate::i18n::{LANGUAGE_ENGLISH, LANGUAGE_JAPANESE, LANGUAGE_KOREAN, LANGUAGE_SYSTEM};
use crate::main_layout_window_count;
use crate::owner_draw_menu_for_theme;

use crate::rail_tool_specs;
use crate::scale_dip;
use crate::scale_for_system_text;
use crate::theme_command_for_mode;

use darknamer_core::LegacyListItem;
use std::ffi::c_void;
use std::io;
use std::mem::size_of;
use std::ptr::null;
use std::ptr::null_mut;

use super::appearance::normalize_new_file_list_theme;
use super::{
    AppState, CANCEL_WORKER_ID, CommandRail, DISCARD_STAGED_JOURNAL, EMPTY_ADD_ID,
    EMPTY_INSTRUCTION_ID, EMPTY_SAFETY_ID, EXPORT_RECOVERY_JOURNAL, LIST_ID,
    LIST_VIEW_EXTENDED_STYLES, SHOW_RECOVERY_STATUS, STATUS_COUNT_ID, STATUS_MESSAGE_ID,
    WM_APP_EMPTY_SAFETY_COPY, WM_APP_LAYOUT, WM_APP_MENU_REDRAW, WM_APP_RESTORE_FOCUS,
    apply_native_appearance_nonblocking, focused_index, install_list_view_notification_subclass,
    native_list_header_height_px, query_system_text_scale_factor, refresh, refresh_system_theme,
    selected_indices, set_status, update_dpi_metrics, update_primary_column_widths, wide,
};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Foundation::LPARAM;
use windows_sys::Win32::Foundation::LRESULT;
use windows_sys::Win32::Foundation::POINT;
use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::Foundation::WPARAM;
use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
use windows_sys::Win32::Graphics::Gdi::CreateFontIndirectW;
use windows_sys::Win32::Graphics::Gdi::DT_CALCRECT;
use windows_sys::Win32::Graphics::Gdi::DT_NOPREFIX;
use windows_sys::Win32::Graphics::Gdi::DT_SINGLELINE;
use windows_sys::Win32::Graphics::Gdi::DT_WORDBREAK;
use windows_sys::Win32::Graphics::Gdi::DeleteObject;
use windows_sys::Win32::Graphics::Gdi::DrawTextW;
use windows_sys::Win32::Graphics::Gdi::GetDC;
use windows_sys::Win32::Graphics::Gdi::HFONT;
use windows_sys::Win32::Graphics::Gdi::RDW_ALLCHILDREN;
use windows_sys::Win32::Graphics::Gdi::RDW_ERASE;
use windows_sys::Win32::Graphics::Gdi::RDW_INVALIDATE;
use windows_sys::Win32::Graphics::Gdi::RedrawWindow;
use windows_sys::Win32::Graphics::Gdi::ReleaseDC;
use windows_sys::Win32::Graphics::Gdi::SelectObject;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::SystemServices::SS_CENTER;
use windows_sys::Win32::System::SystemServices::SS_CENTERIMAGE;
use windows_sys::Win32::System::SystemServices::SS_ENDELLIPSIS;
use windows_sys::Win32::System::SystemServices::SS_NOPREFIX;
use windows_sys::Win32::UI::Accessibility::HCF_HIGHCONTRASTON;
use windows_sys::Win32::UI::Accessibility::HIGHCONTRASTW;
use windows_sys::Win32::UI::Accessibility::MSAA_MENU_SIG;
use windows_sys::Win32::UI::Accessibility::MSAAMENUINFO;
use windows_sys::Win32::UI::Controls::LVCF_FMT;
use windows_sys::Win32::UI::Controls::LVCF_TEXT;
use windows_sys::Win32::UI::Controls::LVCF_WIDTH;
use windows_sys::Win32::UI::Controls::LVCFMT_LEFT;
use windows_sys::Win32::UI::Controls::LVCFMT_RIGHT;
use windows_sys::Win32::UI::Controls::LVCOLUMNW;
use windows_sys::Win32::UI::Controls::LVIR_BOUNDS;
use windows_sys::Win32::UI::Controls::LVM_GETITEMRECT;
use windows_sys::Win32::UI::Controls::LVM_INSERTCOLUMNW;
use windows_sys::Win32::UI::Controls::LVM_SETEXTENDEDLISTVIEWSTYLE;
use windows_sys::Win32::UI::Controls::LVS_REPORT;
use windows_sys::Win32::UI::Controls::LVS_SHAREIMAGELISTS;
use windows_sys::Win32::UI::Controls::LVS_SHOWSELALWAYS;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::HiDpi::SystemParametersInfoForDpi;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetFocus;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_DOWN;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_F6;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_UP;
use windows_sys::Win32::UI::WindowsAndMessaging::AppendMenuW;
use windows_sys::Win32::UI::WindowsAndMessaging::BS_OWNERDRAW;
use windows_sys::Win32::UI::WindowsAndMessaging::BS_PUSHBUTTON;
use windows_sys::Win32::UI::WindowsAndMessaging::BeginDeferWindowPos;
use windows_sys::Win32::UI::WindowsAndMessaging::CheckMenuItem;
use windows_sys::Win32::UI::WindowsAndMessaging::CheckMenuRadioItem;
use windows_sys::Win32::UI::WindowsAndMessaging::CreateMenu;
use windows_sys::Win32::UI::WindowsAndMessaging::CreatePopupMenu;
use windows_sys::Win32::UI::WindowsAndMessaging::CreateWindowExW;
use windows_sys::Win32::UI::WindowsAndMessaging::DeferWindowPos;
use windows_sys::Win32::UI::WindowsAndMessaging::DestroyMenu;
use windows_sys::Win32::UI::WindowsAndMessaging::EnableMenuItem;
use windows_sys::Win32::UI::WindowsAndMessaging::EndDeferWindowPos;
use windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect;
use windows_sys::Win32::UI::WindowsAndMessaging::GetMenuItemCount;
use windows_sys::Win32::UI::WindowsAndMessaging::GetMenuItemInfoW;
use windows_sys::Win32::UI::WindowsAndMessaging::GetParent;
use windows_sys::Win32::UI::WindowsAndMessaging::HMENU;
use windows_sys::Win32::UI::WindowsAndMessaging::HWND_BOTTOM;
use windows_sys::Win32::UI::WindowsAndMessaging::MENUITEMINFOW;
use windows_sys::Win32::UI::WindowsAndMessaging::MF_BYCOMMAND;
use windows_sys::Win32::UI::WindowsAndMessaging::MF_CHECKED;
use windows_sys::Win32::UI::WindowsAndMessaging::MF_ENABLED;
use windows_sys::Win32::UI::WindowsAndMessaging::MF_GRAYED;
use windows_sys::Win32::UI::WindowsAndMessaging::MF_OWNERDRAW;
use windows_sys::Win32::UI::WindowsAndMessaging::MF_POPUP;
use windows_sys::Win32::UI::WindowsAndMessaging::MF_SEPARATOR;
use windows_sys::Win32::UI::WindowsAndMessaging::MF_UNCHECKED;
use windows_sys::Win32::UI::WindowsAndMessaging::MIIM_DATA;
use windows_sys::Win32::UI::WindowsAndMessaging::MIIM_STRING;
use windows_sys::Win32::UI::WindowsAndMessaging::MIIM_SUBMENU;
use windows_sys::Win32::UI::WindowsAndMessaging::MNC_EXECUTE;
use windows_sys::Win32::UI::WindowsAndMessaging::MNC_IGNORE;
use windows_sys::Win32::UI::WindowsAndMessaging::MNC_SELECT;
use windows_sys::Win32::UI::WindowsAndMessaging::MSG;
use windows_sys::Win32::UI::WindowsAndMessaging::MoveWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::NONCLIENTMETRICSW;
use windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW;
use windows_sys::Win32::UI::WindowsAndMessaging::SPI_GETHIGHCONTRAST;
use windows_sys::Win32::UI::WindowsAndMessaging::SPI_GETNONCLIENTMETRICS;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOW;
use windows_sys::Win32::UI::WindowsAndMessaging::SWP_NOACTIVATE;
use windows_sys::Win32::UI::WindowsAndMessaging::SWP_NOMOVE;
use windows_sys::Win32::UI::WindowsAndMessaging::SWP_NOREDRAW;
use windows_sys::Win32::UI::WindowsAndMessaging::SWP_NOSIZE;
use windows_sys::Win32::UI::WindowsAndMessaging::SWP_NOZORDER;
use windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW;
use windows_sys::Win32::UI::WindowsAndMessaging::SetMenu;
use windows_sys::Win32::UI::WindowsAndMessaging::SetMenuItemInfoW;
use windows_sys::Win32::UI::WindowsAndMessaging::SetWindowPos;
use windows_sys::Win32::UI::WindowsAndMessaging::ShowWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::SystemParametersInfoW;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_KEYDOWN;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_SETFONT;
use windows_sys::Win32::UI::WindowsAndMessaging::WS_CHILD;
use windows_sys::Win32::UI::WindowsAndMessaging::WS_CLIPSIBLINGS;
use windows_sys::Win32::UI::WindowsAndMessaging::WS_TABSTOP;
use windows_sys::Win32::UI::WindowsAndMessaging::WS_VISIBLE;

#[derive(Debug)]
pub(super) struct OwnedFont(HFONT);

impl Default for OwnedFont {
    fn default() -> Self {
        Self(null_mut())
    }
}

impl OwnedFont {
    pub(super) fn as_raw(&self) -> HFONT {
        self.0
    }

    pub(super) fn replace(&mut self, replacement: HFONT) {
        let previous = std::mem::replace(&mut self.0, replacement);
        if !previous.is_null() {
            // SAFETY: previous was the distinct font owned by this wrapper and
            // no control uses it after every child received the replacement.
            unsafe { DeleteObject(previous) };
        }
    }
}

impl Drop for OwnedFont {
    fn drop(&mut self) {
        self.replace(null_mut());
    }
}

pub(super) fn nonclient_metrics(dpi: u32) -> Option<NONCLIENTMETRICSW> {
    let mut metrics = NONCLIENTMETRICSW {
        cbSize: u32::try_from(size_of::<NONCLIENTMETRICSW>()).ok()?,
        ..NONCLIENTMETRICSW::default()
    };
    // SAFETY: metrics is writable NONCLIENTMETRICSW storage with the exact
    // checked size; no pointer is retained after the synchronous call.
    let success = unsafe {
        SystemParametersInfoForDpi(
            SPI_GETNONCLIENTMETRICS,
            metrics.cbSize,
            (&mut metrics as *mut NONCLIENTMETRICSW).cast(),
            0,
            dpi.max(BASE_DPI),
        )
    };
    (success != 0).then_some(metrics)
}

pub(super) fn query_high_contrast_active() -> Option<bool> {
    let mut contrast = HIGHCONTRASTW {
        cbSize: u32::try_from(size_of::<HIGHCONTRASTW>()).ok()?,
        ..HIGHCONTRASTW::default()
    };
    // SAFETY: contrast is writable HIGHCONTRASTW storage with its checked
    // structure size; the synchronous query retains no pointer.
    let succeeded = unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            contrast.cbSize,
            (&mut contrast as *mut HIGHCONTRASTW).cast(),
            0,
        )
    };
    (succeeded != 0).then_some(contrast.dwFlags & HCF_HIGHCONTRASTON != 0)
}

pub(super) fn refresh_forced_colors(state: &mut AppState) {
    state.forced_colors = ForcedColorsState::from_high_contrast_query(query_high_contrast_active());
}

pub(super) fn create_message_font(dpi: u32) -> HFONT {
    create_message_font_at_scale(dpi, query_system_text_scale_factor())
}

pub(super) fn create_message_font_at_scale(dpi: u32, text_scale_factor: f64) -> HFONT {
    let Some(metrics) = nonclient_metrics(dpi) else {
        return null_mut();
    };
    let mut descriptor = metrics.lfMessageFont;
    // SystemParametersInfoForDpi already accounts for DPI. UISettings text
    // scaling is an independent accessibility preference applied exactly once.
    descriptor.lfHeight = scale_for_system_text(descriptor.lfHeight, text_scale_factor);
    // SAFETY: descriptor is fully initialized by SystemParametersInfoForDpi
    // and the native call copies the descriptor synchronously.
    unsafe { CreateFontIndirectW(&raw const descriptor) }
}

#[cfg(test)]
pub(super) fn create_status_font(dpi: u32) -> HFONT {
    create_status_font_at_scale(dpi, query_system_text_scale_factor())
}

fn create_status_font_at_scale(dpi: u32, text_scale_factor: f64) -> HFONT {
    let Some(metrics) = nonclient_metrics(dpi) else {
        return null_mut();
    };
    let mut descriptor = metrics.lfStatusFont;
    descriptor.lfHeight = scale_for_system_text(descriptor.lfHeight, text_scale_factor);
    // SAFETY: descriptor is fully initialized by SystemParametersInfoForDpi
    // and the native call copies the descriptor synchronously.
    unsafe { CreateFontIndirectW(&raw const descriptor) }
}

// Windows limits the nonclient menu bar independently of the size requested
// by WM_MEASUREITEM. Use its own DPI-specific font if the message line cannot
// fit. Popup menus keep the full user text size.
fn menu_bar_fallback(window: HWND, message: HFONT, dpi: u32) -> HFONT {
    let Some(metrics) = nonclient_metrics(dpi) else {
        return null_mut();
    };
    if measure_text(window, message, Text::MenuFile.get(), true)
        .is_some_and(|(_, height)| height <= metrics.iMenuHeight)
    {
        return null_mut();
    }
    // SAFETY: the initialized system descriptor is copied synchronously.
    unsafe { CreateFontIndirectW(&raw const metrics.lfMenuFont) }
}

pub(super) fn refresh_system_fonts(state: &mut AppState) {
    let text_scale_factor = query_system_text_scale_factor();
    let message_font = create_message_font_at_scale(state.dpi, text_scale_factor);
    let status_font = create_status_font_at_scale(state.dpi, text_scale_factor);
    // SAFETY: child HWNDs are live; a null font selects the control's default.
    unsafe {
        SendMessageW(state.list_window, WM_SETFONT, message_font as usize, 1);
        SendMessageW(state.status_message, WM_SETFONT, status_font as usize, 1);
        SendMessageW(state.status_count, WM_SETFONT, status_font as usize, 1);
        SendMessageW(state.cancel_worker, WM_SETFONT, message_font as usize, 1);
        SendMessageW(
            state.empty_instruction,
            WM_SETFONT,
            message_font as usize,
            1,
        );
        SendMessageW(state.empty_safety, WM_SETFONT, status_font as usize, 1);
        SendMessageW(state.empty_add, WM_SETFONT, message_font as usize, 1);
        SendMessageW(state.drop_overlay, WM_SETFONT, message_font as usize, 1);
    }
    if let Some(rail) = &state.left_rail {
        rail.apply_font(message_font);
    }
    if let Some(rail) = &state.right_rail {
        rail.apply_font(message_font);
    }
    state.font_metrics =
        measure_font_metrics(state.list_window, message_font, status_font, state.dpi);
    state.menu_bar_font.replace(menu_bar_fallback(
        state.list_window,
        message_font,
        state.dpi,
    ));
    state.font.replace(message_font);
    state.status_font.replace(status_font);
}

pub(super) fn measure_font_metrics(
    window: HWND,
    message_font: HFONT,
    status_font: HFONT,
    dpi: u32,
) -> MeasuredFontMetrics {
    let mut button_text_width = 0;
    let mut button_text_height = 0;
    for tool in rail_tool_specs(LEFT_RAIL).chain(rail_tool_specs(RIGHT_RAIL)) {
        if let Some((width, height)) = measure_text(window, message_font, tool.label, false) {
            button_text_width = button_text_width.max(width);
            button_text_height = button_text_height.max(height);
        }
    }
    let status_text_height = measure_text(window, status_font, CommonText::EmptyList.get(), true)
        .map_or(0, |(_, height)| height);
    let status_count_text_width =
        measure_text(window, status_font, CommonText::StatusSample.get(), true)
            .map_or(0, |(width, _)| width);
    let (cancel_text_width, cancel_text_height) =
        measure_text(window, message_font, CommonText::Cancel.get(), true).unwrap_or_default();
    let (empty_instruction_text_width, empty_instruction_text_height) = measure_text(
        window,
        message_font,
        CommonText::EmptyInstruction.get(),
        true,
    )
    .unwrap_or_default();
    let (empty_safety_text_width, empty_safety_text_height) =
        measure_text(window, status_font, CommonText::EmptySafety.get(), true).unwrap_or_default();
    let (empty_add_text_width, empty_add_text_height) =
        measure_text(window, message_font, CommonText::AddFiles.get(), true).unwrap_or_default();
    let header_fallback_height = empty_instruction_text_height
        .max(scale_dip(16, dpi.max(BASE_DPI)))
        .saturating_add(scale_dip(4, dpi.max(BASE_DPI)));
    let (drop_overlay_text_width, drop_overlay_text_height) = [
        CommonText::DropAccepting.get(),
        CommonText::DropLocked.get(),
        CommonText::DropUnsupported.get(),
        CommonText::DropFull.get(),
    ]
    .into_iter()
    .filter_map(|text| measure_text(window, message_font, text, true))
    .fold((0_i32, 0_i32), |(width, height), measured| {
        (width.max(measured.0), height.max(measured.1))
    });
    MeasuredFontMetrics {
        status_column_minimum: super::list_view::native_status_column_minimum_px_for(
            window,
            message_font,
            dpi,
        ),
        list_header_height: native_list_header_height_px(window).max(header_fallback_height),
        button_text_width,
        button_text_height,
        status_text_height,
        status_count_text_width,
        cancel_text_width,
        cancel_text_height,
        empty_instruction_text_width,
        empty_instruction_text_height,
        empty_safety_text_width,
        empty_safety_text_height,
        empty_add_text_width,
        empty_add_text_height,
        empty_wrap_width: 0,
        empty_instruction_wrapped_height: 0,
        empty_safety_wrapped_height: 0,
        drop_overlay_text_width,
        drop_overlay_text_height,
    }
}

pub(super) fn measure_text(
    window: HWND,
    font: HFONT,
    text: &str,
    single_line: bool,
) -> Option<(i32, i32)> {
    if window.is_null() || font.is_null() || text.is_empty() {
        return None;
    }
    let text = wide(text);
    let length = i32::try_from(text.len().checked_sub(1)?).ok()?;
    // SAFETY: window and font are live UI-thread handles; the returned DC is
    // released before return and no selected object is deleted while selected.
    let dc = unsafe { GetDC(window) };
    if dc.is_null() {
        return None;
    }
    // SAFETY: dc is live and font remains AppState-owned beyond this call.
    let previous = unsafe { SelectObject(dc, font) };
    let mut rect = RECT::default();
    let mut format = DT_CALCRECT | DT_NOPREFIX;
    if single_line {
        format |= DT_SINGLELINE;
    }
    // SAFETY: text is terminated live UTF-16 storage with checked length and
    // rect remains writable throughout this synchronous measurement.
    let measured = unsafe { DrawTextW(dc, text.as_ptr(), length, &mut rect, format) };
    if !previous.is_null() {
        // SAFETY: previous is the object returned from selecting into this DC.
        unsafe { SelectObject(dc, previous) };
    }
    // SAFETY: dc was acquired from this exact window in this function.
    unsafe { ReleaseDC(window, dc) };
    (measured > 0).then_some((
        (rect.right - rect.left).max(0),
        (rect.bottom - rect.top).max(0),
    ))
}

fn measure_wrapped_text(window: HWND, font: HFONT, text: &str, width: i32) -> Option<i32> {
    if window.is_null() || font.is_null() || text.is_empty() || width <= 0 {
        return None;
    }
    let text = wide(text);
    let length = i32::try_from(text.len().checked_sub(1)?).ok()?;
    // SAFETY: window/font are live UI-thread handles; the DC is released below.
    let dc = unsafe { GetDC(window) };
    if dc.is_null() {
        return None;
    }
    // SAFETY: font remains AppState-owned beyond this synchronous measurement.
    let previous = unsafe { SelectObject(dc, font) };
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: width,
        bottom: 0,
    };
    // SAFETY: text/rect/DC remain live for calculation-only word wrapping.
    let measured = unsafe {
        DrawTextW(
            dc,
            text.as_ptr(),
            length,
            &mut rect,
            DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX,
        )
    };
    if !previous.is_null() {
        // SAFETY: restore the exact object returned by SelectObject.
        unsafe { SelectObject(dc, previous) };
    }
    // SAFETY: release the DC acquired from this exact window.
    unsafe { ReleaseDC(window, dc) };
    (measured > 0).then_some((rect.bottom - rect.top).max(0))
}

pub(super) fn create_children(window: HWND, state: &mut AppState) -> io::Result<()> {
    // SAFETY: window is the live top-level HWND being initialized.
    let dpi = unsafe { GetDpiForWindow(window) };
    state.dpi = if dpi == 0 { BASE_DPI } else { dpi };
    refresh_forced_colors(state);
    refresh_system_theme(state);
    // SAFETY: A null module name requests the current process module and dereferences no caller memory.
    let instance = unsafe { GetModuleHandleW(null()) };
    let list_class = wide("SysListView32");
    // SAFETY: window and instance are the live top-level HWND/module; the static
    // ListView class and null creation parameter require no borrowed storage.
    state.list_window = unsafe {
        CreateWindowExW(
            0,
            list_class.as_ptr(),
            null(),
            WS_CHILD
                | WS_VISIBLE
                | WS_TABSTOP
                | WS_CLIPSIBLINGS
                | LVS_REPORT
                | windows_sys::Win32::UI::Controls::LVS_OWNERDATA
                | LVS_SHOWSELALWAYS
                | LVS_SHAREIMAGELISTS,
            0,
            0,
            0,
            0,
            window,
            LIST_ID as *mut c_void,
            instance,
            null_mut(),
        )
    };
    if state.list_window.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: state.list_window is live; each default LVCOLUMNW is populated
    // before its synchronous message and its mutable text buffer stays allocated.
    unsafe {
        SendMessageW(
            state.list_window,
            LVM_SETEXTENDEDLISTVIEWSTYLE,
            0,
            LIST_VIEW_EXTENDED_STYLES as isize,
        );
        for (index, column) in COLUMNS.iter().enumerate() {
            let mut text = wide(column.localized_label());
            let mut native = LVCOLUMNW {
                mask: LVCF_TEXT | LVCF_WIDTH | LVCF_FMT,
                fmt: if index == 4 {
                    LVCFMT_RIGHT
                } else {
                    LVCFMT_LEFT
                },
                cx: scale_dip(column.default_width, state.dpi),
                pszText: text.as_mut_ptr(),
                ..LVCOLUMNW::default()
            };
            SendMessageW(
                state.list_window,
                LVM_INSERTCOLUMNW,
                index,
                (&mut native as *mut LVCOLUMNW) as isize,
            );
        }
        let mut status_text = wide(NATIVE_STATUS_COLUMN.localized_label());
        let mut status_column = LVCOLUMNW {
            mask: LVCF_TEXT | LVCF_WIDTH | LVCF_FMT,
            fmt: LVCFMT_LEFT,
            cx: scale_dip(NATIVE_STATUS_COLUMN_WIDTH_DIP, state.dpi),
            pszText: status_text.as_mut_ptr(),
            ..LVCOLUMNW::default()
        };
        SendMessageW(
            state.list_window,
            LVM_INSERTCOLUMNW,
            NATIVE_STATUS_COLUMN_INDEX,
            (&mut status_column as *mut LVCOLUMNW) as isize,
        );
    }
    (
        state.status_message,
        state.status_count,
        state.cancel_worker,
    ) = create_status_controls(window)?;
    state.left_rail = Some(CommandRail::create(window, &LEFT_RAIL)?);
    state.right_rail = Some(CommandRail::create(window, &RIGHT_RAIL)?);
    (state.empty_instruction, state.empty_safety, state.empty_add) =
        create_empty_state_controls(window)?;
    state.drop_overlay = create_drop_overlay(window)?;
    refresh_system_fonts(state);
    update_dpi_metrics(state);
    let owner_draw_menu = owner_draw_menus_enabled(state.resolved_appearance().theme);
    let menu = create_menu_for_mode(owner_draw_menu)?;
    state.owner_draw_menu = owner_draw_menu;
    state.pending_menu = Some(menu);
    install_list_view_notification_subclass(state)?;
    normalize_new_file_list_theme(state.list_window);
    apply_native_appearance_nonblocking(window, state);
    arrange(window, state);
    refresh(state);
    Ok(())
}

pub(super) fn place_list_view_below_siblings(list_window: HWND) -> io::Result<()> {
    // SAFETY: callers pass the copied HWND of a live direct child without
    // retaining AppState. The flags alter only its sibling z-order, preserving
    // geometry, activation, and the SWP_NOZORDER layout contract.
    if unsafe {
        SetWindowPos(
            list_window,
            HWND_BOTTOM,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        )
    } == 0
    {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

pub(super) fn create_status_controls(parent: HWND) -> io::Result<(HWND, HWND, HWND)> {
    let message = child(
        parent,
        "STATIC",
        "",
        STATUS_MESSAGE_ID as u16,
        SS_CENTERIMAGE | SS_NOPREFIX | SS_ENDELLIPSIS,
    )?;
    let count = child(
        parent,
        "STATIC",
        "",
        STATUS_COUNT_ID as u16,
        windows_sys::Win32::System::SystemServices::SS_OWNERDRAW | SS_NOPREFIX | SS_ENDELLIPSIS,
    )?;
    let cancel = child(
        parent,
        "BUTTON",
        CommonText::Cancel.get(),
        CANCEL_WORKER_ID,
        WS_TABSTOP | BS_OWNERDRAW as u32,
    )?;
    // SAFETY: cancel is the newly created live worker-control HWND. It remains
    // hidden and disabled until one of the three cancellable workers is active.
    unsafe {
        EnableWindow(cancel, 0);
        ShowWindow(cancel, SW_HIDE);
    }
    Ok((message, count, cancel))
}

pub(super) fn create_empty_state_controls(parent: HWND) -> io::Result<(HWND, HWND, HWND)> {
    let instruction = child(
        parent,
        "STATIC",
        CommonText::EmptyInstruction.get(),
        EMPTY_INSTRUCTION_ID,
        SS_CENTER | SS_NOPREFIX,
    )?;
    let safety = child(
        parent,
        "STATIC",
        CommonText::EmptySafetyWrapped.get(),
        EMPTY_SAFETY_ID,
        SS_CENTER | SS_NOPREFIX,
    )?;
    let add = child(
        parent,
        "BUTTON",
        CommonText::AddFiles.get(),
        EMPTY_ADD_ID,
        WS_TABSTOP | BS_PUSHBUTTON as u32 | BS_OWNERDRAW as u32,
    )?;
    Ok((instruction, safety, add))
}

pub(super) fn create_drop_overlay(parent: HWND) -> io::Result<HWND> {
    let class = wide("STATIC");
    // This direct child starts hidden and has no ID, focus, notification, or
    // command semantics. Its system STATIC renderer supplies colors/fonts.
    // SAFETY: parent is live and the system class retains no caller storage.
    let overlay = unsafe {
        CreateWindowExW(
            0,
            class.as_ptr(),
            null(),
            WS_CHILD | SS_CENTER | SS_NOPREFIX,
            0,
            0,
            0,
            0,
            parent,
            null_mut(),
            GetModuleHandleW(null()),
            null_mut(),
        )
    };
    if overlay.is_null() {
        Err(io::Error::last_os_error())
    } else {
        Ok(overlay)
    }
}

pub(super) fn set_drop_overlay_control(overlay: HWND, presentation: DropPresentation) {
    let text = match presentation {
        DropPresentation::Inactive => "",
        DropPresentation::Accepting => CommonText::DropAccepting.get(),
        DropPresentation::Locked => CommonText::DropLocked.get(),
        DropPresentation::Unsupported => CommonText::DropUnsupported.get(),
        DropPresentation::Full => CommonText::DropFull.get(),
    };
    set_status(overlay, text);
    // SAFETY: drop_overlay is the live noninteractive STATIC owned by AppState.
    unsafe {
        ShowWindow(
            overlay,
            if presentation == DropPresentation::Inactive {
                SW_HIDE
            } else {
                SW_SHOW
            },
        )
    };
}

pub(super) fn child(
    parent: HWND,
    class: &str,
    text: &str,
    id: u16,
    extra_style: u32,
) -> io::Result<HWND> {
    let class = wide(class);
    let text = wide(text);
    // SAFETY: parent is a live HWND and the owned terminated class/text buffers
    // remain allocated through this synchronous child CreateWindowExW call.
    let child = unsafe {
        CreateWindowExW(
            0,
            class.as_ptr(),
            text.as_ptr(),
            WS_CHILD | WS_VISIBLE | extra_style,
            0,
            0,
            0,
            0,
            parent,
            id as usize as *mut c_void,
            GetModuleHandleW(null()),
            null_mut(),
        )
    };
    if child.is_null() {
        Err(io::Error::last_os_error())
    } else {
        Ok(child)
    }
}

pub(super) fn arrange(window: HWND, state: &mut AppState) {
    let mut rect = RECT::default();
    // SAFETY: window is live and rect is writable RECT storage retained until GetClientRect returns.
    unsafe { GetClientRect(window, &mut rect) };
    let width = (rect.right - rect.left).max(0);
    let height = (rect.bottom - rect.top).max(0);
    let appearance = state.resolved_appearance().appearance;
    let native_header_height = native_list_header_height_px(state.list_window);
    state.font_metrics.list_header_height = state
        .font_metrics
        .list_header_height
        .max(native_header_height);
    let status_layout_input = current_status_layout_input(state);
    state.status_layout_input = status_layout_input;
    let preliminary = calculate_main_layout_with_safety(
        width,
        height,
        state.dpi,
        state.font_metrics,
        appearance.density,
        appearance.show_empty_safety,
        status_layout_input,
    );
    let safety_copy = empty_state_safety_copy(preliminary.rail_mode);
    let wrap_width = preliminary.empty_instruction.width;
    let mut measured = state.font_metrics;
    measured.empty_wrap_width = wrap_width;
    measured.empty_instruction_wrapped_height = measure_wrapped_text(
        state.empty_instruction,
        state.font.as_raw(),
        CommonText::EmptyInstruction.get(),
        wrap_width,
    )
    .unwrap_or_default();
    measured.empty_safety_wrapped_height = if appearance.show_empty_safety {
        measure_wrapped_text(
            state.empty_safety,
            state.status_font.as_raw(),
            safety_copy,
            wrap_width,
        )
        .unwrap_or_default()
    } else {
        0
    };
    let layout = calculate_main_layout_with_safety(
        width,
        height,
        state.dpi,
        measured,
        appearance.density,
        appearance.show_empty_safety,
        status_layout_input,
    );
    state.status_chrome = layout.status_chrome;
    state.workspace_chrome = layout.workspace_chrome;
    let rails_visible = layout.rail_mode != RailMode::MenuOnly;
    let previously_focused = focused_child(state);
    let mut windows = Vec::with_capacity(main_layout_window_count(&layout));
    if let Some(rail) = &state.left_rail {
        rail.append_placements(0, &layout.left_buttons, state.dpi, &mut windows);
    }
    if let Some(rail) = &state.right_rail {
        rail.append_placements(
            width.saturating_sub(layout.rail_width),
            &layout.right_buttons,
            state.dpi,
            &mut windows,
        );
    }
    windows.push((state.list_window, layout.list));
    windows.push((state.empty_instruction, layout.empty_instruction));
    windows.push((state.empty_safety, layout.empty_safety));
    windows.push((state.empty_add, layout.empty_add));
    windows.push((state.drop_overlay, layout.drop_overlay));
    windows.push((state.status_message, layout.status_message));
    windows.push((state.status_count, layout.status_count));
    windows.push((state.cancel_worker, layout.cancel));
    apply_deferred_layout(&windows);
    if state.rails_visible != rails_visible {
        if let Some(rail) = &state.left_rail {
            rail.set_visible(rails_visible);
        }
        if let Some(rail) = &state.right_rail {
            rail.set_visible(rails_visible);
        }
        // Defer SetWindowTextW until the current AppState borrow and layout
        // callback have ended. The scalar payload carries only the selected
        // presentation family and no borrowed pointer.
        // SAFETY: window is the live top-level owner; posting copies both scalar
        // parameters into its UI-thread queue.
        unsafe {
            PostMessageW(
                window,
                WM_APP_EMPTY_SAFETY_COPY,
                usize::from(rails_visible),
                0,
            )
        };
    }
    state.rails_visible = rails_visible;
    refresh_apply_readiness(
        state,
        if state.command_states[0] {
            ApplyPresentation::Ready
        } else {
            ApplyPresentation::NoChanges
        },
    );
    repair_focus_state(state);
    if !rails_visible && previously_focused.is_some_and(|(child, _)| child != FocusChild::List) {
        schedule_focus_restore(state);
    }
    update_primary_column_widths(state);
    // SAFETY: one parent invalidation repaints the completed child batch,
    // column sizing, and any visibility changes without per-control immediate
    // repaint requests.
    unsafe {
        RedrawWindow(
            window,
            null(),
            null_mut(),
            RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN,
        )
    };
}

fn current_status_layout_input(state: &AppState) -> StatusLayoutInput {
    let count = state.ui_status.count_text();
    let measured_count_width =
        measure_text(state.status_count, state.status_font.as_raw(), &count, true)
            .map_or(state.font_metrics.status_count_text_width, |(width, _)| {
                width
            });
    StatusLayoutInput {
        cancel_visible: cancel_control_state(state.worker_activity()).is_visible(),
        measured_count_width,
    }
}

fn apply_deferred_layout(windows: &[(HWND, LayoutRect)]) {
    let count = i32::try_from(windows.len()).unwrap_or(i32::MAX);
    // SAFETY: count is the bounded number of live child windows supplied below.
    let mut batch = unsafe { BeginDeferWindowPos(count) };
    if !batch.is_null() {
        for (window, rect) in windows {
            // SAFETY: batch is the current live HDWP and every window/rectangle
            // remains valid for this synchronous deferred-position operation.
            batch = unsafe {
                DeferWindowPos(
                    batch,
                    *window,
                    null_mut(),
                    rect.x,
                    rect.y,
                    rect.width,
                    rect.height,
                    SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOREDRAW,
                )
            };
            if batch.is_null() {
                break;
            }
        }
    }
    if !batch.is_null() {
        // SAFETY: batch is the live handle returned by the final successful
        // DeferWindowPos call and is consumed exactly once here.
        if unsafe { EndDeferWindowPos(batch) } != 0 {
            return;
        }
    }
    for (window, rect) in windows {
        // SAFETY: fallback applies the same checked child geometry without
        // repaint; the caller performs one parent redraw after the full batch.
        unsafe {
            SetWindowPos(
                *window,
                null_mut(),
                rect.x,
                rect.y,
                rect.width,
                rect.height,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOREDRAW,
            )
        };
    }
}

pub(super) fn move_window_dip(window: HWND, x: i32, y: i32, width: i32, height: i32, dpi: u32) {
    // SAFETY: callers pass a live child HWND and this helper forwards only
    // scaled integer geometry without borrowed pointers.
    unsafe {
        MoveWindow(
            window,
            scale_dip(x, dpi),
            scale_dip(y, dpi),
            scale_dip(width, dpi),
            scale_dip(height, dpi),
            1,
        )
    };
}

pub(super) fn update_controls(state: &mut AppState) {
    let previously_focused = focused_child(state);
    let selected = selected_indices(state.list_window);
    let selected_count = selected.len();
    let presentation = state.presentation(selected_count);
    state.ui_status.set_preview_counts(presentation.counts);
    state.render_status();
    let status_layout_changed = current_status_layout_input(state) != state.status_layout_input;
    let contains_directory = state.model.items().iter().any(LegacyListItem::is_directory);
    let has_name_changes = state
        .model
        .items()
        .iter()
        .any(|item| item.planned_change_kind().renames());
    let has_path_changes = state
        .model
        .items()
        .iter()
        .any(|item| item.planned_change_kind().moves());
    let can_move_up = selected.first().is_some_and(|first| *first > 0);
    let can_move_down = selected
        .last()
        .is_some_and(|last| last.saturating_add(1) < state.model.len());
    for id in APPLY..=LAST_COMMAND {
        state.command_states[usize::from(id - APPLY)] = if id == APPLY {
            matches!(presentation.apply, ApplyPresentation::Ready)
        } else if state.read_only_locked() || state.mutation_locked {
            id == VERSION
        } else if id == UNIFY_PATH && contains_directory {
            false
        } else if id == MANUAL_CHANGE {
            selected_count == 1
        } else if id == MOVE_UP {
            can_move_up
        } else if id == MOVE_DOWN {
            can_move_down
        } else if id == RESET {
            has_name_changes
        } else if id == RESET_PATH {
            has_path_changes
        } else {
            command_enabled(id, state.model.len(), selected_count)
        };
    }
    apply_command_states(state);
    refresh_apply_readiness(state, presentation.apply);
    apply_cancel_control_state(state);
    apply_empty_state_presentation(state, presentation.empty);
    repair_focus_state(state);
    let focused_target_changed = match previously_focused {
        Some((FocusChild::LeftRail, Some(index))) => {
            focus_index(state, FocusChild::LeftRail) != Some(index)
        }
        Some((FocusChild::RightRail, Some(index))) => {
            focus_index(state, FocusChild::RightRail) != Some(index)
        }
        _ => false,
    };
    if focused_target_changed {
        schedule_focus_restore(state);
    }
    if status_layout_changed {
        // Re-layout can synchronously make Common Controls emit Header
        // notifications. Post a pointer-free request so it runs only after
        // this mutable AppState borrow has ended.
        // SAFETY: list_window remains a live direct child while AppState is live.
        let parent = unsafe { GetParent(state.list_window) };
        if !parent.is_null() {
            // SAFETY: parent is live and the message carries no pointer payload.
            unsafe { PostMessageW(parent, WM_APP_LAYOUT, 0, 0) };
        }
    }
    let can_remove_selection = !state.read_only_locked()
        && !state.mutation_locked
        && !selected_indices(state.list_window).is_empty();
    // SAFETY: state.menu is live and the auxiliary command identifier is owned by this process.
    unsafe {
        EnableMenuItem(
            state.menu,
            u32::from(DELETE_SELECTED_COMMAND),
            MF_BYCOMMAND
                | if can_remove_selection {
                    MF_ENABLED
                } else {
                    MF_GRAYED
                },
        );
    }
}

pub(super) fn refresh_apply_readiness(state: &AppState, apply: ApplyPresentation) {
    let requested =
        apply_readiness_indicator_visible(apply, state.forced_colors, state.rails_visible);
    if let Some(rail) = &state.left_rail {
        rail.set_apply_readiness_visible(requested);
    }
    if let Some(rail) = &state.right_rail {
        rail.set_apply_readiness_visible(requested);
    }
}

fn apply_empty_state_presentation(state: &AppState, presentation: EmptyStatePresentation) {
    let visible = matches!(presentation, EmptyStatePresentation::ReadyToAdd);
    // SAFETY: this query reads only the current UI-thread focus HWND.
    let add_had_focus = unsafe { GetFocus() == state.empty_add };
    set_empty_state_controls(
        state.empty_instruction,
        state.empty_safety,
        state.empty_add,
        presentation,
        state.resolved_appearance().appearance.show_empty_safety,
    );
    // Hiding a focused CTA clears focus; restore the durable ListView target
    // through the existing non-reentrant focus path.
    if !visible && add_had_focus {
        // SAFETY: list_window is a live direct child while AppState exists.
        let parent = unsafe { GetParent(state.list_window) };
        schedule_focus_target(parent, state.list_window);
    }
}

pub(super) fn set_empty_state_controls(
    instruction: HWND,
    safety: HWND,
    add: HWND,
    presentation: EmptyStatePresentation,
    show_safety: bool,
) {
    let visible = matches!(presentation, EmptyStatePresentation::ReadyToAdd);
    // SAFETY: these are live standard direct children owned by AppState or a
    // hidden native test parent. Only the CTA is ever enabled for interaction.
    unsafe {
        EnableWindow(add, i32::from(visible));
        ShowWindow(instruction, if visible { SW_SHOW } else { SW_HIDE });
        ShowWindow(add, if visible { SW_SHOW } else { SW_HIDE });
        ShowWindow(
            safety,
            if visible && show_safety {
                SW_SHOW
            } else {
                SW_HIDE
            },
        );
    }
}

pub(super) fn apply_cancel_control_state(state: &AppState) {
    let control = cancel_control_state(state.worker_activity());
    // SAFETY: this UI-thread query returns a non-owning HWND value only.
    let cancel_had_focus = unsafe { GetFocus() == state.cancel_worker };
    // SAFETY: cancel_worker is the live standard BUTTON owned by AppState.
    // Visibility follows worker lifetime; a repeated request stays visible but
    // disabled until terminal handoff removes the worker from AppState.
    unsafe {
        EnableWindow(state.cancel_worker, i32::from(control.is_enabled()));
        ShowWindow(
            state.cancel_worker,
            if control.is_visible() {
                SW_SHOW
            } else {
                SW_HIDE
            },
        );
    }
    if cancel_had_focus && !control.is_enabled() {
        // Disabling a focused native control clears focus. Restore it through a
        // posted message so SetFocus runs only after this AppState borrow ends.
        // SAFETY: list_window is a live direct child while AppState exists.
        let parent = unsafe { GetParent(state.list_window) };
        schedule_focus_target(parent, state.list_window);
    }
}

fn rail_enabled_states(state: &AppState, spec: CommandRailSpec) -> Vec<bool> {
    spec.commands()
        .map(|command| command_state(state, command))
        .collect()
}

fn command_state(state: &AppState, id: CommandId) -> bool {
    if id == DELETE_SELECTED_COMMAND {
        return !state.read_only_locked()
            && !state.mutation_locked
            && !selected_indices(state.list_window).is_empty();
    }
    id.checked_sub(APPLY)
        .and_then(|index| state.command_states.get(usize::from(index)))
        .copied()
        .unwrap_or(false)
}

fn focus_index(state: &AppState, child: FocusChild) -> Option<usize> {
    let enabled = match child {
        FocusChild::List => return None,
        FocusChild::LeftRail => rail_enabled_states(state, LEFT_RAIL),
        FocusChild::RightRail => rail_enabled_states(state, RIGHT_RAIL),
    };
    state
        .focus
        .active_index(child, &enabled, state.rails_visible)
}

fn repair_focus_state(state: &mut AppState) {
    let left = rail_enabled_states(state, LEFT_RAIL);
    let right = rail_enabled_states(state, RIGHT_RAIL);
    state.focus.repair(&left, &right, state.rails_visible);
    if let Some(rail) = &state.left_rail {
        rail.set_tab_stop(state.focus.active_index(
            FocusChild::LeftRail,
            &left,
            state.rails_visible,
        ));
    }
    if let Some(rail) = &state.right_rail {
        rail.set_tab_stop(state.focus.active_index(
            FocusChild::RightRail,
            &right,
            state.rails_visible,
        ));
    }
}

fn focus_window(state: &AppState, action: FocusAction) -> Option<HWND> {
    match action {
        FocusAction::List => (!state.list_window.is_null()).then_some(state.list_window),
        FocusAction::LeftRail(index) => state.left_rail.as_ref()?.hwnd_at(index),
        FocusAction::RightRail(index) => state.right_rail.as_ref()?.hwnd_at(index),
    }
}

fn focus_target(state: &mut AppState) -> Option<HWND> {
    repair_focus_state(state);
    focus_window(state, state.focus.action())
        .or_else(|| (!state.list_window.is_null()).then_some(state.list_window))
}

fn schedule_focus_restore(state: &AppState) {
    // SAFETY: list_window is a live direct child while AppState exists. Posting
    // is non-reentrant; the handler re-resolves and validates state and target.
    let parent = unsafe { GetParent(state.list_window) };
    if !parent.is_null() {
        schedule_focus_target(parent, null_mut());
    }
}

pub(super) fn schedule_focus_target(window: HWND, target: HWND) {
    if window.is_null() {
        return;
    }
    // SAFETY: window is the live top-level owner at the call site. The HWND is
    // copied as a non-owning request and revalidated when the message runs.
    unsafe { PostMessageW(window, WM_APP_RESTORE_FOCUS, target as usize, 0) };
}

fn focused_child(state: &AppState) -> Option<(FocusChild, Option<usize>)> {
    // SAFETY: this query reads the current UI-thread focus HWND only.
    let focused = unsafe { GetFocus() };
    if focused.is_null() {
        return None;
    }
    if focused == state.list_window {
        return Some((FocusChild::List, None));
    }
    if let Some(index) = state
        .left_rail
        .as_ref()
        .and_then(|rail| rail.index_for_hwnd(focused))
    {
        return Some((FocusChild::LeftRail, Some(index)));
    }
    state
        .right_rail
        .as_ref()
        .and_then(|rail| rail.index_for_hwnd(focused))
        .map(|index| (FocusChild::RightRail, Some(index)))
}

pub(super) fn record_child_focus(state: &mut AppState, focused: HWND) -> bool {
    let focused_child = if focused == state.list_window {
        Some((FocusChild::List, None))
    } else if let Some(index) = state
        .left_rail
        .as_ref()
        .and_then(|rail| rail.index_for_hwnd(focused))
    {
        Some((FocusChild::LeftRail, Some(index)))
    } else {
        state
            .right_rail
            .as_ref()
            .and_then(|rail| rail.index_for_hwnd(focused))
            .map(|index| (FocusChild::RightRail, Some(index)))
    };
    let Some((child, index)) = focused_child else {
        return false;
    };
    state.focus.record(child, index);
    repair_focus_state(state);
    true
}

pub(super) fn restore_child_focus(state: &mut AppState) -> Option<HWND> {
    focus_target(state)
}

pub(super) fn handle_focus_navigation(state: &mut AppState, message: &MSG) -> Option<HWND> {
    if message.message != WM_KEYDOWN {
        return None;
    }
    if let Some((child, index)) = focused_child(state) {
        state.focus.record(child, index);
    }
    let left = rail_enabled_states(state, LEFT_RAIL);
    let right = rail_enabled_states(state, RIGHT_RAIL);
    let target = match u16::try_from(message.wParam).ok() {
        Some(VK_F6) => Some(state.focus.cycle_major(&left, &right, state.rails_visible)),
        Some(VK_UP) => state
            .focus
            .move_within_rail(false, &left, &right, state.rails_visible)
            .map(|(child, _)| child),
        Some(VK_DOWN) => state
            .focus
            .move_within_rail(true, &left, &right, state.rails_visible)
            .map(|(child, _)| child),
        _ => return None,
    };
    let target = target?;
    repair_focus_state(state);
    let action = match target {
        FocusChild::List => FocusAction::List,
        FocusChild::LeftRail => FocusAction::LeftRail(state.focus.left_rail_index),
        FocusChild::RightRail => FocusAction::RightRail(state.focus.right_rail_index),
    };
    focus_window(state, action)
}

pub(super) fn apply_command_states(state: &AppState) {
    for id in LEFT_RAIL.commands() {
        if let Some(rail) = &state.left_rail {
            rail.set_enabled(id, command_state(state, id));
        }
    }
    for id in RIGHT_RAIL.commands() {
        if let Some(rail) = &state.right_rail {
            rail.set_enabled(id, command_state(state, id));
        }
    }
    for id in APPLY..=LAST_COMMAND {
        let enabled = state.command_states[usize::from(id - APPLY)];
        // SAFETY: AppState's menu and parent HWND are live and command IDs are validated resource values.
        unsafe {
            EnableMenuItem(
                state.menu,
                u32::from(id),
                MF_BYCOMMAND | if enabled { MF_ENABLED } else { MF_GRAYED },
            );
        }
    }
    let can_export_journal = state.can_export_recovery_journal();
    // SAFETY: state.menu is the live application menu and the diagnostic
    // command identifier is owned by this process.
    unsafe {
        EnableMenuItem(
            state.menu,
            u32::from(EXPORT_RECOVERY_JOURNAL),
            MF_BYCOMMAND
                | if can_export_journal {
                    MF_ENABLED
                } else {
                    MF_GRAYED
                },
        );
        EnableMenuItem(
            state.menu,
            u32::from(DISCARD_STAGED_JOURNAL),
            MF_BYCOMMAND
                | if state.can_discard_staged_intent() {
                    MF_ENABLED
                } else {
                    MF_GRAYED
                },
        );
        EnableMenuItem(
            state.menu,
            u32::from(SHOW_RECOVERY_STATUS),
            MF_BYCOMMAND
                | if state.recovery_locked {
                    MF_ENABLED
                } else {
                    MF_GRAYED
                },
        );
    }
    for (index, id) in [SHOW_FULL_PATH, SHOW_SIZE, SHOW_MODIFIED, SHOW_CREATED]
        .into_iter()
        .enumerate()
    {
        // SAFETY: AppState's menu and parent HWND are live and command IDs are validated resource values.
        unsafe {
            CheckMenuItem(
                state.menu,
                u32::from(id),
                MF_BYCOMMAND
                    | if state.shown_columns[index] {
                        MF_CHECKED
                    } else {
                        MF_UNCHECKED
                    },
            );
        }
    }
    // SAFETY: the three appearance commands are contiguous auxiliary menu IDs
    // owned by this process. The checked item reflects persisted preference,
    // not the forced-colors or system-resolved rendering result.
    unsafe {
        CheckMenuRadioItem(
            state.menu,
            u32::from(THEME_SYSTEM),
            u32::from(THEME_DARK),
            u32::from(theme_command_for_mode(state.appearance.theme)),
            MF_BYCOMMAND,
        )
    };
    // SAFETY: the four contiguous language IDs belong to this live menu. The
    // check follows the acknowledged saved preference, without changing this
    // window's language or work session.
    unsafe {
        CheckMenuRadioItem(
            state.menu,
            u32::from(LANGUAGE_SYSTEM),
            u32::from(LANGUAGE_JAPANESE),
            u32::from(state.language_preference.command()),
            MF_BYCOMMAND,
        )
    };
    let activity = state.worker_activity();
    let worker_active = activity.admission || activity.import || activity.plan || activity.apply;
    let history_unlocked = !state.read_only_locked()
        && !state.mutation_locked
        && !state.close_pending
        && !worker_active;
    let advanced_enabled = advanced_appearance_available(worker_active, state.confirmation_pending);
    // SAFETY: these are application-owned auxiliary menu items on the live menu.
    unsafe {
        EnableMenuItem(
            state.menu,
            u32::from(UNDO_PROPOSAL),
            MF_BYCOMMAND
                | if history_unlocked && state.proposal_history.can_undo() {
                    MF_ENABLED
                } else {
                    MF_GRAYED
                },
        );
        EnableMenuItem(
            state.menu,
            u32::from(REDO_PROPOSAL),
            MF_BYCOMMAND
                | if history_unlocked && state.proposal_history.can_redo() {
                    MF_ENABLED
                } else {
                    MF_GRAYED
                },
        );
        EnableMenuItem(
            state.menu,
            u32::from(APPEARANCE_ADVANCED),
            MF_BYCOMMAND
                | if advanced_enabled {
                    MF_ENABLED
                } else {
                    MF_GRAYED
                },
        );
        EnableMenuItem(
            state.menu,
            u32::from(PREVIEW_DETAILS),
            MF_BYCOMMAND
                | if state.preview_details_available(selected_indices(state.list_window).len()) {
                    MF_ENABLED
                } else {
                    MF_GRAYED
                },
        )
    };
    if !state.menu.is_null() {
        // Owner-draw measurement and painting synchronously reenter the parent
        // WndProc. Post the redraw so it runs only after the current AppState
        // lease ends; nested callbacks can then borrow the rendering state.
        // SAFETY: list_window is a live direct child. Its parent remains live
        // while AppState is installed, and the posted message carries no
        // pointers or borrowed state.
        unsafe {
            let parent = GetParent(state.list_window);
            if !parent.is_null() {
                PostMessageW(parent, WM_APP_MENU_REDRAW, 0, 0);
            }
        }
    }
}

#[repr(C)]
pub(super) struct OwnerMenuData {
    accessibility: MSAAMENUINFO,
    tag: usize,
    _text: Box<[u16]>,
}

// Each Box gives itemData a stable address while menu trees and their stores
// move between construction, pending attachment, and live AppState ownership.
#[allow(clippy::vec_box)]
pub(super) type OwnerMenuDataStore = Vec<Box<OwnerMenuData>>;

impl OwnerMenuData {
    fn new(tag: usize, label: &[u16]) -> io::Result<Box<Self>> {
        let text = label.to_vec().into_boxed_slice();
        let length = u32::try_from(text.len().saturating_sub(1))
            .map_err(|_| io::Error::other("owner-draw menu label is too long"))?;
        let text_pointer = text.as_ptr().cast_mut();
        Ok(Box::new(Self {
            accessibility: MSAAMENUINFO {
                dwMSAASignature: MSAA_MENU_SIG as u32,
                cchWText: length,
                pszWText: text_pointer,
            },
            tag,
            _text: text,
        }))
    }
}

pub(super) struct OwnedMenu {
    handle: HMENU,
    owner_data: OwnerMenuDataStore,
    owner_draw: bool,
}

pub(super) struct AttachedMenu {
    pub(super) handle: HMENU,
    pub(super) owner_data: OwnerMenuDataStore,
    pub(super) owner_draw: bool,
}

impl OwnedMenu {
    fn new_bar(owner_draw: bool) -> io::Result<Self> {
        // SAFETY: CreateMenu takes no pointers and returns a newly owned menu.
        let menu = unsafe { CreateMenu() };
        (!menu.is_null())
            .then_some(Self {
                handle: menu,
                owner_data: Vec::new(),
                owner_draw,
            })
            .ok_or_else(io::Error::last_os_error)
    }

    fn new_popup(owner_draw: bool) -> io::Result<Self> {
        // SAFETY: CreatePopupMenu takes no pointers and returns a newly owned menu.
        let menu = unsafe { CreatePopupMenu() };
        (!menu.is_null())
            .then_some(Self {
                handle: menu,
                owner_data: Vec::new(),
                owner_draw,
            })
            .ok_or_else(io::Error::last_os_error)
    }

    pub(super) fn as_raw(&self) -> HMENU {
        self.handle
    }

    pub(super) const fn owner_draw(&self) -> bool {
        self.owner_draw
    }

    #[cfg(test)]
    pub(super) fn owner_data_len(&self) -> usize {
        self.owner_data.len()
    }

    fn release_handle(&mut self) -> HMENU {
        std::mem::replace(&mut self.handle, null_mut())
    }

    fn release_attached(&mut self) -> AttachedMenu {
        AttachedMenu {
            handle: self.release_handle(),
            owner_data: std::mem::take(&mut self.owner_data),
            owner_draw: self.owner_draw,
        }
    }

    pub(super) fn attach(mut self, window: HWND) -> io::Result<AttachedMenu> {
        // SAFETY: window and this unattached menu are live; successful SetMenu
        // transfers menu destruction to the top-level window.
        if unsafe { SetMenu(window, self.handle) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(self.release_attached())
    }
}

impl Drop for OwnedMenu {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            // SAFETY: only unattached menus remain non-null in this owner. Child
            // popups already transferred to this menu are destroyed recursively.
            unsafe { DestroyMenu(self.handle) };
            self.handle = null_mut();
        }
    }
}

struct MenuBuilder {
    menu: OwnedMenu,
    owner_draw: bool,
}

pub(super) const fn owner_draw_menus_enabled(theme: ResolvedTheme) -> bool {
    owner_draw_menu_for_theme(theme)
}

const MENU_POPUP_FILE: usize = 0x1_0000;
const MENU_POPUP_EDIT: usize = 0x1_0001;
const MENU_POPUP_VIEW: usize = 0x1_0002;
const MENU_POPUP_TRANSFORM: usize = 0x1_0003;
const MENU_POPUP_HELP: usize = 0x1_0004;
const MENU_POPUP_EXPORT: usize = 0x1_0005;
const MENU_POPUP_TARGET_FOLDER: usize = 0x1_0006;
const MENU_POPUP_THEME: usize = 0x1_0007;
const MENU_POPUP_TEXT: usize = 0x1_0008;
const MENU_POPUP_REMOVAL: usize = 0x1_0009;
const MENU_POPUP_NUMBER: usize = 0x1_000A;
const MENU_POPUP_EXTENSION: usize = 0x1_000B;
const MENU_POPUP_FOLDER_NAME: usize = 0x1_000C;
const MENU_POPUP_RECOVERY: usize = 0x1_000D;
const MENU_SEPARATOR: usize = 0x1_000E;
const MENU_POPUP_LANGUAGE: usize = 0x1_000F;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum OwnerMenuKind {
    Bar,
    Popup,
}

fn owner_menu_tag(data: usize) -> Option<usize> {
    let data = data as *const OwnerMenuData;
    if data.is_null() {
        return None;
    }
    // SAFETY: owner-draw callbacks receive the stable item pointer installed
    // by MenuBuilder and retained by OwnedMenu or AppState for the complete
    // lifetime of the corresponding native menu tree.
    let data = unsafe { &*data };
    (data.accessibility.dwMSAASignature == MSAA_MENU_SIG as u32).then_some(data.tag)
}

#[cfg(test)]
pub(super) fn owner_menu_accessibility_label(data: usize) -> Option<String> {
    let data = data as *const OwnerMenuData;
    let tag = owner_menu_tag(data as usize)?;
    // SAFETY: owner_menu_tag validated the stable MenuBuilder allocation and
    // the embedded pointer/length refer to its retained terminated UTF-16 box.
    let data = unsafe { &*data };
    // SAFETY: the validated accessibility prefix retains this exact text
    // allocation and its checked element count for the complete menu lifetime.
    let text = unsafe {
        std::slice::from_raw_parts(
            data.accessibility.pszWText,
            usize::try_from(data.accessibility.cchWText).ok()?,
        )
    };
    debug_assert_eq!(data.tag, tag);
    String::from_utf16(text).ok()
}

pub(super) fn owner_menu_kind(data: usize) -> OwnerMenuKind {
    let Some(data) = owner_menu_tag(data) else {
        return OwnerMenuKind::Popup;
    };
    if matches!(
        data,
        MENU_POPUP_FILE
            | MENU_POPUP_EDIT
            | MENU_POPUP_VIEW
            | MENU_POPUP_TRANSFORM
            | MENU_POPUP_RECOVERY
            | MENU_POPUP_HELP
    ) {
        OwnerMenuKind::Bar
    } else {
        OwnerMenuKind::Popup
    }
}

pub(super) fn owner_menu_has_submenu(data: usize) -> bool {
    let Some(data) = owner_menu_tag(data) else {
        return false;
    };
    matches!(
        data,
        MENU_POPUP_EXPORT
            | MENU_POPUP_TARGET_FOLDER
            | MENU_POPUP_THEME
            | MENU_POPUP_LANGUAGE
            | MENU_POPUP_TEXT
            | MENU_POPUP_REMOVAL
            | MENU_POPUP_NUMBER
            | MENU_POPUP_EXTENSION
            | MENU_POPUP_FOLDER_NAME
    )
}

pub(super) fn owner_menu_is_separator(data: usize) -> bool {
    owner_menu_tag(data) == Some(MENU_SEPARATOR)
}

pub(super) fn owner_menu_uses_radio(data: usize) -> bool {
    let Some(data) = owner_menu_tag(data) else {
        return false;
    };
    u16::try_from(data).ok().is_some_and(|id| {
        matches!(
            id,
            THEME_SYSTEM
                | THEME_LIGHT
                | THEME_DARK
                | LANGUAGE_SYSTEM
                | LANGUAGE_KOREAN
                | LANGUAGE_ENGLISH
                | LANGUAGE_JAPANESE
        )
    })
}

pub(super) fn owner_menu_label(data: usize) -> Option<String> {
    owner_menu_label_for_tag(owner_menu_tag(data)?)
}

fn owner_menu_label_for_tag(data: usize) -> Option<String> {
    let popup = match data {
        MENU_POPUP_FILE => Some(Text::MenuFile.get()),
        MENU_POPUP_EDIT => Some(Text::MenuEdit.get()),
        MENU_POPUP_VIEW => Some(Text::MenuView.get()),
        MENU_POPUP_TRANSFORM => Some(Text::MenuTransform.get()),
        MENU_POPUP_HELP => Some(Text::MenuHelp.get()),
        MENU_POPUP_EXPORT => Some(Text::MenuExport.get()),
        MENU_POPUP_TARGET_FOLDER => Some(Text::MenuTargetFolder.get()),
        MENU_POPUP_THEME => Some(Text::MenuTheme.get()),
        MENU_POPUP_LANGUAGE => Some(Text::MenuLanguage.get()),
        MENU_POPUP_TEXT => Some(Text::MenuTextTransforms.get()),
        MENU_POPUP_REMOVAL => Some(Text::MenuRemoval.get()),
        MENU_POPUP_NUMBER => Some(Text::MenuNumber.get()),
        MENU_POPUP_EXTENSION => Some(Text::MenuExtension.get()),
        MENU_POPUP_FOLDER_NAME => Some(Text::MenuFolderName.get()),
        MENU_POPUP_RECOVERY => Some(Text::MenuRecovery.get()),
        MENU_SEPARATOR => Some(""),
        _ => None,
    };
    if let Some(popup) = popup {
        return Some(popup.to_owned());
    }
    let id = u16::try_from(data).ok()?;
    if let Some(spec) = command_ui_spec(id) {
        return Some(command_menu_label(spec));
    }
    match id {
        EXIT_COMMAND => Some(Text::MenuExit.get().to_owned()),
        UNDO_PROPOSAL => Some(Text::MenuUndoProposal.get().to_owned()),
        REDO_PROPOSAL => Some(Text::MenuRedoProposal.get().to_owned()),
        DELETE_SELECTED_COMMAND => Some(Text::MenuRemoveSelected.get().to_owned()),
        THEME_SYSTEM => Some(Text::MenuThemeSystem.get().to_owned()),
        THEME_LIGHT => Some(Text::MenuThemeLight.get().to_owned()),
        THEME_DARK => Some(Text::MenuThemeDark.get().to_owned()),
        LANGUAGE_SYSTEM => Some(Text::MenuLanguageSystem.get().to_owned()),
        LANGUAGE_KOREAN => Some(Text::MenuLanguageKorean.get().to_owned()),
        LANGUAGE_ENGLISH => Some(Text::MenuLanguageEnglish.get().to_owned()),
        LANGUAGE_JAPANESE => Some(Text::MenuLanguageJapanese.get().to_owned()),
        APPEARANCE_ADVANCED => Some(Text::MenuAppearance.get().to_owned()),
        PREVIEW_DETAILS => Some(Text::MenuPreviewDetails.get().to_owned()),
        EXPORT_RECOVERY_JOURNAL => Some(Text::MenuExportRecovery.get().to_owned()),
        DISCARD_STAGED_JOURNAL => Some(Text::MenuDiscardStaged.get().to_owned()),
        SHOW_RECOVERY_STATUS => Some(Text::MenuRecoveryStatus.get().to_owned()),
        _ => None,
    }
}

fn menu_mnemonic(label: &str) -> Option<char> {
    let mut characters = label.chars();
    while let Some(character) = characters.next() {
        if character == '&' {
            let mnemonic = characters.next()?;
            if mnemonic != '&' {
                return Some(mnemonic.to_ascii_uppercase());
            }
        }
    }
    None
}

pub(super) fn handle_owner_menu_char(wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let menu = lparam as HMENU;
    if menu.is_null() {
        return (MNC_IGNORE as LRESULT) << 16;
    }
    let requested = char::from_u32(u32::try_from(wparam & 0xFFFF).unwrap_or_default())
        .map(|character| character.to_ascii_uppercase());
    let Some(requested) = requested else {
        return (MNC_IGNORE as LRESULT) << 16;
    };
    // SAFETY: menu is the current live menu supplied by WM_MENUCHAR.
    let count = unsafe { GetMenuItemCount(menu) };
    if count <= 0 {
        return (MNC_IGNORE as LRESULT) << 16;
    }
    let mut matches = Vec::new();
    for position in 0..count {
        let mut info = MENUITEMINFOW {
            cbSize: size_of::<MENUITEMINFOW>() as u32,
            fMask: MIIM_DATA | MIIM_SUBMENU,
            ..MENUITEMINFOW::default()
        };
        // SAFETY: info is writable and position is bounded by the current count.
        if unsafe {
            GetMenuItemInfoW(
                menu,
                u32::try_from(position).unwrap_or_default(),
                1,
                &mut info,
            )
        } == 0
        {
            continue;
        }
        if owner_menu_label(info.dwItemData)
            .as_deref()
            .and_then(menu_mnemonic)
            == Some(requested)
        {
            matches.push(position);
        }
    }
    let Some(position) = matches.first().copied() else {
        return (MNC_IGNORE as LRESULT) << 16;
    };
    let action = if matches.len() == 1 {
        MNC_EXECUTE
    } else {
        MNC_SELECT
    };
    (position as LRESULT) | ((action as LRESULT) << 16)
}

impl MenuBuilder {
    fn bar(owner_draw: bool) -> io::Result<Self> {
        OwnedMenu::new_bar(owner_draw).map(|menu| Self { menu, owner_draw })
    }

    fn popup(owner_draw: bool) -> io::Result<Self> {
        OwnedMenu::new_popup(owner_draw).map(|menu| Self { menu, owner_draw })
    }

    fn item(&mut self, id: u16, label: &str) -> io::Result<()> {
        let label = wide(label);
        let owner_data = if self.owner_draw {
            Some(OwnerMenuData::new(usize::from(id), &label)?)
        } else {
            None
        };
        let item_data = owner_data
            .as_ref()
            .map_or(label.as_ptr(), |data| (&raw const **data).cast::<u16>());
        // SAFETY: owner-draw mode copies a stable metadata pointer retained on
        // success. Standard mode copies the terminated label synchronously.
        if unsafe {
            AppendMenuW(
                self.menu.as_raw(),
                if self.owner_draw { MF_OWNERDRAW } else { 0 },
                usize::from(id),
                item_data,
            )
        } == 0
        {
            Err(io::Error::last_os_error())
        } else {
            if let Some(owner_data) = owner_data {
                self.menu.owner_data.push(owner_data);
            }
            set_last_menu_item_text(self.menu.as_raw(), &label)
        }
    }

    fn separator(&mut self) -> io::Result<()> {
        let data = self
            .owner_draw
            .then(|| OwnerMenuData::new(MENU_SEPARATOR, &[0]))
            .transpose()?;
        let flags = MF_SEPARATOR | if self.owner_draw { MF_OWNERDRAW } else { 0 };
        let pointer = data
            .as_ref()
            .map_or(null(), |data| (&raw const **data).cast::<u16>());
        // SAFETY: the menu is live; owner-draw separator metadata is retained
        // until the same native menu tree is destroyed. MF_SEPARATOR preserves
        // its non-command role and native keyboard traversal.
        if unsafe { AppendMenuW(self.menu.as_raw(), flags, 0, pointer) } == 0 {
            Err(io::Error::last_os_error())
        } else {
            if let Some(data) = data {
                self.menu.owner_data.push(data);
            }
            Ok(())
        }
    }

    fn popup_child(&mut self, mut popup: Self, data: usize, label: &str) -> io::Result<()> {
        debug_assert!(owner_menu_label_for_tag(data).is_some());
        debug_assert_eq!(self.owner_draw, popup.owner_draw);
        let label = wide(label);
        let owner_data = if self.owner_draw {
            Some(OwnerMenuData::new(data, &label)?)
        } else {
            None
        };
        let item_data = owner_data
            .as_ref()
            .map_or(label.as_ptr(), |data| (&raw const **data).cast::<u16>());
        // SAFETY: both menus are live; owner-draw mode copies a stable metadata
        // pointer, standard mode copies the label, and success transfers popup
        // ownership.
        if unsafe {
            AppendMenuW(
                self.menu.as_raw(),
                MF_POPUP | if self.owner_draw { MF_OWNERDRAW } else { 0 },
                popup.menu.as_raw() as usize,
                item_data,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        if let Some(owner_data) = owner_data {
            self.menu.owner_data.push(owner_data);
        }
        self.menu.owner_data.append(&mut popup.menu.owner_data);
        // AppendMenuW transferred recursive destruction to the parent. Disarm
        // the child owner before any later fallible metadata update.
        popup.menu.release_handle();
        set_last_menu_item_text(self.menu.as_raw(), &label)?;
        Ok(())
    }

    fn finish(self) -> OwnedMenu {
        self.menu
    }
}

fn set_last_menu_item_text(menu: HMENU, label: &[u16]) -> io::Result<()> {
    // SAFETY: menu is live and this value query retains no caller storage.
    let count = unsafe { GetMenuItemCount(menu) };
    if count <= 0 {
        return Err(io::Error::other("owner-draw menu item was not appended"));
    }
    let info = MENUITEMINFOW {
        cbSize: size_of::<MENUITEMINFOW>() as u32,
        fMask: MIIM_STRING,
        dwTypeData: label.as_ptr().cast_mut(),
        cch: u32::try_from(label.len().saturating_sub(1)).unwrap_or(u32::MAX),
        ..MENUITEMINFOW::default()
    };
    // SAFETY: label remains live through the synchronous copy; count-1 names
    // the item appended immediately before this call.
    if unsafe { SetMenuItemInfoW(menu, u32::try_from(count - 1).unwrap_or_default(), 1, &info) }
        == 0
    {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(test)]
pub(super) fn create_owner_draw_menu_for_test() -> io::Result<OwnedMenu> {
    create_menu_for_mode(true)
}

pub(super) struct PreparedContextMenu {
    pub(super) menu: OwnedMenu,
    pub(super) x: i32,
    pub(super) y: i32,
}

pub(super) fn context_menu_command_allowed(state: &AppState, command: u16) -> bool {
    if state.active_prompt.is_some()
        || state.appearance_dialog.is_some()
        || state.close_pending
        || state.read_only_locked()
        || state.mutation_locked
    {
        return false;
    }
    match command {
        MANUAL_CHANGE | MOVE_UP | MOVE_DOWN | UNIFY_PATH | DELETE_SELECTED_COMMAND => {
            command_state(state, command)
        }
        PREVIEW_DETAILS => {
            state.preview_details_available(selected_indices(state.list_window).len())
        }
        _ => false,
    }
}

pub(super) fn prepare_list_context_menu(
    state: &AppState,
    lparam: LPARAM,
) -> Option<PreparedContextMenu> {
    if state.active_prompt.is_some()
        || state.appearance_dialog.is_some()
        || state.close_pending
        || state.model.is_empty()
        || state.list_window.is_null()
    {
        return None;
    }
    let selected = selected_indices(state.list_window);
    let selected_count = selected.len();
    let raw_x = (lparam & 0xFFFF) as u16 as i16 as i32;
    let raw_y = ((lparam >> 16) & 0xFFFF) as u16 as i16 as i32;
    let (x, y) = if raw_x == -1 && raw_y == -1 {
        let anchor_row = focused_index(state.list_window)
            .or_else(|| selected.first().copied())
            .filter(|&row| row < state.model.len());
        let mut point = POINT {
            x: scale_dip(16, state.dpi),
            y: scale_dip(24, state.dpi),
        };
        if let Some(row) = anchor_row {
            let mut rect = RECT {
                left: LVIR_BOUNDS as i32,
                ..RECT::default()
            };
            // SAFETY: list_window is live, row < model.len(), and rect is writable.
            if unsafe {
                SendMessageW(
                    state.list_window,
                    LVM_GETITEMRECT,
                    row,
                    (&mut rect as *mut RECT) as LPARAM,
                )
            } != 0
            {
                point.x = rect.left.saturating_add(scale_dip(24, state.dpi));
                point.y = rect
                    .top
                    .saturating_add(rect.bottom.saturating_sub(rect.top) / 2);
            }
        }
        // SAFETY: list_window is live and point is writable stack storage.
        if unsafe { ClientToScreen(state.list_window, &mut point) } == 0 {
            return None;
        }
        (point.x, point.y)
    } else {
        (raw_x, raw_y)
    };
    let mut popup = MenuBuilder::popup(state.owner_draw_menu).ok()?;
    let manual_label = catalog_menu_label(MANUAL_CHANGE).ok()?;
    let move_up_label = catalog_menu_label(MOVE_UP).ok()?;
    let move_down_label = catalog_menu_label(MOVE_DOWN).ok()?;
    let unify_label = catalog_menu_label(UNIFY_PATH).ok()?;
    popup.item(MANUAL_CHANGE, &manual_label).ok()?;
    popup
        .item(PREVIEW_DETAILS, Text::MenuPreviewDetails.get())
        .ok()?;
    popup.separator().ok()?;
    popup.item(MOVE_UP, &move_up_label).ok()?;
    popup.item(MOVE_DOWN, &move_down_label).ok()?;
    popup.separator().ok()?;
    popup.item(UNIFY_PATH, &unify_label).ok()?;
    popup
        .item(
            DELETE_SELECTED_COMMAND,
            &command_menu_label(&DELETE_SELECTED_UI_SPEC),
        )
        .ok()?;
    let menu = popup.finish();
    let entries = [
        (MANUAL_CHANGE, command_state(state, MANUAL_CHANGE)),
        (
            PREVIEW_DETAILS,
            state.preview_details_available(selected_count),
        ),
        (MOVE_UP, command_state(state, MOVE_UP)),
        (MOVE_DOWN, command_state(state, MOVE_DOWN)),
        (UNIFY_PATH, command_state(state, UNIFY_PATH)),
        (
            DELETE_SELECTED_COMMAND,
            command_state(state, DELETE_SELECTED_COMMAND),
        ),
    ];
    for (id, enabled) in entries {
        // SAFETY: menu is our live transient HMENU just built above.
        unsafe {
            EnableMenuItem(
                menu.as_raw(),
                u32::from(id),
                MF_BYCOMMAND | if enabled { MF_ENABLED } else { MF_GRAYED },
            );
        }
    }
    if state.owner_draw_menu
        && let Some(resources) = state.appearance_resources.as_ref()
    {
        let info = windows_sys::Win32::UI::WindowsAndMessaging::MENUINFO {
            cbSize: size_of::<windows_sys::Win32::UI::WindowsAndMessaging::MENUINFO>() as u32,
            fMask: windows_sys::Win32::UI::WindowsAndMessaging::MIM_BACKGROUND,
            hbrBack: resources.window_brush(),
            ..windows_sys::Win32::UI::WindowsAndMessaging::MENUINFO::default()
        };
        // SAFETY: menu is live and window_brush remains owned by AppState while
        // the transient context menu tracks on this UI thread.
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::SetMenuInfo(menu.as_raw(), &info);
        }
    }
    Some(PreparedContextMenu { menu, x, y })
}

fn create_menu_for_mode(owner_draw: bool) -> io::Result<OwnedMenu> {
    let mut menu = MenuBuilder::bar(owner_draw)?;
    append_file_popup(&mut menu)?;
    append_edit_popup(&mut menu)?;
    append_view_popup(&mut menu)?;
    append_transform_popup(&mut menu)?;
    append_recovery_popup(&mut menu)?;
    append_help_popup(&mut menu)?;
    Ok(menu.finish())
}

pub(super) fn prepare_menu_appearance(
    state: &mut AppState,
    theme: ResolvedTheme,
) -> io::Result<()> {
    let owner_draw = owner_draw_menus_enabled(theme);
    if state
        .pending_menu
        .as_ref()
        .is_some_and(|menu| menu.owner_draw() == owner_draw)
    {
        return Ok(());
    }
    if state.pending_menu.is_some() && !state.menu.is_null() && owner_draw == state.owner_draw_menu
    {
        state.pending_menu = None;
        return Ok(());
    }
    if state.pending_menu.is_none() && owner_draw == state.owner_draw_menu {
        return Ok(());
    }
    state.pending_menu = Some(create_menu_for_mode(owner_draw)?);
    Ok(())
}

fn append_file_popup(menu: &mut MenuBuilder) -> io::Result<()> {
    let mut file = MenuBuilder::popup(menu.owner_draw)?;
    append_catalog_section(&mut file, MenuGroup::File, 0)?;
    file.separator()?;
    file.item(APPLY, &catalog_menu_label(APPLY)?)?;
    file.separator()?;
    append_catalog_section(&mut file, MenuGroup::File, 4)?;
    let mut export = MenuBuilder::popup(menu.owner_draw)?;
    append_catalog_section(&mut export, MenuGroup::File, 2)?;
    export.separator()?;
    append_catalog_section(&mut export, MenuGroup::File, 3)?;
    file.popup_child(export, MENU_POPUP_EXPORT, Text::MenuExport.get())?;
    file.separator()?;
    file.item(EXIT_COMMAND, Text::MenuExit.get())?;
    menu.popup_child(file, MENU_POPUP_FILE, Text::MenuFile.get())
}

fn append_edit_popup(menu: &mut MenuBuilder) -> io::Result<()> {
    let mut edit = MenuBuilder::popup(menu.owner_draw)?;
    edit.item(UNDO_PROPOSAL, Text::MenuUndoProposal.get())?;
    edit.item(REDO_PROPOSAL, Text::MenuRedoProposal.get())?;
    edit.separator()?;
    edit.item(MANUAL_CHANGE, &catalog_menu_label(MANUAL_CHANGE)?)?;
    edit.item(
        DELETE_SELECTED_COMMAND,
        &command_menu_label(&DELETE_SELECTED_UI_SPEC),
    )?;
    edit.separator()?;
    edit.item(MOVE_UP, &catalog_menu_label(MOVE_UP)?)?;
    edit.item(MOVE_DOWN, &catalog_menu_label(MOVE_DOWN)?)?;
    edit.item(SORT, &catalog_menu_label(SORT)?)?;
    edit.separator()?;
    edit.item(RESET, &catalog_menu_label(RESET)?)?;
    let mut target = MenuBuilder::popup(menu.owner_draw)?;
    target.item(UNIFY_PATH, &catalog_menu_label(UNIFY_PATH)?)?;
    target.item(RESET_PATH, &catalog_menu_label(RESET_PATH)?)?;
    edit.popup_child(
        target,
        MENU_POPUP_TARGET_FOLDER,
        Text::MenuTargetFolder.get(),
    )?;
    edit.separator()?;
    edit.item(CLEAR_LIST, &catalog_menu_label(CLEAR_LIST)?)?;
    menu.popup_child(edit, MENU_POPUP_EDIT, Text::MenuEdit.get())
}

fn append_view_popup(menu: &mut MenuBuilder) -> io::Result<()> {
    let mut view = MenuBuilder::popup(menu.owner_draw)?;
    append_catalog_items(&mut view, MenuGroup::View)?;
    view.item(PREVIEW_DETAILS, Text::MenuPreviewDetails.get())?;
    view.separator()?;
    let mut theme = MenuBuilder::popup(menu.owner_draw)?;
    theme.item(THEME_SYSTEM, Text::MenuThemeSystem.get())?;
    theme.item(THEME_LIGHT, Text::MenuThemeLight.get())?;
    theme.item(THEME_DARK, Text::MenuThemeDark.get())?;
    view.popup_child(theme, MENU_POPUP_THEME, Text::MenuTheme.get())?;
    view.item(APPEARANCE_ADVANCED, Text::MenuAppearance.get())?;
    view.separator()?;
    let mut language = MenuBuilder::popup(menu.owner_draw)?;
    language.item(LANGUAGE_SYSTEM, Text::MenuLanguageSystem.get())?;
    language.item(LANGUAGE_KOREAN, Text::MenuLanguageKorean.get())?;
    language.item(LANGUAGE_ENGLISH, Text::MenuLanguageEnglish.get())?;
    language.item(LANGUAGE_JAPANESE, Text::MenuLanguageJapanese.get())?;
    view.popup_child(language, MENU_POPUP_LANGUAGE, Text::MenuLanguage.get())?;
    menu.popup_child(view, MENU_POPUP_VIEW, Text::MenuView.get())
}

fn append_transform_popup(menu: &mut MenuBuilder) -> io::Result<()> {
    let mut transform = MenuBuilder::popup(menu.owner_draw)?;
    for (section, data, label) in [
        (0, MENU_POPUP_TEXT, Text::MenuTextTransforms.get()),
        (1, MENU_POPUP_REMOVAL, Text::MenuRemoval.get()),
        (2, MENU_POPUP_NUMBER, Text::MenuNumber.get()),
        (3, MENU_POPUP_EXTENSION, Text::MenuExtension.get()),
        (4, MENU_POPUP_FOLDER_NAME, Text::MenuFolderName.get()),
    ] {
        let mut popup = MenuBuilder::popup(menu.owner_draw)?;
        if section == 4 {
            for command in [PARENT_PREFIX, PARENT_SUFFIX] {
                popup.item(command, &catalog_menu_label(command)?)?;
            }
        } else {
            append_catalog_section(&mut popup, MenuGroup::Transform, section)?;
        }
        transform.popup_child(popup, data, label)?;
    }
    menu.popup_child(transform, MENU_POPUP_TRANSFORM, Text::MenuTransform.get())
}

fn append_help_popup(menu: &mut MenuBuilder) -> io::Result<()> {
    let mut help = MenuBuilder::popup(menu.owner_draw)?;
    append_catalog_items(&mut help, MenuGroup::Help)?;
    menu.popup_child(help, MENU_POPUP_HELP, Text::MenuHelp.get())
}

fn append_recovery_popup(menu: &mut MenuBuilder) -> io::Result<()> {
    let mut recovery = MenuBuilder::popup(menu.owner_draw)?;
    recovery.item(SHOW_RECOVERY_STATUS, Text::MenuRecoveryStatus.get())?;
    recovery.item(EXPORT_RECOVERY_JOURNAL, Text::MenuExportRecovery.get())?;
    recovery.separator()?;
    recovery.item(DISCARD_STAGED_JOURNAL, Text::MenuDiscardStaged.get())?;
    menu.popup_child(recovery, MENU_POPUP_RECOVERY, Text::MenuRecovery.get())
}

fn append_catalog_section(menu: &mut MenuBuilder, group: MenuGroup, section: u8) -> io::Result<()> {
    let mut specs = COMMAND_UI_SPECS
        .iter()
        .filter(|spec| spec.menu.group == group && spec.menu.section == section)
        .collect::<Vec<_>>();
    specs.sort_by_key(|spec| spec.menu.order);
    for spec in specs {
        menu.item(spec.id, &command_menu_label(spec))?;
    }
    Ok(())
}

fn catalog_menu_label(command: CommandId) -> io::Result<String> {
    command_ui_spec(command)
        .map(command_menu_label)
        .ok_or_else(|| io::Error::other("menu command is missing from the UI catalog"))
}

fn append_catalog_items(menu: &mut MenuBuilder, group: MenuGroup) -> io::Result<()> {
    let mut specs = COMMAND_UI_SPECS
        .iter()
        .filter(|spec| spec.menu.group == group)
        .collect::<Vec<_>>();
    specs.sort_by_key(|spec| (spec.menu.section, spec.menu.order));
    let mut previous_section = None;
    for spec in specs {
        if previous_section.is_some_and(|section| section != spec.menu.section) {
            menu.separator()?;
        }
        previous_section = Some(spec.menu.section);
        menu.item(spec.id, &command_menu_label(spec))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{create_owner_draw_menu_for_test, handle_owner_menu_char};
    use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::MNC_EXECUTE;

    #[test]
    fn owner_draw_menu_preserves_alt_mnemonics() -> Result<(), Box<dyn std::error::Error>> {
        let menu = create_owner_draw_menu_for_test()?;

        for (position, mnemonic) in ['f', 'e', 'v', 't', 'r', 'h'].into_iter().enumerate() {
            let result = handle_owner_menu_char(mnemonic as WPARAM, menu.as_raw() as LPARAM);
            assert_eq!(result & 0xFFFF, position as LRESULT);
            assert_eq!((result >> 16) & 0xFFFF, MNC_EXECUTE as LRESULT);
        }
        Ok(())
    }
}
