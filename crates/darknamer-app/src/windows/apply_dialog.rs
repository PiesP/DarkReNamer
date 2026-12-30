//! Modal presentation of one frozen Apply plan. This module never owns a plan,
//! journal, or AppState, and cannot start a filesystem operation.

use std::cell::{Cell, RefCell};
use std::io;
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    HDC, InvalidateRect, RDW_ALLCHILDREN, RDW_ERASE, RDW_INVALIDATE, RedrawWindow,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::SystemServices::{SS_ICON, SS_NOPREFIX};
use windows_sys::Win32::UI::Controls::{
    EM_GETLINECOUNT, EM_SCROLLCARET, EM_SETRECTNP, EM_SETSEL, ShowScrollBar,
};
use windows_sys::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetFocus, SetFocus};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use super::appearance::{NativeThemeTarget, apply_native_control_theme};
use super::dialog::{self, PreparedTaskDialogSpec, PromptAppearance, TEXT_DETAILS_BUTTON_ID};
use super::{
    AppearanceResources, OwnedFont, child, create_message_font, draw_custom_button, menu,
    query_high_contrast_active, query_system_theme, set_status,
};
use crate::i18n::native_ui::Text;
use crate::{APPLY_CONFIRM_BUTTON_ID, ForcedColorsState, scale_dip};

const TOGGLE: i32 = 1103;
const STYLE: u32 = WS_POPUP | WS_CAPTION | WS_SYSMENU | DS_MODALFRAME as u32 | DS_CENTER as u32;

// DLGTEMPLATE is packed. Win32 requires DWORD alignment, then three WORDs
// for the default menu, dialog class and initially empty caption.
#[repr(C, align(4))]
struct Template {
    header: DLGTEMPLATE,
    strings: [u16; 3],
}

const _: () = assert!(std::mem::offset_of!(Template, strings) == size_of::<DLGTEMPLATE>());

struct Session<'a> {
    spec: &'a PreparedTaskDialogSpec,
    appearance: PromptAppearance,
    controls: RefCell<Option<Controls>>,
    answer: Cell<Option<i32>>,
    error: Cell<Option<io::Error>>,
}

struct Controls {
    icon: HWND,
    question: HWND,
    body: HWND,
    toggle: HWND,
    details: HWND,
    apply: HWND,
    cancel: HWND,
    font: OwnedFont,
    resources: Option<AppearanceResources>,
    expanded: bool,
    body_inset: i32,
    dpi: u32,
}

pub(super) fn show(
    owner: HWND,
    spec: &PreparedTaskDialogSpec,
    appearance: PromptAppearance,
) -> io::Result<i32> {
    if owner.is_null()
        || !spec.warning
        || spec.main_instruction.is_empty()
        || spec.content.is_empty()
        || spec
            .expanded_information
            .as_deref()
            .is_none_or(str::is_empty)
        || !matches!(spec.buttons.as_slice(), [apply, details]
            if apply.id == APPLY_CONFIRM_BUTTON_ID && details.id == TEXT_DETAILS_BUTTON_ID
                && !apply.text.is_empty() && !details.text.is_empty())
    {
        return Err(io::Error::other("incomplete Apply confirmation"));
    }
    let session = Session {
        spec,
        appearance,
        controls: RefCell::new(None),
        answer: Cell::new(None),
        error: Cell::new(None),
    };
    let template = Template {
        header: DLGTEMPLATE {
            style: STYLE,
            cx: 1,
            cy: 1,
            ..Default::default()
        },
        strings: [0; 3],
    };
    // SAFETY: both the aligned template and the immutable session address
    // outlive the synchronous modal loop and all of its child windows.
    let result = unsafe {
        DialogBoxIndirectParamW(
            GetModuleHandleW(std::ptr::null()),
            (&raw const template).cast::<DLGTEMPLATE>(),
            owner,
            Some(procedure),
            (&raw const session) as LPARAM,
        )
    };
    if let Some(error) = session.error.take() {
        return Err(error);
    }
    if result == -1 {
        return Err(io::Error::last_os_error());
    }
    // A dialog manager return value alone is never authorization.
    Ok(session
        .answer
        .get()
        .filter(|id| *id as isize == result)
        .unwrap_or(IDCANCEL))
}

fn body_text(
    spec: &PreparedTaskDialogSpec,
    expanded: bool,
) -> io::Result<darknamer_core::LegacyText> {
    if expanded {
        let detail = spec
            .expanded_information
            .as_deref()
            .ok_or_else(|| io::Error::other("missing Apply details"))?;
        dialog::text_details_value(&format!("{}\n\n{detail}", spec.content))
    } else {
        dialog::text_details_value(&spec.content)
    }
}

// Grow the window with the margins so the measured text keeps its wrapping
// width and the footer never has to stack just to accommodate extra space.
fn extra_apply_spacing(dpi: u32, spare_width: i32, spare_height: i32) -> (i32, i32) {
    let outer = scale_dip(16, dpi) - scale_dip(14, dpi);
    let inner = scale_dip(12, dpi) - scale_dip(8, dpi);
    if spare_width >= 2 * (outer + inner) && spare_height >= 3 * outer + 2 * inner {
        (outer, inner)
    } else {
        (0, 0)
    }
}

impl Controls {
    fn new(window: HWND, spec: &PreparedTaskDialogSpec) -> io::Result<Self> {
        if !set_status(window, &spec.title) {
            return Err(io::Error::last_os_error());
        }
        let icon = child(window, "STATIC", "", 1106, SS_ICON)?;
        // SAFETY: IDI_WARNING is a shared system icon, borrowed by STATIC.
        unsafe {
            let warning = LoadIconW(null_mut(), IDI_WARNING);
            if warning.is_null() {
                return Err(io::Error::last_os_error());
            }
            SendMessageW(icon, STM_SETICON, warning as WPARAM, 0);
        }
        let question = child(window, "STATIC", &spec.main_instruction, 1105, SS_NOPREFIX)?;
        let content = body_text(spec, false)?;
        let body = dialog::create_prompt_details_edit(window, &content, 1104)?;
        let button = |id, label, style| {
            child(
                window,
                "BUTTON",
                label,
                id as u16,
                WS_TABSTOP | style as u32,
            )
        };
        Ok(Self {
            icon,
            question,
            body,
            toggle: button(TOGGLE, Text::DialogShowDetails.get(), BS_PUSHBUTTON)?,
            details: button(TEXT_DETAILS_BUTTON_ID, &spec.buttons[1].text, BS_PUSHBUTTON)?,
            apply: button(
                APPLY_CONFIRM_BUTTON_ID,
                &spec.buttons[0].text,
                BS_PUSHBUTTON,
            )?,
            cancel: button(IDCANCEL, Text::DialogCancel.get(), BS_DEFPUSHBUTTON)?,
            font: OwnedFont::default(),
            resources: None,
            expanded: false,
            body_inset: 8,
            dpi: 96,
        })
    }

    fn buttons(&self) -> [HWND; 4] {
        [self.toggle, self.details, self.apply, self.cancel]
    }

    fn theme(&mut self, window: HWND, mut appearance: PromptAppearance) {
        appearance.forced_colors =
            ForcedColorsState::from_high_contrast_query(query_high_contrast_active());
        appearance.system_theme = query_system_theme();
        self.resources = dialog::dialog_palette(window, appearance, &self.buttons());
        // The edit owns a real scrollbar. Keep its native theming available
        // even though the buttons use custom drawing.
        let theme = if self.resources.is_some() {
            appearance
                .preference
                .resolve(appearance.forced_colors, appearance.system_theme)
                .theme
        } else {
            crate::ResolvedTheme::NativeSystem
        };
        apply_native_control_theme(self.body, NativeThemeTarget::ApplyPreview, theme);
        self.format_body();
        // SAFETY: all brushes remain owned until replaced or the dialog exits.
        unsafe {
            RedrawWindow(
                window,
                std::ptr::null(),
                null_mut(),
                RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN,
            )
        };
    }

    fn arrange(
        &mut self,
        window: HWND,
        anchor: HWND,
        spec: &PreparedTaskDialogSpec,
    ) -> io::Result<()> {
        // SAFETY: the owner and dialog belong to this UI thread.
        let dpi = unsafe { GetDpiForWindow(anchor) };
        let font = create_message_font(dpi);
        if dpi == 0 || font.is_null() {
            return Err(io::Error::last_os_error());
        }
        for control in self.buttons().into_iter().chain([self.question, self.body]) {
            // SAFETY: all children borrow the replacement font until the next
            // layout or destruction. The old font remains alive throughout.
            unsafe { SendMessageW(control, WM_SETFONT, font as WPARAM, 0) };
        }
        self.font.replace(font);
        self.dpi = dpi;
        let work = dialog::prompt_work_area(anchor).ok_or_else(io::Error::last_os_error)?;
        let mut frame = RECT::default();
        let mut bounds = RECT::default();
        // SAFETY: writable rectangles and the dialog's actual non-client styles.
        unsafe {
            if AdjustWindowRectExForDpi(
                &mut frame,
                STYLE,
                0,
                GetWindowLongPtrW(window, GWL_EXSTYLE) as u32,
                dpi,
            ) == 0
                || GetWindowRect(anchor, &mut bounds) == 0
            {
                return Err(io::Error::last_os_error());
            }
        }
        let frame_w = frame.right - frame.left;
        let frame_h = frame.bottom - frame.top;
        let dip = |value| scale_dip(value, dpi);
        let minimum_pad = dip(14);
        let gap = dip(8);
        let measure = |text| {
            menu::measure_text(window, font, text, true)
                .ok_or_else(|| io::Error::other("unable to measure Apply controls"))
        };
        let line = measure("Mg")?.1;
        let label_width = |text| measure(text).map(|(w, _)| (w + dip(24)).max(dip(78)));
        let toggle = label_width(Text::DialogShowDetails.get())?
            .max(label_width(Text::DialogHideDetails.get())?);
        let details = label_width(&spec.buttons[1].text)?;
        let apply = label_width(&spec.buttons[0].text)?;
        let cancel = label_width(Text::DialogCancel.get())?;
        let actions = apply + gap + cancel;
        let info = toggle + gap + details;
        let max_width = work.right - work.left - frame_w;
        let max_height = work.bottom - work.top - frame_h;
        let minimum_width = dip(554).max(info + actions + gap * 2 + minimum_pad * 2);
        let content_width = minimum_width.min(max_width) - minimum_pad * 2;
        let stacked = info + gap * 2 + actions > content_width;
        let button_height = (line + dip(12)).max(dip(30));
        let footer = if stacked {
            button_height * 2 + gap
        } else {
            button_height
        };
        let icon = dip(32);
        let heading_width = content_width - icon - gap;
        let question_height =
            dialog::measured_prompt_text(window, font, &spec.main_instruction, heading_width)
                .height;
        if question_height <= 0 {
            return Err(io::Error::other("cannot measure Apply question"));
        }
        let heading = question_height.max(icon);

        let body_height =
            dialog::measured_prompt_text(window, font, &spec.content, content_width - dip(36))
                .height
                + line
                + dip(12);
        let minimum_height = heading + gap + body_height + minimum_pad * 3 + footer;
        let (outer_extra, inner_extra) =
            extra_apply_spacing(dpi, max_width - minimum_width, max_height - minimum_height);
        let pad = minimum_pad + outer_extra;
        self.body_inset = dip(8) + inner_extra;
        let inner = content_width + 2 * inner_extra;
        let width = inner + 2 * pad;
        let body_top = pad + heading + gap;
        let height = (body_top + body_height + 2 * inner_extra + pad * 2 + footer).min(max_height);
        let bottom = height - pad - button_height;
        let upper = height - pad - footer;
        let visible = upper - pad - body_top;
        if inner < info.max(actions) || visible < line * 2 || heading_width <= 0 {
            return Err(io::Error::other(
                "insufficient work area for Apply confirmation",
            ));
        }
        let outer_w = width + frame_w;
        let outer_h = height + frame_h;
        let x = (bounds.left + (bounds.right - bounds.left - outer_w) / 2)
            .clamp(work.left, work.right - outer_w);
        let y = (bounds.top + (bounds.bottom - bounds.top - outer_h) / 2)
            .clamp(work.top, work.bottom - outer_h);
        let place = |target, x, y, w, h| {
            // SAFETY: these live dialog windows are positioned in their own
            // coordinate spaces without changing activation or stacking order.
            if unsafe {
                SetWindowPos(
                    target,
                    null_mut(),
                    x,
                    y,
                    w,
                    h,
                    SWP_NOACTIVATE | SWP_NOZORDER,
                )
            } == 0
            {
                Err(io::Error::last_os_error())
            } else {
                Ok(())
            }
        };
        place(window, x, y, outer_w, outer_h)?;
        place(self.icon, pad, pad + (heading - icon) / 2, icon, icon)?;
        place(
            self.question,
            pad + icon + gap,
            pad + (heading - question_height) / 2,
            heading_width,
            question_height,
        )?;
        place(self.body, pad, body_top, inner, visible)?;
        place(self.toggle, pad, upper, toggle, button_height)?;
        place(
            self.details,
            pad + toggle + gap,
            upper,
            details,
            button_height,
        )?;
        place(
            self.apply,
            width - pad - actions,
            bottom,
            apply,
            button_height,
        )?;
        place(
            self.cancel,
            width - pad - cancel,
            bottom,
            cancel,
            button_height,
        )?;
        Ok(())
    }

    fn format_body(&self) {
        let inset = self.body_inset;
        let Some((_, line)) = menu::measure_text(self.body, self.font.as_raw(), "Mg", true) else {
            return;
        };
        // SAFETY: EM_SETRECTNP copies the local client rectangle immediately.
        // Start with the scrollbar present to account for its wrapping width.
        // If all lines fit, reclaim its width and refresh the formatting rect.
        unsafe {
            for visible in [true, false] {
                ShowScrollBar(self.body, SB_VERT, i32::from(visible));
                let mut area = RECT::default();
                if GetClientRect(self.body, &mut area) == 0
                    || area.right <= inset * 2
                    || area.bottom <= inset * 2 + line
                {
                    break;
                }
                area.left += inset;
                area.top += inset;
                area.right -= inset;
                area.bottom -= inset;
                SendMessageW(self.body, EM_SETRECTNP, 0, (&raw const area) as LPARAM);
                let lines = SendMessageW(self.body, EM_GETLINECOUNT, 0, 0);
                if lines <= 0
                    || lines.saturating_mul(line as isize) > (area.bottom - area.top) as isize
                {
                    break;
                }
            }
        }
    }

    fn toggle(&mut self, spec: &PreparedTaskDialogSpec) -> io::Result<()> {
        let expanded = !self.expanded;
        let caption = if expanded {
            Text::DialogHideDetails
        } else {
            Text::DialogShowDetails
        };
        let value = body_text(spec, expanded)?;
        if !set_status(self.body, &value.to_string_lossy())
            || !set_status(self.toggle, caption.get())
        {
            return Err(io::Error::last_os_error());
        }
        self.expanded = expanded;
        self.format_body();
        let end = if expanded { value.len() } else { 0 };
        // SAFETY: this read-only child owns the normalized text. Selection
        // and scrolling use only offsets in that same UTF-16 buffer.
        unsafe {
            SendMessageW(self.body, EM_SETSEL, end, end as LPARAM);
            SendMessageW(self.body, EM_SCROLLCARET, 0, 0);
            InvalidateRect(self.body, std::ptr::null(), 1);
            InvalidateRect(self.toggle, std::ptr::null(), 1);
        }
        Ok(())
    }
}

impl Session<'_> {
    fn finish(&self, window: HWND, answer: i32) {
        if self.answer.get().is_none() {
            self.answer.set(Some(answer));
            // SAFETY: this is the current modal HWND. EndDialog schedules
            // teardown after this callback returns; it does not free Session.
            if unsafe { EndDialog(window, answer as isize) } == 0 {
                self.answer.set(None);
                self.error.set(Some(io::Error::last_os_error()));
            }
        }
    }

    fn handle(&self, window: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> io::Result<isize> {
        if msg == WM_CLOSE || (msg == WM_COMMAND && wp as u16 == IDCANCEL as u16) {
            self.finish(window, IDCANCEL);
            return Ok(1);
        }
        if self.answer.get().is_some() {
            return Ok(0);
        }
        let Ok(mut slot) = self.controls.try_borrow_mut() else {
            // Child initialization, layout, and theme changes can notify us
            // synchronously. Never dispatch a nested activation.
            return Ok(isize::from(msg == WM_COMMAND));
        };
        if msg == WM_INITDIALOG {
            let mut controls = Controls::new(window, self.spec)?;
            // SAFETY: the system established this modal owner at creation.
            let owner = unsafe { GetWindow(window, GW_OWNER) };
            controls.arrange(window, owner, self.spec)?;
            controls.theme(window, self.appearance);
            let cancel = controls.cancel;
            *slot = Some(controls);
            // SAFETY: the enabled Cancel child is live and belongs to this
            // dialog. Returning FALSE retains our explicit initial focus.
            unsafe {
                SendMessageW(window, DM_SETDEFID, IDCANCEL as WPARAM, 0);
                SetFocus(cancel);
                if GetFocus() != cancel {
                    return Err(io::Error::other("cannot focus Cancel"));
                }
            }
            return Ok(0);
        }
        let Some(c) = slot.as_mut() else { return Ok(0) };
        let resources = c.resources.as_ref();
        match msg {
            WM_COMMAND => {
                let id = i32::from(wp as u16);
                let sender = lp as HWND;
                if wp >> 16 == BN_CLICKED as usize && !sender.is_null() {
                    match id {
                        APPLY_CONFIRM_BUTTON_ID if sender == c.apply => {
                            // The read-only display is never an input to the rename plan.
                            // Reject a truncated or replaced preview before returning Apply.
                            let expected = body_text(self.spec, c.expanded)?;
                            if dialog::prompt_window_text_with_limit(c.body, expected.len())?
                                != expected
                            {
                                return Err(io::Error::other("Apply preview changed"));
                            }
                            self.finish(window, id);
                        }
                        TEXT_DETAILS_BUTTON_ID if sender == c.details => self.finish(window, id),
                        TOGGLE if sender == c.toggle => c.toggle(self.spec)?,
                        _ => {}
                    }
                }
            }
            WM_DPICHANGED | WM_SETTINGCHANGE | WM_FONTCHANGE | WM_THEMECHANGED
            | WM_SYSCOLORCHANGE => {
                if msg == WM_DPICHANGED && lp != 0 {
                    // SAFETY: Windows provides a suggested screen rectangle
                    // for this message. Move to the new monitor before sizing.
                    unsafe {
                        let r = &*(lp as *const RECT);
                        SetWindowPos(
                            window,
                            null_mut(),
                            r.left,
                            r.top,
                            r.right - r.left,
                            r.bottom - r.top,
                            SWP_NOACTIVATE | SWP_NOZORDER,
                        );
                    }
                }
                c.arrange(window, window, self.spec)?;
                c.theme(window, self.appearance);
            }
            WM_CTLCOLORDLG | WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT => {
                if let Some(resources) = resources {
                    return Ok(if msg != WM_CTLCOLORDLG && lp as HWND == c.body {
                        dialog::prompt_input_color(resources, wp as HDC)
                    } else {
                        dialog::prompt_static_color(resources, wp as HDC)
                    });
                }
                return Ok(0);
            }
            WM_NOTIFY if resources.is_some() => {
                let Some(result) = c
                    .buttons()
                    .into_iter()
                    .find_map(|button| draw_custom_button(resources, button, c.dpi, lp))
                else {
                    return Ok(0);
                };
                // SAFETY: a dialog procedure reports a handled notification's
                // result through this system-reserved slot immediately before TRUE.
                unsafe { SetWindowLongPtrW(window, DWLP_MSGRESULT as i32, result) };
            }
            _ => return Ok(0),
        }
        Ok(1)
    }
}

unsafe extern "system" fn procedure(window: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> isize {
    // SAFETY: this dialog class reserves user data for its creator. The only
    // installed address comes from the synchronous DialogBoxIndirectParamW call.
    let mut address = unsafe { GetWindowLongPtrW(window, GWLP_USERDATA) };
    if msg == WM_NCDESTROY {
        // SAFETY: detach before the system releases the dialog's storage.
        unsafe { SetWindowLongPtrW(window, GWLP_USERDATA, 0) };
        return 0;
    }
    if msg == WM_INITDIALOG {
        if address != 0 || lp == 0 {
            return 0;
        }
        address = lp;
        // SAFETY: WM_INITDIALOG supplies the caller's Session for this HWND.
        unsafe {
            SetWindowLongPtrW(window, GWLP_USERDATA, address);
            if GetWindowLongPtrW(window, GWLP_USERDATA) != address {
                EndDialog(window, IDCANCEL as isize);
                return 0;
            }
        }
    }
    if address == 0 {
        return 0;
    }
    // SAFETY: Session is stack-owned until modal destruction. Shared access
    // uses Cell and fallible RefCell borrows across reentrant messages.
    let session = unsafe { &*(address as *const Session<'_>) };
    match session.handle(window, msg, wp, lp) {
        Ok(value) => value,
        Err(error) => {
            session.error.set(Some(error));
            session.finish(window, IDCANCEL);
            0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apply_spacing_keeps_the_full_text_area_or_uses_the_original_margins() {
        for dpi in [96, 120, 144, 168, 192] {
            let outer = scale_dip(16, dpi) - scale_dip(14, dpi);
            let inner = scale_dip(12, dpi) - scale_dip(8, dpi);
            let width = 2 * outer + 2 * inner;
            let height = width + outer;
            assert_eq!(extra_apply_spacing(dpi, width, height), (outer, inner));
            assert_eq!(extra_apply_spacing(dpi, width - 1, height), (0, 0));
            assert_eq!(extra_apply_spacing(dpi, width, height - 1), (0, 0));
        }
    }

    #[test]
    fn apply_requires_the_live_button_and_an_intact_preview() -> io::Result<()> {
        // Deliberately no native body. Even an otherwise valid click must
        // fail before EndDialog if the displayed preview cannot be read.
        let apply = std::ptr::dangling_mut();
        let spec = PreparedTaskDialogSpec {
            title: String::new(),
            main_instruction: String::new(),
            content: "Before: a\nAfter: b".into(),
            expanded_information: Some("revision 1".into()),
            text_details: None,
            buttons: vec![],
            warning: true,
        };
        assert_eq!(
            body_text(&spec, true)?.to_string_lossy(),
            "Before: a\r\nAfter: b\r\n\r\nrevision 1"
        );
        let session = Session {
            spec: &spec,
            appearance: PromptAppearance {
                preference: crate::UiAppearance::default(),
                forced_colors: ForcedColorsState::Inactive,
                system_theme: None,
            },
            controls: RefCell::new(Some(Controls {
                icon: null_mut(),
                question: null_mut(),
                body: null_mut(),
                toggle: null_mut(),
                details: null_mut(),
                apply,
                cancel: null_mut(),
                font: OwnedFont::default(),
                resources: None,
                expanded: false,
                body_inset: 8,
                dpi: 96,
            })),
            answer: Cell::new(None),
            error: Cell::new(None),
        };
        let command = |wp, lp| session.handle(null_mut(), WM_COMMAND, wp, lp);
        let id = APPLY_CONFIRM_BUTTON_ID as WPARAM;
        let sender = apply as LPARAM;
        command(id, 0)?;
        command(id, sender + 1)?;
        command(id | 1 << 16, sender)?;
        command(IDOK as WPARAM, sender)?;
        {
            let _busy = session.controls.borrow_mut();
            command(id, sender)?;
        }
        assert!(command(id, sender).is_err());
        assert_eq!(session.answer.get(), None);
        session.answer.set(Some(IDCANCEL));
        command(id, sender)?;
        assert_eq!(session.answer.get(), Some(IDCANCEL));
        Ok(())
    }
}
