use super::{DpiContext, foreground_at, foreground_input_available, gesture_target};
use crate::platform::{GameWindow, window_rect};
use anyhow::{Context, Result, ensure};
use std::{
    sync::Mutex,
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{ERROR_NOT_READY, GetLastError, POINT, RECT},
    UI::{
        HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        Input::{
            KeyboardAndMouse::{GetAsyncKeyState, VK_MENU},
            Pointer::*,
        },
        WindowsAndMessaging::{PT_TOUCH, TOUCH_MASK_CONTACTAREA},
    },
};

// Windows maintains one injection context per process. Serialize complete
// down/up frames so separate workers cannot reuse a live contact ID.
static INITIALIZED: Mutex<bool> = Mutex::new(false);

pub fn touch_frame(
    game: GameWindow,
    size: [usize; 2],
    points: &[[i32; 2]],
    active: impl Fn() -> bool,
) -> Result<bool> {
    crate::diagnostics::input("touch", "touch", size, points, 0, || {
        deliver(game, size, points, None, active)
    })
}

pub fn touch_drag(
    game: GameWindow,
    size: [usize; 2],
    from: [i32; 2],
    to: [i32; 2],
    duration: Duration,
    active: impl Fn() -> bool,
) -> Result<bool> {
    ensure!(
        !duration.is_zero() && duration <= Duration::from_secs(5),
        "Invalid touch drag duration"
    );
    crate::diagnostics::input("drag", "touch", size, &[from, to], 0, || {
        deliver(game, size, &[from], Some((to, duration)), active)
    })
}

fn deliver(
    game: GameWindow,
    size: [usize; 2],
    points: &[[i32; 2]],
    drag: Option<([i32; 2], Duration)>,
    active: impl Fn() -> bool,
) -> Result<bool> {
    ensure!(
        !points.is_empty() && points.len() <= 256,
        "Invalid touch frame size"
    );
    if !foreground_input_available(game) {
        return Ok(false);
    }
    let _dpi = DpiContext::enter(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)?;
    let [left, top, right, bottom] = window_rect(game.hwnd())?;
    ensure!(
        size == [(right - left) as usize, (bottom - top) as usize],
        "Game resized before touch placement"
    );
    if let Some((end, _)) = drag {
        gesture_target(game, size, end)?;
    }
    let mut contacts = Vec::with_capacity(points.len());
    for (i, &point) in points.iter().enumerate() {
        let receiver = gesture_target(game, size, point)?;
        let (x, y) = (left + point[0], top + point[1]);
        if i == 0 && active() {
            super::mouse::focus_render_child(game, receiver, [x, y]);
        }
        contacts.push(POINTER_TOUCH_INFO {
            pointerInfo: POINTER_INFO {
                pointerType: PT_TOUCH,
                pointerId: (i + 1) as u32,
                pointerFlags: POINTER_FLAG_DOWN | POINTER_FLAG_INRANGE | POINTER_FLAG_INCONTACT,
                ptPixelLocation: POINT { x, y },
                ..Default::default()
            },
            touchMask: TOUCH_MASK_CONTACTAREA,
            rcContact: RECT {
                left: x - 2,
                top: y - 2,
                right: x + 2,
                bottom: y + 2,
            },
            ..Default::default()
        });
    }
    let mut initialized = INITIALIZED
        .lock()
        .map_err(|_| anyhow::anyhow!("Touch context unavailable"))?;
    if !*initialized {
        *initialized = unsafe { InitializeTouchInjection(256, TOUCH_FEEDBACK_NONE) } != 0;
        if !*initialized {
            return Ok(false);
        }
    }
    let owned = |contacts: &[POINTER_TOUCH_INFO]| {
        active()
            && unsafe { GetAsyncKeyState(i32::from(VK_MENU)) } >= 0
            && window_rect(game.hwnd()).is_ok_and(|r| r == [left, top, right, bottom])
            && contacts.iter().all(|c| {
                let p = c.pointerInfo.ptPixelLocation;
                foreground_at(game.hwnd(), [p.x, p.y])
            })
    };
    let inject = |contacts: &[POINTER_TOUCH_INFO], require_owned: bool| -> Result<bool> {
        let start = Instant::now();
        loop {
            if require_owned && !owned(contacts) {
                return Ok(false);
            }
            if unsafe { InjectTouchInput(contacts.len() as u32, contacts.as_ptr()) } != 0 {
                return Ok(true);
            }
            let error = unsafe { GetLastError() };
            if error != ERROR_NOT_READY || start.elapsed() >= Duration::from_millis(40) {
                if require_owned {
                    return Ok(false);
                }
                return Err(std::io::Error::from_raw_os_error(error as i32))
                    .context("Releasing touch contacts");
            }
            thread::yield_now();
        }
    };
    if !inject(&contacts, true)? {
        return Ok(false);
    }
    // High-refresh displays can present several times between guest polls.
    // Keep all fingers stationary for a guest frame, including a contact
    // update, then release the same IDs. A focus change cancels the gesture.
    let duration = drag.map_or(Duration::from_millis(20), |(_, duration)| duration);
    let began = Instant::now();
    let mut canceled = false;
    let mut update;
    for c in &mut contacts {
        c.pointerInfo.pointerFlags =
            POINTER_FLAG_UPDATE | POINTER_FLAG_INRANGE | POINTER_FLAG_INCONTACT;
    }
    loop {
        thread::sleep(Duration::from_millis(12).min(duration.saturating_sub(began.elapsed())));
        let elapsed = began.elapsed();
        let last_position = contacts[0].pointerInfo.ptPixelLocation;
        let last_area = contacts[0].rcContact;
        if let Some((to, _)) = drag {
            let t = (elapsed.as_secs_f64() / duration.as_secs_f64()).min(1.);
            let [sx, sy] = points[0];
            let x = left + sx + (f64::from(to[0] - sx) * t).round() as i32;
            let y = top + sy + (f64::from(to[1] - sy) * t).round() as i32;
            contacts[0].pointerInfo.ptPixelLocation = POINT { x, y };
            contacts[0].rcContact = RECT {
                left: x - 2,
                top: y - 2,
                right: x + 2,
                bottom: y + 2,
            };
        }
        update = inject(&contacts, true);
        if !matches!(update, Ok(true)) {
            contacts[0].pointerInfo.ptPixelLocation = last_position;
            contacts[0].rcContact = last_area;
            canceled = true;
            break;
        }
        if elapsed >= duration {
            break;
        }
    }
    let release = POINTER_FLAG_UP
        | if canceled || !owned(&contacts) {
            POINTER_FLAG_CANCELED
        } else {
            0
        };
    for c in &mut contacts {
        c.pointerInfo.pointerFlags = release;
    }
    // Always release after a successful down, including on a failed update.
    inject(&contacts, false)?;
    update?;
    // Even a canceled contact may already have reached the guest. Returning
    // "attempted" lets the caller verify the game before trying another input.
    Ok(true)
}
