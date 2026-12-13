use super::{GameWindow, is_click_target};
use crate::config::ClientAnchor;
use anyhow::{Context, Result, ensure};
use std::{thread, time::Duration};
use windows_sys::Win32::{
    Foundation::{GetLastError, HWND, POINT, RECT, SetLastError},
    Graphics::Gdi::MapWindowPoints,
    UI::{
        HiDpi::{
            DPI_AWARENESS_CONTEXT, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
            GetWindowDpiAwarenessContext, SetProcessDpiAwarenessContext,
            SetThreadDpiAwarenessContext,
        },
        Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_MENU},
        WindowsAndMessaging::{
            GetClientRect, GetForegroundWindow, GetPhysicalCursorPos, IsChild, IsIconic,
            IsWindowVisible, PostMessageW, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
            WindowFromPoint,
        },
    },
};

mod gesture;
mod mouse;
pub(crate) use mouse::foreground_mouse_tap;
pub use mouse::{foreground_tap, foreground_touch_tap};
mod touch;
pub use gesture::{WindowGesture, dispatch_gesture, frame_anchor, game_focused, gesture_target};
pub use touch::{touch_drag, touch_frame};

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

// Alt can be down before the Windows task switcher takes the foreground.
// During that interval the game can still receive window-targeted messages.
pub(crate) fn foreground_input_available(game: GameWindow) -> bool {
    game_focused(game) && unsafe { GetAsyncKeyState(i32::from(VK_MENU)) } >= 0
}

// Let a user's click finish before inspecting or acting on the selected game.
// This reads the button state only while the physical pointer is over this game.
pub fn wait_for_game_click(game: GameWindow, active: impl Fn() -> bool) -> bool {
    let mut waited = false;
    while active()
        && unsafe { GetAsyncKeyState(i32::from(VK_LBUTTON)) } < 0
        && cursor().is_some_and(|p| foreground_at(game.hwnd(), p))
    {
        waited = true;
        thread::sleep(Duration::from_millis(12));
    }
    if waited {
        for _ in 0..5 {
            if !active() {
                break;
            }
            thread::sleep(Duration::from_millis(16));
        }
    }
    waited
}

// Dispatch only to an input surface belonging to the selected window. Posted
// mouse messages carry client coordinates and never use the system input queue.
pub fn dispatch_held_tap(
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
        .context("Detected tap position is outside the game")?;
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
    let hover = ((y as u32) << 16 | (x.saturating_sub(2) as u32)) as isize;
    let receiver = GameWindow::from_hwnd(target).context("Game input surface closed")?;
    // Nudge the pointer across the target before pressing so background emulators
    // refresh hover state even after a focus switch or repeated clicks at one point.
    if hover != lp {
        post_mouse(target, WM_MOUSEMOVE, 0, hover)?;
    }
    post_mouse(target, WM_MOUSEMOVE, 0, lp)?;
    post_mouse(target, WM_LBUTTONDOWN, 1, lp)?;
    // Let the guest sample the pressed state. A down and up queued together
    // can both be consumed within the same emulator frame.
    for _ in 0..4 {
        if !active() {
            break;
        }
        thread::sleep(Duration::from_millis(12));
    }
    ensure!(
        receiver.is_open(),
        "Game input surface changed before release"
    );
    post_mouse(target, WM_LBUTTONUP, 0, lp)?;
    Ok(true)
}
