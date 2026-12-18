use super::*;

struct InteractionMessageWindow(HWND);

impl Drop for InteractionMessageWindow {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.0);
        }
    }
}

// Keep edits, grabs and persisted settings private to each test.
fn window(tab: Tab) -> Result<(Window, InteractionMessageWindow, tempfile::TempDir)> {
    let hwnd = unsafe {
        CreateWindowExW(
            0,
            wide("STATIC").as_ptr(),
            wide("Interaction test").as_ptr(),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            ptr::null_mut(),
            GetModuleHandleW(ptr::null()),
            ptr::null(),
        )
    };
    ensure!(!hwnd.is_null(), "Could not create isolated test window");
    let hwnd = InteractionMessageWindow(hwnd);
    let dir = tempfile::tempdir()?;
    let fonts = Fonts::new()?;
    let mut model = Dashboard::new(
        Config::default(),
        dir.path().join("config.json"),
        fonts.clone(),
    );
    model.tab = tab;
    model.motion = motion::Motion::new(tab);
    model.motion.reduced = true;
    let window = Window {
        model,
        fonts,
        scale: 1.,
        edit: ptr::null_mut(),
        selection_anchor: None,
        blink_start: Instant::now(),
        grab: None,
        pressed: None,
        wheel_delta: 0,
        last_refresh: Instant::now(),
        fade_started: None,
        timer_ms: IDLE_MS,
    };
    Ok((window, hwnd, dir))
}

fn mouse_lparam(x: i16, y: i16) -> LPARAM {
    (((y as u16 as u32) << 16) | x as u16 as u32) as LPARAM
}

#[test]
fn editor_blocks_clicks_on_background_controls() -> Result<()> {
    let (mut w, hwnd, dir) = window(Tab::Home)?;
    w.begin_edit(hwnd.0, Field::Gold);
    for (x, y) in [(112, 65), (218, 359), (156, 456), (280, 545)] {
        let point = mouse_lparam(x, y);
        w.mouse_down(hwnd.0, point);
        assert_eq!(w.pressed, None);
        w.mouse_up(hwnd.0, point);
        assert_eq!(w.model.tab, Tab::Home);
        assert_eq!(w.model.edit, Some(Field::Gold));
        assert_eq!(w.model.dragged, None);
    }
    assert!(!dir.path().join("config.json").exists());
    w.key(hwnd.0, VK_ESCAPE);
    assert!(w.edit.is_null());
    Ok(())
}

#[test]
fn opening_and_closing_editor_clears_stale_focus() -> Result<()> {
    let (mut w, hwnd, _dir) = window(Tab::Home)?;
    w.model.focused = Some(Action::Edit(Field::Gold));
    w.begin_edit(hwnd.0, Field::Gold);
    assert!(!w.edit.is_null());
    assert_eq!(w.model.focused, None);
    assert!(w.end_edit(false));
    assert_eq!(w.model.focused, None);
    Ok(())
}

#[test]
fn editor_tab_order_visits_cancel_and_save_then_returns_to_text() -> Result<()> {
    let (mut w, hwnd, dir) = window(Tab::Home)?;
    w.begin_edit(hwnd.0, Field::Gold);
    for focus in [Some(Action::Dismiss), Some(Action::Save), None] {
        w.key(hwnd.0, VK_TAB);
        assert_eq!(w.model.focused, focus);
    }
    unsafe {
        SetWindowTextW(w.edit, wide("-1").as_ptr());
    }
    w.refresh_edit();
    for focus in [Some(Action::Dismiss), None] {
        w.key(hwnd.0, VK_TAB);
        assert_eq!(w.model.focused, focus);
    }
    w.key(hwnd.0, VK_RETURN);
    assert_eq!(w.model.edit, Some(Field::Gold));
    assert!(!dir.path().join("config.json").exists());
    w.key(hwnd.0, VK_ESCAPE);
    Ok(())
}

#[test]
fn mouse_pressing_slider_keeps_it_keyboard_focused() -> Result<()> {
    let (mut w, hwnd, dir) = window(Tab::Home)?;
    w.scale = 1.5;
    let point = mouse_lparam(327, 539);
    w.mouse_down(hwnd.0, point);
    assert_eq!(w.model.dragged, Some(Field::Gold));
    assert_eq!(w.model.cfg.min_gold, 1_000_000);
    let file = dir.path().join("config.json");
    assert!(!file.exists());
    w.mouse_up(hwnd.0, point);
    assert_eq!(w.model.focused, Some(Action::Slider(Field::Gold)));
    assert_eq!(w.model.dragged, None);
    assert_eq!(Config::load(&file)?.min_gold, 1_000_000);
    for (key, value) in [
        (VK_RIGHT, 1_010_000),
        (VK_LEFT, 1_000_000),
        (VK_HOME, 0),
        (VK_LEFT, 0),
        (VK_END, view::SLIDER_MAX),
        (VK_RIGHT, view::SLIDER_MAX),
    ] {
        w.key(hwnd.0, key);
        assert_eq!(w.model.cfg.min_gold, value);
        assert_eq!(Config::load(&file)?.min_gold, value);
    }
    w.key(hwnd.0, VK_RETURN);
    assert_eq!(w.model.edit, Some(Field::Gold));
    w.key(hwnd.0, VK_ESCAPE);
    Ok(())
}

#[test]
fn cancelled_grab_restores_exact_amount_without_saving() -> Result<()> {
    let (mut w, hwnd, dir) = window(Tab::Home)?;
    w.model.cfg.min_elixir = 1_275_005;
    for (message, key) in [
        (WM_CANCELMODE, 0),
        (WM_CAPTURECHANGED, 0),
        (WM_KEYDOWN, VK_ESCAPE),
    ] {
        w.mouse_down(hwnd.0, mouse_lparam(218, 413));
        assert_eq!(w.model.cfg.min_elixir, 1_000_000);
        w.handle(hwnd.0, message, key as WPARAM, 0);
        w.mouse_up(hwnd.0, mouse_lparam(-20, 413));
        assert_eq!(w.model.cfg.min_elixir, 1_275_005);
        assert_eq!(w.model.dragged, None);
        assert!(w.grab.is_none());
        assert!(!dir.path().join("config.json").exists());
    }
    Ok(())
}

fn wheel(w: &mut Window, hwnd: HWND, delta: i16) {
    w.handle(hwnd, WM_MOUSEWHEEL, (delta as u16 as WPARAM) << 16, 0);
}

#[test]
fn activity_scroll_accumulates_fractional_rows_and_reverses_at_bounds() -> Result<()> {
    let (mut w, hwnd, _dir) = window(Tab::Activity)?;
    w.model.history = (0..31)
        .map(|i| ("00:01".into(), format!("Skipped base {i}")))
        .collect();
    w.model.has_replays = true;
    let limit = w.model.activity_scroll_limit();
    assert_eq!(limit, 31 - 8);
    for (delta, expected) in [
        (20, 0),
        (-10, 0),
        (-20, 0),
        (-10, 1),
        (-240, 7),
        (-1200, limit),
        (-30, limit),
        (40, limit - 1),
        (120, limit - 4),
        (1200, 0),
        (-40, 1),
    ] {
        wheel(&mut w, hwnd.0, delta);
        assert_eq!(w.model.scroll, expected, "wheel delta {delta}");
    }
    for (key, expected) in [
        (VK_END, limit),
        (VK_UP, limit - 1),
        (VK_HOME, 0),
        (VK_DOWN, 1),
    ] {
        w.key(hwnd.0, key);
        assert_eq!(w.model.scroll, expected);
    }
    let first = w.model.history[w.model.scroll].clone();
    w.model.feedback("Paused", "Paused by user");
    assert_eq!(w.model.history[w.model.scroll], first);
    w.activate(hwnd.0, Action::Clear);
    wheel(&mut w, hwnd.0, -120);
    assert_eq!(w.model.scroll, 0);
    Ok(())
}

#[test]
fn scrolling_picker_moves_only_its_highlight_until_confirmed() -> Result<()> {
    let (mut w, hwnd, dir) = window(Tab::Settings)?;
    w.activate(hwnd.0, Action::Select(Choice::Backend));
    for (delta, expected) in [(30, 0), (-60, 0), (-60, 1), (-240, 2), (-75, 2), (120, 1)] {
        wheel(&mut w, hwnd.0, delta);
        assert_eq!(w.model.popup.as_ref().unwrap().highlighted, expected);
        assert_eq!(w.model.cfg.ocr_backend, "auto");
    }
    let config = dir.path().join("config.json");
    w.key(hwnd.0, VK_ESCAPE);
    assert!(!config.exists());
    w.activate(hwnd.0, Action::Select(Choice::Backend));
    wheel(&mut w, hwnd.0, -240);
    w.key(hwnd.0, VK_RETURN);
    assert_eq!(Config::load(&config)?.ocr_backend, "gpu");
    Ok(())
}

#[test]
fn pointer_press_can_be_cancelled_or_reentered_before_commit() -> Result<()> {
    let (mut w, hwnd, dir) = window(Tab::Home)?;
    let point = mouse_lparam(95, 456);
    let away = mouse_lparam(95, 480);
    let config = dir.path().join("config.json");
    for commit in [false, true] {
        w.mouse_down(hwnd.0, point);
        let pressed = |w: &Window| {
            w.model
                .motion
                .highlight(Action::AutoAttack, Instant::now())
                .1
        };
        assert_eq!(pressed(&w), 1.);
        w.handle(hwnd.0, WM_MOUSEMOVE, 0, away);
        assert_eq!(pressed(&w), 0.);
        if commit {
            w.handle(hwnd.0, WM_MOUSEMOVE, 0, point);
            assert_eq!(pressed(&w), 1.);
        }
        assert!(!config.exists());
        w.mouse_up(hwnd.0, if commit { point } else { away });
        assert_eq!(pressed(&w), 0.);
        assert_eq!(config.exists(), commit);
        assert_eq!(w.model.cfg.auto_attack, commit);
    }
    Ok(())
}

#[test]
fn session_shortcuts_cancel_pending_clicks_and_ignore_repeats() -> Result<()> {
    let (mut w, hwnd, dir) = window(Tab::Home)?;
    w.model.fixture_session("Searching", 42);
    let pause = mouse_lparam(110, 545);
    let repeat = 1 << 30;
    w.mouse_down(hwnd.0, pause);
    w.handle(hwnd.0, WM_KEYDOWN, VK_F6 as WPARAM, 0);
    assert_eq!(w.model.main_button(), "RESUME");
    w.mouse_up(hwnd.0, pause);
    w.handle(hwnd.0, WM_KEYDOWN, VK_F6 as WPARAM, repeat);
    assert_eq!(w.model.main_button(), "RESUME");
    w.model.focused = Some(Action::Start);
    for key in [VK_RETURN, VK_SPACE] {
        w.handle(hwnd.0, WM_KEYDOWN, key as WPARAM, 0);
        assert_eq!(w.model.main_button(), "PAUSE");
        w.handle(hwnd.0, WM_KEYDOWN, key as WPARAM, repeat);
        assert_eq!(w.model.main_button(), "PAUSE");
        w.handle(hwnd.0, WM_KEYDOWN, VK_F6 as WPARAM, 0);
    }
    w.mouse_down(hwnd.0, pause);
    w.handle(hwnd.0, WM_KEYDOWN, VK_F7 as WPARAM, 0);
    assert!(!w.pointer_active());
    w.mouse_up(hwnd.0, pause);
    w.handle(hwnd.0, WM_KEYDOWN, VK_F6 as WPARAM, 0);
    assert_eq!(w.model.main_button(), "STOPPING");
    assert!(!dir.path().join("config.json").exists());
    Ok(())
}

#[test]
fn releasing_pause_after_a_match_does_not_resume_or_restart() -> Result<()> {
    let (mut w, hwnd, dir) = window(Tab::Home)?;
    w.model.fixture_session("Searching", 42);
    let primary = mouse_lparam(110, 545);
    w.mouse_down(hwnd.0, primary);
    w.model.fixture_session("Match found", 43);
    w.mouse_up(hwnd.0, primary);
    assert_eq!(w.model.status, "Match found");
    assert_eq!(w.model.main_button(), "RESUME");
    w.mouse_down(hwnd.0, primary);
    w.mouse_up(hwnd.0, primary);
    assert_eq!(w.model.main_button(), "PAUSE");
    w.mouse_down(hwnd.0, primary);
    w.model.fixture_session("Stopped", 44);
    w.mouse_up(hwnd.0, primary);
    assert_eq!(w.model.tab, Tab::Home);
    assert_eq!(w.model.status, "Stopped");
    assert_eq!(w.model.main_button(), "START");
    assert!(!dir.path().join("config.json").exists());
    Ok(())
}

#[test]
fn an_outgoing_session_label_cannot_activate_the_next_action() -> Result<()> {
    use motion::Phase;
    // Freeze each transition on its first frame even if the test is preempted.
    let (mut w, hwnd, dir) = window(Tab::Home)?;
    w.model.motion.reduced = false;
    let primary = mouse_lparam(110, 545);
    for (phase, status, from, expected) in [
        (
            Phase::Start,
            "Loading OCR",
            SessionAction::Start,
            SessionAction::Pause,
        ),
        (
            Phase::Match,
            "Match found",
            SessionAction::Pause,
            SessionAction::Resume,
        ),
        (
            Phase::Stop,
            "Stopped",
            SessionAction::Resume,
            SessionAction::Start,
        ),
    ] {
        w.model.fixture_session(status, 42);
        let start = Instant::now() + std::time::Duration::from_secs(60);
        w.model.motion.begin(phase, from, start);
        for key in [VK_RETURN, VK_SPACE] {
            w.model.focused = Some(Action::Start);
            w.key(hwnd.0, key);
            assert_eq!(w.model.session_action(), expected);
            assert_eq!(w.model.status, status);
        }
        w.mouse_down(hwnd.0, primary);
        assert!(w.pressed.is_none());
        w.mouse_up(hwnd.0, primary);
        assert_eq!(w.model.session_action(), expected);
        assert_eq!(w.model.status, status);
        if phase == Phase::Start {
            w.handle(hwnd.0, WM_KEYDOWN, VK_F7 as WPARAM, 0);
            assert_eq!(w.model.session_action(), SessionAction::Stopping);
        }
    }
    assert!(!dir.path().join("config.json").exists());
    Ok(())
}

#[test]
fn dismissing_the_editor_does_not_expose_the_switch_under_the_fading_panel() -> Result<()> {
    let (mut w, hwnd, dir) = window(Tab::Home)?;
    w.begin_edit(hwnd.0, Field::Gold);
    w.model.motion.reduced = false;
    assert!(w.end_edit(false));
    let start = Instant::now() + std::time::Duration::from_secs(60);
    w.model.motion.set_editor_at(true, start);
    w.model
        .motion
        .set_editor_at(false, start + std::time::Duration::from_secs(1));
    let point = mouse_lparam(180, 456);
    w.mouse_down(hwnd.0, point);
    w.mouse_up(hwnd.0, point);
    assert!(!w.model.cfg.auto_attack);
    assert!(!dir.path().join("config.json").exists());
    Ok(())
}
