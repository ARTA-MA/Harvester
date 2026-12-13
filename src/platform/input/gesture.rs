use super::{DpiContext, belongs_to, client_size, post_mouse};
use crate::{
    config::ClientAnchor,
    platform::{GameWindow, click_targets, is_click_target, window_rect},
};
use anyhow::{Context, Result, ensure};
use std::{thread, time::Duration};
use windows_sys::Win32::{
    Foundation::{HWND, POINT},
    Graphics::Gdi::{ClientToScreen, ScreenToClient},
    UI::{
        HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetWindowDpiAwarenessContext},
        WindowsAndMessaging::{
            GetForegroundWindow, WHEEL_DELTA, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
            WM_MOUSEWHEEL,
        },
    },
};

/// All positions are pixels of the original PrintWindow bitmap, including its window frame.
#[derive(Clone, Copy, Debug)]
pub enum WindowGesture {
    Tap([i32; 2]),
    /// Ordered down/up for a placement whose stack count will be checked afterwards.
    QuickTap([i32; 2]),
    Drag {
        from: [i32; 2],
        to: [i32; 2],
        duration: Duration,
    },
    /// One signed Windows wheel notch per step. Positive requests a closer camera view.
    Zoom {
        at: [i32; 2],
        notches: i16,
    },
}

pub fn game_focused(game: GameWindow) -> bool {
    game.is_open() && belongs_to(game.hwnd(), unsafe { GetForegroundWindow() })
}

fn frame_origin(game: GameWindow, size: [usize; 2]) -> Result<[i32; 2]> {
    ensure!(game.is_open(), "The selected game window closed");
    let [x, y, right, bottom] = window_rect(game.hwnd())?;
    ensure!(
        size == [(right - x) as usize, (bottom - y) as usize],
        "Game window size changed since capture ({size:?} to {}x{})",
        right - x,
        bottom - y
    );
    Ok([x, y])
}

fn local_anchor(target: HWND, origin: [i32; 2], point: [i32; 2]) -> Result<ClientAnchor> {
    let mut p = POINT {
        x: origin[0] + point[0],
        y: origin[1] + point[1],
    };
    ensure!(
        unsafe { ScreenToClient(target, &mut p) } != 0,
        "Cannot map to the game input surface"
    );
    Ok(ClientAnchor {
        point: [p.x, p.y],
        size: client_size(target)?,
    })
}

pub fn frame_anchor(game: GameWindow, size: [usize; 2], point: [i32; 2]) -> Result<ClientAnchor> {
    let _dpi = DpiContext::enter(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)?;
    ensure!(
        in_frame(size, point),
        "Next position is outside the captured frame"
    );
    local_anchor(game.hwnd(), frame_origin(game, size)?, point)
}

fn in_frame(size: [usize; 2], point: [i32; 2]) -> bool {
    (0..2).all(|i| point[i] >= 0 && (point[i] as usize) < size[i])
}

/// Resolve the input receiver for a point inside the game's render bounds.
pub fn gesture_target(game: GameWindow, frame_size: [usize; 2], point: [i32; 2]) -> Result<HWND> {
    let _dpi = DpiContext::enter(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)?;
    let origin = frame_origin(game, frame_size)?;
    ensure!(
        in_frame(frame_size, point),
        "Gesture position {point:?} is outside the captured frame"
    );
    let root = game.hwnd();
    let targets = click_targets(root);
    let root_receives_input = targets.first() == Some(&root);
    for &target in &targets {
        if target == root && targets.len() > 1 {
            continue; // A render child defines the playable area inside the host.
        }
        let anchor = local_anchor(target, origin, point)?;
        if anchor.at_size(anchor.size).is_some() {
            return Ok(if root_receives_input { root } else { target });
        }
    }
    anyhow::bail!("No game input surface contains frame position {point:?}")
}

fn packed(point: [i32; 2]) -> Result<isize> {
    let [x, y] = point;
    let x = i16::try_from(x).context("Mouse x exceeds the Win32 message range")?;
    let y = i16::try_from(y).context("Mouse y exceeds the Win32 message range")?;
    Ok(((u32::from(y as u16) << 16) | u32::from(x as u16)) as isize)
}

struct Surface {
    game: GameWindow,
    receiver: GameWindow,
    frame_size: [usize; 2],
}

impl Surface {
    fn is_attached(&self) -> bool {
        self.game.is_open()
            && self.receiver.is_open()
            && belongs_to(self.game.hwnd(), self.receiver.hwnd())
    }

    fn point(&self, point: [i32; 2], wheel: bool) -> Result<isize> {
        ensure!(
            self.is_attached(),
            "Game input surface changed during the gesture"
        );
        ensure!(
            in_frame(self.frame_size, point),
            "Gesture position {point:?} is outside the captured frame"
        );
        let hwnd = self.receiver.hwnd();
        let origin = frame_origin(self.game, self.frame_size)?;
        let local = local_anchor(hwnd, origin, point)?;
        let _target_dpi = DpiContext::enter(unsafe { GetWindowDpiAwarenessContext(hwnd) })?;
        let [x, y] = local.at_size(client_size(hwnd)?).with_context(|| {
            format!("Gesture position {point:?} is outside the game input surface")
        })?;
        let mut mapped = POINT { x, y };
        // WM_MOUSEWHEEL uses signed screen coordinates in the receiver's DPI context.
        if wheel {
            ensure!(
                unsafe { ClientToScreen(hwnd, &mut mapped) } != 0,
                "Cannot map the zoom position to screen coordinates"
            );
        }
        packed([mapped.x, mapped.y])
    }
}

/// Ok(true) means Windows queued the messages. The calling flow must still confirm game pixels.
/// Ok(false) means Pause/Stop was requested. A press already in flight is released on its own HWND.
pub fn dispatch_gesture(
    game: GameWindow,
    target: HWND,
    frame_size: [usize; 2],
    gesture: WindowGesture,
    active: impl Fn() -> bool,
) -> Result<bool> {
    let dispatch = || dispatch_window_gesture(game, target, frame_size, gesture, active);
    use crate::diagnostics::input;
    match gesture {
        WindowGesture::Tap(at) | WindowGesture::QuickTap(at) => {
            input("tap", "window", frame_size, &[at], 0, dispatch)
        }
        WindowGesture::Drag { from, to, .. } => {
            input("drag", "window", frame_size, &[from, to], 0, dispatch)
        }
        WindowGesture::Zoom { at, notches } => {
            input("zoom", "window", frame_size, &[at], notches, dispatch)
        }
    }
}

fn dispatch_window_gesture(
    game: GameWindow,
    target: HWND,
    frame_size: [usize; 2],
    gesture: WindowGesture,
    active: impl Fn() -> bool,
) -> Result<bool> {
    if !active() {
        return Ok(false);
    }
    ensure!(
        game.is_open() && is_click_target(game.hwnd(), target),
        "The selected game input surface is no longer available"
    );
    let _dpi = DpiContext::enter(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)?;
    let surface = Surface {
        game,
        receiver: GameWindow::from_hwnd(target)
            .context("The selected game input surface closed")?,
        frame_size,
    };
    let (start, drag) = match gesture {
        WindowGesture::Tap(at) | WindowGesture::QuickTap(at) => (at, None),
        WindowGesture::Drag { from, to, duration } => {
            ensure!(
                !duration.is_zero() && duration <= Duration::from_secs(5) && from != to,
                "Invalid game drag length or duration"
            );
            surface.point(to, false)?;
            (from, Some((to, duration)))
        }
        WindowGesture::Zoom { at, notches } => {
            let count = notches.unsigned_abs();
            ensure!(
                (1..=32).contains(&count),
                "Invalid number of zoom wheel notches"
            );
            let delta = i32::from(notches.signum()) * WHEEL_DELTA as i32;
            for i in 0..count {
                if i > 0 {
                    thread::sleep(Duration::from_millis(16));
                }
                let position = surface.point(at, true)?;
                if !active() {
                    return Ok(false);
                }
                post_mouse(
                    target,
                    WM_MOUSEWHEEL,
                    usize::from(delta as u16) << 16,
                    position,
                )?;
            }
            return Ok(true);
        }
    };
    let mut last = surface.point(start, false)?;
    if !active() {
        return Ok(false);
    }
    if drag.is_none()
        && let Ok(hover) = surface.point([start[0].saturating_sub(2), start[1]], false)
        && hover != last
    {
        post_mouse(target, WM_MOUSEMOVE, 0, hover)?;
    }
    post_mouse(target, WM_MOUSEMOVE, 0, last)?;
    post_mouse(target, WM_LBUTTONDOWN, 1, last)?;
    let result = (|| -> Result<bool> {
        if let Some((end, duration)) = drag {
            let steps = duration.as_millis().div_ceil(16).max(1) as i32;
            for i in 1..=steps {
                thread::sleep(duration / (steps as u32));
                if !active() {
                    return Ok(false);
                }
                let point = [
                    start[0] + (end[0] - start[0]) * i / steps,
                    start[1] + (end[1] - start[1]) * i / steps,
                ];
                let position = surface.point(point, false)?;
                post_mouse(target, WM_MOUSEMOVE, 1, position)?;
                last = position;
            }
        } else if matches!(gesture, WindowGesture::Tap(_)) {
            // Brief contact hold prevents background emulators from coalescing
            // a down and up into a single ignored frame.
            for _ in 0..2 {
                if !active() {
                    break;
                }
                thread::sleep(Duration::from_millis(12));
            }
        }
        Ok(true)
    })();
    ensure!(
        surface.is_attached(),
        "Game input surface closed before button release"
    );
    post_mouse(target, WM_LBUTTONUP, 0, last).context("Releasing the game gesture")?;
    result
}
