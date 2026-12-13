#![expect(
    clippy::not_unsafe_ptr_arg_deref,
    reason = "Win32 HWND values are opaque OS handles, never Rust pointees"
)]

use crate::imaging::Frame;
use anyhow::{Context, Result, bail, ensure};
use std::{ffi::c_void, mem, ptr, thread};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, RECT},
    Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
        DeleteDC, DeleteObject, GdiFlush, GetWindowDC, HBITMAP, HDC, HGDIOBJ, ReleaseDC,
        SelectObject,
    },
    Storage::Xps::PrintWindow,
    System::{Console::GetConsoleWindow, Threading::GetCurrentThreadId},
    UI::{
        Input::KeyboardAndMouse::{MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey, VK_F6, VK_F7},
        WindowsAndMessaging::{
            DispatchMessageW, EnumChildWindows, EnumWindows, GetClassNameW, GetMessageW,
            GetShellWindow, GetWindowRect, GetWindowTextLengthW, GetWindowTextW,
            GetWindowThreadProcessId, IsWindow, IsWindowVisible, MSG, PostThreadMessageW,
            TranslateMessage, WM_HOTKEY, WM_QUIT,
        },
    },
};

mod cancel;
mod input;
pub use cancel::ConsoleCancel;
pub use input::dispatch_held_tap as dispatch_next;
pub use input::{
    WindowGesture, dispatch_gesture, dispatch_held_tap, enable_per_monitor_dpi, foreground_tap,
    foreground_touch_tap, frame_anchor, game_focused, gesture_target, touch_drag, touch_frame,
    wait_for_game_click,
};
pub(crate) use input::{foreground_input_available, foreground_mouse_tap};
pub mod desktop;
pub mod fixture;
pub use desktop::VirtualDesktop;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GameWindow {
    handle: usize,
    process: u32,
    thread: u32,
}

impl GameWindow {
    pub fn from_hwnd(hwnd: HWND) -> Option<Self> {
        let mut process = 0;
        // SAFETY: Windows validates the handle and writes the owner process ID.
        let thread = unsafe { GetWindowThreadProcessId(hwnd, &mut process) };
        (thread != 0 && process != 0).then_some(Self {
            handle: hwnd as usize,
            process,
            thread,
        })
    }

    pub fn hwnd(self) -> HWND {
        self.handle as HWND
    }

    pub fn is_open(self) -> bool {
        Self::from_hwnd(self.hwnd()) == Some(self)
    }

    pub fn from_title(title: &str) -> Result<Self> {
        ensure!(!title.trim().is_empty(), "Choose the game window first");
        let mut matches = game_windows().into_iter().filter(|(_, name)| name == title);
        let (game, _) = matches
            .next()
            .with_context(|| format!("Open the game window named {title}"))?;
        ensure!(
            matches.next().is_none(),
            "Several windows are named {title}. Choose the game in Harvester's window picker"
        );
        Ok(game)
    }
}

pub const DASHBOARD_CLASS: &str = "HarvesterUI";

pub fn window_title(hwnd: HWND) -> String {
    let length = unsafe { GetWindowTextLengthW(hwnd) };
    if length <= 0 {
        return String::new();
    }
    let mut buf = vec![0u16; length as usize + 1];
    let copied = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    String::from_utf16_lossy(&buf[..copied.max(0) as usize])
}

pub fn game_windows() -> Vec<(GameWindow, String)> {
    unsafe extern "system" fn visit(hwnd: HWND, data: LPARAM) -> i32 {
        // SAFETY: EnumWindows synchronously visits top-level windows on this desktop.
        // The output Vec remains alive until enumeration returns.
        let windows = unsafe { &mut *(data as *mut Vec<(GameWindow, String)>) };
        if unsafe { IsWindowVisible(hwnd) } != 0
            && hwnd != unsafe { GetShellWindow() }
            && hwnd != unsafe { GetConsoleWindow() }
        {
            let name = window_title(hwnd);
            if !name.trim().is_empty()
                && let Some(game) = GameWindow::from_hwnd(hwnd)
            {
                let mut class = [0u16; 64];
                let n = unsafe { GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32) };
                if !class[..n as usize]
                    .iter()
                    .copied()
                    .eq(DASHBOARD_CLASS.encode_utf16())
                {
                    windows.push((game, name));
                }
            }
        }
        1
    }
    let mut windows: Vec<(GameWindow, String)> = Vec::new();
    unsafe {
        EnumWindows(Some(visit), &mut windows as *mut _ as LPARAM);
    }
    windows.sort_by_cached_key(|(_, name)| name.to_lowercase());
    windows
}

pub fn window_rect(hwnd: HWND) -> Result<[i32; 4]> {
    let mut r = RECT::default();
    // SAFETY: r is a writable RECT for the duration of the Win32 call.
    ensure!(
        unsafe { GetWindowRect(hwnd, &mut r) } != 0,
        "GetWindowRect failed"
    );
    Ok([r.left, r.top, r.right, r.bottom])
}
pub fn is_window(hwnd: HWND) -> bool {
    // SAFETY: IsWindow accepts an opaque handle, including a stale one.
    (unsafe { IsWindow(hwnd) }) != 0
}
pub struct WindowCapture {
    hwnd: HWND,
    dc: HDC,
    mem_dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
    width: usize,
    height: usize,
}
impl WindowCapture {
    pub fn new(hwnd: HWND) -> Result<Self> {
        let r = window_rect(hwnd)?;
        let w = (r[2] - r[0]) as usize;
        let h = (r[3] - r[1]) as usize;
        ensure!(
            w > 0 && h > 0 && w <= 16384 && h <= 16384,
            "Unsupported window dimensions {w}x{h}"
        );
        // SAFETY: hwnd is a live window; its DC is released by Drop.
        let dc = unsafe { GetWindowDC(hwnd) };
        ensure!(!dc.is_null(), "GetWindowDC failed");
        // SAFETY: dc is valid and the compatible DC is owned by this capture object.
        let mem_dc = unsafe { CreateCompatibleDC(dc) };
        if mem_dc.is_null() {
            unsafe {
                ReleaseDC(hwnd, dc);
            }
            bail!("CreateCompatibleDC failed");
        }
        // SAFETY: Zero-initialized RGBQUAD is a valid unused palette entry for a 32-bit BI_RGB DIB.
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                biSizeImage: (w * h * 4) as u32,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            bmiColors: [unsafe { mem::zeroed() }],
        };
        let mut raw: *mut c_void = ptr::null_mut();
        // SAFETY: info and raw are writable; resulting bitmap storage remains valid until DeleteObject.
        let bitmap =
            unsafe { CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut raw, ptr::null_mut(), 0) };
        if bitmap.is_null() || raw.is_null() {
            unsafe {
                DeleteDC(mem_dc);
                ReleaseDC(hwnd, dc);
            }
            bail!("CreateDIBSection failed");
        }
        // SAFETY: bitmap and memory DC are live; restore the prior object in Drop.
        let old = unsafe { SelectObject(mem_dc, bitmap as HGDIOBJ) };
        if old.is_null() || old as isize == -1 {
            unsafe {
                DeleteObject(bitmap as HGDIOBJ);
                DeleteDC(mem_dc);
                ReleaseDC(hwnd, dc);
            }
            bail!("Select capture bitmap failed");
        }
        Ok(Self {
            hwnd,
            dc,
            mem_dc,
            bitmap,
            old,
            bits: raw.cast(),
            width: w,
            height: h,
        })
    }
    pub fn frame(&mut self) -> Result<Frame> {
        let (width, height, bytes) = self.bgra()?;
        let mut bgr = Vec::with_capacity(width * height * 3);
        for p in bytes.as_chunks::<4>().0 {
            bgr.extend_from_slice(&p[..3]);
        }
        Frame::new(width, height, bgr)
    }

    pub fn bgra(&mut self) -> Result<(usize, usize, &[u8])> {
        let rect = window_rect(self.hwnd)?;
        if rect[2] - rect[0] != self.width as i32 || rect[3] - rect[1] != self.height as i32 {
            *self = Self::new(self.hwnd)?;
        }
        // SAFETY: HWND, DC, DIB and buffer are owned and valid for the synchronous PrintWindow call.
        ensure!(
            unsafe { PrintWindow(self.hwnd, self.mem_dc, 2) } != 0,
            "PrintWindow failed"
        );
        // SAFETY: Direct DIB memory reads must wait for this thread's batched GDI drawing to complete.
        ensure!(unsafe { GdiFlush() } != 0, "GDI capture flush failed");
        // SAFETY: CreateDIBSection allocated width*height*4 bytes for this object's lifetime.
        let bytes = unsafe { std::slice::from_raw_parts(self.bits, self.width * self.height * 4) };
        Ok((self.width, self.height, bytes))
    }
    pub fn close(self) {}
}
impl Drop for WindowCapture {
    fn drop(&mut self) {
        // SAFETY: All handles are owned by this object; restore the old selected object before deleting the bitmap.
        unsafe {
            if !self.mem_dc.is_null() {
                SelectObject(self.mem_dc, self.old);
                DeleteObject(self.bitmap as HGDIOBJ);
                DeleteDC(self.mem_dc);
            }
            if !self.dc.is_null() {
                ReleaseDC(self.hwnd, self.dc);
            }
        }
    }
}

fn window_class(hwnd: HWND) -> String {
    let mut buffer = [0u16; 256];
    let count = unsafe { GetClassNameW(hwnd, buffer.as_mut_ptr(), buffer.len() as i32) };
    String::from_utf16_lossy(&buffer[..count.max(0) as usize])
}

/// Physical pixel bounds of the playable surface within the PrintWindow bitmap.
pub fn replay_bounds(game: GameWindow) -> Result<([i32; 2], [i32; 4], [i32; 4])> {
    use windows_sys::Win32::{
        Foundation::POINT,
        Graphics::Gdi::ClientToScreen,
        UI::WindowsAndMessaging::{GetClientRect, IsWindowVisible},
    };
    let root = game.hwnd();
    let bounds = window_rect(root)?;
    let client = |hwnd| -> Result<[i32; 4]> {
        let mut rect = RECT::default();
        let mut point = POINT::default();
        ensure!(
            unsafe { GetClientRect(hwnd, &mut rect) != 0 && ClientToScreen(hwnd, &mut point) != 0 },
            "Game client unavailable"
        );
        Ok([
            point.x - bounds[0],
            point.y - bounds[1],
            rect.right,
            rect.bottom,
        ])
    };
    let full = client(root)?;
    let play = click_targets(root)
        .into_iter()
        .filter(|&h| h != root && window_class(h) == "subWin" && unsafe { IsWindowVisible(h) != 0 })
        .filter_map(|h| client(h).ok())
        .find(|p| {
            p[2] > 0
                && p[3] > 0
                && p[0] >= full[0]
                && p[1] >= full[1]
                && p[0] + p[2] <= full[0] + full[2]
                && p[1] + p[3] <= full[1] + full[3]
        })
        .unwrap_or(full);
    ensure!(play[2] > 0 && play[3] > 0, "Game client is empty");
    Ok(([bounds[2] - bounds[0], bounds[3] - bounds[1]], full, play))
}

pub fn click_targets(hwnd: HWND) -> Vec<HWND> {
    let mut found: Vec<(String, HWND)> = Vec::new();
    unsafe extern "system" fn callback(child: HWND, p: isize) -> i32 {
        // SAFETY: p points to the Vec borrowed by click_targets for this synchronous enumeration.
        let found = unsafe { &mut *(p as *mut Vec<(String, HWND)>) };
        found.push((window_class(child), child));
        1
    }
    // SAFETY: callback context remains live until EnumChildWindows returns.
    unsafe {
        EnumChildWindows(hwnd, Some(callback), &mut found as *mut _ as LPARAM);
    }
    let mut out = Vec::new();
    // Google Play Games can make CROSVM_1 the top-level input receiver.
    // Its subWin still supplies the render bounds, but can ignore mouse messages.
    if window_class(hwnd) == "CROSVM_1" {
        out.push(hwnd);
    }
    for wanted in ["CROSVM_1", "subWin"] {
        if let Some((_, target)) = found.iter().rev().find(|(name, _)| name == wanted)
            && !out.contains(target)
        {
            out.push(*target);
        }
    }
    if !out.contains(&hwnd) {
        out.push(hwnd);
    }
    out
}
pub fn is_click_target(root: HWND, target: HWND) -> bool {
    is_window(root) && is_window(target) && click_targets(root).contains(&target)
}
pub fn beep(freq: u32, duration: u32) {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn Beep(freq: u32, duration: u32) -> i32;
    }
    // SAFETY: Beep receives only scalar values.
    unsafe {
        Beep(freq, duration);
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hotkey {
    F6,
    F7,
    Failed,
}
pub struct Hotkeys {
    rx: std::sync::mpsc::Receiver<Hotkey>,
    tid: u32,
    join: Option<thread::JoinHandle<()>>,
}
impl Hotkeys {
    pub fn start(
        active: std::sync::Arc<std::sync::atomic::AtomicBool>,
        quit: std::sync::Arc<std::sync::atomic::AtomicBool>,
    ) -> Result<Self> {
        let (tx, rx) = std::sync::mpsc::channel();
        let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel(1);
        let join = thread::spawn(move || {
            // SAFETY: IDs are unique to this listener thread and are unregistered before it exits.
            let a = unsafe { RegisterHotKey(ptr::null_mut(), 1, MOD_NOREPEAT, VK_F6 as u32) } != 0;
            let b = unsafe { RegisterHotKey(ptr::null_mut(), 2, MOD_NOREPEAT, VK_F7 as u32) } != 0;
            let tid = unsafe { GetCurrentThreadId() };
            let _ = ready_tx.send((tid, a && b));
            if !a || !b {
                let _ = tx.send(Hotkey::Failed);
                if a {
                    unsafe {
                        UnregisterHotKey(ptr::null_mut(), 1);
                    }
                }
                if b {
                    unsafe {
                        UnregisterHotKey(ptr::null_mut(), 2);
                    }
                }
                return;
            }
            // SAFETY: MSG is a plain C structure populated by GetMessageW.
            let mut msg: MSG = unsafe { mem::zeroed() };
            loop {
                // SAFETY: Null HWND receives messages for this thread's queue.
                let rc = unsafe { GetMessageW(&mut msg, ptr::null_mut(), 0, 0) };
                if rc <= 0 {
                    break;
                }
                if msg.message == WM_HOTKEY {
                    let e = match msg.wParam {
                        1 => Some(Hotkey::F6),
                        2 => Some(Hotkey::F7),
                        _ => None,
                    };
                    if let Some(e) = e {
                        match e {
                            Hotkey::F6 => {
                                active.fetch_xor(true, std::sync::atomic::Ordering::SeqCst);
                            }
                            Hotkey::F7 => {
                                active.store(false, std::sync::atomic::Ordering::SeqCst);
                                quit.store(true, std::sync::atomic::Ordering::SeqCst);
                            }
                            Hotkey::Failed => {}
                        }
                        if tx.send(e).is_err() || e == Hotkey::F7 {
                            break;
                        }
                    }
                }
                // SAFETY: msg was filled by GetMessageW.
                unsafe {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            active.store(false, std::sync::atomic::Ordering::SeqCst);
            if !quit.swap(true, std::sync::atomic::Ordering::SeqCst) {
                let _ = tx.send(Hotkey::Failed);
            }
            // SAFETY: These identifiers were registered by this same listener thread.
            unsafe {
                UnregisterHotKey(ptr::null_mut(), 1);
                UnregisterHotKey(ptr::null_mut(), 2);
            }
        });
        let (tid, ok) = ready_rx
            .recv()
            .context("Hotkey listener failed to initialize")?;
        if !ok {
            let _ = join.join();
            bail!("Could not register global F6/F7 hotkeys; another application may own them");
        }
        Ok(Self {
            rx,
            tid,
            join: Some(join),
        })
    }
    pub fn try_recv(&self) -> Option<Hotkey> {
        self.rx.try_recv().ok()
    }
}
impl Drop for Hotkeys {
    fn drop(&mut self) {
        // SAFETY: WM_QUIT is posted to the listener's own thread queue so it can unregister hotkeys.
        unsafe {
            PostThreadMessageW(self.tid, WM_QUIT, 0, 0);
        }
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

pub fn fixture_window() -> Result<()> {
    fixture::show()
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::{
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::{
            CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, RegisterClassW, WNDCLASSW,
            WS_OVERLAPPEDWINDOW,
        },
    };
    #[test]
    fn lparam_signed_coords() {
        assert_eq!(
            crate::logic::client_lparam([90, 180], [100, 200]) as u32,
            0xffecfff6
        );
    }
    #[test]
    fn synthetic_window_capture_and_target() -> Result<()> {
        let class: Vec<u16> = "CoCTestWindow".encode_utf16().chain(Some(0)).collect();
        let title: Vec<u16> = "Harvester Synthetic Test"
            .encode_utf16()
            .chain(Some(0))
            .collect();
        unsafe extern "system" fn proc(h: HWND, m: u32, w: usize, l: isize) -> isize {
            unsafe { DefWindowProcW(h, m, w, l) }
        }
        let inst = unsafe { GetModuleHandleW(ptr::null()) };
        let cls = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: inst,
            hIcon: ptr::null_mut(),
            hCursor: ptr::null_mut(),
            hbrBackground: ptr::null_mut(),
            lpszMenuName: ptr::null(),
            lpszClassName: class.as_ptr(),
        };
        unsafe {
            RegisterClassW(&cls);
        }
        let h = unsafe {
            CreateWindowExW(
                0,
                class.as_ptr(),
                title.as_ptr(),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                240,
                160,
                ptr::null_mut(),
                ptr::null_mut(),
                inst,
                ptr::null(),
            )
        };
        ensure!(!h.is_null());
        let game = GameWindow::from_hwnd(h).context("Could not attach to the fixture")?;
        assert!(game.is_open());
        assert!(GameWindow::from_title("Harvester Synthetic Test").is_err());
        let ts = click_targets(h);
        assert_eq!(ts.last(), Some(&h));
        let mut c = WindowCapture::new(h)?;
        let f = c.frame()?;
        assert_eq!([f.width, f.height], [240, 160]);
        drop(c);
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::DestroyWindow(h);
        }
        assert!(!game.is_open());
        Ok(())
    }
}
