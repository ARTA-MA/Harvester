//! Isolated Win32 fixtures. No game, recorder, personal settings or runtime worker is used.
mod timeline;

use super::*;
use harvester::{platform::GameWindow, statistics::Statistics};
use std::{fs, path::Path};

struct MessageWindow(HWND);
impl MessageWindow {
    fn new() -> Result<Self> {
        // A message-only window has an owner thread and class, but never appears on screen.
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                wide("STATIC").as_ptr(),
                wide("Clash of Clans").as_ptr(),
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
        ensure!(!hwnd.is_null(), "Could not create isolated message window");
        Ok(Self(hwnd))
    }
}
impl Drop for MessageWindow {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.0);
        }
    }
}

fn fixture(id: u8, fonts: &Fonts, file: &Path, game: GameWindow) -> Dashboard {
    let cfg = Config {
        min_gold: if matches!(id, 2 | 3 | 9 | 11 | 12 | 15 | 17 | 18) {
            1_275_000
        } else {
            1_250_000
        },
        min_elixir: 1_000_000,
        require: "both".into(),
        stay_visible: true,
        instant_replay: id == 4,
        window_title: "Clash of Clans".into(),
        auto_attack: id == 8,
        auto_wall_upgrades: id == 8,
        ..Config::default()
    };
    let mut m = Dashboard::new(cfg, file.to_owned(), fonts.clone());
    m.tab = match id {
        4 | 10 => Tab::Settings,
        5 => Tab::Statistics,
        6 => Tab::Activity,
        _ => Tab::Home,
    };
    m.motion = motion::Motion::new(m.tab);
    m.motion.reduced = true;
    if id != 10 {
        m.game = Some(game);
        m.status = "Ready".into();
    }
    match id {
        4 => m.cfg.stop_on_progress_base = false,
        2 | 9 => {
            if id == 2 {
                m.fixture_session("Searching", 134);
            } else {
                m.fixture_session("Paused", 136);
            }
            m.skips = 12;
            m.gold = Some(817_200);
            m.elixir = Some(643_080);
        }
        3 | 12 | 18 => {
            if id == 12 {
                m.fixture_session("Stopped", 144);
            } else {
                m.fixture_session("Match found", 138);
                m.note = "MATCH".into();
            }
            m.skips = 12;
            m.gold = Some(1_524_800);
            m.elixir = Some(1_168_300);
            if id == 18 {
                m.motion.reduced = false;
                m.motion.hold_before_checks();
            }
        }
        5 => {
            m.statistics = Statistics {
                gold: 126_485_200,
                elixir: 108_641_700,
                dark_elixir: 1_278_410,
                attacks: 147,
                active_ms: (18 * 60 + 42) * 60_000,
                ..Statistics::default()
            }
        }
        6 => {
            m.has_replays = true;
            m.history = [
                ("02:18", "Match found"),
                ("02:18", "Gold 1,524,800  ·  Elixir 1,168,300"),
                ("02:14", "Skipped base 12"),
                ("02:14", "Gold 817,200  ·  Elixir 643,080"),
                ("02:03", "Skipped base 11"),
                ("02:03", "Gold 547,610  ·  Elixir 933,400"),
                ("01:52", "Skipped base 10"),
                ("01:52", "Gold 388,040  ·  Elixir 528,100"),
            ]
            .into_iter()
            .map(|(a, b)| (a.to_owned(), b.to_owned()))
            .collect();
            for i in (1..10).rev() {
                m.history.push_back((
                    format!("{:02}:{:02}", i / 6, i % 6 * 10),
                    format!("Skipped base {i}"),
                ));
                m.history.push_back((
                    format!("{:02}:{:02}", i / 6, i % 6 * 10),
                    "Gold 400,000  ·  Elixir 800,000".into(),
                ));
            }
        }
        7 | 14 | 16 => {
            m.edit = Some(Field::Gold);
            m.edit_changed(if id == 14 { "-100" } else { "1,275,000" }.into());
            let len = m.edit_text.len();
            m.edit_selection = (len, len);
            m.edit_caret = true;
            m.motion.set_editor(true);
            if id == 16 {
                m.motion.press(Action::Save);
            }
        }
        11 => m.fixture_session("Loading OCR", 0),
        13 => m.focused = Some(Action::Slider(Field::Gold)),
        15 => m.saved = Some(Field::Gold),
        17 => m.motion.press(Action::Start),
        _ => {}
    }
    m
}

fn raster(shapes: &[paint::Shape], fonts: &Fonts, scale: u32) -> Result<image::RgbImage> {
    let (w, h) = (view::W as u32 * scale, view::H as u32 * scale);
    let mut bits = ptr::null_mut();
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w as i32,
            biHeight: -(h as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    };
    // Match the application's GDI raster target. Copy pixels before releasing the DIB.
    let rgb = unsafe {
        let dc = CreateCompatibleDC(ptr::null_mut());
        ensure!(!dc.is_null(), "Could not create offscreen HDC");
        let bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, ptr::null_mut(), 0);
        if bmp.is_null() {
            DeleteDC(dc);
            anyhow::bail!("Could not create test image");
        }
        let old = SelectObject(dc, bmp);
        paint::draw(dc, scale as f32, fonts, shapes);
        GdiFlush();
        let source = std::slice::from_raw_parts(bits.cast::<u8>(), (w * h * 4) as usize);
        let mut rgb = Vec::with_capacity((w * h * 3) as usize);
        for pixel in source.as_chunks::<4>().0 {
            rgb.extend([pixel[2], pixel[1], pixel[0]]);
        }
        SelectObject(dc, old);
        DeleteObject(bmp);
        DeleteDC(dc);
        rgb
    };
    image::RgbImage::from_raw(w, h, rgb)
        .ok_or_else(|| anyhow::anyhow!("Unexpected raster dimensions"))
}

#[test]
fn long_labels_show_ellipsis_inside_their_bounds() -> Result<()> {
    use paint::{Align, Rect, Shape, Weight};

    let fonts = Fonts::new()?;
    // Full-height H strokes make the short trailing dots distinct from clipping.
    let shapes = [
        Shape::Fill(Rect::new(0., 0., view::W, view::H), 0., 0xff000000),
        Shape::Label(
            Rect::new(100., 20., 120., 24.),
            "H".repeat(60),
            13.,
            Align::Left,
            0xffffffff,
            Weight::SemiBold,
            0.,
        ),
    ];
    for scale in [1, 2] {
        let image = raster(&shapes, &fonts, scale)?;
        let mut columns = vec![0u32; image.width() as usize];
        for (x, y, pixel) in image.enumerate_pixels() {
            if pixel[0] > 30 {
                assert!((100 * scale..220 * scale).contains(&x));
                assert!((20 * scale..44 * scale).contains(&y));
                columns[x as usize] += 1;
            }
        }
        let last_stem = columns
            .iter()
            .rposition(|&ink| ink >= 7 * scale)
            .expect("missing label text");
        let dots = columns[last_stem..]
            .windows(2)
            .filter(|pair| pair[0] == 0 && pair[1] > 0)
            .count();
        assert_eq!(dots, 3, "missing ellipsis at {scale}x");
    }
    Ok(())
}

#[test]
fn editor_artwork_follows_panel_opacity() -> Result<()> {
    use paint::{Art, Rect, Shape};

    let fonts = Fonts::new()?;
    let gold = |x| Shape::Art(Art::Gold, Rect::new(x, 8., 24., 24.));
    let shapes = [
        Shape::Fill(Rect::new(0., 0., view::W, view::H), 0., 0xff10141c),
        Shape::BeginOpacity(0.),
        gold(8.),
        Shape::EndOpacity,
        Shape::BeginOpacity(0.5),
        gold(40.),
        Shape::EndOpacity,
        gold(72.),
    ];
    for scale in [1, 2] {
        let image = raster(&shapes, &fonts, scale)?;
        let at = |x: u32| image.get_pixel(x * scale, 20 * scale).0;
        let (hidden, fading, visible) = (at(20), at(52), at(84));
        assert_eq!(hidden, [16, 20, 28]);
        assert!(visible[0] > 120);
        for channel in 0..3 {
            let midpoint = u8::midpoint(hidden[channel], visible[channel]);
            assert!(
                fading[channel].abs_diff(midpoint) <= 3,
                "{fading:?} at {scale}x"
            );
        }
    }
    Ok(())
}

/// A valid display list can still paint an empty path or invisible text on the GDI target.
fn check_pixels(id: u8, scale: u32, image: &image::RgbImage) {
    const INK: u32 = 0x0a2524;
    const TEAL: u32 = 0x52e7d1;
    const MUTED: u32 = 0xb4bfd0;
    const GOLD: u32 = 0xffd36e;
    const ELIXIR: u32 = 0xff85c7;
    const GOOD: u32 = 0x73e9a7;

    // Probe all physical pixels in each logical rectangle, including both rows of a 2x stroke.
    let count = |(x, y, w, h): (u32, u32, u32, u32), rgb: u32, tolerance: u8| {
        let [_, r, g, b] = rgb.to_be_bytes();
        let mut n = 0;
        for row in y * scale..(y + h) * scale {
            for col in x * scale..(x + w) * scale {
                let [red, green, blue] = image.get_pixel(col, row).0;
                if red.abs_diff(r) <= tolerance
                    && green.abs_diff(g) <= tolerance
                    && blue.abs_diff(b) <= tolerance
                {
                    n += 1;
                }
            }
        }
        n
    };
    let band = |name: &str, rect, rgb| {
        let n = count(rect, rgb, 5);
        let area = rect.2 * rect.3 * scale * scale;
        assert!(
            n * 100 >= area * 95,
            "screen {id:02} at {scale}x, {name} {rect:?} has {n}/{area} pixels near #{rgb:06x}"
        );
    };
    // Allow variation in font hinting. A solid block of the ink color also fails this check.
    let ink = |name: &str, rect, rgb, minimum: u32| {
        let n = count(rect, rgb, 36);
        let area = rect.2 * rect.3 * scale * scale;
        assert!(
            n >= minimum * scale * scale && n * 2 < area,
            "screen {id:02} at {scale}x, {name} {rect:?} has {n}/{area} ink pixels near #{rgb:06x}"
        );
    };

    match id {
        4 => {
            ink("Test OCR", (322, 238, 80, 25), TEAL, 45);
            band("replay on", (377, 211, 5, 5), TEAL);
            band("progress bases off", (391, 356, 5, 5), 0x424d60);
        }
        5 => {
            for (y, color) in [(217, GOLD), (295, ELIXIR), (373, 0xbea1ff)] {
                ink("statistics total", (220, y, 183, 30), color, 160);
            }
        }
        6 => {
            ink("match event", (140, 166, 170, 24), GOOD, 60);
            ink("gold reading", (140, 210, 93, 24), GOLD, 50);
            ink("elixir reading", (278, 210, 110, 24), ELIXIR, 50);
        }
        7 | 14 | 16 => {
            let (fill, label) = match id {
                14 => (0x374450, MUTED), // invalid, disabled
                16 => (0x27bfa8, INK),   // pressed
                _ => (TEAL, INK),
            };
            band("Save", (283, 471, 110, 3), fill);
            ink("Save", (310, 474, 58, 20), label, 35);
            band("dimmed primary action", (30, 545, 96, 2), 0x286863);
            if id == 14 {
                band("invalid amount", (150, 400, 235, 1), 0xff938e);
                ink("validation message", (134, 439, 266, 22), 0xffaaa4, 135);
            }
        }
        10 => {
            band("window picker", (190, 209, 170, 32), TEAL);
            ink("Choose window", (76, 213, 116, 24), INK, 95);
        }
        _ => {
            let locked = matches!(id, 2 | 3 | 9 | 11 | 18);
            let width = if locked { 234 } else { 380 };
            let (top, bottom) = if id == 17 {
                (0x35cbb4, 0x26bda7) // pressed
            } else {
                (0x65edd6, 0x45dbc5)
            };
            band("primary border", (28, 523, width, 1), 0x7af4e1);
            band("primary gradient top", (28, 527, width, 3), top);
            band("primary gradient bottom", (28, 561, width, 3), bottom);
            let text_x = if locked { 80 } else { 182 };
            ink("primary label", (text_x, 533, 118, 26), INK, 115);
            if locked {
                ink("Stop", (324, 533, 49, 25), 0xf3f6fc, 35);
                band("locked gold", (30, 358, 220, 2), 0xab8643);
                band("locked elixir", (30, 412, 165, 2), 0x985478);
            } else {
                // Sample both ends clear of the thumb. Each track must brighten horizontally.
                band("gold start", (30, 358, 16, 2), 0xdb982c);
                band("gold end", (235, 358, 16, 2), 0xfacc66);
                band("elixir start", (30, 412, 16, 2), 0xbb5b99);
                band("elixir end", (190, 412, 16, 2), 0xf781c2);
            }
            for (y, color) in [(358, GOLD), (412, ELIXIR)] {
                band("unfilled track", (302, y, 100, 2), 0x505d70);
                ink(
                    "minimum",
                    (310, y - 37, 107, 24),
                    if locked { MUTED } else { color },
                    65,
                );
            }
            if id == 13 {
                ink("keyboard focus", (254, 345, 28, 28), 0xa1f9ec, 40);
            }
            if id == 15 {
                ink("saved confirmation", (39, 487, 205, 24), GOOD, 85);
            }
            if matches!(id, 3 | 18) {
                for x in [185, 387] {
                    let n = count((x, 205, 15, 15), GOOD, 36);
                    assert!(
                        if id == 3 {
                            n >= 80 * scale * scale
                        } else {
                            n == 0
                        },
                        "screen {id:02} at {scale}x has {n} match check pixels at x={x}"
                    );
                }
            }
        }
    }
}

/// Set HARVESTER_UI_CAPTURE_DIR to keep the PNGs for external side-by-side comparisons.
#[test]
fn render_refined_screens() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let export = std::env::var_os("HARVESTER_UI_CAPTURE_DIR").map(PathBuf::from);
    if let Some(path) = &export {
        fs::create_dir_all(path)?;
    }
    let window = MessageWindow::new()?;
    let game = GameWindow::from_hwnd(window.0).unwrap();
    let fonts = Fonts::new()?;
    let mut fingerprints = std::collections::HashSet::new();
    for id in 1..=18 {
        let model = fixture(id, &fonts, &temp.path().join("config.json"), game);
        let scene = view::render(&model);
        let labels = scene
            .shapes
            .iter()
            .filter_map(|shape| match shape {
                paint::Shape::Label(_, text, ..) => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>();
        let signature = match id {
            1 => "Ready to search",
            2 => "Searching",
            3 => "Match found",
            4 => "Game and capture",
            5 => "Lifetime statistics",
            6 => "Session activity",
            7 => "You can enter more than 2,000,000.",
            8 => "Start session",
            9 => "Paused",
            10 => "Choose a game window",
            11 => "Preparing search",
            12 => "Session stopped",
            13 => "← / → adjust by 10,000. Enter edits the amount.",
            14 => "Enter zero or a positive whole number.",
            15 => "Minimum gold saved.",
            16 => "Minimum gold",
            17 => "Start search",
            18 => "Match found",
            _ => unreachable!(),
        };
        assert!(
            labels.contains(&signature),
            "screen {id} is missing its expected visible label: {signature}"
        );
        if id == 16 {
            assert_eq!(model.motion.highlight(Action::Save, Instant::now()).1, 1.);
        } else if id == 17 {
            assert_eq!(model.motion.highlight(Action::Start, Instant::now()).1, 1.);
        } else if id == 18 {
            assert_eq!(model.motion.checks(Instant::now()), (0., 0.));
        }
        for scale in [1, 2] {
            let image = raster(&scene.shapes, &fonts, scale)?;
            assert_eq!(image.dimensions(), (436 * scale, 584 * scale));
            let hash = image
                .as_raw()
                .iter()
                .fold(0u64, |h, &x| h.wrapping_mul(31).wrapping_add(x as u64));
            assert!(
                fingerprints.insert(hash),
                "duplicate screen {id} at scale {scale}"
            );
            if let Some(dir) = &export {
                let suffix = if scale == 1 { "" } else { "@2x" };
                image.save(dir.join(format!("{id:02}{suffix}.png")))?;
            }
            check_pixels(id, scale, &image);
        }
    }
    assert!(!temp.path().join("config.json").exists());
    Ok(())
}

#[test]
fn duplicate_window_titles_show_handles_first_and_save_the_original_title() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let file = temp.path().join("config.json");
    let mut model = Dashboard::new(Config::default(), file.clone(), Fonts::new()?);
    let windows = [
        MessageWindow::new()?,
        MessageWindow::new()?,
        MessageWindow::new()?,
    ];
    let title = "An unusually long game title ".repeat(5);
    for (window, label) in windows
        .iter()
        .zip([title.as_str(), title.as_str(), "Unique"])
    {
        model
            .windows
            .push((GameWindow::from_hwnd(window.0).unwrap(), label.into()));
    }
    model.open_picker(Choice::Window);
    let options = &model.popup.as_ref().unwrap().options;
    for (label, window) in options.iter().zip(&windows[..2]) {
        assert!(label.starts_with(&format!("{:#x} ", window.0 as usize)));
    }
    assert_eq!(options[2], "Unique");
    model.select(1);
    assert_eq!(model.game, GameWindow::from_hwnd(windows[1].0));
    assert_eq!(Config::load(&file)?.window_title, title);
    Ok(())
}

#[test]
fn amount_edit_validates_saves_and_cancels_in_isolation() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let file = temp.path().join("config.json");
    let hwnd = MessageWindow::new()?;
    let fonts = Fonts::new()?;
    let model = fixture(1, &fonts, &file, GameWindow::from_hwnd(hwnd.0).unwrap());
    let mut w = Window {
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
    w.begin_edit(hwnd.0, Field::Gold);
    assert!(!w.edit.is_null());
    assert_eq!(w.model.edit_selection, (0, 9));
    unsafe {
        SetWindowTextW(w.edit, wide("-100").as_ptr());
    }
    w.refresh_edit();
    assert_eq!(
        w.model.edit_error.as_deref(),
        Some("Enter zero or a positive whole number.")
    );
    assert!(!w.end_edit(true));
    assert!(!file.exists());
    assert_eq!(w.model.cfg.min_gold, 1_250_000);
    unsafe {
        SetWindowTextW(w.edit, wide("2,515,005").as_ptr());
    }
    w.refresh_edit();
    assert!(w.model.edit_error.is_none());
    assert!(w.end_edit(true));
    assert_eq!(w.model.saved, Some(Field::Gold));
    assert_eq!(Config::load(&file)?.min_gold, 2_515_005);
    assert!(w.edit.is_null());
    w.begin_edit(hwnd.0, Field::Gold);
    assert!(!w.edit.is_null());
    unsafe {
        SetWindowTextW(w.edit, wide("9223372036854775808").as_ptr());
    }
    w.refresh_edit();
    assert_eq!(
        w.model.edit_error.as_deref(),
        Some("Enter zero or a positive whole number.")
    );
    assert!(!w.end_edit(true));
    assert_eq!(Config::load(&file)?.min_gold, 2_515_005);
    w.begin_edit(hwnd.0, Field::Gold);
    unsafe {
        SetWindowTextW(w.edit, wide("9").as_ptr());
    }
    w.refresh_edit();
    assert!(w.end_edit(false));
    assert_eq!(Config::load(&file)?.min_gold, 2_515_005);
    assert!(w.edit.is_null());
    Ok(())
}

#[test]
fn slider_preserves_grab_offset_and_exact_value_on_click() {
    let mut grab = SliderGrab::new(280., 1_275_000);
    assert_eq!(grab.amount(280.), None);
    assert_eq!(grab.amount(285.), Some(1_300_000));
    assert_eq!(grab.amount(-20.), Some(0));
    assert_eq!(grab.amount(460.), Some(2_000_000));
    assert_eq!(
        SliderGrab::new(418., 2_500_000).amount(418.),
        Some(2_000_000)
    );
}

#[test]
fn editor_can_reverse_and_checks_follow_result() {
    use std::time::Duration;
    let mut motion = motion::Motion::new(Tab::Home);
    motion.reduced = false;
    let now = Instant::now();
    let at = |ms| now + Duration::from_millis(ms);
    motion.set_editor_at(true, now);
    assert_eq!(motion.editor(at(105)), 0.5);
    motion.set_editor_at(false, at(105));
    assert_eq!(motion.editor(at(105)), 0.5);
    assert_eq!(motion.editor(at(235)), 0.);
    motion.begin(motion::Phase::Match, SessionAction::Pause, at(235));
    assert_eq!(motion.checks(at(235)), (0., 0.));
    assert_eq!(motion.checks(at(235 + 240)), (1., 1.));
    motion.reduced = true;
    motion.set_editor(true);
    motion.matched();
    assert_eq!(motion.editor(Instant::now()), 1.);
    assert_eq!(motion.checks(Instant::now()), (1., 1.));
}
