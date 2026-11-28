use super::*;
use crate::{
    config::ClientAnchor,
    platform::{
        WindowCapture, WindowGesture, click_targets, dispatch_gesture, dispatch_next, fixture,
        gesture_target,
    },
};
use std::{
    os::windows::process::CommandExt,
    process::{Child, Command, Stdio},
    time::Instant,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowExW, GetForegroundWindow, GetWindowThreadProcessId, IsWindowVisible,
};

const PROBE: &str = "HARVESTER_TEST_DESKTOP_PROBE";
const TEST: &str = "platform::desktop::integration::hidden_game_stays_attached";

struct Probe(Child);

impl Probe {
    fn start() -> Result<Self> {
        Ok(Self(
            Command::new(std::env::current_exe()?)
                .args(["--exact", TEST, "--ignored"])
                .env(PROBE, "1")
                .creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW)
                .stdout(Stdio::null())
                .spawn()?,
        ))
    }

    fn window(&mut self) -> Result<GameWindow> {
        let class: Vec<_> = "HarvesterSyntheticFixture"
            .encode_utf16()
            .chain([0])
            .collect();
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let mut hwnd = ptr::null_mut();
            loop {
                hwnd = unsafe { FindWindowExW(ptr::null_mut(), hwnd, class.as_ptr(), ptr::null()) };
                if hwnd.is_null() {
                    break;
                }
                let mut owner = 0;
                unsafe { GetWindowThreadProcessId(hwnd, &mut owner) };
                if owner == self.0.id() && unsafe { IsWindowVisible(hwnd) } != 0 {
                    return GameWindow::from_hwnd(hwnd).context("Probe closed");
                }
            }
            ensure!(
                self.0.try_wait()?.is_none() && Instant::now() < deadline,
                "Probe did not open its window"
            );
            thread::sleep(Duration::from_millis(10));
        }
    }
}

impl Drop for Probe {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn top_level_windows() -> Result<Vec<GameWindow>> {
    unsafe extern "system" fn collect(hwnd: HWND, param: isize) -> i32 {
        if let Some(window) = GameWindow::from_hwnd(hwnd) {
            unsafe { &mut *(param as *mut Vec<GameWindow>) }.push(window);
        }
        1
    }
    let mut windows = Vec::new();
    ensure!(
        unsafe {
            EnumWindows(
                Some(collect),
                (&mut windows as *mut Vec<GameWindow>) as isize,
            )
        } != 0,
        "Window enumeration failed"
    );
    Ok(windows)
}

fn create_test_desktop(vd: &VirtualDesktop) -> Result<ComPtr> {
    // Retain the exact desktop created by this test. Its index may change if the user adds one.
    let create: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32 =
        unsafe { vmethod(vd.internal.p(), 11) };
    let mut created = ptr::null_mut();
    let hr = unsafe { create(vd.internal.p(), &mut created) };
    ensure!(
        hr >= 0 && !created.is_null(),
        "Could not create the test desktop: {hr:#x}"
    );
    Ok(ComPtr::new(created))
}

fn remove_test_desktop(vd: &VirtualDesktop, desktop: &ComPtr, origin: [u8; 16]) -> Result<()> {
    let id = VirtualDesktop::id(desktop)?;
    ensure!(
        vd.current_id()? != id,
        "The user switched to the test desktop; leaving it intact"
    );
    ensure!(
        !top_level_windows()?
            .iter()
            .any(|window| vd.window_desktop(*window).ok() == Some(id)),
        "The test desktop is occupied; leaving it intact"
    );
    let fallback = vd.find(origin)?;
    // IVirtualDesktopManagerInternal::RemoveDesktop is slot 13 on this interface IID.
    let remove: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut c_void) -> i32 =
        unsafe { vmethod(vd.internal.p(), 13) };
    let hr = unsafe { remove(vd.internal.p(), desktop.p(), fallback.p()) };
    ensure!(
        hr >= 0 && vd.find(id).is_err(),
        "Could not remove the test desktop: {hr:#x}"
    );
    Ok(())
}

fn expect_color(capture: &mut WindowCapture, color: [u8; 3]) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        let frame = capture.frame()?;
        let pixel = 3 * ((frame.height / 2) * frame.width + frame.width / 2);
        if frame.bgr[pixel..pixel + 3] == color {
            return Ok(());
        }
        ensure!(
            Instant::now() < deadline,
            "Expected {color:?}, captured {:?}",
            &frame.bgr[pixel..pixel + 3]
        );
        thread::sleep(Duration::from_millis(20));
    }
}

#[test]
#[ignore = "requires an interactive Explorer desktop other than Desktop 2"]
fn hidden_game_stays_attached() -> Result<()> {
    if std::env::var_os(PROBE).is_some() {
        return fixture::show_desktop_probe();
    }
    let vd = VirtualDesktop::new()?;
    let user_desktop = vd.current_id()?;
    let foreground = unsafe { GetForegroundWindow() };
    let mut controller_process = Probe::start()?;
    let mut game_process = Probe::start()?;
    let controller = controller_process.window()?;
    let game = game_process.window()?;
    let controller_origin = vd.window_desktop(controller)?;
    let game_origin = vd.window_desktop(game)?;
    ensure!(controller_origin == user_desktop && game_origin == user_desktop);
    let mut capture = WindowCapture::new(game.hwnd())?;
    expect_color(&mut capture, [31, 87, 143])?;

    let created = if vd.count()? == 1 {
        Some(create_test_desktop(&vd)?)
    } else {
        None
    };
    let verify = (|| -> Result<()> {
        let list = vd.desktop_list()?;
        let second = VirtualDesktop::id(list.get(1).context("Desktop 2 missing")?)?;
        let mut placement = GameDesktop::new(&vd, game);
        placement.hide()?;
        ensure!(vd.window_desktop(game)? == second && second != user_desktop);
        ensure!(
            vd.window_desktop(controller)? == controller_origin && vd.current_id()? == user_desktop
        );
        ensure!(
            unsafe { GetForegroundWindow() } == foreground,
            "Foreground window changed on hide"
        );
        expect_color(&mut capture, [31, 87, 143])?;

        // The receiver toggles its rendered color after a complete mouse down/up pair.
        let target = click_targets(game.hwnd())[0];
        ensure!(target != game.hwnd(), "Expected the fixture's render child");
        let anchor = ClientAnchor {
            point: [40, 50],
            size: [160, 100],
        };
        ensure!(dispatch_next(game, target, anchor, || true)?);
        expect_color(&mut capture, [48, 48, 48])?;
        let size = [160, 100];
        let from = [40, 75];
        ensure!(gesture_target(game, size, from)? == target);
        ensure!(dispatch_gesture(
            game,
            target,
            size,
            WindowGesture::Drag {
                from,
                to: [40, 20],
                duration: Duration::from_millis(300)
            },
            || true
        )?);
        expect_color(&mut capture, [31, 87, 143])?;
        ensure!(dispatch_gesture(
            game,
            target,
            size,
            WindowGesture::Zoom {
                at: from,
                notches: -1
            },
            || true
        )?);
        expect_color(&mut capture, [48, 48, 48])?;
        expect_color(&mut WindowCapture::new(controller.hwnd())?, [31, 87, 143])?;

        placement.restore()?;
        ensure!(vd.window_desktop(game)? == game_origin);
        ensure!(
            vd.window_desktop(controller)? == controller_origin && vd.current_id()? == user_desktop
        );
        ensure!(
            unsafe { GetForegroundWindow() } == foreground,
            "Foreground window changed on restore"
        );
        Ok(())
    })();
    // Close the test windows even if placement or capture failed before cleaning up the desktop.
    drop(game_process);
    drop(controller_process);
    if let Some(desktop) = created {
        remove_test_desktop(&vd, &desktop, user_desktop)?;
    }
    verify
}
