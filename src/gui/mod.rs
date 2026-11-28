mod app;
mod motion;
mod paint;
mod view;

use anyhow::{Result, ensure};
use app::{Action, Choice, Dashboard, Field, Tab};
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

const SAVE_EDIT: u32 = WM_APP + 4;
const CANCEL_EDIT: u32 = WM_APP + 5;
const FRAME_MS: u32 = 16;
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

struct Window {
    model: Dashboard,
    fonts: Fonts,
    scale: f32,
    edit: HWND,
    edit_brush: HBRUSH,
    pressed: Option<Action>,
    last_refresh: Instant,
    fade_started: Option<Instant>,
    timer_ms: u32,
}
impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            DeleteObject(self.edit_brush);
        }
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
        if let Some(f) = self.model.edit
            && save
            && let Err(e) = self.model.apply_text(f, &window_title(self.edit))
        {
            self.model.edit_error = Some(e.to_string());
            self.model.dirty = true;
            return false;
        }
        self.model.edit = None;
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
    fn position_edit(&self) {
        if !self.edit.is_null() {
            let r = view::EDIT_RECT;
            let s = self.scale;
            unsafe {
                MoveWindow(
                    self.edit,
                    (r.x * s) as i32,
                    (r.y * s) as i32,
                    (r.w * s) as i32,
                    (r.h * s) as i32,
                    1,
                );
            }
        }
    }
    fn begin_edit(&mut self, hwnd: HWND, f: Field) {
        if self.model.busy() {
            return;
        }
        self.end_edit(false);
        self.model.popup = None;
        self.model.edit = Some(f);
        let value = wide(&self.model.field_value(f));
        unsafe {
            self.edit = CreateWindowExW(
                WS_EX_CLIENTEDGE,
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
            self.position_edit();
            SendMessageW(
                self.edit,
                WM_SETFONT,
                GetStockObject(DEFAULT_GUI_FONT) as usize,
                1,
            );
            SendMessageW(self.edit, 0x00c5, 256, 0); // EM_SETLIMITTEXT
            SetFocus(self.edit);
            SendMessageW(self.edit, 0x00b1, 0, -1); // EM_SETSEL
        }
        self.model.dirty = true;
    }
    fn slider(&mut self, f: Field, x: f32) {
        let proportion = ((x - view::TRACK_X) / view::TRACK_W).clamp(0., 1.);
        let amount = (proportion * (view::SLIDER_MAX / 10000) as f32).round() as i64 * 10000;
        match f {
            Field::Gold => self.model.cfg.min_gold = amount,
            Field::Elixir => self.model.cfg.min_elixir = amount,
            _ => return,
        }
        self.model.dirty = true;
    }
    fn close(&mut self, hwnd: HWND) {
        self.end_edit(false);
        self.model.closing = true;
        self.model.stop();
        if !self.model.busy() {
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
        match a {
            Action::Close => self.close(hwnd),
            Action::Minimize => unsafe {
                ShowWindow(hwnd, SW_MINIMIZE);
            },
            Action::Tab(t) => self.model.switch_tab(t),
            Action::Select(c) => {
                if c == Choice::Window {
                    self.model.windows = game_windows();
                }
                self.model.open_picker(c);
            }
            Action::Option(i) => self.model.select(i),
            Action::Edit(f) => self.begin_edit(hwnd, f),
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
                if self.model.game.is_some()
                    && matches!(self.model.status.as_str(), "Ready" | "Calibrate Next")
                {
                    self.model.status = if self.model.cfg.needs_calibration() {
                        "Calibrate Next"
                    } else {
                        "Ready"
                    }
                    .into();
                    self.model.note.clear();
                }
                self.model.save();
            }
            Action::Slider(f) => self.begin_edit(hwnd, f),
            Action::Calibrate => self.model.calibrate(),
            Action::Test => self.model.test_ocr(),
            Action::Start => self.model.start(),
            Action::Stop => self.model.stop(),
            Action::Clear => {
                self.model.history.clear();
                self.model.scroll = 0;
            }
            Action::Dismiss => {
                self.model.popup = None;
                self.end_edit(false);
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
        if self.model.edit.is_some() {
            if key == VK_ESCAPE {
                self.activate(hwnd, Action::Dismiss);
            } else if key == VK_RETURN {
                self.activate(hwnd, Action::Save);
            }
            return;
        }
        if let Some(p) = &mut self.model.popup {
            match key {
                VK_UP => p.scroll(-1),
                VK_DOWN => p.scroll(1),
                VK_RETURN | VK_SPACE => {
                    let idx = p.highlighted;
                    self.activate(hwnd, Action::Option(idx));
                }
                VK_ESCAPE | VK_TAB => self.model.popup = None,
                _ => {}
            }
            self.model.dirty = true;
            return;
        }
        if unsafe { GetKeyState(VK_CONTROL as i32) } < 0 && (0x31..=0x34).contains(&key) {
            self.model.switch_tab(Tab::ALL[(key - 0x31) as usize]);
            return;
        }
        if key == VK_TAB {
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
            self.model.motion.press(a);
            self.model.motion.release();
            self.activate(hwnd, a);
        } else if matches!(key, VK_LEFT | VK_RIGHT | VK_HOME | VK_END)
            && let Some(Action::Slider(f)) = self.model.focused
        {
            let v = if f == Field::Gold {
                &mut self.model.cfg.min_gold
            } else {
                &mut self.model.cfg.min_elixir
            };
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
    fn mouse_down(&mut self, hwnd: HWND, l: LPARAM) {
        if self.model.closing {
            return;
        }
        self.model.focused = None;
        let (x, y) = self.pos(l);
        self.pressed = self.view().hit(x, y);
        if let Some(Action::Slider(f)) = self.pressed {
            self.model.dragged = Some(f);
            self.slider(f, x);
        }
        if let Some(a) = self.pressed {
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
        if let Some(f) = self.model.dragged.take() {
            self.slider(f, x);
            self.model.save();
        } else if let Some(action) = pressed
            && Some(action) == self.view().hit(x, y)
        {
            self.activate(hwnd, action);
        }
        unsafe {
            if GetCapture() == hwnd {
                ReleaseCapture();
            }
        }
        self.model.dirty = true;
    }
    fn fade_frame(&mut self, hwnd: HWND) {
        let Some(start) = self.fade_started else {
            return;
        };
        let elapsed = start.elapsed().as_secs_f32() * 1000.;
        let t = (elapsed / FADE_MS).min(1.);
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
                self.fade_frame(hwnd);
                if self.timer_ms == FRAME_MS {
                    self.model.dirty = true;
                }
                if self.model.closing && !self.model.busy() {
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
                self.position_edit();
                self.model.dirty = true;
            }
            WM_NCHITTEST => {
                let (x, y) = position(l);
                let mut pt = POINT { x, y };
                unsafe {
                    ScreenToClient(hwnd, &mut pt);
                }
                if (pt.y as f32) < 36. * self.scale && (pt.x as f32) < (view::W - 58.) * self.scale
                {
                    return Some(HTCAPTION as isize);
                }
                return Some(HTCLIENT as isize);
            }
            WM_LBUTTONDOWN => self.mouse_down(hwnd, l),
            WM_LBUTTONUP => self.mouse_up(hwnd, l),
            WM_CAPTURECHANGED => {
                self.pressed = None;
                self.model.motion.release();
                if self.model.dragged.take().is_some() {
                    self.model.save();
                }
            }
            WM_MOUSEMOVE => {
                let (x, y) = self.pos(l);
                if let Some(f) = self.model.dragged {
                    self.slider(f, x);
                }
                let hover = self.view().hit(x, y);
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
                        if self.model.hovered.is_some() {
                            IDC_HAND
                        } else {
                            IDC_ARROW
                        },
                    ));
                }
                return Some(1);
            }
            WM_MOUSEWHEEL => {
                let d = ((w >> 16) as u16 as i16).signum() as isize;
                if let Some(p) = &mut self.model.popup {
                    p.scroll(-d);
                } else if self.model.tab == Tab::Activity {
                    self.model.scroll = self
                        .model
                        .scroll
                        .saturating_add_signed(-d * 3)
                        .min(self.model.history.len().saturating_sub(1));
                }
                self.model.dirty = true;
            }
            WM_KEYDOWN if self.model.searching() && matches!(w as u16, VK_F6 | VK_F7) => {
                // Bit 30 marks an auto-repeat while the key is held down.
                if l & (1 << 30) == 0 {
                    if w as u16 == VK_F6 {
                        self.model.start();
                    } else {
                        self.model.stop();
                    }
                }
            }
            WM_KEYDOWN => self.key(hwnd, w as u16),
            SAVE_EDIT => self.activate(hwnd, Action::Save),
            CANCEL_EDIT => self.activate(hwnd, Action::Dismiss),
            WM_CTLCOLOREDIT => {
                unsafe {
                    SetTextColor(w as HDC, 0x00f4f4f4);
                    SetBkColor(w as HDC, 0x00242222);
                }
                return Some(self.edit_brush as isize);
            }
            _ => return None,
        }
        let interval = if self.fade_started.is_some() || self.model.motion.running(Instant::now()) {
            FRAME_MS
        } else {
            IDLE_MS
        };
        if interval != self.timer_ms {
            unsafe {
                SetTimer(hwnd, 1, interval, None);
            }
            self.timer_ms = interval;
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
    let model = Dashboard::new(cfg, path);
    let cell = Box::new(RefCell::new(Window {
        model,
        fonts,
        scale: 1.,
        edit: ptr::null_mut(),
        edit_brush: unsafe { CreateSolidBrush(0x00242222) },
        pressed: None,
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
            && matches!(msg.wParam as u16, VK_RETURN | VK_ESCAPE)
        {
            unsafe {
                SendMessageW(
                    hwnd,
                    if msg.wParam as u16 == VK_RETURN {
                        SAVE_EDIT
                    } else {
                        CANCEL_EDIT
                    },
                    0,
                    0,
                );
            }
            continue;
        }
        unsafe {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    Ok(())
}
