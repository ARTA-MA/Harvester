use super::{GameWindow, is_click_target};
use crate::config::{Calibration, ClientAnchor, Regions};
use anyhow::{Context, Result, ensure};
use std::{thread, time::Duration};
use windows_sys::Win32::{
    Foundation::{GetLastError, HWND, POINT, RECT, SetLastError},
    Graphics::Gdi::{MapWindowPoints, ScreenToClient},
    UI::{
        HiDpi::{
            DPI_AWARENESS_CONTEXT, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
            GetWindowDpiAwarenessContext, SetProcessDpiAwarenessContext,
            SetThreadDpiAwarenessContext,
        },
        Input::KeyboardAndMouse::{GetAsyncKeyState, VK_ESCAPE, VK_LBUTTON},
        WindowsAndMessaging::{
            GetClientRect, GetForegroundWindow, GetPhysicalCursorPos, IsChild, IsIconic,
            IsWindowVisible, PostMessageW, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
            WindowFromPoint,
        },
    },
};

mod gesture;
mod touch;
pub use gesture::{WindowGesture, dispatch_gesture, game_focused, gesture_target};
pub use touch::touch_frame;

pub fn enable_per_monitor_dpi() {
    // A launcher manifest may already have set process awareness. Input operations
    // additionally establish their own per-monitor thread context.
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
}

struct DpiContext(DPI_AWARENESS_CONTEXT);

impl DpiContext {
    fn enter(context: DPI_AWARENESS_CONTEXT) -> Result<Self> {
        let old = unsafe { SetThreadDpiAwarenessContext(context) };
        ensure!(!old.is_null(), "Could not select the window DPI context");
        Ok(Self(old))
    }
}

impl Drop for DpiContext {
    fn drop(&mut self) {
        unsafe { SetThreadDpiAwarenessContext(self.0) };
    }
}

fn client_size(hwnd: HWND) -> Result<[i32; 2]> {
    let mut r = RECT::default();
    ensure!(
        unsafe { GetClientRect(hwnd, &mut r) } != 0,
        "Cannot read the game client area"
    );
    let size = [r.right - r.left, r.bottom - r.top];
    ensure!(size[0] > 0 && size[1] > 0, "The game client area is empty");
    Ok(size)
}

fn from_screen(hwnd: HWND, screen: [i32; 2]) -> Result<ClientAnchor> {
    let mut p = POINT {
        x: screen[0],
        y: screen[1],
    };
    ensure!(
        unsafe { ScreenToClient(hwnd, &mut p) } != 0,
        "Cannot map the screen point to the game"
    );
    let anchor = ClientAnchor {
        point: [p.x, p.y],
        size: client_size(hwnd)?,
    };
    ensure!(
        anchor.at_size(anchor.size).is_some(),
        "Next lies outside the game client area; calibrate it again"
    );
    Ok(anchor)
}

pub fn next_anchor(root: HWND, regions: &Regions) -> Result<ClientAnchor> {
    let _dpi = DpiContext::enter(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)?;
    if let Some(anchor) = regions.next_client {
        ensure!(
            anchor.at_size(client_size(root)?).is_some(),
            "Invalid Next calibration; calibrate it again"
        );
        return Ok(anchor);
    }
    from_screen(root, regions.next.context("Next button is not calibrated")?)
}

fn cursor() -> Option<[i32; 2]> {
    let mut point = POINT::default();
    (unsafe { GetPhysicalCursorPos(&mut point) } != 0).then_some([point.x, point.y])
}

fn belongs_to(root: HWND, window: HWND) -> bool {
    !window.is_null() && (window == root || unsafe { IsChild(root, window) } != 0)
}

fn post_mouse(target: HWND, message: u32, buttons: usize, position: isize) -> Result<()> {
    // Mouse messages here carry scalar values only. The caller verifies ownership.
    ensure!(
        unsafe { PostMessageW(target, message, buttons, position) } != 0,
        "Game window rejected mouse message {message:#x}: {}",
        std::io::Error::last_os_error()
    );
    Ok(())
}

fn foreground_at(root: HWND, [x, y]: [i32; 2]) -> bool {
    // WindowFromPoint also excludes an unrelated topmost window covering Next.
    unsafe {
        IsWindowVisible(root) != 0
            && IsIconic(root) == 0
            && belongs_to(root, GetForegroundWindow())
            && belongs_to(root, WindowFromPoint(POINT { x, y }))
    }
}

pub fn calibrate_next(title: &str, cancelled: impl Fn() -> bool) -> Result<Option<Calibration>> {
    calibrate_window(GameWindow::from_title(title)?, cancelled)
}

pub fn calibrate_window(
    game: GameWindow,
    cancelled: impl Fn() -> bool,
) -> Result<Option<Calibration>> {
    let _dpi = DpiContext::enter(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)?;
    let root = game.hwnd();
    println!(
        "Click the center of Next in the game, or press Esc to cancel. The click passes through."
    );
    let mut held = unsafe { GetAsyncKeyState(i32::from(VK_LBUTTON)) } < 0;
    loop {
        if cancelled() || unsafe { GetAsyncKeyState(i32::from(VK_ESCAPE)) } < 0 {
            return Ok(None);
        }
        ensure!(game.is_open(), "The game window closed during calibration");
        let down = unsafe { GetAsyncKeyState(i32::from(VK_LBUTTON)) } < 0;
        if down
            && !held
            && let Some(screen) = cursor()
            && foreground_at(root, screen)
            && let Ok(client) = from_screen(root, screen)
        {
            return Ok(Some(Calibration { screen, client }));
        }
        held = down;
        thread::sleep(Duration::from_millis(8));
    }
}

// Dispatch only to an input surface belonging to the selected window. Posted
// mouse messages carry client coordinates and never use the system input queue.
pub fn dispatch_next(
    game: GameWindow,
    target: HWND,
    anchor: ClientAnchor,
    active: impl Fn() -> bool,
) -> Result<bool> {
    let root = game.hwnd();
    if !active() || !game.is_open() || !is_click_target(root, target) {
        return Ok(false);
    }
    let _dpi = DpiContext::enter(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)?;
    let [x, y] = anchor
        .at_size(client_size(root)?)
        .context("Invalid Next calibration")?;
    let mut point = POINT { x, y };
    if target != root {
        // Map directly between client areas, including when the game is covered,
        // moving, or on another virtual desktop. A zero offset can be successful.
        unsafe {
            SetLastError(0);
            if MapWindowPoints(root, target, &mut point, 1) == 0 && GetLastError() != 0 {
                return Ok(false);
            }
        }
    }
    let local = ClientAnchor {
        point: [point.x, point.y],
        size: client_size(target)?,
    };
    // WM_MOUSE coordinates use the receiving HWND's logical client space.
    let _target_dpi = DpiContext::enter(unsafe { GetWindowDpiAwarenessContext(target) })?;
    let Some([x, y]) = local.at_size(client_size(target)?) else {
        return Ok(false);
    };
    ensure!(
        i16::try_from(x).is_ok() && i16::try_from(y).is_ok(),
        "Mouse point exceeds Win32 message range"
    );
    if !active() || !game.is_open() || !is_click_target(root, target) {
        return Ok(false);
    }
    let lp = ((y as u32) << 16 | x as u32) as isize;
    for (msg, buttons) in [(WM_MOUSEMOVE, 0), (WM_LBUTTONDOWN, 1), (WM_LBUTTONUP, 0)] {
        post_mouse(target, msg, buttons, lp)?;
    }
    Ok(true)
}
