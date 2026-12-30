use std::ffi::c_void;
use std::io;
use std::marker::PhantomData;
use std::mem::size_of;
use std::ptr::{null, null_mut};
use std::rc::Rc;

use ::windows::UI::ViewManagement::{UIColorType, UISettings};
use ::windows::Win32::System::WinRT::{RO_INIT_SINGLETHREADED, RoInitialize, RoUninitialize};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows_sys::Win32::Graphics::Gdi::{
    COLOR_3DSHADOW, COLOR_BTNFACE, COLOR_BTNTEXT, COLOR_GRAYTEXT, COLOR_HIGHLIGHT,
    COLOR_HIGHLIGHTTEXT, COLOR_INFOBK, COLOR_INFOTEXT, COLOR_MENU, COLOR_MENUTEXT, COLOR_WINDOW,
    COLOR_WINDOWFRAME, COLOR_WINDOWTEXT, CreateSolidBrush, DC_BRUSH, DT_CALCRECT, DT_CENTER,
    DT_END_ELLIPSIS, DT_HIDEPREFIX, DT_LEFT, DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE, DT_VCENTER,
    DT_WORDBREAK, DeleteObject, DrawFocusRect, DrawTextW, FillRect, FrameRect, GetDC,
    GetStockObject, GetSysColor, GetSysColorBrush, GetWindowDC, HBRUSH, HDC, IntersectClipRect,
    RDW_ALLCHILDREN, RDW_ERASE, RDW_FRAME, RDW_INVALIDATE, RedrawWindow, ReleaseDC, RestoreDC,
    SaveDC, SelectObject, SetBkMode, SetDCBrushColor, SetTextColor, TRANSPARENT,
};
use windows_sys::Win32::UI::Controls::{
    CDDS_PREPAINT, CDIS_DEFAULT, CDIS_DISABLED, CDIS_FOCUS, CDIS_HOT, CDIS_SELECTED,
    CDIS_SHOWKEYBOARDCUES, CDRF_DODEFAULT, CDRF_SKIPDEFAULT, DRAWITEMSTRUCT, MEASUREITEMSTRUCT,
    NM_CUSTOMDRAW, NMCUSTOMDRAW, ODS_CHECKED, ODS_DEFAULT, ODS_DISABLED, ODS_FOCUS, ODS_GRAYED,
    ODS_HOTLIGHT, ODS_NOACCEL, ODS_SELECTED, ODT_BUTTON, ODT_MENU, ODT_STATIC, SetWindowTheme,
    TTM_SETTIPBKCOLOR, TTM_SETTIPTEXTCOLOR,
};
use windows_sys::Win32::UI::Controls::{LVM_SETBKCOLOR, LVM_SETTEXTBKCOLOR, LVM_SETTEXTCOLOR};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    BS_DEFPUSHBUTTON, BS_TYPEMASK, GWL_STYLE, GetMenuBarInfo, GetWindowLongPtrW,
    GetWindowTextLengthW, GetWindowTextW, MENUBARINFO, MENUINFO, MIM_APPLYTOSUBMENUS,
    MIM_BACKGROUND, OBJID_MENU, PostMessageW, SendMessageW, SetMenuInfo, WM_GETFONT,
};

use crate::BASE_DPI;
use crate::DwmFrameAction;
use crate::LayoutRect;
use crate::ResolvedTheme;
use crate::SemanticPalette;
use crate::StatusChromeGeometry;
use crate::WorkspaceChromeGeometry;
use crate::calculate_button_paint_geometry;
use crate::calculate_menu_bottom_edge;
use crate::command_ui_spec;
use crate::decorative_separator_line;
use crate::dwm_frame_action;

use crate::scale_dip;
use crate::semantic_palette;
use crate::theme_from_foreground;

use windows_sys::Win32::Foundation::LPARAM;
use windows_sys::Win32::Foundation::LRESULT;
use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::Graphics::Gdi::HFONT;
#[cfg(test)]
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::LVM_GETTOOLTIPS;

use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowRect;
use windows_sys::Win32::UI::WindowsAndMessaging::HMENU;

use super::{
    AppState, CallbackState, OwnerMenuKind, WM_APP_MENU_REDRAW, WM_APP_POPUP_MENU_UPDATE,
    app_state_slot, command_rail, owner_menu_has_submenu, owner_menu_is_separator, owner_menu_kind,
    owner_menu_label, owner_menu_uses_radio, prepare_menu_appearance, wide,
};

use crate::{ButtonMnemonicRendering, button_mnemonic_rendering};

/// Balances a successful WinRT initialization on the native UI thread.
pub(super) struct WinRtGuard {
    // RoUninitialize must run on the initializing apartment. Only initialize
    // creates this guard, and Rc makes it neither Send nor Sync.
    _apartment: PhantomData<Rc<()>>,
}

impl WinRtGuard {
    pub(super) fn initialize() -> Option<Self> {
        // SAFETY: the UI thread was initialized as STA by OleInitialize. A
        // successful S_OK or S_FALSE result is balanced by this guard's Drop.
        unsafe { RoInitialize(RO_INIT_SINGLETHREADED) }
            .ok()
            .map(|()| Self {
                _apartment: PhantomData,
            })
    }
}

impl Drop for WinRtGuard {
    fn drop(&mut self) {
        // SAFETY: this guard exists only for a successful RoInitialize call and
        // drops on the same UI thread after every UISettings query is complete.
        unsafe { RoUninitialize() };
    }
}

#[derive(Debug)]
struct OwnedSolidBrush(HBRUSH);

impl OwnedSolidBrush {
    fn create(color: u32) -> io::Result<Self> {
        // SAFETY: color is a semantic COLORREF value and ownership of the new
        // brush transfers directly into this wrapper.
        let brush = unsafe { CreateSolidBrush(color) };
        if brush.is_null() {
            Err(io::Error::last_os_error())
        } else {
            Ok(Self(brush))
        }
    }

    const fn as_raw(&self) -> HBRUSH {
        self.0
    }
}

impl Drop for OwnedSolidBrush {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: this wrapper solely owns the unselected solid brush.
            unsafe { DeleteObject(self.0) };
            self.0 = null_mut();
        }
    }
}

struct OwnedWindowDc {
    window: HWND,
    dc: HDC,
}

impl OwnedWindowDc {
    fn acquire(window: HWND) -> Option<Self> {
        // SAFETY: window is the live top-level HWND. A successful window DC is
        // paired with ReleaseDC by this wrapper on every subsequent path.
        let dc = unsafe { GetWindowDC(window) };
        (!dc.is_null()).then_some(Self { window, dc })
    }

    const fn as_raw(&self) -> HDC {
        self.dc
    }
}

impl Drop for OwnedWindowDc {
    fn drop(&mut self) {
        if !self.dc.is_null() {
            // SAFETY: this is the exact DC returned for this HWND by GetWindowDC.
            unsafe { ReleaseDC(self.window, self.dc) };
            self.dc = null_mut();
        }
    }
}

/// Restores every caller-owned GDI DC attribute changed while drawing.
struct SavedDcState {
    dc: HDC,
    state: i32,
}

#[cfg(test)]
thread_local! {
    static SAVED_DC_RESTORE_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl SavedDcState {
    fn save(dc: HDC) -> Option<Self> {
        // SAFETY: dc is the live WM_DRAWITEM DC and SaveDC copies its current
        // state into the DC-owned stack without retaining application pointers.
        let state = unsafe { SaveDC(dc) };
        (state != 0).then(|| Self { dc, state })
    }
}

impl Drop for SavedDcState {
    fn drop(&mut self) {
        #[cfg(test)]
        SAVED_DC_RESTORE_CALLS.with(|calls| calls.set(calls.get() + 1));
        // SAFETY: state identifies this guard's successful SaveDC call on the
        // same live synchronous WM_DRAWITEM DC.
        unsafe { RestoreDC(self.dc, self.state) };
    }
}

/// GDI resources for the app-owned native surfaces only.
pub(super) struct AppearanceResources {
    window: OwnedSolidBrush,
    workspace: OwnedSolidBrush,
    status: OwnedSolidBrush,
    drop_overlay: OwnedSolidBrush,
    header: OwnedSolidBrush,
    dialog: OwnedSolidBrush,
    control_normal: OwnedSolidBrush,
    control_hover: OwnedSolidBrush,
    control_pressed: OwnedSolidBrush,
    control_disabled: OwnedSolidBrush,
    primary_normal: OwnedSolidBrush,
    primary_hover: OwnedSolidBrush,
    primary_pressed: OwnedSolidBrush,
    control_outline: OwnedSolidBrush,
    disabled_outline: OwnedSolidBrush,
    divider_subtle: OwnedSolidBrush,
    palette: SemanticPalette,
}

impl AppearanceResources {
    pub(super) fn create(palette: SemanticPalette) -> io::Result<Self> {
        Ok(Self {
            window: OwnedSolidBrush::create(palette.surface_window)?,
            workspace: OwnedSolidBrush::create(palette.surface_workspace)?,
            status: OwnedSolidBrush::create(palette.surface_status)?,
            drop_overlay: OwnedSolidBrush::create(palette.surface_drop)?,
            header: OwnedSolidBrush::create(palette.surface_header)?,
            dialog: OwnedSolidBrush::create(palette.surface_dialog)?,
            control_normal: OwnedSolidBrush::create(palette.control_normal)?,
            control_hover: OwnedSolidBrush::create(palette.control_hover)?,
            control_pressed: OwnedSolidBrush::create(palette.control_pressed)?,
            control_disabled: OwnedSolidBrush::create(palette.control_disabled)?,
            primary_normal: OwnedSolidBrush::create(palette.primary_normal)?,
            primary_hover: OwnedSolidBrush::create(palette.primary_hover)?,
            primary_pressed: OwnedSolidBrush::create(palette.primary_pressed)?,
            control_outline: OwnedSolidBrush::create(palette.control_outline)?,
            disabled_outline: OwnedSolidBrush::create(palette.disabled_outline)?,
            divider_subtle: OwnedSolidBrush::create(palette.divider_subtle)?,
            palette,
        })
    }

    pub(super) const fn palette(&self) -> SemanticPalette {
        self.palette
    }

    pub(super) const fn window_brush(&self) -> HBRUSH {
        self.window.as_raw()
    }

    pub(super) const fn workspace_brush(&self) -> HBRUSH {
        self.workspace.as_raw()
    }

    pub(super) const fn header_brush(&self) -> HBRUSH {
        self.header.as_raw()
    }

    pub(super) const fn status_brush(&self) -> HBRUSH {
        self.status.as_raw()
    }

    pub(super) const fn dialog_brush(&self) -> HBRUSH {
        self.dialog.as_raw()
    }

    pub(super) const fn control_brush(&self, pressed: bool, hot: bool, disabled: bool) -> HBRUSH {
        if disabled {
            self.control_disabled.as_raw()
        } else if pressed {
            self.control_pressed.as_raw()
        } else if hot {
            self.control_hover.as_raw()
        } else {
            self.control_normal.as_raw()
        }
    }

    pub(super) const fn primary_brush(&self, pressed: bool, hot: bool) -> HBRUSH {
        if pressed {
            self.primary_pressed.as_raw()
        } else if hot {
            self.primary_hover.as_raw()
        } else {
            self.primary_normal.as_raw()
        }
    }

    pub(super) const fn divider_brush(&self) -> HBRUSH {
        self.divider_subtle.as_raw()
    }

    pub(super) const fn control_normal_brush(&self) -> HBRUSH {
        self.control_normal.as_raw()
    }
}

#[derive(Clone, Copy)]
pub(super) struct StaticControlColors {
    pub(super) brush: HBRUSH,
    pub(super) text: u32,
    pub(super) background: u32,
}

pub(super) fn query_system_theme() -> Option<ResolvedTheme> {
    let settings = UISettings::new().ok()?;
    let foreground = settings.GetColorValue(UIColorType::Foreground).ok()?;
    Some(theme_from_foreground(
        foreground.R,
        foreground.G,
        foreground.B,
    ))
}

pub(super) fn query_system_text_scale_factor() -> f64 {
    UISettings::new()
        .and_then(|settings| settings.TextScaleFactor())
        .unwrap_or(1.0)
}

pub(super) fn refresh_system_theme(state: &mut AppState) {
    state.system_theme = query_system_theme();
}

pub(super) fn static_control_colors(state: &AppState, child: HWND) -> Option<StaticControlColors> {
    let resources = state.appearance_resources.as_ref()?;
    if child == state.status_message {
        Some(StaticControlColors {
            brush: resources.status.as_raw(),
            text: resources.palette.text_primary,
            background: resources.palette.surface_status,
        })
    } else if child == state.status_count {
        Some(StaticControlColors {
            brush: resources.status.as_raw(),
            text: resources.palette.text_secondary,
            background: resources.palette.surface_status,
        })
    } else if child == state.empty_instruction {
        Some(StaticControlColors {
            brush: resources.workspace.as_raw(),
            text: resources.palette.text_primary,
            background: resources.palette.surface_workspace,
        })
    } else if child == state.empty_safety {
        Some(StaticControlColors {
            brush: resources.workspace.as_raw(),
            text: resources.palette.text_secondary,
            background: resources.palette.surface_workspace,
        })
    } else if child == state.drop_overlay {
        Some(StaticControlColors {
            brush: resources.drop_overlay.as_raw(),
            text: resources.palette.text_primary,
            background: resources.palette.surface_drop,
        })
    } else {
        None
    }
}

pub(super) fn erase_themed_background(
    window: HWND,
    dc: HDC,
    resources: Option<&AppearanceResources>,
    status: StatusChromeGeometry,
    workspace: WorkspaceChromeGeometry,
) {
    let mut rect = windows_sys::Win32::Foundation::RECT::default();
    // SAFETY: window/dc are live for WM_ERASEBKGND and rect is writable.
    if unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect(window, &mut rect) } == 0
    {
        return;
    }
    let brush = resources.map_or_else(
        || {
            // SAFETY: COLOR_WINDOW is a process-global cached system brush.
            unsafe { GetSysColorBrush(COLOR_WINDOW) }
        },
        AppearanceResources::window_brush,
    );
    let status_brush = resources.map_or_else(
        || {
            // SAFETY: COLOR_WINDOW is a process-global cached system brush.
            unsafe { GetSysColorBrush(COLOR_WINDOW) }
        },
        AppearanceResources::status_brush,
    );
    let separator_brush = resources.map_or_else(
        || {
            // SAFETY: COLOR_3DSHADOW is a process-global cached system brush.
            unsafe { GetSysColorBrush(COLOR_3DSHADOW) }
        },
        AppearanceResources::divider_brush,
    );
    let outer = RECT {
        left: status.outer.x,
        top: status.outer.y,
        right: status.outer.right(),
        bottom: status.outer.bottom(),
    };
    let top_line = RECT {
        left: status.outer.x,
        top: status.outer.y,
        right: status
            .top_line_right
            .clamp(status.outer.x, status.outer.right()),
        bottom: status
            .outer
            .y
            .saturating_add(i32::from(status.outer.height > 0)),
    };
    let boundary = status
        .message_count_boundary
        .clamp(status.outer.x, status.top_line_right);
    let divider = RECT {
        left: boundary,
        top: top_line.bottom,
        right: boundary.saturating_add(1),
        bottom: status.outer.bottom(),
    };
    let left_list_divider = RECT {
        left: workspace.left_list_divider.x,
        top: workspace.left_list_divider.y,
        right: workspace.left_list_divider.right(),
        bottom: workspace.left_list_divider.bottom(),
    };
    let right_list_divider = RECT {
        left: workspace.right_list_divider.x,
        top: workspace.right_list_divider.y,
        right: workspace.right_list_divider.right(),
        bottom: workspace.right_list_divider.bottom(),
    };
    // SAFETY: dc and all selected brushes are live. Every rectangle is derived
    // from the current client layout and checked for positive area before use.
    unsafe {
        FillRect(dc, &rect, brush);
        if outer.left < outer.right && outer.top < outer.bottom {
            FillRect(dc, &outer, status_brush);
        }
        if top_line.left < top_line.right && top_line.top < top_line.bottom {
            FillRect(dc, &top_line, separator_brush);
        }
        for divider in [left_list_divider, right_list_divider] {
            if divider.left < divider.right && divider.top < divider.bottom {
                FillRect(dc, &divider, separator_brush);
            }
        }
        if boundary > status.outer.x
            && boundary < status.top_line_right
            && divider.top < divider.bottom
        {
            FillRect(dc, &divider, separator_brush);
        }
    }
}

pub(super) fn draw_owner_button(
    resources: Option<&AppearanceResources>,
    dpi: u32,
    lparam: LPARAM,
) -> bool {
    draw_owner_button_with_emphasis(resources, None, None, dpi, false, lparam)
}

#[cfg(test)]
pub(super) fn draw_owner_rail_button(
    resources: Option<&AppearanceResources>,
    apply_readiness_button: Option<HWND>,
    dpi: u32,
    lparam: LPARAM,
) -> bool {
    draw_owner_button_with_emphasis(resources, apply_readiness_button, None, dpi, true, lparam)
}

pub(super) fn draw_owner_main_button(
    resources: Option<&AppearanceResources>,
    apply_readiness_button: Option<HWND>,
    primary_cta_button: Option<HWND>,
    dpi: u32,
    lparam: LPARAM,
) -> bool {
    draw_owner_button_with_emphasis(
        resources,
        apply_readiness_button,
        primary_cta_button,
        dpi,
        true,
        lparam,
    )
}

fn draw_owner_button_with_emphasis(
    resources: Option<&AppearanceResources>,
    apply_readiness_button: Option<HWND>,
    primary_cta_button: Option<HWND>,
    dpi: u32,
    rail_button: bool,
    lparam: LPARAM,
) -> bool {
    let draw = lparam as *const DRAWITEMSTRUCT;
    if draw.is_null() {
        return false;
    }
    // SAFETY: WM_DRAWITEM supplies readable DRAWITEMSTRUCT storage synchronously.
    let draw = unsafe { &*draw };
    if draw.CtlType != ODT_BUTTON || draw.hwndItem.is_null() || draw.hDC.is_null() {
        return false;
    }
    let rail_spec = u16::try_from(draw.CtlID)
        .ok()
        .and_then(command_ui_spec)
        .filter(|spec| rail_button && spec.rail.is_some());
    let primary_emphasis =
        apply_readiness_button == Some(draw.hwndItem) || primary_cta_button == Some(draw.hwndItem);
    paint_button(
        resources,
        draw.hwndItem,
        rail_spec.map(|spec| spec.localized_rail_label()),
        draw.hDC,
        draw.rcItem,
        ButtonPaintContext {
            dpi,
            shares_top_edge: rail_spec
                .and_then(|spec| spec.rail)
                .is_some_and(|rail| rail.order > 0),
            primary_emphasis,
        },
        ButtonDrawState {
            disabled: draw.itemState & (ODS_DISABLED | ODS_GRAYED) != 0,
            pressed: draw.itemState & ODS_SELECTED != 0,
            hot: draw.itemState & ODS_HOTLIGHT != 0
                || (rail_button && command_rail::is_rail_button_hot(draw.hwndItem)),
            focused: draw.itemState & ODS_FOCUS != 0,
            default: draw.itemState & ODS_DEFAULT != 0,
            show_keyboard_cues: draw.itemState & ODS_NOACCEL == 0,
        },
    )
}

#[derive(Clone, Copy)]
pub(super) enum SeparatorSurface {
    Window,
    Dialog,
}

/// Keep one native accessible caption. Only the final, changed count is accented.
pub(super) fn draw_status_count(state: &AppState, lparam: LPARAM) -> bool {
    if lparam == 0 || state.status_count.is_null() {
        return false;
    }
    // SAFETY: WM_DRAWITEM supplies this structure for the synchronous callback.
    let draw = unsafe { &*(lparam as *const DRAWITEMSTRUCT) };
    let dc = draw.hDC;
    if draw.CtlType != ODT_STATIC || draw.hwndItem != state.status_count || dc.is_null() {
        return false;
    }
    let Some(_saved) = SavedDcState::save(dc) else {
        return false;
    };
    let mut rect = draw.rcItem;
    // Match the last native caption committed by the coalescing timer,
    // including during a resize between model and caption updates.
    // Each caption has three bounded decimal counts and short localized labels.
    let mut text = [0_u16; 128];
    let colors = static_control_colors(state, state.status_count);
    let flags = DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX;
    // SAFETY: the callback owns this DC, all text buffers and rectangles live
    // through their calls, and the saved DC restores the font and colors.
    unsafe {
        let background = colors.map_or_else(|| GetSysColorBrush(COLOR_BTNFACE), |c| c.brush);
        FillRect(dc, &rect, background);
        SelectObject(dc, state.status_font.as_raw());
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(
            dc,
            colors.map_or_else(|| GetSysColor(COLOR_BTNTEXT), |c| c.text),
        );
        let length = GetWindowTextW(state.status_count, text.as_mut_ptr(), text.len() as i32);
        let caption = &text[..length.max(0) as usize];
        let mut extent = rect;
        if let Some(resources) = &state.appearance_resources
            && !caption.ends_with(&[32, 48])
            && let Some(separator) = caption.windows(3).rposition(|s| s == [32, 0xb7, 32])
            && DrawTextW(dc, text.as_ptr(), -1, &mut extent, flags | DT_CALCRECT) > 0
            && extent.right <= rect.right
        {
            let prefix_len = (separator + 3) as i32;
            let changed = &text[separator + 3..];
            let mut leading = rect;
            if DrawTextW(
                dc,
                text.as_ptr(),
                prefix_len,
                &mut leading,
                flags | DT_CALCRECT,
            ) > 0
            {
                DrawTextW(dc, text.as_ptr(), prefix_len, &mut rect, flags);
                rect.left = leading.right;
                SetTextColor(dc, resources.palette.changed_standard);
                DrawTextW(dc, changed.as_ptr(), -1, &mut rect, flags);
                return true;
            }
        }
        DrawTextW(dc, text.as_ptr(), -1, &mut rect, flags | DT_END_ELLIPSIS);
    }
    true
}

pub(super) fn draw_owner_separator(
    resources: Option<&AppearanceResources>,
    separator: HWND,
    surface: SeparatorSurface,
    lparam: LPARAM,
) -> bool {
    if separator.is_null() {
        return false;
    }
    let draw = lparam as *const DRAWITEMSTRUCT;
    if draw.is_null() {
        return false;
    }
    // SAFETY: WM_DRAWITEM supplies readable DRAWITEMSTRUCT storage synchronously.
    let draw = unsafe { &*draw };
    if draw.CtlType != ODT_STATIC || draw.hwndItem != separator || draw.hDC.is_null() {
        return false;
    }
    let brush = resources.map_or_else(
        || {
            // SAFETY: system color brushes are process-global cached objects and
            // retain native/Forced Colors behavior.
            unsafe { GetSysColorBrush(COLOR_3DSHADOW) }
        },
        AppearanceResources::divider_brush,
    );
    let background = resources.map_or_else(
        // SAFETY: the cached system brush retains Native System/Forced Colors.
        || unsafe { GetSysColorBrush(COLOR_BTNFACE) },
        |resources| match surface {
            SeparatorSurface::Window => resources.window_brush(),
            SeparatorSurface::Dialog => resources.dialog_brush(),
        },
    );
    let line = decorative_separator_line(LayoutRect {
        x: draw.rcItem.left,
        y: draw.rcItem.top,
        width: draw.rcItem.right.saturating_sub(draw.rcItem.left),
        height: draw.rcItem.bottom.saturating_sub(draw.rcItem.top),
    });
    let line = RECT {
        left: line.x,
        top: line.y,
        right: line.right(),
        bottom: line.bottom(),
    };
    // SAFETY: both brushes remain live; the centered physical hairline and
    // background are bounded inside the existing decorative child slot.
    unsafe {
        FillRect(draw.hDC, &draw.rcItem, background);
        if line.left < line.right && line.top < line.bottom {
            FillRect(draw.hDC, &line, brush);
        }
    }
    true
}

pub(super) fn draw_custom_button(
    resources: Option<&AppearanceResources>,
    button: HWND,
    dpi: u32,
    lparam: LPARAM,
) -> Option<LRESULT> {
    let custom = lparam as *const NMCUSTOMDRAW;
    if custom.is_null() {
        return None;
    }
    // SAFETY: WM_NOTIFY supplies a readable NMHDR prefix synchronously.
    if unsafe { (*custom).hdr.hwndFrom } != button || unsafe { (*custom).hdr.code } != NM_CUSTOMDRAW
    {
        return None;
    }
    // SAFETY: same live button custom-draw payload.
    if unsafe { (*custom).dwDrawStage } != CDDS_PREPAINT {
        return Some(CDRF_DODEFAULT as LRESULT);
    }
    // SAFETY: all copied fields belong to the synchronous notification.
    let state = unsafe { (*custom).uItemState };
    let painted = paint_button(
        resources,
        button,
        None,
        // SAFETY: the DC is live for this custom-draw stage.
        unsafe { (*custom).hdc },
        // SAFETY: the rectangle is copied integral callback data.
        unsafe { (*custom).rc },
        ButtonPaintContext {
            dpi,
            shares_top_edge: false,
            primary_emphasis: false,
        },
        ButtonDrawState {
            disabled: state & CDIS_DISABLED != 0,
            pressed: state & CDIS_SELECTED != 0,
            hot: state & CDIS_HOT != 0,
            focused: state & CDIS_FOCUS != 0,
            // BUTTON custom draw can omit CDIS_DEFAULT while the live control
            // still has BS_DEFPUSHBUTTON (including BM_SETSTYLE changes).
            default: state & CDIS_DEFAULT != 0 || is_default_push_button(button),
            show_keyboard_cues: state & CDIS_SHOWKEYBOARDCUES != 0,
        },
    );
    Some(if painted {
        CDRF_SKIPDEFAULT
    } else {
        CDRF_DODEFAULT
    } as LRESULT)
}

fn is_default_push_button(button: HWND) -> bool {
    // SAFETY: WM_NOTIFY identifies this live button on the UI thread. Its
    // integral style reflects the current native default-button state.
    let style = unsafe { GetWindowLongPtrW(button, GWL_STYLE) };
    style & BS_TYPEMASK as isize == BS_DEFPUSHBUTTON as isize
}

#[derive(Clone, Copy)]
struct ButtonDrawState {
    disabled: bool,
    pressed: bool,
    hot: bool,
    focused: bool,
    default: bool,
    show_keyboard_cues: bool,
}

#[derive(Clone, Copy)]
struct ButtonPaintContext {
    dpi: u32,
    shares_top_edge: bool,
    primary_emphasis: bool,
}

fn paint_button(
    resources: Option<&AppearanceResources>,
    button: HWND,
    visible_label: Option<&str>,
    dc: HDC,
    rect: windows_sys::Win32::Foundation::RECT,
    context: ButtonPaintContext,
    state: ButtonDrawState,
) -> bool {
    let Some(_saved_dc) = SavedDcState::save(dc) else {
        return false;
    };
    // SAFETY: callback DC and copied item bounds remain live. SaveDC restores
    // this clip and all font/color attributes on every return/unwind path.
    if unsafe { IntersectClipRect(dc, rect.left, rect.top, rect.right, rect.bottom) } == 0 {
        return false;
    }
    let geometry = calculate_button_paint_geometry(
        LayoutRect {
            x: rect.left,
            y: rect.top,
            width: rect.right.saturating_sub(rect.left),
            height: rect.bottom.saturating_sub(rect.top),
        },
        context.dpi,
        context.shares_top_edge,
    );
    let to_rect = |value: LayoutRect| RECT {
        left: value.x,
        top: value.y,
        right: value.right(),
        bottom: value.bottom(),
    };
    let ButtonDrawState {
        disabled,
        pressed,
        hot,
        focused,
        default,
        show_keyboard_cues,
    } = state;
    let (background, border, text) = if let Some(resources) = resources {
        let palette = resources.palette;
        if context.primary_emphasis && !disabled {
            (
                resources.primary_brush(pressed, hot),
                resources.primary_pressed.as_raw(),
                palette.primary_text,
            )
        } else {
            let background = resources.control_brush(pressed, hot, disabled);
            (
                background,
                if disabled {
                    resources.disabled_outline.as_raw()
                } else if default {
                    resources.primary_normal.as_raw()
                } else {
                    resources.control_outline.as_raw()
                },
                if disabled {
                    palette.text_disabled
                } else {
                    palette.text_primary
                },
            )
        }
    } else {
        // SAFETY: system color/brush queries return cached process-global values.
        unsafe {
            (
                GetSysColorBrush(if pressed {
                    COLOR_3DSHADOW
                } else {
                    COLOR_BTNFACE
                }),
                GetSysColorBrush(COLOR_WINDOWFRAME),
                GetSysColor(if disabled {
                    COLOR_GRAYTEXT
                } else {
                    COLOR_BTNTEXT
                }),
            )
        }
    };
    // SAFETY: callback DC and GDI objects remain live through this paint.
    unsafe {
        FillRect(dc, &rect, background);
        for edge in geometry.outline {
            if edge.width > 0 && edge.height > 0 {
                FillRect(dc, &to_rect(edge), border);
            }
        }
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, text);
    }
    if default && let Some(inner) = geometry.default_outline {
        // SAFETY: pure geometry bounds this one-pixel default cue inside rect.
        unsafe { FrameRect(dc, &to_rect(inner), border) };
    }
    // Avoid heap allocation per paint for typical short button labels.
    const STACK_LABEL_CAPACITY: usize = 65;
    let mut stack_label = [0_u16; STACK_LABEL_CAPACITY];
    let mut heap_label: Vec<u16>;
    let visible_units: &[u16] = if let Some(label) = visible_label {
        let mut len = 0_usize;
        let mut overflow = false;
        for unit in label.encode_utf16() {
            if len < STACK_LABEL_CAPACITY {
                stack_label[len] = unit;
                len += 1;
            } else {
                overflow = true;
                break;
            }
        }
        if overflow {
            heap_label = label.encode_utf16().collect();
            &heap_label
        } else {
            &stack_label[..len]
        }
    } else {
        // SAFETY: button is the live native BUTTON being drawn.
        let length = unsafe { GetWindowTextLengthW(button) };
        if length <= 0 {
            &[]
        } else {
            let capacity = usize::try_from(length)
                .unwrap_or_default()
                .saturating_add(1);
            if capacity <= STACK_LABEL_CAPACITY {
                // SAFETY: stack_label has at least length+1 writable units.
                let copied =
                    unsafe { GetWindowTextW(button, stack_label.as_mut_ptr(), length + 1) };
                let copied_len = usize::try_from(copied).unwrap_or_default();
                stack_label.get(..copied_len).unwrap_or_default()
            } else {
                heap_label = vec![0_u16; capacity];
                // SAFETY: heap_label has length+1 writable units and button remains live.
                let copied = unsafe { GetWindowTextW(button, heap_label.as_mut_ptr(), length + 1) };
                let copied_len = usize::try_from(copied).unwrap_or_default();
                heap_label.get(..copied_len).unwrap_or_default()
            }
        }
    };
    if !visible_units.is_empty() {
        let copied = i32::try_from(visible_units.len()).unwrap_or(i32::MAX);
        // SAFETY: WM_GETFONT returns the borrowed font installed on button.
        let font = unsafe { SendMessageW(button, WM_GETFONT, 0, 0) } as HFONT;
        let previous = if font.is_null() {
            null_mut()
        } else {
            // SAFETY: font remains control-owned through this callback.
            unsafe { SelectObject(dc, font) }
        };
        let mut text_rect = rect;
        if pressed {
            text_rect.left = text_rect.left.saturating_add(geometry.pressed_offset);
            text_rect.top = text_rect.top.saturating_add(geometry.pressed_offset);
            text_rect.right = text_rect.right.saturating_add(geometry.pressed_offset);
            text_rect.bottom = text_rect.bottom.saturating_add(geometry.pressed_offset);
        }
        let multiline = visible_units.contains(&u16::from(b'\n'));
        let prefix = match button_mnemonic_rendering(visible_units, show_keyboard_cues) {
            ButtonMnemonicRendering::Literal => DT_NOPREFIX,
            ButtonMnemonicRendering::HiddenCue => DT_HIDEPREFIX,
            ButtonMnemonicRendering::ShownCue => 0,
        };
        if multiline {
            let mut measured = windows_sys::Win32::Foundation::RECT {
                left: text_rect.left,
                top: 0,
                right: text_rect.right,
                bottom: 0,
            };
            // SAFETY: visible_units/DC/measurement rect remain live and writable.
            unsafe {
                DrawTextW(
                    dc,
                    visible_units.as_ptr(),
                    copied,
                    &mut measured,
                    DT_CALCRECT | DT_CENTER | DT_WORDBREAK | prefix,
                )
            };
            let available = (text_rect.bottom - text_rect.top).max(0);
            let block = (measured.bottom - measured.top).max(0).min(available);
            text_rect.top = text_rect
                .top
                .saturating_add(available.saturating_sub(block) / 2);
            text_rect.bottom = text_rect.top.saturating_add(block);
            // SAFETY: same live resources and vertically centered rect.
            unsafe {
                DrawTextW(
                    dc,
                    visible_units.as_ptr(),
                    copied,
                    &mut text_rect,
                    DT_CENTER | DT_WORDBREAK | prefix,
                )
            };
        } else {
            // SAFETY: same live resources and single-line text rectangle.
            unsafe {
                DrawTextW(
                    dc,
                    visible_units.as_ptr(),
                    copied,
                    &mut text_rect,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | prefix,
                )
            };
        }
        if !previous.is_null() {
            // SAFETY: restore the exact object returned by SelectObject.
            unsafe { SelectObject(dc, previous) };
        }
    }
    if focused && let Some(focus) = geometry.focus {
        // A solid cue avoids XOR colors that can disappear on a blue action.
        // Keep native focus drawing for dialogs, system colors and GDI failure.
        let focus = to_rect(focus);
        let drawn = resources.is_some_and(|resources| {
            let color = if context.primary_emphasis {
                resources.palette.primary_text
            } else if visible_label.is_some() {
                resources.palette.changed_strong
            } else {
                return false;
            };
            // SAFETY: the stock brush is borrowed. The saved DC restores its
            // previous color, and the bounded rectangle is copied synchronously.
            unsafe {
                let brush = GetStockObject(DC_BRUSH);
                !brush.is_null()
                    && SetDCBrushColor(dc, color) != u32::MAX
                    && FrameRect(dc, &focus, brush) != 0
            }
        });
        if !drawn {
            // SAFETY: the callback DC and inset rectangle remain live.
            unsafe { DrawFocusRect(dc, &focus) };
        }
    }
    true
}

fn menu_item_font(kind: OwnerMenuKind, message: HFONT, bar: HFONT) -> HFONT {
    if !bar.is_null() && kind == OwnerMenuKind::Bar {
        bar
    } else {
        message
    }
}

pub(super) fn draw_owner_menu(
    resources: Option<&AppearanceResources>,
    font: HFONT,
    bar_font: HFONT,
    dpi: u32,
    lparam: LPARAM,
) -> bool {
    let draw = lparam as *const DRAWITEMSTRUCT;
    if draw.is_null() {
        return false;
    }
    // SAFETY: WM_DRAWITEM supplies readable DRAWITEMSTRUCT storage synchronously.
    let draw = unsafe { &*draw };
    if draw.CtlType != ODT_MENU || draw.hDC.is_null() {
        return false;
    }
    let Some(_saved_dc) = SavedDcState::save(draw.hDC) else {
        return false;
    };
    if owner_menu_is_separator(draw.itemData) {
        let Some(resources) = resources else {
            return false;
        };
        let mut line = draw.rcItem;
        let inset = scale_dip(8, dpi).max(0);
        line.left = line.left.saturating_add(inset).min(line.right);
        line.right = line.right.saturating_sub(inset).max(line.left);
        line.top = line.top.saturating_add((line.bottom - line.top).max(0) / 2);
        line.bottom = line.top.saturating_add(1).min(draw.rcItem.bottom);
        // SAFETY: the menu owns this live drawing DC and rectangle; both
        // brushes remain AppState-owned throughout this synchronous callback.
        unsafe {
            FillRect(draw.hDC, &draw.rcItem, resources.window_brush());
            FillRect(draw.hDC, &line, resources.divider_brush());
        }
        return true;
    }
    let Some(label) = owner_menu_label(draw.itemData) else {
        return false;
    };
    let disabled = draw.itemState & (ODS_DISABLED | ODS_GRAYED) != 0;
    let selected = draw.itemState & ODS_SELECTED != 0;
    let (background, text) = if let Some(resources) = resources {
        let palette = resources.palette();
        (
            if selected {
                resources.control_brush(false, true, disabled)
            } else {
                resources.window_brush()
            },
            if disabled {
                palette.text_disabled
            } else {
                palette.text_primary
            },
        )
    } else {
        // SAFETY: system color/brush queries return cached process-global values.
        unsafe {
            (
                GetSysColorBrush(if selected {
                    COLOR_HIGHLIGHT
                } else {
                    COLOR_MENU
                }),
                GetSysColor(if disabled {
                    COLOR_GRAYTEXT
                } else if selected {
                    COLOR_HIGHLIGHTTEXT
                } else {
                    COLOR_MENUTEXT
                }),
            )
        }
    };
    // SAFETY: draw DC/item rect and selected brush remain live for this callback.
    unsafe {
        FillRect(draw.hDC, &draw.rcItem, background);
        SetBkMode(draw.hDC, TRANSPARENT as i32);
        SetTextColor(draw.hDC, text);
    }
    let kind = owner_menu_kind(draw.itemData);
    let font = menu_item_font(kind, font, bar_font);
    let previous = if font.is_null() {
        null_mut()
    } else {
        // SAFETY: font remains AppState-owned through this callback.
        unsafe { SelectObject(draw.hDC, font) }
    };
    let item_height = (draw.rcItem.bottom - draw.rcItem.top).max(1);
    let insets = owner_menu_horizontal_insets(
        kind,
        owner_menu_has_submenu(draw.itemData),
        item_height,
        dpi,
    );
    let mut content = draw.rcItem;
    content.left = content.left.saturating_add(insets.leading);
    content.right = content.right.saturating_sub(insets.trailing);
    let prefix = if draw.itemState & ODS_NOACCEL != 0 {
        DT_HIDEPREFIX
    } else {
        0
    };
    let (primary, shortcut) = label
        .split_once('\t')
        .map_or((label.as_str(), None), |parts| (parts.0, Some(parts.1)));
    let primary = wide(primary);
    let primary_alignment = if kind == OwnerMenuKind::Bar {
        DT_CENTER
    } else {
        DT_LEFT
    };
    // SAFETY: text buffers and rect remain live for synchronous menu drawing.
    unsafe {
        DrawTextW(
            draw.hDC,
            primary.as_ptr(),
            i32::try_from(primary.len().saturating_sub(1)).unwrap_or(i32::MAX),
            &mut content,
            primary_alignment | DT_VCENTER | DT_SINGLELINE | prefix,
        )
    };
    if kind == OwnerMenuKind::Popup
        && let Some(shortcut) = shortcut
    {
        let shortcut = wide(shortcut);
        // SAFETY: same live DC/rect and terminated shortcut buffer.
        unsafe {
            DrawTextW(
                draw.hDC,
                shortcut.as_ptr(),
                i32::try_from(shortcut.len().saturating_sub(1)).unwrap_or(i32::MAX),
                &mut content,
                DT_RIGHT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            )
        };
    }
    if kind == OwnerMenuKind::Popup && draw.itemState & ODS_CHECKED != 0 {
        let check = wide(if owner_menu_uses_radio(draw.itemData) {
            "●"
        } else {
            "✓"
        });
        let mut check_rect = draw.rcItem;
        check_rect.right = check_rect.left.saturating_add(item_height);
        // SAFETY: same live DC/rect and one-glyph terminated buffer.
        unsafe {
            DrawTextW(
                draw.hDC,
                check.as_ptr(),
                1,
                &mut check_rect,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            )
        };
    }
    // Keep a visible palette-colored fallback in the owner-draw callback. The
    // popup subclass erases this reserved slot after native paint and replaces
    // both this glyph and Windows' native marker with one triangle. If scoped
    // subclass installation is unavailable, this glyph keeps the hierarchy
    // visible without changing the menu tree or its accessibility behavior.
    if kind == OwnerMenuKind::Popup && owner_menu_has_submenu(draw.itemData) {
        let arrow = wide("›");
        let mut arrow_rect = draw.rcItem;
        arrow_rect.left = arrow_rect.right.saturating_sub(item_height);
        // SAFETY: same live DC/rect and one-glyph terminated buffer.
        unsafe {
            DrawTextW(
                draw.hDC,
                arrow.as_ptr(),
                1,
                &mut arrow_rect,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            )
        };
    }
    if !previous.is_null() {
        // SAFETY: restore the exact object returned by SelectObject.
        unsafe { SelectObject(draw.hDC, previous) };
    }
    true
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct OwnerMenuHorizontalInsets {
    leading: i32,
    trailing: i32,
}

fn owner_menu_horizontal_insets(
    kind: OwnerMenuKind,
    has_submenu: bool,
    item_height: i32,
    dpi: u32,
) -> OwnerMenuHorizontalInsets {
    let item_height = item_height.max(1);
    match kind {
        OwnerMenuKind::Bar => {
            let padding = scale_dip(8, dpi.max(BASE_DPI));
            OwnerMenuHorizontalInsets {
                leading: padding,
                trailing: padding,
            }
        }
        OwnerMenuKind::Popup => {
            let padding = item_height / 3;
            OwnerMenuHorizontalInsets {
                leading: item_height.saturating_add(padding),
                trailing: if has_submenu {
                    item_height.saturating_add(padding)
                } else {
                    padding
                },
            }
        }
    }
}

pub(super) fn measure_owner_menu(
    window: HWND,
    font: HFONT,
    bar_font: HFONT,
    dpi: u32,
    lparam: LPARAM,
) -> bool {
    let measure = lparam as *mut MEASUREITEMSTRUCT;
    if measure.is_null() {
        return false;
    }
    // SAFETY: WM_MEASUREITEM supplies writable storage synchronously.
    let measure = unsafe { &mut *measure };
    if measure.CtlType != ODT_MENU {
        return false;
    }
    if owner_menu_is_separator(measure.itemData) {
        measure.itemWidth = 1;
        measure.itemHeight = u32::try_from(scale_dip(8, dpi).max(1)).unwrap_or(u32::MAX);
        return true;
    }
    let Some(label) = owner_menu_label(measure.itemData) else {
        return false;
    };
    let (primary, shortcut) = label
        .split_once('\t')
        .map_or((label.as_str(), None), |parts| (parts.0, Some(parts.1)));
    let kind = owner_menu_kind(measure.itemData);
    let font = menu_item_font(kind, font, bar_font);
    let (primary_width, primary_height) = measure_owner_menu_text(window, font, primary, false);
    let shortcut_width = shortcut.map_or(0, |shortcut| {
        measure_owner_menu_text(window, font, shortcut, true).0
    });
    let item_height = primary_height
        .max(scale_dip(16, dpi))
        .saturating_add(scale_dip(8, dpi));
    let insets = owner_menu_horizontal_insets(
        kind,
        owner_menu_has_submenu(measure.itemData),
        item_height,
        dpi,
    );
    measure.itemWidth = u32::try_from(
        primary_width
            .saturating_add(if shortcut_width > 0 {
                shortcut_width.saturating_add(scale_dip(24, dpi))
            } else {
                0
            })
            .saturating_add(insets.leading)
            .saturating_add(insets.trailing),
    )
    .unwrap_or(u32::MAX);
    measure.itemHeight = u32::try_from(item_height).unwrap_or(u32::MAX);
    true
}

fn measure_owner_menu_text(window: HWND, font: HFONT, text: &str, hide_prefix: bool) -> (i32, i32) {
    let text = wide(text);
    let mut rect = windows_sys::Win32::Foundation::RECT::default();
    // SAFETY: window/font are live UI resources; the DC and selected font are
    // restored before return, and DrawTextW retains no borrowed pointers.
    unsafe {
        let dc = GetDC(window);
        if dc.is_null() {
            return (0, 0);
        }
        let previous = SelectObject(dc, font);
        DrawTextW(
            dc,
            text.as_ptr(),
            i32::try_from(text.len().saturating_sub(1)).unwrap_or(i32::MAX),
            &mut rect,
            DT_CALCRECT | DT_SINGLELINE | if hide_prefix { DT_NOPREFIX } else { 0 },
        );
        if !previous.is_null() {
            SelectObject(dc, previous);
        }
        ReleaseDC(window, dc);
    }
    (
        (rect.right - rect.left).max(0),
        (rect.bottom - rect.top).max(0),
    )
}

fn apply_menu_background(menu: HMENU, resources: Option<&AppearanceResources>) -> io::Result<()> {
    if menu.is_null() {
        return Ok(());
    }
    let background = resources.map_or_else(
        || {
            // SAFETY: COLOR_MENU is a process-global cached system brush.
            unsafe { GetSysColorBrush(COLOR_MENU) }
        },
        AppearanceResources::window_brush,
    );
    let info = MENUINFO {
        cbSize: size_of::<MENUINFO>() as u32,
        fMask: MIM_BACKGROUND | MIM_APPLYTOSUBMENUS,
        hbrBack: background,
        ..MENUINFO::default()
    };
    // SAFETY: menu is live and info is readable for this synchronous update.
    if unsafe { SetMenuInfo(menu, &info) } == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

pub(super) fn apply_tooltip_appearance(tooltip: HWND, palette: Option<SemanticPalette>) {
    if tooltip.is_null() {
        return;
    }
    let empty = [0_u16];
    // SAFETY: tooltip is a borrowed live common-control HWND. Empty theme
    // names disable visual styles so the documented TTM color messages are
    // authoritative; the messages copy scalar COLORREF values and no call
    // retains caller-owned storage. Null names restore the native class theme.
    unsafe {
        let colors = palette
            .filter(|_| SetWindowTheme(tooltip, empty.as_ptr(), empty.as_ptr()) >= 0)
            .map_or_else(
                || {
                    // This is also the fail-closed path for Forced Colors and
                    // a failed custom-theme association. Reset retained TTM
                    // values as well as the theme association.
                    SetWindowTheme(tooltip, null(), null());
                    (GetSysColor(COLOR_INFOBK), GetSysColor(COLOR_INFOTEXT))
                },
                |palette| (palette.surface_panel, palette.text_primary),
            );
        SendMessageW(tooltip, TTM_SETTIPBKCOLOR, colors.0 as usize, 0);
        SendMessageW(tooltip, TTM_SETTIPTEXTCOLOR, colors.1 as usize, 0);
    }
}

fn screen_layout_rect(rect: RECT) -> Option<LayoutRect> {
    Some(LayoutRect {
        x: rect.left,
        y: rect.top,
        width: rect.right.checked_sub(rect.left)?,
        height: rect.bottom.checked_sub(rect.top)?,
    })
}

pub(super) fn paint_menu_bottom_edge(window: HWND, color: u32) {
    let mut menu = MENUBARINFO {
        cbSize: u32::try_from(size_of::<MENUBARINFO>()).unwrap_or(u32::MAX),
        ..MENUBARINFO::default()
    };
    // SAFETY: window is live and menu is exact initialized writable storage for
    // this synchronous top-level menu query.
    if unsafe { GetMenuBarInfo(window, OBJID_MENU, 0, &mut menu) } == 0 {
        return;
    }
    let mut window_rect = RECT::default();
    // SAFETY: window is live and window_rect remains writable for this query.
    if unsafe { GetWindowRect(window, &mut window_rect) } == 0 {
        return;
    }
    let Some(window_screen) = screen_layout_rect(window_rect) else {
        return;
    };
    let Some(menu_screen) = screen_layout_rect(menu.rcBar) else {
        return;
    };
    let Some(edge) = calculate_menu_bottom_edge(window_screen, menu_screen) else {
        return;
    };
    let Some(dc) = OwnedWindowDc::acquire(window) else {
        return;
    };
    let Ok(brush) = OwnedSolidBrush::create(color) else {
        return;
    };
    let rect = RECT {
        left: edge.x,
        top: edge.y,
        right: edge.right(),
        bottom: edge.bottom(),
    };
    // SAFETY: dc and brush are live RAII-owned GDI handles and rect is readable
    // for this synchronous one-pixel fill.
    unsafe { FillRect(dc.as_raw(), &rect, brush.as_raw()) };
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum NativeThemeTarget {
    FileList,
    AppearanceViewport,
    ApplyPreview,
}

fn configure_native_control_theme(
    target: NativeThemeTarget,
    theme: ResolvedTheme,
    mut set_theme: impl FnMut(Option<&str>) -> bool,
) -> bool {
    // The existing dark association themes native scrollbar chrome. ListView
    // postpaint clears only blank body below rows so Explorer's decorative
    // column dividers cannot extend through the empty workspace.
    let association = match (target, theme) {
        (
            NativeThemeTarget::FileList
            | NativeThemeTarget::AppearanceViewport
            | NativeThemeTarget::ApplyPreview,
            ResolvedTheme::Dark,
        ) => Some("DarkMode_Explorer"),
        _ => None,
    };
    if set_theme(association) {
        return true;
    }
    if association.is_some() {
        set_theme(None);
    }
    false
}

pub(super) fn apply_native_control_theme(
    window: HWND,
    target: NativeThemeTarget,
    theme: ResolvedTheme,
) -> bool {
    if window.is_null() {
        return false;
    }
    configure_native_control_theme(target, theme, |association| {
        let name = association.map(wide);
        // SAFETY: window is a live app-owned control. SetWindowTheme copies the
        // optional NUL-terminated association. True null pointers restore the
        // system association; empty strings would disable visual styles.
        // The caller's callback guard rejects any synchronous state reentry.
        unsafe {
            SetWindowTheme(
                window,
                name.as_ref().map_or(null(), |name| name.as_ptr()),
                null(),
            ) >= 0
        }
    })
}

pub(super) fn normalize_new_file_list_theme(window: HWND) {
    let explorer = wide("Explorer");
    // A fresh ListView changes its clipped text after the first Explorer-family
    // theme transition at 150% text size. Initialize those native metrics once
    // before rows are rendered, then leave the system association in force.
    // SAFETY: window is the newly created, live app-owned ListView. Both calls
    // are synchronous and the temporary name remains live for the first call.
    // Always restore the true null association, including if Explorer fails;
    // normal appearance application below still selects the desired theme.
    unsafe {
        SetWindowTheme(window, explorer.as_ptr(), null());
        SetWindowTheme(window, null(), null());
    }
}

pub(super) fn apply_native_appearance(window: HWND, state: &mut AppState) -> io::Result<()> {
    // A failed resource refresh must not leave dark tracking active in Forced Colors.
    super::list_view::stop_thumb_drag(state.list_window);
    let resolved = state.resolved_appearance();
    let palette = semantic_palette(resolved.theme);
    let replacement = palette.map(AppearanceResources::create).transpose()?;
    prepare_menu_appearance(state, resolved.theme)?;
    let menu_transition = state.pending_menu.is_some();
    let (menu, owner_draw_menu) = state
        .pending_menu
        .as_ref()
        .map_or((state.menu, state.owner_draw_menu), |menu| {
            (menu.as_raw(), menu.owner_draw())
        });

    // Install the replacement brush while both old and new resources remain
    // alive. Only a successful menu update permits dropping the old brush set.
    let menu_resources = if owner_draw_menu {
        replacement.as_ref()
    } else {
        None
    };
    if let Err(error) = apply_menu_background(menu, menu_resources) {
        // MIM_APPLYTOSUBMENUS does not document transactional failure. Retain
        // every custom brush set for an attached tree so any partially updated
        // submenu can never reference a deleted GDI object. An unattached
        // replacement is destroyed while its candidate resources remain live.
        if menu_transition {
            state.pending_menu = None;
        } else if let Some(replacement) = replacement {
            state.menu_fallback_resources.push(replacement);
        }
        return Err(error);
    }
    let (list_background, list_text) = palette.map_or_else(
        || {
            // SAFETY: these process-global system colors are integral values
            // re-queried whenever the relevant system messages arrive.
            unsafe { (GetSysColor(COLOR_WINDOW), GetSysColor(COLOR_WINDOWTEXT)) }
        },
        |palette| (palette.surface_workspace, palette.text_primary),
    );
    // Restoring the default control association can reset colors; apply the
    // resolved palette afterwards, including when the app remains in Dark mode.
    apply_native_control_theme(
        state.list_window,
        NativeThemeTarget::FileList,
        resolved.theme,
    );
    // SAFETY: list_window is the live ListView owned by AppState. These messages
    // copy integral COLORREF values and retain no caller pointer.
    unsafe {
        SendMessageW(
            state.list_window,
            LVM_SETBKCOLOR,
            0,
            list_background as isize,
        );
        SendMessageW(
            state.list_window,
            LVM_SETTEXTBKCOLOR,
            0,
            list_background as isize,
        );
        SendMessageW(state.list_window, LVM_SETTEXTCOLOR, 0, list_text as isize);
    }
    // The ListView owns this borrowed Tooltip and may recreate it. Query the
    // current HWND on every appearance refresh instead of caching ownership.
    // SAFETY: list_window is live and LVM_GETTOOLTIPS returns a borrowed HWND
    // without pointer payloads or ownership transfer.
    let list_tooltip = unsafe { SendMessageW(state.list_window, LVM_GETTOOLTIPS, 0, 0) as HWND };
    apply_tooltip_appearance(list_tooltip, palette);
    for rail in [&state.left_rail, &state.right_rail].into_iter().flatten() {
        rail.set_separators_visible(resolved.appearance.show_separators);
        apply_tooltip_appearance(rail.tooltip_window(), palette);
    }
    let previous_resources = std::mem::replace(&mut state.appearance_resources, replacement);
    if menu_transition {
        if let Some(previous_resources) = previous_resources {
            // The attached owner-draw tree may still retain its old background
            // brush until the deferred SetMenu succeeds and destroys that tree.
            state.menu_fallback_resources.push(previous_resources);
        }
    } else {
        drop(previous_resources);
        state.menu_fallback_resources.clear();
    }
    // Mirror only the scalar COLORREF into the callback allocation's disjoint
    // sidecar. Nested non-client callbacks can read it without borrowing the
    // AppState value whose resources established this successful appearance.
    // SAFETY: this main-window AppState is currently published from the live
    // UI-thread slot; the method touches only its separate scalar Cell.
    unsafe {
        CallbackState::set_menu_edge_color(
            app_state_slot(window),
            palette.map(|palette| palette.surface_window),
        )
    };
    apply_dwm_title_frame(window, state, resolved.theme);
    // SAFETY: window is the live top-level HWND. One invalidation repaints all
    // children after every brush and ListView color has been installed.
    unsafe {
        RedrawWindow(
            window,
            null(),
            null_mut(),
            RDW_INVALIDATE | RDW_ERASE | RDW_FRAME | RDW_ALLCHILDREN,
        )
    };
    if menu_transition {
        // SetMenu and DrawMenuBar can synchronously reenter the window
        // procedure. Defer the pointer-free transition until this state lease
        // and every reference derived from it have ended.
        // SAFETY: window is the live top-level owner and the private message
        // carries no caller-owned pointers.
        if unsafe { PostMessageW(window, WM_APP_MENU_REDRAW, 0, 0) } == 0 {
            return Err(io::Error::last_os_error());
        }
    }
    // Refresh any already-open owner-draw popup after the AppState lease ends.
    // This keeps immutable subclass palette snapshots current across system
    // appearance changes without retaining AppState or brush references.
    // SAFETY: the private message is pointer-free and the live owner rechecks
    // its attached menu generation before touching a popup.
    let _popup_refresh_posted = unsafe { PostMessageW(window, WM_APP_POPUP_MENU_UPDATE, 0, 0) };
    Ok(())
}

pub(super) fn apply_native_appearance_nonblocking(window: HWND, state: &mut AppState) {
    if let Err(error) = apply_native_appearance(window, state) {
        state.set_transient_status(crate::i18n::native_ui::appearance_apply_failure(&error));
    }
}

fn apply_dwm_title_frame(window: HWND, state: &mut AppState, theme: ResolvedTheme) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_REMOTESESSION};
    // Remote Desktop can keep black minimize/maximize glyphs on an immersive
    // dark caption. Leave the client palette and local desktop frame independent.
    // SAFETY: this process-local session query takes only a scalar metric index.
    let remote = unsafe { GetSystemMetrics(SM_REMOTESESSION) } != 0;
    let DwmFrameAction::SetDark(dark) =
        dwm_frame_action(theme, state.dwm_dark_frame_requested, remote)
    else {
        // NativeSystem performs no initial or repeated override. A successful
        // prior dark request is explicitly cleared by the SetDark(false) case.
        return;
    };
    let enabled = i32::from(dark);
    // SAFETY: window is the live top-level HWND and enabled is retained for the
    // complete synchronous documented DWM attribute call. Failure is a
    // best-effort capability result and never changes application safety state.
    let result = unsafe {
        DwmSetWindowAttribute(
            window,
            DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
            (&raw const enabled).cast::<c_void>(),
            size_of::<i32>() as u32,
        )
    };
    if result >= 0 {
        state.dwm_dark_frame_requested = dark;
    }
}

pub(super) fn apply_auxiliary_dwm_title_frame(window: HWND, theme: ResolvedTheme) {
    let enabled = i32::from(matches!(theme, ResolvedTheme::Dark));
    // SAFETY: window is a live top-level auxiliary HWND and enabled remains
    // readable for the complete synchronous DWM call.
    unsafe {
        DwmSetWindowAttribute(
            window,
            DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
            (&raw const enabled).cast::<c_void>(),
            size_of::<i32>() as u32,
        )
    };
}

#[cfg(test)]
mod native_control_theme_tests {
    use super::*;

    #[test]
    fn constrained_menu_font_applies_only_to_the_menu_bar() {
        // Distinct local addresses are compared as opaque tokens, never passed to GDI.
        let mut message_token = 0u8;
        let mut bar_token = 0u8;
        let message = (&raw mut message_token).cast();
        let bar = (&raw mut bar_token).cast();
        assert_eq!(menu_item_font(OwnerMenuKind::Bar, message, bar), bar);
        assert_eq!(menu_item_font(OwnerMenuKind::Popup, message, bar), message);
        assert_eq!(
            menu_item_font(OwnerMenuKind::Bar, message, null_mut()),
            message
        );
    }

    #[test]
    fn custom_draw_default_cue_follows_live_button_style() -> io::Result<()> {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            BM_SETSTYLE, BS_PUSHBUTTON, CreateWindowExW, DestroyWindow, WS_CHILD,
            WS_OVERLAPPEDWINDOW,
        };

        // SAFETY: these standard classes retain no caller-owned memory; the
        // parent owns the child until both are destroyed below.
        let parent = unsafe {
            CreateWindowExW(
                0,
                wide("STATIC").as_ptr(),
                null(),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                100,
                100,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                null_mut(),
            )
        };
        if parent.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: the live test parent owns this standard BUTTON until its
        // destruction; the class retains no caller-owned creation storage.
        let button = unsafe {
            CreateWindowExW(
                0,
                wide("BUTTON").as_ptr(),
                null(),
                WS_CHILD | BS_DEFPUSHBUTTON as u32,
                0,
                0,
                75,
                30,
                parent,
                null_mut(),
                GetModuleHandleW(null()),
                null_mut(),
            )
        };
        if button.is_null() {
            let error = io::Error::last_os_error();
            // SAFETY: parent is the test-owned window created above.
            unsafe { DestroyWindow(parent) };
            return Err(error);
        }
        assert!(is_default_push_button(button));
        // SAFETY: BM_SETSTYLE changes the live native button type and keeps
        // the same HWND, as happens when dialog default focus changes.
        unsafe { SendMessageW(button, BM_SETSTYLE, BS_PUSHBUTTON as usize, 0) };
        assert!(!is_default_push_button(button));
        // SAFETY: the same live standard button regains default style.
        unsafe { SendMessageW(button, BM_SETSTYLE, BS_DEFPUSHBUTTON as usize, 0) };
        assert!(is_default_push_button(button));
        // SAFETY: destroying the parent also destroys its child.
        unsafe { DestroyWindow(parent) };
        Ok(())
    }

    #[test]
    fn file_list_dark_association_returns_to_native_and_light_styles() {
        let mut calls = Vec::new();
        for theme in [
            ResolvedTheme::Dark,
            ResolvedTheme::Light,
            ResolvedTheme::Dark,
            ResolvedTheme::NativeSystem,
        ] {
            assert!(configure_native_control_theme(
                NativeThemeTarget::FileList,
                theme,
                |name| {
                    calls.push(name.map(str::to_owned));
                    true
                }
            ));
        }
        assert_eq!(
            calls,
            [
                Some("DarkMode_Explorer".to_owned()),
                None,
                Some("DarkMode_Explorer".to_owned()),
                None
            ]
        );
    }

    #[test]
    fn viewport_transition_and_failure_restore_the_default_association() {
        let mut calls = Vec::new();
        for theme in [
            ResolvedTheme::Dark,
            ResolvedTheme::Light,
            ResolvedTheme::NativeSystem,
        ] {
            assert!(configure_native_control_theme(
                NativeThemeTarget::AppearanceViewport,
                theme,
                |name| {
                    calls.push(name.map(str::to_owned));
                    true
                }
            ));
        }
        assert_eq!(calls, [Some("DarkMode_Explorer".to_owned()), None, None]);
        for target in [
            NativeThemeTarget::FileList,
            NativeThemeTarget::AppearanceViewport,
            NativeThemeTarget::ApplyPreview,
        ] {
            calls.clear();
            assert!(!configure_native_control_theme(
                target,
                ResolvedTheme::Dark,
                |name| {
                    calls.push(name.map(str::to_owned));
                    name.is_none()
                }
            ));
            assert_eq!(calls, [Some("DarkMode_Explorer".to_owned()), None]);
        }
    }
}

#[cfg(test)]
mod saved_dc_state_tests {
    use super::*;
    use windows_sys::Win32::Graphics::Gdi::{CreateCompatibleDC, DeleteDC, GetTextColor};

    #[test]
    fn failed_save_never_restores() {
        SAVED_DC_RESTORE_CALLS.with(|calls| calls.set(0));
        // SAFETY: SaveDC rejects a null DC without creating a saved state.
        assert!(SavedDcState::save(null_mut()).is_none());
        assert_eq!(SAVED_DC_RESTORE_CALLS.with(std::cell::Cell::get), 0);
    }

    #[test]
    fn successful_save_restores_on_normal_and_early_return() {
        // SAFETY: null creates an owned memory DC, released below after guards.
        let dc = unsafe { CreateCompatibleDC(null_mut()) };
        assert!(!dc.is_null());
        // SAFETY: this owned DC stays live through all color queries and saves.
        let original = unsafe { GetTextColor(dc) };
        assert_ne!(original, 0x0012_3456);
        assert_ne!(original, 0x0065_4321);
        {
            let _saved = SavedDcState::save(dc);
            assert!(_saved.is_some(), "save owned DC");
            // SAFETY: this only changes the live owned DC's text color.
            unsafe { SetTextColor(dc, 0x0012_3456) };
            // SAFETY: the owned DC is still live within the saved scope.
            assert_eq!(unsafe { GetTextColor(dc) }, 0x0012_3456);
        }
        // SAFETY: the DC is still owned and live.
        assert_eq!(unsafe { GetTextColor(dc) }, original);

        fn change_then_maybe_return(dc: HDC, abort: bool) -> Option<()> {
            let _saved = SavedDcState::save(dc)?;
            // SAFETY: caller keeps its owned DC live through this scope.
            unsafe { SetTextColor(dc, 0x0065_4321) };
            // SAFETY: the caller-owned DC remains live until this return.
            assert_eq!(unsafe { GetTextColor(dc) }, 0x0065_4321);
            if abort {
                return None;
            }
            Some(())
        }
        assert!(change_then_maybe_return(dc, true).is_none());
        // SAFETY: the DC remains live until deletion after this assertion.
        assert_eq!(unsafe { GetTextColor(dc) }, original);
        // SAFETY: no saved states or selected test objects remain on this DC.
        assert_ne!(unsafe { DeleteDC(dc) }, 0);
    }
}
