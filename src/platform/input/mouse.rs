use super::{
    DpiContext, belongs_to, cursor, foreground_at, foreground_input_available, game_focused,
    gesture_target, touch_frame,
};
use crate::platform::{GameWindow, window_class, window_rect};
use anyhow::{Result, bail};
use std::{
    mem::size_of,
    ptr, thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::UI::{
    HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    Input::KeyboardAndMouse::{
        GetAsyncKeyState, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
        MOUSEINPUT, SendInput, SetFocus, VK_LBUTTON, VK_MBUTTON, VK_MENU, VK_RBUTTON, VK_XBUTTON1,
        VK_XBUTTON2,
    },
    WindowsAndMessaging::{
        GUITHREADINFO, GetGUIThreadInfo, GetWindowThreadProcessId, SetPhysicalCursorPos,
    },
};
use windows_sys::Win32::{
    Foundation::HWND,
    System::Threading::{AttachThreadInput, GetCurrentThreadId},
};

// Alt+Tab can activate the Play Games host while focus stays on its wrapper.
// In that state even a delivered touch can leave the same opponent on screen.
pub(super) fn focus_render_child(game: GameWindow, receiver: HWND, point: [i32; 2]) {
    let root = game.hwnd();
    if receiver == root || !foreground_at(root, point) {
        return;
    }
    let tid = unsafe { GetWindowThreadProcessId(receiver, ptr::null_mut()) };
    let host_has_focus = || {
        let mut gui = GUITHREADINFO {
            cbSize: size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        (unsafe { GetGUIThreadInfo(tid, &mut gui) } != 0)
            && gui.hwndActive == root
            && (gui.hwndFocus == root || gui.hwndFocus.is_null())
            && gui.flags == 0
            && gui.hwndCapture.is_null()
    };
    if tid == 0
        || !host_has_focus()
        || window_class(receiver) != "CROSVM_1"
        || !pointer_available(game)
    {
        return;
    }
    let caller = unsafe { GetCurrentThreadId() };
    if caller != tid && unsafe { AttachThreadInput(caller, tid, 1) } == 0 {
        return;
    }
    // Recheck after joining input queues. Leave another focused control alone.
    if foreground_at(root, point) && belongs_to(root, receiver) && host_has_focus() {
        unsafe { SetFocus(receiver) };
    }
    if caller != tid {
        unsafe { AttachThreadInput(caller, tid, 0) };
    }
}

fn pointer_available(game: GameWindow) -> bool {
    let mut gui = GUITHREADINFO {
        cbSize: size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    (unsafe { GetGUIThreadInfo(0, &mut gui) } != 0)
        && (gui.hwndCapture.is_null() || belongs_to(game.hwnd(), gui.hwndCapture))
        && [
            VK_MENU,
            VK_LBUTTON,
            VK_RBUTTON,
            VK_MBUTTON,
            VK_XBUTTON1,
            VK_XBUTTON2,
        ]
        .iter()
        .all(|&key| unsafe { GetAsyncKeyState(i32::from(key)) } >= 0)
}

fn restore_cursor(game: GameWindow, original: [i32; 2], target: [i32; 2]) -> bool {
    original != target
        && game_focused(game)
        && pointer_available(game)
        && cursor() == Some(target)
        && unsafe { SetPhysicalCursorPos(original[0], original[1]) } != 0
}

pub fn foreground_touch_tap(
    game: GameWindow,
    size: [usize; 2],
    point: [i32; 2],
    active: impl Fn() -> bool,
) -> Result<bool> {
    if !active() || !foreground_input_available(game) || !pointer_available(game) {
        return Ok(false);
    }
    let _dpi = DpiContext::enter(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)?;
    let bounds = window_rect(game.hwnd())?;
    let target = [bounds[0] + point[0], bounds[1] + point[1]];
    let Some(original) = cursor() else {
        return Ok(false);
    };
    let sent = touch_frame(game, size, &[point], || {
        active() && window_rect(game.hwnd()).is_ok_and(|r| r == bounds)
    })?;
    if sent && original != target {
        // The promoted mouse move can arrive *after* InjectTouchInput returns.
        // Stop watching immediately if the user moves elsewhere or switches apps.
        let deadline = Instant::now() + Duration::from_millis(50);
        let mut saw_contact = false;
        while active() && game_focused(game) && Instant::now() < deadline {
            match cursor() {
                Some(p) if p == target => {
                    if saw_contact && restore_cursor(game, original, target) {
                        break;
                    }
                    saw_contact = true;
                }
                Some(p) if p == original && !saw_contact => {}
                _ => break,
            }
            thread::sleep(Duration::from_millis(3));
        }
    }
    Ok(sent)
}

pub fn foreground_tap(
    game: GameWindow,
    size: [usize; 2],
    point: [i32; 2],
    active: impl Fn() -> bool,
) -> Result<bool> {
    foreground_mouse_tap(game, size, point, false, active)
}

pub(crate) fn foreground_mouse_tap(
    game: GameWindow,
    size: [usize; 2],
    point: [i32; 2],
    quick: bool,
    active: impl Fn() -> bool,
) -> Result<bool> {
    if !active() || !foreground_input_available(game) {
        return Ok(false);
    }
    crate::diagnostics::input("tap", "foreground mouse", size, &[point], 0, || {
        let _dpi = DpiContext::enter(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)?;
        let receiver = gesture_target(game, size, point)?;
        let bounds = window_rect(game.hwnd())?;
        let target = [bounds[0] + point[0], bounds[1] + point[1]];
        focus_render_child(game, receiver, target);
        let can_click = || {
            active()
                && game.is_open()
                && foreground_at(game.hwnd(), target)
                && window_rect(game.hwnd()).is_ok_and(|r| r == bounds)
                && pointer_available(game)
        };
        let Some(original) = cursor() else {
            return Ok(false);
        };
        if !can_click() || unsafe { SetPhysicalCursorPos(target[0], target[1]) } == 0 {
            return Ok(false);
        }
        let event = |flags| INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dwFlags: flags,
                    ..Default::default()
                },
            },
        };
        let send = |flag| unsafe { SendInput(1, &event(flag), size_of::<INPUT>() as i32) == 1 };
        let pressed = can_click() && cursor() == Some(target) && send(MOUSEEVENTF_LEFTDOWN);
        if pressed {
            // Give the guest a chance to sample the pressed state. Always release
            // our press, including when Pause or Alt+Tab interrupts the hold.
            if !quick {
                for _ in 0..4 {
                    if !active() || !game_focused(game) || cursor() != Some(target) {
                        break;
                    }
                    thread::sleep(Duration::from_millis(12));
                }
            }
            if !send(MOUSEEVENTF_LEFTUP) && !send(MOUSEEVENTF_LEFTUP) {
                bail!("Windows did not accept the foreground mouse release");
            }
        }
        restore_cursor(game, original, target);
        Ok(pressed)
    })
}
