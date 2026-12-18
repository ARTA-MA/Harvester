mod app;
#[cfg(test)]
mod captures;
#[cfg(test)]
mod interaction_tests;
mod motion;
mod paint;
mod replay;
mod view;

use anyhow::{Result, ensure};
use app::{Action, Choice, Dashboard, Field, SessionAction, Tab};
use harvester::{
    config::Config,
    platform::{DASHBOARD_CLASS, game_windows, window_title},
};
use paint::Fonts;
use std::{cell::RefCell, mem, path::PathBuf, ptr, time::Instant};
use windows_sys::Win32::{
    Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Graphics::Gdi::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{HiDpi::GetDpiForWindow, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

const REFRESH_EDIT: u32 = WM_APP + 6;
const EM_GETSEL: u32 = 0xb0;
const EM_SETSEL: u32 = 0xb1;
// Stay below a 15.625 ms Windows timer tick so animation doesn't wait two ticks.
const FRAME_MS: u32 = 15;
const IDLE_MS: u32 = 80;
const FADE_MS: f32 = 260.;
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}
fn position(l: LPARAM) -> (i32, i32) {
    (
        l as u16 as i16 as i32,
        (l as u32 >> 16) as u16 as i16 as i32,
    )
}

fn release_capture(hwnd: HWND) {
    unsafe {
        if GetCapture() == hwnd {
            ReleaseCapture();
        }
    }
}

struct Window {
    model: Dashboard,
    fonts: Fonts,
    scale: f32,
    edit: HWND,
    selection_anchor: Option<usize>,
    blink_start: Instant,
    grab: Option<SliderGrab>,
    pressed: Option<(Action, SessionAction)>,
    wheel_delta: i32,
    last_refresh: Instant,
    fade_started: Option<Instant>,
    timer_ms: u32,
}
struct SliderGrab {
    original: i64,
    offset: f32,
    start: f32,
    moved: bool,
}

impl SliderGrab {
    fn new(x: f32, value: i64) -> Self {
        let thumb =
            view::TRACK_X + view::TRACK_W * (value as f32 / view::SLIDER_MAX as f32).clamp(0., 1.);
        let offset = x - thumb;
        let on_thumb = offset.abs() <= 10. && value <= view::SLIDER_MAX;
        Self {
            original: value,
            offset: if on_thumb { offset } else { 0. },
            start: x,
            moved: !on_thumb,
        }
    }
    fn amount(&mut self, x: f32) -> Option<i64> {
        self.moved |= (x - self.start).abs() >= 1.;
        if !self.moved {
            return None;
        }
        let proportion = ((x - self.offset - view::TRACK_X) / view::TRACK_W).clamp(0., 1.);
        Some((proportion * (view::SLIDER_MAX / 10_000) as f32).round() as i64 * 10_000)
    }
}
impl Window {
    fn view(&self) -> view::View {
        view::render(&self.model)
    }
    fn pos(&self, l: LPARAM) -> (f32, f32) {
        let (x, y) = position(l);
        (x as f32 / self.scale, y as f32 / self.scale)
    }
    fn paint(&self, hwnd: HWND, dc: HDC) {
        if dc.is_null() {
            return;
        }
        let mut r = RECT::default();
        unsafe {
            GetClientRect(hwnd, &mut r);
            let off = CreateCompatibleDC(dc);
            let bitmap = CreateCompatibleBitmap(dc, r.right.max(1), r.bottom.max(1));
            if off.is_null() || bitmap.is_null() {
                if !off.is_null() {
                    DeleteDC(off);
                }
                if !bitmap.is_null() {
                    DeleteObject(bitmap);
                }
                paint::draw(dc, self.scale, &self.fonts, &self.view().shapes);
                return;
            }
            let old = SelectObject(off, bitmap);
            paint::draw(off, self.scale, &self.fonts, &self.view().shapes);
            BitBlt(dc, 0, 0, r.right, r.bottom, off, 0, 0, SRCCOPY);
            SelectObject(off, old);
            DeleteObject(bitmap);
            DeleteDC(off);
        }
    }
    fn end_edit(&mut self, save: bool) -> bool {
        let Some(f) = self.model.edit else {
            return true;
        };
        if save && let Err(e) = self.model.apply_text(f, &window_title(self.edit)) {
            self.model.edit_error = Some(e.to_string());
            self.model.focused = None;
            if !self.edit.is_null() {
                unsafe { SetFocus(self.edit) };
            }
            self.model.dirty = true;
            return false;
        }
        self.model.motion.set_editor(false);
        self.model.exiting_edit = (!self.model.motion.reduced).then_some(f);
        self.model.focused = None;
        self.model.hover(None);
        self.model.edit = None;
        self.model.edit_caret = false;
        self.selection_anchor = None;
        self.model.edit_error = None;
        if !self.edit.is_null() {
            let edit = mem::replace(&mut self.edit, ptr::null_mut());
            unsafe {
                DestroyWindow(edit);
            }
        }
        self.model.dirty = true;
        true
    }
    fn refresh_edit(&mut self) {
        if self.edit.is_null() {
            return;
        }
        let text = window_title(self.edit);
        let sel = unsafe { SendMessageW(self.edit, EM_GETSEL, 0, 0) } as usize;
        let selection = (sel & 0xffff, (sel >> 16) & 0xffff);
        if text != self.model.edit_text || self.model.edit_selection != selection {
            self.blink_start = Instant::now();
            self.model.edit_selection = selection;
            self.model.edit_changed(text);
        }
        let interval = unsafe { GetCaretBlinkTime() };
        let caret = selection.0 == selection.1
            && unsafe { GetFocus() } == self.edit
            && (interval == 0
                || (self.blink_start.elapsed().as_millis() / u128::from(interval))
                    .is_multiple_of(2));
        if caret != self.model.edit_caret {
            self.model.edit_caret = caret;
            self.model.dirty = true;
        }
    }
    fn select_text(&mut self, anchor: usize, end: usize) {
        unsafe {
            SendMessageW(self.edit, EM_SETSEL, anchor, end as isize);
        }
        self.refresh_edit();
    }
    fn begin_edit(&mut self, hwnd: HWND, f: Field) {
        if self.model.busy() {
            return;
        }
        self.end_edit(false);
        self.model.popup = None;
        self.model.saved = None;
        self.model.exiting_edit = None;
        self.model.focused = None;
        self.model.hover(None);
        self.model.edit = Some(f);
        self.model.edit_changed(self.model.field_value(f));
        let value = wide(&self.model.edit_text);
        // Keep Windows editing, selection, clipboard and undo. The zero-sized child
        // takes keyboard focus, and the same scene draws the text and caret at every DPI.
        unsafe {
            self.edit = CreateWindowExW(
                0,
                wide("EDIT").as_ptr(),
                value.as_ptr(),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | ES_AUTOHSCROLL as u32,
                0,
                0,
                0,
                0,
                hwnd,
                ptr::null_mut(),
                GetModuleHandleW(ptr::null()),
                ptr::null(),
            );
            if self.edit.is_null() {
                self.model.edit = None;
                self.model
                    .feedback("Edit failed", "Windows could not open the text field.");
                return;
            }
            self.model.motion.set_editor(true);
            SendMessageW(self.edit, 0x00c5, 256, 0); // EM_SETLIMITTEXT
            SetFocus(self.edit);
            SendMessageW(self.edit, EM_SETSEL, 0, -1);
        }
        self.refresh_edit();
        self.model.dirty = true;
    }
    fn threshold(&mut self, f: Field) -> &mut i64 {
        match f {
            Field::Gold => &mut self.model.cfg.min_gold,
            Field::Elixir => &mut self.model.cfg.min_elixir,
            _ => unreachable!("Only resource thresholds have sliders"),
        }
    }
    fn slider(&mut self, f: Field, x: f32) {
        let Some(amount) = self.grab.as_mut().and_then(|grab| grab.amount(x)) else {
            return;
        };
        self.model.saved = None;
        *self.threshold(f) = amount;
        self.model.dirty = true;
    }
    fn pointer_active(&self) -> bool {
        self.pressed.is_some()
            || self.selection_anchor.is_some()
            || self.model.dragged.is_some()
            || self.grab.is_some()
    }
    fn cancel_pointer(&mut self, hwnd: HWND) {
        // A drag previews a value. Only a matching button-up commits it.
        if let (Some(field), Some(grab)) = (self.model.dragged.take(), self.grab.take()) {
            *self.threshold(field) = grab.original;
        }
        self.selection_anchor = None;
        self.pressed = None;
        self.model.motion.release();
        self.model.hover(None);
        self.model.dirty = true;
        release_capture(hwnd);
    }
    fn close(&mut self, hwnd: HWND) {
        self.cancel_pointer(hwnd);
        self.end_edit(false);
        self.model.closing = true;
        self.model.stop();
        if !self.model.busy() && !self.model.recorder.exporting() {
            unsafe {
                DestroyWindow(hwnd);
            }
        } else {
            self.model.status = "Closing".into();
            self.model.dirty = true;
        }
    }
    fn activate(&mut self, hwnd: HWND, a: Action) {
        if self.model.closing {
            return;
        }
        self.wheel_delta = 0;
        match a {
            Action::Close => self.close(hwnd),
            Action::Minimize => unsafe {
                ShowWindow(hwnd, SW_MINIMIZE);
            },
            Action::Tab(t) => self.model.switch_tab(t),
            Action::Select(c) => {
                self.model.hover(None);
                if c == Choice::Window {
                    self.model.windows = game_windows();
                }
                self.model.open_picker(c);
            }
            Action::Option(i) => {
                self.model.hover(None);
                self.model.select(i);
            }
            Action::Limits => self.model.limits_open = !self.model.limits_open,
            Action::Edit(f) => self.begin_edit(hwnd, f),
            Action::Replay => {
                self.model.cfg.instant_replay = !self.model.cfg.instant_replay;
                self.model.save();
            }
            Action::OpenReplays => self.model.open_replays(),
            Action::Progress | Action::AutoAttack | Action::AutoWalls if self.model.busy() => {}
            Action::Progress => {
                self.model.cfg.stop_on_progress_base = !self.model.cfg.stop_on_progress_base;
                self.model.save();
            }
            Action::AutoAttack | Action::AutoWalls => {
                let option = if a == Action::AutoAttack {
                    &mut self.model.cfg.auto_attack
                } else {
                    &mut self.model.cfg.auto_wall_upgrades
                };
                *option = !*option;
                self.model.save();
            }
            Action::Slider(f) => self.begin_edit(hwnd, f),
            Action::Test => self.model.test_ocr(),
            Action::Start => self.model.start(),
            Action::Stop => self.model.stop(),
            Action::Clear => {
                self.model.recorder.listener.clear();
                self.model.history.clear();
                self.model.scroll = 0;
            }
            Action::Dismiss => {
                self.model.hover(None);
                self.model.popup = None;
                self.end_edit(false);
                unsafe {
                    SetFocus(hwnd);
                }
            }
            Action::Save => {
                if self.end_edit(true) {
                    unsafe {
                        SetFocus(hwnd);
                    }
                }
            }
        }
        self.model.dirty = true;
    }
    fn key(&mut self, hwnd: HWND, key: u16) {
        if self.model.closing {
            return;
        }
        let tab_shortcut =
            (0x31..=0x34).contains(&key) && unsafe { GetKeyState(VK_CONTROL as i32) } < 0;
        if self.pointer_active() {
            if matches!(key, VK_ESCAPE | VK_TAB) || tab_shortcut {
                self.cancel_pointer(hwnd);
            } else if self.grab.is_some() {
                // Keyboard actions must not edit or save a pointer preview.
                return;
            }
        }
        if self.model.edit.is_some() {
            if key == VK_ESCAPE {
                self.activate(hwnd, Action::Dismiss);
            } else if key == VK_TAB {
                let controls = self
                    .view()
                    .hits
                    .into_iter()
                    .map(|(_, action)| action)
                    .filter(|action| matches!(action, Action::Dismiss | Action::Save))
                    .collect::<Vec<_>>();
                if !controls.is_empty() {
                    let backward = unsafe { GetKeyState(VK_SHIFT as i32) } < 0;
                    let current = self
                        .model
                        .focused
                        .and_then(|focus| controls.iter().position(|action| *action == focus));
                    let next = match (current, backward) {
                        (None, false) => Some(controls[0]),
                        (None, true) => controls.last().copied(),
                        (Some(i), false) if i + 1 < controls.len() => Some(controls[i + 1]),
                        (Some(i), true) if i > 0 => Some(controls[i - 1]),
                        _ => None,
                    };
                    self.model.focused = next;
                    unsafe {
                        SetFocus(if next.is_some() { hwnd } else { self.edit });
                    }
                }
            } else if matches!(key, VK_RETURN | VK_SPACE) {
                let action = match self.model.focused {
                    Some(action @ (Action::Dismiss | Action::Save)) => action,
                    _ if key == VK_RETURN => Action::Save,
                    _ => return,
                };
                self.activate(hwnd, action);
            }
            self.model.dirty = true;
            return;
        }
        if tab_shortcut {
            self.activate(hwnd, Action::Tab(Tab::ALL[(key - 0x31) as usize]));
            return;
        }
        if let Some(p) = &mut self.model.popup {
            self.wheel_delta = 0;
            match key {
                VK_UP => p.scroll(-1),
                VK_DOWN => p.scroll(1),
                VK_RETURN | VK_SPACE => {
                    let idx = p.highlighted;
                    self.activate(hwnd, Action::Option(idx));
                }
                VK_ESCAPE | VK_TAB => {
                    self.model.popup = None;
                    self.model.hover(None);
                }
                _ => {}
            }
            self.model.dirty = true;
            return;
        }
        if self.model.tab == Tab::Activity && matches!(key, VK_UP | VK_DOWN | VK_HOME | VK_END) {
            self.wheel_delta = 0;
            let limit = self.model.activity_scroll_limit();
            self.model.scroll = match key {
                VK_HOME => 0,
                VK_END => limit,
                VK_UP => self.model.scroll.saturating_sub(1),
                _ => self.model.scroll + 1,
            }
            .min(limit);
            self.model.dirty = true;
            return;
        }
        if key == VK_RETURN
            && self.model.focused.is_none()
            && self.model.tab == Tab::Settings
            && self.model.game.is_none()
            && !self.model.limits_open
        {
            self.activate(hwnd, Action::Select(Choice::Window));
        } else if key == VK_TAB {
            let mut actions = Vec::new();
            for (_, a) in self.view().hits {
                if !actions.contains(&a) {
                    actions.push(a);
                }
            }
            if !actions.is_empty() {
                let backward = unsafe { GetKeyState(VK_SHIFT as i32) } < 0;
                let i = self
                    .model
                    .focused
                    .and_then(|f| actions.iter().position(|a| *a == f));
                let next = if backward {
                    i.map_or(actions.len() - 1, |i| {
                        (i + actions.len() - 1) % actions.len()
                    })
                } else {
                    i.map_or(0, |i| (i + 1) % actions.len())
                };
                self.model.focused = Some(actions[next]);
            }
        } else if (key == VK_RETURN || key == VK_SPACE)
            && let Some(a) = self.model.focused
        {
            // A focused session action can be changing its label. Use the
            // same live hit map as the pointer until the new action appears.
            if a == Action::Start && !self.view().hits.iter().any(|(_, hit)| *hit == a) {
                return;
            }
            self.model.motion.press(a);
            self.model.motion.release();
            self.activate(hwnd, a);
        } else if matches!(key, VK_LEFT | VK_RIGHT | VK_HOME | VK_END)
            && let Some(Action::Slider(f)) = self.model.focused
        {
            self.model.saved = None;
            let v = self.threshold(f);
            *v = match key {
                VK_HOME => 0,
                VK_END => view::SLIDER_MAX,
                VK_LEFT => v.saturating_sub(10_000).clamp(0, view::SLIDER_MAX),
                _ => v.saturating_add(10_000).clamp(0, view::SLIDER_MAX),
            };
            self.model.save();
        }
        self.model.dirty = true;
    }
    fn wheel(&mut self, delta: i16) {
        let (current, limit, rows) = if let Some(p) = &self.model.popup {
            (p.highlighted, p.options.len().saturating_sub(1), 1)
        } else if self.model.tab == Tab::Activity && self.model.edit.is_none() {
            (self.model.scroll, self.model.activity_scroll_limit(), 3)
        } else {
            return;
        };
        // Precision touchpads can send a fraction of a notch. Retain only the
        // fractional part of a row and discard overscroll at either boundary.
        self.wheel_delta -= i32::from(delta) * rows;
        let steps = self.wheel_delta / WHEEL_DELTA as i32;
        self.wheel_delta %= WHEEL_DELTA as i32;
        let next = current.saturating_add_signed(steps as isize).min(limit);
        if (next == 0 && self.wheel_delta < 0) || (next == limit && self.wheel_delta > 0) {
            self.wheel_delta = 0;
        }
        if current != next {
            if let Some(p) = &mut self.model.popup {
                p.scroll(steps as isize);
            } else {
                self.model.scroll = next;
            }
            self.model.dirty = true;
        }
    }
    fn mouse_down(&mut self, hwnd: HWND, l: LPARAM) {
        if self.model.closing {
            return;
        }
        if self.pointer_active() {
            self.cancel_pointer(hwnd);
        }
        let (x, y) = self.pos(l);
        // A second click on the fading panel must not activate a setting below it.
        if view::exiting_editor_contains(&self.model, x, y) {
            return;
        }
        if self.model.edit.is_some() && view::edit_rect(&self.model).contains(x, y) {
            self.model.focused = None;
            let index = view::edit_index_at(&self.model, x);
            unsafe {
                SetFocus(self.edit);
                SetCapture(hwnd);
            }
            self.selection_anchor = Some(index);
            self.select_text(index, index);
            return;
        }
        let hit = self.view().hit(x, y);
        if self.model.edit.is_some()
            && !matches!(
                hit,
                Some(Action::Save | Action::Dismiss | Action::Minimize | Action::Close)
            )
        {
            // The editor is modal. Ignore controls behind it so a stray click
            // cannot change tabs, start a search, or alter settings.
            self.pressed = None;
            self.model.dirty = true;
            return;
        }
        self.model.focused = None;
        self.model.hover(hit);
        // Pause and Resume share one hit target. A match can arrive between
        // down and up, so a click must retain its original session action.
        self.pressed = hit.map(|action| (action, self.model.session_action()));
        if let Some(Action::Slider(f)) = hit {
            self.model.focused = Some(Action::Slider(f));
            self.model.dragged = Some(f);
            let value = *self.threshold(f);
            self.grab = Some(SliderGrab::new(x, value));
            self.slider(f, x);
        }
        if let Some(a) = hit {
            self.model.motion.press(a);
            unsafe {
                SetCapture(hwnd);
            }
        }
        self.model.dirty = true;
    }
    fn mouse_up(&mut self, hwnd: HWND, l: LPARAM) {
        let (x, y) = self.pos(l);
        let pressed = self.pressed.take();
        self.model.motion.release();
        if let Some(anchor) = self.selection_anchor.take() {
            self.select_text(anchor, view::edit_index_at(&self.model, x));
        } else if let Some(f) = self.model.dragged {
            if pressed.map(|p| p.0) != Some(Action::Slider(f)) {
                self.cancel_pointer(hwnd);
                return;
            }
            self.model.dragged = None;
            self.slider(f, x);
            if self.grab.take().is_some_and(|g| g.moved) {
                self.model.save();
            }
        } else if let Some((action, session_action)) = pressed
            && Some(action) == self.view().hit(x, y)
        {
            if action == Action::Start {
                self.model.apply_session_action(session_action);
            } else {
                self.activate(hwnd, action);
            }
        }
        release_capture(hwnd);
        self.model.dirty = true;
    }
    fn fade_frame(&mut self, hwnd: HWND) {
        let Some(start) = self.fade_started else {
            return;
        };
        let elapsed = start.elapsed().as_secs_f32() * 1000.;
        let t = if self.model.motion.reduced {
            1.
        } else {
            (elapsed / FADE_MS).min(1.)
        };
        let alpha = (255. * t * t * (3. - 2. * t)).round() as u8;
        unsafe {
            if SetLayeredWindowAttributes(hwnd, 0, alpha, LWA_ALPHA) == 0 || t >= 1. {
                let style = GetWindowLongW(hwnd, GWL_EXSTYLE);
                SetWindowLongW(hwnd, GWL_EXSTYLE, style & !(WS_EX_LAYERED as i32));
                self.fade_started = None;
                self.model.dirty = true;
            }
        }
    }
    fn handle(&mut self, hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        match msg {
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = unsafe { BeginPaint(hwnd, &mut ps) };
                self.paint(hwnd, dc);
                unsafe {
                    EndPaint(hwnd, &ps);
                }
            }
            WM_PRINT | WM_PRINTCLIENT => self.paint(hwnd, w as HDC),
            WM_ERASEBKGND => return Some(1),
            WM_CLOSE => self.close(hwnd),
            WM_TIMER => {
                self.model.update();
                self.refresh_edit();
                self.fade_frame(hwnd);
                if self.timer_ms == FRAME_MS {
                    self.model.dirty = true;
                }
                if self.model.closing && !self.model.busy() && !self.model.recorder.exporting() {
                    unsafe {
                        DestroyWindow(hwnd);
                    }
                    return Some(0);
                }
                if self.model.searching() && self.last_refresh.elapsed().as_secs() >= 1 {
                    self.model.dirty = true;
                    self.last_refresh = Instant::now();
                }
            }
            WM_DPICHANGED => {
                let suggested = unsafe { &*(l as *const RECT) };
                self.scale = fit_scale((w as u16) as f32 / 96., *suggested);
                unsafe {
                    SetWindowPos(
                        hwnd,
                        ptr::null_mut(),
                        suggested.left,
                        suggested.top,
                        (view::W * self.scale).round() as i32,
                        (view::H * self.scale).round() as i32,
                        SWP_NOACTIVATE | SWP_NOZORDER,
                    );
                }
                round_window(hwnd, self.scale);
                self.model.dirty = true;
            }
            WM_SETTINGCHANGE => {
                self.model.motion.refresh_preferences();
                self.model.dirty = true;
            }
            WM_NCHITTEST => {
                let (x, y) = position(l);
                let mut pt = POINT { x, y };
                unsafe {
                    ScreenToClient(hwnd, &mut pt);
                }
                if (pt.y as f32) < 44. * self.scale && (pt.x as f32) < 345. * self.scale {
                    return Some(HTCAPTION as isize);
                }
                return Some(HTCLIENT as isize);
            }
            WM_LBUTTONDOWN => self.mouse_down(hwnd, l),
            WM_LBUTTONUP => self.mouse_up(hwnd, l),
            WM_CANCELMODE | WM_CAPTURECHANGED => self.cancel_pointer(hwnd),
            WM_KILLFOCUS if self.pointer_active() => self.cancel_pointer(hwnd),
            WM_MOUSEMOVE => {
                let (x, y) = self.pos(l);
                if let Some(anchor) = self.selection_anchor {
                    self.select_text(anchor, view::edit_index_at(&self.model, x));
                }
                if let Some(f) = self.model.dragged {
                    self.slider(f, x);
                }
                let hover = self.view().hit(x, y);
                if let Some((a, _)) = self.pressed
                    && self.model.dragged.is_none()
                    && hover != self.model.hovered
                {
                    if hover == Some(a) {
                        self.model.motion.press(a);
                    } else {
                        self.model.motion.release();
                    }
                }
                self.model.hover(hover);
                let mut track = TRACKMOUSEEVENT {
                    cbSize: mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                unsafe {
                    TrackMouseEvent(&mut track);
                }
            }
            0x02a3 => {
                self.model.hover(None);
            } // WM_MOUSELEAVE
            WM_SETCURSOR => {
                if (l as u16) as u32 != HTCLIENT {
                    return None;
                }
                unsafe {
                    SetCursor(LoadCursorW(
                        ptr::null_mut(),
                        if self.model.edit.is_some() && self.model.hovered.is_none() {
                            IDC_IBEAM
                        } else if self.model.hovered.is_some() {
                            IDC_HAND
                        } else {
                            IDC_ARROW
                        },
                    ));
                }
                return Some(1);
            }
            WM_MOUSEWHEEL => self.wheel((w >> 16) as i16),
            // A held activation key must not confirm a picker and then start a
            // session, or repeatedly toggle a setting after its first action.
            WM_KEYDOWN if matches!(w as u16, VK_RETURN | VK_SPACE) && l & (1 << 30) != 0 => {}
            WM_KEYDOWN if self.model.searching() && matches!(w as u16, VK_F6 | VK_F7) => {
                // Bit 30 marks an auto-repeat while the key is held down.
                if l & (1 << 30) == 0 {
                    if self.pointer_active() {
                        self.cancel_pointer(hwnd);
                    }
                    if w as u16 == VK_F6 {
                        self.model.start();
                    } else {
                        self.model.stop();
                    }
                }
            }
            WM_KEYDOWN => self.key(hwnd, w as u16),
            REFRESH_EDIT => self.refresh_edit(),
            WM_COMMAND if l as HWND == self.edit && (w >> 16) as u32 == EN_CHANGE => {
                self.refresh_edit()
            }
            _ => return None,
        }
        let interval = if self.fade_started.is_some() || self.model.motion.running(Instant::now()) {
            FRAME_MS
        } else {
            IDLE_MS
        };
        if interval != self.timer_ms {
            // A paint can start during the transition and complete after the
            // deadline. Always present the settled state before going idle.
            if interval == IDLE_MS {
                self.model.dirty = true;
            }
            if unsafe { SetTimer(hwnd, 1, interval, None) } != 0 {
                self.timer_ms = interval;
            }
        }
        if self.model.dirty {
            unsafe {
                InvalidateRect(hwnd, ptr::null(), 0);
            }
            self.model.dirty = false;
        }
        Some(0)
    }
}
unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // The RefCell is owned by run() through the complete message loop. Synchronous
    // Win32 callbacks during SetFocus/DestroyWindow must never alias a mutable borrow.
    if msg == WM_NCCREATE {
        let cs = unsafe { &*(l as *const CREATESTRUCTW) };
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
        }
    }
    if msg == WM_DESTROY {
        unsafe {
            PostQuitMessage(0);
        }
        return 0;
    }
    if msg == WM_NCDESTROY {
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        }
        return unsafe { DefWindowProcW(hwnd, msg, w, l) };
    }
    let pointer = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *const RefCell<Window>;
    if let Some(cell) = unsafe { pointer.as_ref() }
        && let Ok(mut window) = cell.try_borrow_mut()
        && let Some(value) = window.handle(hwnd, msg, w, l)
    {
        return value;
    }
    unsafe { DefWindowProcW(hwnd, msg, w, l) }
}
fn work_area(rect: RECT) -> RECT {
    let mut info = MONITORINFO {
        cbSize: mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let monitor = unsafe { MonitorFromRect(&rect, MONITOR_DEFAULTTONEAREST) };
    if unsafe { GetMonitorInfoW(monitor, &mut info) } != 0 {
        info.rcWork
    } else {
        RECT {
            left: 0,
            top: 0,
            right: 1280,
            bottom: 720,
        }
    }
}
fn fit_scale(dpi_scale: f32, rect: RECT) -> f32 {
    let a = work_area(rect);
    dpi_scale
        .min((a.right - a.left) as f32 / view::W)
        .min((a.bottom - a.top) as f32 / view::H)
        .max(0.25)
}
fn round_window(hwnd: HWND, scale: f32) {
    let diameter = (26. * scale).round() as i32;
    // A successful SetWindowRgn hands ownership to Windows.
    unsafe {
        let region = CreateRoundRectRgn(
            0,
            0,
            (view::W * scale).round() as i32 + 1,
            (view::H * scale).round() as i32 + 1,
            diameter,
            diameter,
        );
        if !region.is_null() && SetWindowRgn(hwnd, region, 1) == 0 {
            DeleteObject(region);
        }
    }
}
pub fn error_dialog(message: &str) {
    unsafe {
        MessageBoxW(
            ptr::null_mut(),
            wide(message).as_ptr(),
            wide("Harvester").as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}
pub fn run(cfg: Config, path: PathBuf) -> Result<()> {
    let fonts = Fonts::new()?;
    let model = Dashboard::new(cfg, path, fonts.clone());
    let cell = Box::new(RefCell::new(Window {
        model,
        fonts,
        scale: 1.,
        edit: ptr::null_mut(),
        selection_anchor: None,
        blink_start: Instant::now(),
        grab: None,
        pressed: None,
        wheel_delta: 0,
        last_refresh: Instant::now(),
        fade_started: None,
        timer_ms: IDLE_MS,
    }));
    let instance = unsafe { GetModuleHandleW(ptr::null()) } as HINSTANCE;
    let class = wide(DASHBOARD_CLASS);
    let wc = WNDCLASSW {
        lpfnWndProc: Some(procedure),
        hInstance: instance,
        lpszClassName: class.as_ptr(),
        hCursor: unsafe { LoadCursorW(ptr::null_mut(), IDC_ARROW) },
        hIcon: unsafe { LoadIconW(instance, 101usize as *const u16) },
        ..Default::default()
    };
    ensure!(
        unsafe { RegisterClassW(&wc) } != 0,
        "Could not register the dashboard window"
    );
    let mut cursor = POINT::default();
    unsafe {
        GetCursorPos(&mut cursor);
    }
    let area = work_area(RECT {
        left: cursor.x,
        top: cursor.y,
        right: cursor.x + 1,
        bottom: cursor.y + 1,
    });
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_APPWINDOW | WS_EX_LAYERED,
            class.as_ptr(),
            wide("Harvester").as_ptr(),
            WS_POPUP | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN,
            area.left,
            area.top,
            view::W as i32,
            view::H as i32,
            ptr::null_mut(),
            ptr::null_mut(),
            instance,
            (&*cell as *const RefCell<Window>).cast(),
        )
    };
    ensure!(!hwnd.is_null(), "Could not open the dashboard");
    let scale = fit_scale(unsafe { GetDpiForWindow(hwnd) }.max(96) as f32 / 96., area);
    {
        let mut window = cell.borrow_mut();
        window.scale = scale;
        window.model.restore_game(&game_windows());
    }
    let (w, h) = (
        (view::W * scale).round() as i32,
        (view::H * scale).round() as i32,
    );
    unsafe {
        SetWindowPos(
            hwnd,
            ptr::null_mut(),
            area.left + (area.right - area.left - w) / 2,
            area.top + (area.bottom - area.top - h) / 2,
            w,
            h,
            SWP_NOZORDER,
        );
        round_window(hwnd, scale);
        {
            let mut window = cell.borrow_mut();
            window.fade_started = Some(Instant::now());
            window.fade_frame(hwnd);
            window.timer_ms = if window.fade_started.is_some() {
                FRAME_MS
            } else {
                IDLE_MS
            };
            ensure!(
                SetTimer(hwnd, 1, window.timer_ms, None) != 0,
                "Could not start the dashboard timer"
            );
        }
        ShowWindow(hwnd, SW_SHOWNORMAL);
        UpdateWindow(hwnd);
    }
    let mut msg = MSG::default();
    loop {
        let result = unsafe { GetMessageW(&mut msg, ptr::null_mut(), 0, 0) };
        if result <= 0 {
            ensure!(result == 0, "Windows message loop failed");
            break;
        }
        let editing = cell.borrow().edit;
        if !editing.is_null()
            && msg.hwnd == editing
            && msg.message == WM_KEYDOWN
            && msg.wParam as u16 == VK_A
            && unsafe { GetKeyState(VK_CONTROL as i32) } < 0
        {
            unsafe {
                SendMessageW(editing, EM_SETSEL, 0, -1);
                SendMessageW(hwnd, REFRESH_EDIT, 0, 0);
            }
            continue;
        }
        if !editing.is_null()
            && msg.hwnd == editing
            && msg.message == WM_KEYDOWN
            && matches!(msg.wParam as u16, VK_RETURN | VK_ESCAPE | VK_TAB)
        {
            unsafe {
                SendMessageW(hwnd, WM_KEYDOWN, msg.wParam, msg.lParam);
            }
            continue;
        }
        unsafe {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
            if !editing.is_null()
                && msg.hwnd == editing
                && matches!(msg.message, WM_KEYDOWN | WM_CHAR)
            {
                SendMessageW(hwnd, REFRESH_EDIT, 0, 0);
            }
        }
    }
    Ok(())
}
