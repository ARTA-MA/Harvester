use super::{
    GameWindow, Hotkey, Hotkeys, WindowCapture, WindowGesture, click_targets, dispatch_gesture,
    dispatch_next, gesture_target,
};
use crate::config::ClientAnchor;
use crate::imaging::Frame;
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    cell::Cell,
    ffi::c_void,
    mem, ptr,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{GetLastError, HWND},
    Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BeginPaint, DIB_RGB_COLORS, EndPaint, HDC,
        InvalidateRect, PAINTSTRUCT, SetDIBitsToDevice,
    },
    System::{
        LibraryLoader::GetModuleHandleW,
        Threading::{GetCurrentProcess, GetGuiResources},
    },
    UI::WindowsAndMessaging::{
        CREATESTRUCTW, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
        GWLP_USERDATA, GetWindowLongPtrW, GetWindowTextW, IsWindow, MSG, PM_REMOVE, PeekMessageW,
        PostQuitMessage, PostThreadMessageW, RegisterClassW, SW_SHOWNOACTIVATE, SWP_NOACTIVATE,
        SWP_NOMOVE, SWP_NOZORDER, SetWindowLongPtrW, SetWindowPos, ShowWindow, TranslateMessage,
        WM_CLOSE, WM_DESTROY, WM_HOTKEY, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
        WM_MOUSEWHEEL, WM_NCCREATE, WM_NCDESTROY, WM_PAINT, WM_PRINT, WM_PRINTCLIENT, WNDCLASSW,
        WS_CHILD, WS_EX_APPWINDOW, WS_POPUP,
    },
};

const FIXTURE_TITLE: &str = "Harvester SYNTHETIC Fixture - Esc closes";

struct State {
    info: BITMAPINFO,
    pixels: Vec<u8>,
    clouds: Vec<u8>,
    panel: Cell<bool>,
    down: Cell<bool>,
    clicks: Cell<usize>,
    last: Cell<[i32; 2]>,
    drag_moves: Cell<usize>,
    wheel_delta: Cell<i32>,
    wheel_point: Cell<[i32; 2]>,
    interactive: bool,
    stuck_next: bool,
    draws: Cell<usize>,
    last_lines: Cell<i32>,
}
impl State {
    fn draw(&self, dc: HDC) {
        let pixels = if self.panel.get() {
            &self.pixels
        } else {
            &self.clouds
        };
        self.draws.set(self.draws.get() + 1);
        // SAFETY: The initialized top-down DIB and its backing pixels live through this synchronous GDI call.
        let lines = unsafe {
            SetDIBitsToDevice(
                dc,
                0,
                0,
                self.info.bmiHeader.biWidth as u32,
                (-self.info.bmiHeader.biHeight) as u32,
                0,
                0,
                0,
                (-self.info.bmiHeader.biHeight) as u32,
                pixels.as_ptr().cast(),
                &self.info,
                DIB_RGB_COLORS,
            )
        };
        self.last_lines.set(lines);
    }
}

unsafe extern "system" fn procedure(h: HWND, m: u32, w: usize, l: isize) -> isize {
    if m == WM_NCCREATE {
        // SAFETY: Windows supplies a live CREATESTRUCTW containing our State pointer during creation.
        let create = unsafe { &*(l as *const CREATESTRUCTW) };
        unsafe {
            SetWindowLongPtrW(h, GWLP_USERDATA, create.lpCreateParams as isize);
        }
        // The default WM_NCCREATE handler below initializes the window's title.
    }
    // SAFETY: The pointer is installed only for this owned fixture and cleared before State is freed.
    let state = unsafe { (GetWindowLongPtrW(h, GWLP_USERDATA) as *const State).as_ref() };
    if let Some(state) = state {
        match m {
            WM_MOUSEMOVE if state.down.get() && w & 1 != 0 => {
                state.drag_moves.set(state.drag_moves.get() + 1);
                return 0;
            }
            WM_MOUSEWHEEL => {
                state
                    .wheel_delta
                    .set(state.wheel_delta.get() + (w >> 16) as u16 as i16 as i32);
                state.wheel_point.set([
                    (l as u16 as i16) as i32,
                    ((l as u32 >> 16) as u16 as i16) as i32,
                ]);
                state.panel.set(!state.panel.get());
                unsafe { InvalidateRect(h, ptr::null(), 0) };
                return 0;
            }
            WM_PRINT | WM_PRINTCLIENT => {
                state.draw(w as HDC);
                return 1;
            }
            WM_PAINT => {
                let mut paint: PAINTSTRUCT = unsafe { mem::zeroed() };
                // SAFETY: The PAINTSTRUCT is writable and EndPaint balances BeginPaint for this HWND.
                let dc = unsafe { BeginPaint(h, &mut paint) };
                state.draw(dc);
                unsafe {
                    EndPaint(h, &paint);
                }
                return 0;
            }
            WM_LBUTTONDOWN => {
                state.down.set(true);
                return 0;
            }
            WM_LBUTTONUP => {
                if state.down.replace(false) {
                    state.clicks.set(state.clicks.get() + 1);
                    state.last.set([
                        (l as u16 as i16) as i32,
                        ((l as u32 >> 16) as u16 as i16) as i32,
                    ]);
                    if !state.stuck_next {
                        state.panel.set(!state.panel.get());
                    }
                    unsafe {
                        InvalidateRect(h, ptr::null(), 0);
                    }
                }
                return 0;
            }
            WM_KEYDOWN if w == 0x1b => {
                unsafe {
                    DestroyWindow(h);
                }
                return 0;
            }
            WM_CLOSE => {
                unsafe {
                    DestroyWindow(h);
                }
                return 0;
            }
            WM_DESTROY if state.interactive => {
                unsafe {
                    PostQuitMessage(0);
                }
                return 0;
            }
            WM_NCDESTROY => unsafe {
                SetWindowLongPtrW(h, GWLP_USERDATA, 0);
            },
            _ => {}
        }
    }
    // SAFETY: Unhandled native window messages use the standard window procedure.
    unsafe { DefWindowProcW(h, m, w, l) }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}
struct Fixture {
    hwnd: HWND,
    state: Box<State>,
}
impl Fixture {
    fn new(frame: &Frame, interactive: bool) -> Result<Self> {
        let mut pixels = Vec::with_capacity(frame.width * frame.height * 4);
        for p in frame.bgr.as_chunks::<3>().0 {
            pixels.extend_from_slice(&[p[0], p[1], p[2], 0]);
        }
        let mut state = Box::new(State {
            info: BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: frame.width as i32,
                    biHeight: -(frame.height as i32),
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    ..Default::default()
                },
                bmiColors: [Default::default()],
            },
            clouds: vec![48; pixels.len()],
            pixels,
            panel: Cell::new(true),
            down: Cell::new(false),
            clicks: Cell::new(0),
            last: Cell::new([0; 2]),
            drag_moves: Cell::new(0),
            wheel_delta: Cell::new(0),
            wheel_point: Cell::new([0; 2]),
            interactive,
            stuck_next: interactive && std::env::var_os("COC_FIXTURE_STUCK_NEXT").is_some(),
            draws: Cell::new(0),
            last_lines: Cell::new(0),
        });
        // SAFETY: Null module name requests this executable's module handle.
        let module = unsafe { GetModuleHandleW(ptr::null()) };
        for name in ["HarvesterSyntheticFixture", "CROSVM_1", "subWin"] {
            let name = wide(name);
            let class = WNDCLASSW {
                lpfnWndProc: Some(procedure),
                hInstance: module,
                lpszClassName: name.as_ptr(),
                ..Default::default()
            };
            // SAFETY: Class strings live during registration and procedure remains executable for the process lifetime.
            let atom = unsafe { RegisterClassW(&class) };
            ensure!(
                atom != 0 || unsafe { GetLastError() } == 1410,
                "Register fixture class failed"
            );
        }
        let class = wide("HarvesterSyntheticFixture");
        let title = wide(FIXTURE_TITLE);
        let pointer = (&mut *state as *mut State).cast::<c_void>();
        // SAFETY: The boxed State address is stable until after the owned window is destroyed.
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_APPWINDOW,
                class.as_ptr(),
                title.as_ptr(),
                WS_POPUP,
                if interactive { 80 } else { -20000 },
                if interactive { 80 } else { -20000 },
                frame.width as i32,
                frame.height as i32,
                ptr::null_mut(),
                ptr::null_mut(),
                module,
                pointer,
            )
        };
        ensure!(!hwnd.is_null(), "Create synthetic fixture failed");
        let fixture = Self { hwnd, state };
        for name in ["subWin", "CROSVM_1"] {
            let class = wide(name);
            // SAFETY: Hidden child targets belong to our synthetic root and share its longer-lived State.
            let child = unsafe {
                CreateWindowExW(
                    0,
                    class.as_ptr(),
                    ptr::null(),
                    WS_CHILD,
                    0,
                    0,
                    frame.width as i32,
                    frame.height as i32,
                    hwnd,
                    ptr::null_mut(),
                    module,
                    pointer,
                )
            };
            ensure!(!child.is_null(), "Create synthetic child target failed");
        }
        Ok(fixture)
    }
    fn pump(&self) {
        // SAFETY: Only this thread's queue is dispatched; message storage remains writable through each call.
        unsafe {
            let mut message: MSG = mem::zeroed();
            while PeekMessageW(&mut message, ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        // SAFETY: Window destruction is synchronous on its owning thread and precedes dropping the boxed State.
        unsafe {
            if IsWindow(self.hwnd) != 0 {
                DestroyWindow(self.hwnd);
            }
        }
    }
}

#[cfg(test)]
pub(crate) fn with_battle_window(
    frame: &Frame,
    run: impl FnOnce(GameWindow) -> Result<()>,
) -> Result<usize> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{HWND_BOTTOM, SWP_NOSIZE, SWP_SHOWWINDOW};
    let mut fixture = Fixture::new(frame, false)?;
    fixture.state.stuck_next = true;
    // PrintWindow needs a rendered surface. Keep this test behind other windows.
    ensure!(
        unsafe {
            SetWindowPos(
                fixture.hwnd,
                HWND_BOTTOM,
                0,
                0,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOSIZE | SWP_SHOWWINDOW,
            )
        } != 0
    );
    let mut capture = WindowCapture::new(fixture.hwnd)?;
    let paint = Instant::now();
    loop {
        fixture.pump();
        if capture.frame()?.bgr == frame.bgr {
            break;
        }
        ensure!(
            paint.elapsed() < Duration::from_secs(2),
            "Battle fixture did not finish painting"
        );
        thread::sleep(Duration::from_millis(16));
    }
    run(GameWindow::from_hwnd(fixture.hwnd).context("Missing battle fixture window")?)?;
    fixture.pump();
    ensure!(
        !fixture.state.down.get(),
        "Placement left the mouse button down"
    );
    Ok(fixture.state.clicks.get())
}

#[cfg(test)]
pub(super) fn show_desktop_probe() -> Result<()> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{HWND_BOTTOM, SWP_SHOWWINDOW};

    let fixture = Fixture::new(&Frame::solid(160, 100, [31, 87, 143]), false)?;
    // Keep both test processes behind the user's applications without activating them.
    ensure!(
        unsafe {
            SetWindowPos(
                fixture.hwnd,
                HWND_BOTTOM,
                8,
                8,
                160,
                100,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )
        } != 0,
        "Could not show the desktop probe"
    );
    // Bound the lifetime even if the test runner is interrupted.
    let deadline = Instant::now() + Duration::from_secs(30);
    while Instant::now() < deadline && unsafe { IsWindow(fixture.hwnd) } != 0 {
        fixture.pump();
        thread::sleep(Duration::from_millis(3));
    }
    Ok(())
}

pub fn show() -> Result<()> {
    let relative = "tests/fixtures/screenshots/Screenshot 2026-11-14 082600.png";
    let path = crate::paths::asset_candidates(relative)
        .into_iter()
        .find(|path| path.is_file())
        .context("Synthetic fixture screenshot missing")?;
    let frame = Frame::load(&path)?;
    let frame = crate::imaging::resize_area(&frame, 960, 540);
    let fixture = Fixture::new(&frame, true)?;
    // SAFETY: Only our own fixture becomes visible, without changing foreground focus.
    unsafe {
        ShowWindow(fixture.hwnd, SW_SHOWNOACTIVATE);
    }
    println!(
        "SYNTHETIC fixture only. A click toggles the panel/cloud frame. Use Alt+F4 or Esc to close."
    );
    while unsafe { IsWindow(fixture.hwnd) } != 0 {
        fixture.pump();
        thread::sleep(Duration::from_millis(10));
    }
    Ok(())
}
fn key_event(keys: &Hotkeys, id: usize, active: &AtomicBool, expected: bool) -> Result<Hotkey> {
    // SAFETY: Posts only to our registered listener's private thread, never global keyboard input.
    ensure!(
        unsafe { PostThreadMessageW(keys.tid, WM_HOTKEY, id, 0) } != 0,
        "Post private test hotkey failed"
    );
    let start = Instant::now();
    loop {
        if let Some(event) = keys.try_recv() {
            ensure!(
                active.load(Ordering::SeqCst) == expected,
                "Hotkey state transition failed"
            );
            return Ok(event);
        }
        ensure!(
            start.elapsed() < Duration::from_secs(2),
            "Hotkey response timed out"
        );
        thread::sleep(Duration::from_millis(2));
    }
}

fn background_gestures(fixture: &Fixture, unrelated: &Fixture, game: GameWindow) -> Result<()> {
    ensure!(
        !super::game_focused(game),
        "Expected a background game fixture"
    );
    let size = [240, 160];
    let from = [45, 100];
    let to = [90, 60];
    let target = gesture_target(game, size, from)?;
    ensure!(
        target == click_targets(game.hwnd())[0],
        "Expected the CROSVM fixture child"
    );
    // Offset the child within the root to exercise full-frame coordinates -> local coordinates.
    ensure!(
        unsafe {
            SetWindowPos(
                target,
                ptr::null_mut(),
                15,
                20,
                180,
                120,
                SWP_NOZORDER | SWP_NOACTIVATE,
            )
        } != 0
    );
    let drag = WindowGesture::Drag {
        from,
        to,
        duration: Duration::from_millis(64),
    };
    ensure!(dispatch_gesture(game, target, size, drag, || true)?);
    fixture.pump();
    ensure!(
        fixture.state.drag_moves.get() == 4
            && fixture.state.last.get() == [75, 40]
            && !fixture.state.down.get(),
        "Background drag did not reach the child's local endpoint with the button released"
    );

    ensure!(dispatch_gesture(
        game,
        target,
        size,
        WindowGesture::Zoom {
            at: from,
            notches: -2
        },
        || true
    )?);
    fixture.pump();
    let [x, y, ..] = super::window_rect(game.hwnd())?;
    ensure!(
        fixture.state.wheel_delta.get() == -240
            && fixture.state.wheel_point.get() == [x + from[0], y + from[1]],
        "Zoom wheel messages did not carry the signed delta and screen point"
    );

    let checks = Cell::new(0);
    ensure!(!dispatch_gesture(game, target, size, drag, || {
        checks.set(checks.get() + 1);
        checks.get() <= 3
    })?);
    fixture.pump();
    ensure!(
        fixture.state.drag_moves.get() == 5
            && !fixture.state.down.get()
            && fixture.state.last.get() == [41, 70],
        "Cancelled drag did not release at its last delivered point"
    );
    let clicks = fixture.state.clicks.get();
    ensure!(dispatch_gesture(game, unrelated.hwnd, size, drag, || true).is_err());
    ensure!(dispatch_gesture(game, target, [239, 160], drag, || true).is_err());
    ensure!(
        dispatch_gesture(
            game,
            target,
            size,
            WindowGesture::Drag {
                from,
                to: [5, 5],
                duration: Duration::from_millis(64)
            },
            || true
        )
        .is_err()
    );
    fixture.pump();
    ensure!(
        fixture.state.clicks.get() == clicks
            && !fixture.state.down.get()
            && unrelated.state.clicks.get() == 0
            && unrelated.state.wheel_delta.get() == 0,
        "Invalid gestures delivered input to a window"
    );
    // Later click position checks use the original full-size child.
    ensure!(
        unsafe {
            SetWindowPos(
                target,
                ptr::null_mut(),
                0,
                0,
                240,
                160,
                SWP_NOZORDER | SWP_NOACTIVATE,
            )
        } != 0
    );
    Ok(())
}

pub fn selftest() -> Result<Value> {
    let mut checks = Vec::new();
    let mut frame = Frame::solid(240, 160, [31, 87, 143]);
    for y in 30..90 {
        for x in 40..170 {
            let i = (y * 240 + x) * 3;
            frame.bgr[i..i + 3].copy_from_slice(&[200, 111, 15]);
        }
    }
    let fixture = Fixture::new(&frame, false)?;
    let mut title = [0u16; 128];
    // SAFETY: The buffer is writable and the fixture owns this HWND.
    let length = unsafe { GetWindowTextW(fixture.hwnd, title.as_mut_ptr(), title.len() as i32) };
    ensure!(
        String::from_utf16_lossy(&title[..length as usize]) == FIXTURE_TITLE,
        "Synthetic fixture does not expose the title used by the search runner"
    );
    checks.push(json!({"id":"fixture_window_title","pass":true}));
    // SAFETY: Only the synthetic HWND is positioned onscreen without activation; offscreen clipping is not a virtual-desktop test.
    unsafe {
        ensure!(
            SetWindowPos(
                fixture.hwnd,
                ptr::null_mut(),
                80,
                80,
                0,
                0,
                SWP_NOACTIVATE | windows_sys::Win32::UI::WindowsAndMessaging::SWP_NOSIZE
            ) != 0,
            "Position synthetic fixture failed"
        );
        ShowWindow(fixture.hwnd, SW_SHOWNOACTIVATE);
    }
    fixture.pump();
    let draws_before = fixture.state.draws.get();
    let mut capture = WindowCapture::new(fixture.hwnd)?;
    let mut captured = capture.frame()?;
    let painting = Instant::now();
    while captured.bgr != frame.bgr && painting.elapsed() < Duration::from_secs(2) {
        fixture.pump();
        thread::sleep(Duration::from_millis(16));
        captured = capture.frame()?;
    }
    if let Some(path) = std::env::var_os("COC_SMOKE_CAPTURE") {
        captured.save(std::path::Path::new(&path))?;
    }
    let differing = captured
        .bgr
        .iter()
        .zip(&frame.bgr)
        .filter(|(a, b)| a != b)
        .count();
    ensure!(
        captured.bgr == frame.bgr,
        "Renderable synthetic PrintWindow pixels differ: {}x{}, {differing} channels, draws_before={draws_before}, draws={}, lines={}, actual first={:?}, expected first={:?}",
        captured.width,
        captured.height,
        fixture.state.draws.get(),
        fixture.state.last_lines.get(),
        &captured.bgr[..18],
        &frame.bgr[..18]
    );
    checks.push(json!({"id":"printwindow_renderable_exact_bgr","pass":true}));
    let game = GameWindow::from_hwnd(fixture.hwnd).context("Could not bind synthetic game")?;
    let targets = click_targets(fixture.hwnd);
    ensure!(
        targets.len() == 3 && targets[2] == fixture.hwnd,
        "Synthetic click target count/order differs"
    );
    for (index, target) in targets.iter().enumerate() {
        ensure!(
            super::is_click_target(fixture.hwnd, *target),
            "Target must belong to synthetic root"
        );
        ensure!(
            dispatch_next(
                game,
                *target,
                ClientAnchor {
                    point: [17, 23],
                    size: [frame.width as i32, frame.height as i32]
                },
                || true
            )?,
            "Synthetic posted click failed"
        );
        fixture.pump();
        ensure!(
            fixture.state.clicks.get() == index + 1 && fixture.state.last.get() == [17, 23],
            "Posted click/client conversion not received"
        );
    }
    checks
        .push(json!({"id":"child_order_posted_clicks_client_coordinates","pass":true,"targets":3}));
    let unrelated = Fixture::new(&frame, false)?;
    // SAFETY: Only our two synthetic HWNDs are positioned and shown without activation; no other window receives input.
    unsafe {
        SetWindowPos(
            fixture.hwnd,
            ptr::null_mut(),
            80,
            80,
            0,
            0,
            SWP_NOACTIVATE | windows_sys::Win32::UI::WindowsAndMessaging::SWP_NOSIZE,
        );
        ShowWindow(fixture.hwnd, SW_SHOWNOACTIVATE);
        SetWindowPos(
            unrelated.hwnd,
            ptr::null_mut(),
            80,
            80,
            0,
            0,
            SWP_NOACTIVATE | windows_sys::Win32::UI::WindowsAndMessaging::SWP_NOSIZE,
        );
        ShowWindow(unrelated.hwnd, SW_SHOWNOACTIVATE);
    }
    ensure!(
        GameWindow::from_title(FIXTURE_TITLE).is_err(),
        "An ambiguous title must require a fresh window selection"
    );
    fixture.state.panel.set(true);
    ensure!(
        capture.frame()?.bgr == frame.bgr,
        "Occluded synthetic PrintWindow pixels differ"
    );
    checks.push(json!({"id":"printwindow_own_window_occlusion_exact_bgr","pass":true}));
    ensure!(
        !super::is_click_target(fixture.hwnd, unrelated.hwnd),
        "Unrelated synthetic HWND accepted"
    );
    checks.push(json!({"id":"reject_stale_unrelated_click_target","pass":true}));
    let anchor = super::frame_anchor(game, [240, 160], [40, 50])?;
    unsafe {
        ShowWindow(
            fixture.hwnd,
            windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE,
        )
    };
    let before_click = fixture.state.clicks.get();
    ensure!(!dispatch_next(game, unrelated.hwnd, anchor, || true)?);
    let checks_at_delivery = Cell::new(0);
    ensure!(!dispatch_next(game, targets[0], anchor, || {
        checks_at_delivery.set(checks_at_delivery.get() + 1);
        checks_at_delivery.get() == 1
    })?);
    fixture.pump();
    ensure!(fixture.state.clicks.get() == before_click && unrelated.state.clicks.get() == 0);
    checks.push(json!({"id":"cancellation_and_unrelated_window_veto_before_delivery","pass":true}));
    background_gestures(&fixture, &unrelated, game)?;
    checks.push(json!({"id":"background_child_drag_zoom_cancel_and_stale_geometry","pass":true,"global_input_sent":false}));
    let before_click = fixture.state.clicks.get();
    // The other window has the same original title. Renaming the game after
    // binding must never retarget either capture or clicks to its namesake.
    ensure!(
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::SetWindowTextW(
                fixture.hwnd,
                wide("Renamed synthetic game").as_ptr(),
            )
        } != 0
    );
    ensure!(dispatch_next(game, targets[0], anchor, || true)?);
    ensure!(
        GameWindow::from_title(FIXTURE_TITLE)? == GameWindow::from_hwnd(unrelated.hwnd).unwrap()
    );
    fixture.pump();
    ensure!(
        fixture.state.clicks.get() == before_click + 1
            && fixture.state.last.get() == [40, 50]
            && unrelated.state.clicks.get() == 0
            && game.is_open()
    );
    ensure!(!dispatch_next(game, fixture.hwnd, anchor, || false)?);
    ensure!(
        unsafe {
            SetWindowPos(
                fixture.hwnd,
                ptr::null_mut(),
                130,
                100,
                480,
                320,
                SWP_NOZORDER | SWP_NOACTIVATE,
            )
        } != 0
    );
    ensure!(dispatch_next(game, fixture.hwnd, anchor, || true)?);
    fixture.pump();
    ensure!(
        fixture.state.clicks.get() == before_click + 2
            && fixture.state.last.get() == anchor.at_size([480, 320]).unwrap()
    );
    checks.push(json!({"id":"background_routing_and_move_resize_position","pass":true,"global_input_sent":false}));
    unsafe { ShowWindow(fixture.hwnd, SW_SHOWNOACTIVATE) };
    fixture.state.panel.set(true);
    // SAFETY: Resizes only this offscreen synthetic test window.
    ensure!(
        unsafe {
            SetWindowPos(
                fixture.hwnd,
                ptr::null_mut(),
                0,
                0,
                264,
                180,
                SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
            )
        } != 0,
        "Resize synthetic fixture failed"
    );
    let resized = capture.frame()?;
    ensure!(
        [resized.width, resized.height] == [264, 180],
        "Capture did not recreate resized DIB"
    );
    checks.push(json!({"id":"capture_reallocates_after_window_resize","pass":true}));
    drop(capture);
    // SAFETY: Current-process GUI resource count is a read-only diagnostic.
    let before = unsafe { GetGuiResources(GetCurrentProcess(), 0) };
    let mut peak = before;
    for _ in 0..32 {
        let mut c = WindowCapture::new(fixture.hwnd)?;
        let _ = c.frame()?;
        // SAFETY: Reads this process's resource count while the test capture still owns its DIB/DC.
        peak = peak.max(unsafe { GetGuiResources(GetCurrentProcess(), 0) });
    }
    let after = unsafe { GetGuiResources(GetCurrentProcess(), 0) };
    ensure!(
        peak > before && after <= before,
        "GDI handles leaked or query failed: before={before}, peak={peak}, after={after}"
    );
    checks.push(json!({"id":"capture_raii_no_gdi_handle_leak_32_cycles","pass":true,"before":before,"peak":peak,"after":after}));
    let active = Arc::new(AtomicBool::new(false));
    let quit = Arc::new(AtomicBool::new(false));
    let keys = Hotkeys::start(active.clone(), quit.clone())?;
    ensure!(
        key_event(&keys, 1, &active, true)? == Hotkey::F6,
        "F6 start failed"
    );
    ensure!(
        key_event(&keys, 1, &active, false)? == Hotkey::F6,
        "F6 pause failed"
    );
    ensure!(
        key_event(&keys, 2, &active, false)? == Hotkey::F7 && quit.load(Ordering::SeqCst),
        "F7 quit failed"
    );
    drop(keys);
    drop(Hotkeys::start(active, quit)?);
    checks.push(json!({"id":"registered_f6_f7_dispatch_and_unregister","pass":true,"global_input_sent":false}));
    let active = Arc::new(AtomicBool::new(true));
    let quit = Arc::new(AtomicBool::new(false));
    let keys = Hotkeys::start(active.clone(), quit.clone())?;
    // SAFETY: Stops only our listener thread, simulating a lost hotkey message loop without global input.
    ensure!(
        unsafe {
            PostThreadMessageW(
                keys.tid,
                windows_sys::Win32::UI::WindowsAndMessaging::WM_QUIT,
                0,
                0,
            )
        } != 0,
        "Stop private test listener failed"
    );
    let start = Instant::now();
    loop {
        if let Some(event) = keys.try_recv() {
            ensure!(
                event == Hotkey::Failed
                    && !active.load(Ordering::SeqCst)
                    && quit.load(Ordering::SeqCst),
                "Lost hotkey listener did not cancel search"
            );
            break;
        }
        ensure!(
            start.elapsed() < Duration::from_secs(2),
            "Lost listener cancellation timed out"
        );
        thread::sleep(Duration::from_millis(2));
    }
    drop(keys);
    checks.push(
        json!({"id":"lost_hotkey_listener_cancels_search","pass":true,"global_input_sent":false}),
    );
    let desktop = super::VirtualDesktop::new()?;
    let ids = desktop.live_ids()?;
    let count = desktop.count()?;
    let current = desktop.current_id()?;
    ensure!(
        count > 0
            && count as usize == ids.len()
            && ids.iter().collect::<std::collections::HashSet<_>>().len() == ids.len()
            && ids.contains(&current),
        "Live desktop COM enumeration inconsistent: GetCount={count}, GetDesktops={ids:?}, current={current:?}"
    );
    checks.push(
        json!({"id":"desktop_com_live_readonly_enumeration","pass":true,"desktops":ids.len()}),
    );
    // Explorer may not yet have persisted a newly created desktop. Hidden mode
    // resolves and moves windows through these live COM interfaces.
    let registry = match super::desktop::desktop_ids() {
        Ok((saved, active)) => json!({
            "desktops": saved.len(), "matches_live_ids": saved == ids, "matches_current": active == current
        }),
        Err(error) => json!({"error": error.to_string()}),
    };
    Ok(
        json!({"kind":"platform-summary","pass":true,"checks":checks,"desktop_registry":registry,"game_input_sent":false,"desktop_moves":0}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crosvm_parent_receives_taps_inside_offset_render_child() -> Result<()> {
        let fixture = Fixture::new(&Frame::solid(240, 160, [0; 3]), false)?;
        let windows = click_targets(fixture.hwnd);
        let (input, render) = (windows[0], windows[1]);
        assert_eq!(super::super::window_class(input), "CROSVM_1");
        assert_eq!(super::super::window_class(render), "subWin");
        // Reproduce the live GPG layout with two windows owned by this fixture.
        assert_eq!(
            unsafe { windows_sys::Win32::UI::WindowsAndMessaging::SetParent(render, input) },
            fixture.hwnd
        );
        assert_ne!(
            unsafe {
                SetWindowPos(
                    render,
                    ptr::null_mut(),
                    15,
                    20,
                    180,
                    120,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                )
            },
            0
        );
        let game = GameWindow::from_hwnd(input).unwrap();
        let size = [240, 160];
        let at = [80, 90];
        assert_eq!(click_targets(input), [input, render]);
        assert!(gesture_target(game, size, [5, 5]).is_err());
        let target = gesture_target(game, size, at)?;
        assert_eq!(target, input);
        for gesture in [
            WindowGesture::Tap(at),
            WindowGesture::QuickTap([95, 70]),
            WindowGesture::QuickTap(at),
        ] {
            assert!(dispatch_gesture(game, target, size, gesture, || true)?);
        }
        assert!(!dispatch_gesture(
            game,
            target,
            size,
            WindowGesture::QuickTap(at),
            || false
        )?);
        fixture.pump();
        assert_eq!(fixture.state.clicks.get(), 3);
        assert!(!fixture.state.down.get());
        assert_eq!(fixture.state.last.get(), at);
        Ok(())
    }

    #[test]
    fn native_fixture_paths() -> anyhow::Result<()> {
        let result = super::selftest()?;
        assert_eq!(result["pass"], true);
        Ok(())
    }
}
