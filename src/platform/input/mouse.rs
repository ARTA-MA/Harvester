use super::{DpiContext, belongs_to, cursor, foreground_at, game_focused, gesture_target};
use crate::platform::{GameWindow, window_rect};
use anyhow::{Result, bail};
use std::{mem::size_of, thread, time::Duration};
use windows_sys::Win32::UI::{
    HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    Input::KeyboardAndMouse::{
        GetAsyncKeyState, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
        MOUSEINPUT, SendInput, VK_LBUTTON, VK_MBUTTON, VK_MENU, VK_RBUTTON, VK_XBUTTON1,
        VK_XBUTTON2,
    },
    WindowsAndMessaging::{GUITHREADINFO, GetGUIThreadInfo, SetPhysicalCursorPos},
};

// The emulator's active window can ignore forwarded mouse messages and simulated
// touch. Use the Windows mouse stream only while both focus and the target
// point belong to the game. A covered/background target uses its HWND instead.
pub fn foreground_tap(
    game: GameWindow,
    size: [usize; 2],
    point: [i32; 2],
    active: impl Fn() -> bool,
) -> Result<bool> {
    if !active() || !game_focused(game) {
        return Ok(false);
    }
    crate::diagnostics::input("tap", "foreground mouse", size, &[point], 0, || {
        let _dpi = DpiContext::enter(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)?;
        gesture_target(game, size, point)?;
        let bounds = window_rect(game.hwnd())?;
        let target = [bounds[0] + point[0], bounds[1] + point[1]];
        let can_click = || {
            let mut gui = GUITHREADINFO {
                cbSize: size_of::<GUITHREADINFO>() as u32,
                ..Default::default()
            };
            active()
                && game.is_open()
                && foreground_at(game.hwnd(), target)
                && window_rect(game.hwnd()).is_ok_and(|r| r == bounds)
                && unsafe { GetGUIThreadInfo(0, &mut gui) } != 0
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
            for _ in 0..4 {
                if !active() || !game_focused(game) || cursor() != Some(target) {
                    break;
                }
                thread::sleep(Duration::from_millis(12));
            }
            if !send(MOUSEEVENTF_LEFTUP) && !send(MOUSEEVENTF_LEFTUP) {
                bail!("Windows did not accept the foreground mouse release");
            }
        }
        if original != target
            && game_focused(game)
            && unsafe { GetAsyncKeyState(i32::from(VK_LBUTTON)) } >= 0
            && cursor() == Some(target)
        {
            unsafe { SetPhysicalCursorPos(original[0], original[1]) };
        }
        Ok(pressed)
    })
}
