//! Sample the production renderer on the original Harvester session's 60 Hz clock.
//! Only session data is simulated. No sleeps, worker input, or global Windows changes.
use super::*;
use motion::Phase;
use paint::{Icon, Shape};
use std::time::Duration;

struct Session {
    _window: MessageWindow,
    _dir: tempfile::TempDir,
    fonts: Fonts,
    model: Dashboard,
    start: Instant,
}

impl Session {
    fn new() -> Result<Self> {
        let window = MessageWindow::new()?;
        let dir = tempfile::tempdir()?;
        let fonts = Fonts::new()?;
        let model = fixture(
            1,
            &fonts,
            &dir.path().join("config.json"),
            GameWindow::from_hwnd(window.0).unwrap(),
        );
        Ok(Self {
            _window: window,
            _dir: dir,
            fonts,
            model,
            start: Instant::now(),
        })
    }

    fn enter(&mut self, screen: u8, reduced: bool) {
        let m = &mut self.model;
        m.motion.reduced = reduced;
        let from = m.session_action();
        match screen {
            7 => {
                m.edit = Some(Field::Gold);
                m.edit_changed("1,275,000".into());
                m.edit_selection = (9, 9);
                m.edit_caret = true;
                m.motion.set_editor_at(true, self.start);
            }
            1 => {
                m.edit = None;
                m.exiting_edit = (!reduced).then_some(Field::Gold);
                m.edit_caret = false;
                m.motion.set_editor_at(false, self.start);
            }
            11 => {
                m.exiting_edit = None;
                m.fixture_session("Loading OCR", 0);
                m.motion.begin(Phase::Start, from, self.start);
            }
            2 => {
                m.fixture_session("Searching", 134);
                m.skips = 12;
                m.set_readings(817_200, 643_080);
                m.motion.begin(Phase::Running, from, self.start);
            }
            3 => {
                m.fixture_session("Match found", 138);
                m.set_readings(1_524_800, 1_168_300);
                m.note = "MATCH".into();
                m.motion.begin(Phase::Match, from, self.start);
            }
            12 => {
                m.stop_at(self.start);
                m.fixture_session("Stopped", 144);
            }
            _ => unreachable!(),
        }
    }

    fn at(&self, ms: u64) -> view::View {
        view::render_at(&self.model, self.start + Duration::from_millis(ms))
    }

    fn save(&self, dir: &Path, frame: u32, first: u32) -> Result<()> {
        let now = self.start + Duration::from_secs_f64(f64::from(frame - first) / 60.);
        let scene = view::render_at(&self.model, now);
        raster(&scene.shapes, &self.fonts, 2)?.save(dir.join(format!("{frame:03}.png")))?;
        Ok(())
    }
}

#[test]
fn the_editor_shade_leads_the_panel_and_input_follows_the_panel() -> Result<()> {
    let mut session = Session::new()?;
    session.enter(7, false);
    let layers = |v: &view::View| {
        v.shapes
            .iter()
            .filter_map(|shape| match shape {
                Shape::BeginOpacity(alpha) => Some(*alpha),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let panel_y = |v: &view::View| {
        v.shapes
            .iter()
            .find_map(|s| match s {
                Shape::Shadow(r, ..) if r.w == 302. && r.h == 160. => Some(r.y),
                _ => None,
            })
            .unwrap()
    };
    assert_eq!(layers(&session.at(30)), [0.25, 0.]);
    let opening = session.at(105);
    assert_eq!(layers(&opening), [0.875, 0.5]);
    assert_eq!(panel_y(&opening), 354.);
    assert_eq!(opening.hit(330., 466.), Some(Action::Save));
    assert_eq!(opening.hit(180., 456.), None);
    assert_eq!(session.at(180).hit(330., 466.), None);
    session.start += Duration::from_secs(1);
    session.enter(1, false);
    let closing = session.at(65);
    assert_eq!(layers(&closing), [0.5, 0.375]);
    assert_eq!(panel_y(&closing), 353.5);
    assert!(!closing.hits.iter().any(|(_, a)| *a == Action::Save));
    Ok(())
}

fn primary_width(v: &view::View) -> f32 {
    v.shapes
        .iter()
        .find_map(|s| match s {
            Shape::Gradient(r, ..) if r.y == 523. => Some(r.w),
            _ => None,
        })
        .unwrap()
}

fn minimum_right(v: &view::View) -> f32 {
    v.shapes
        .iter()
        .find_map(|s| match s {
            Shape::Label(r, text, ..) if text == "1,250,000" => Some(r.x + r.w),
            _ => None,
        })
        .unwrap()
}

#[test]
fn stop_reverses_an_interrupted_transition_from_the_same_pixels() -> Result<()> {
    for (screen, ms) in [
        (11, 25),
        (11, 115),
        (11, 180),
        (11, 250),
        (2, 25),
        (2, 150),
        (3, 35),
        (3, 116),
        (3, 200),
    ] {
        let mut s = Session::new()?;
        s.enter(screen, false);
        s.start += Duration::from_millis(ms);
        let before = raster(&s.at(0).shapes, &s.fonts, 1)?;
        s.model.stop_at(s.start);
        let after = raster(&s.at(0).shapes, &s.fonts, 1)?;
        assert!(before == after, "Stop changed screen {screen} at {ms}ms");
    }
    Ok(())
}

#[test]
fn stop_leaves_the_presented_match_once_while_the_worker_drains() -> Result<()> {
    let mut s = Session::new()?;
    s.enter(3, false);
    s.start += Duration::from_secs(1);
    let before = raster(&s.at(0).shapes, &s.fonts, 1)?;
    s.model.stop_at(s.start);
    assert!(raster(&s.at(0).shapes, &s.fonts, 1)? == before);
    s.model.stop_at(s.start + Duration::from_millis(25));
    let has = |v: &view::View, label: &str| {
        v.shapes
            .iter()
            .any(|shape| matches!(shape, Shape::Label(_, text, ..) if text == label))
    };
    for ms in [0, 17, 33, 50, 60, 109, 110, 219, 220, 800] {
        let v = s.at(ms);
        assert!(!v.hits.iter().any(|(_, a)| matches!(
            a,
            Action::Start
                | Action::Stop
                | Action::Edit(_)
                | Action::Select(_)
                | Action::Slider(_)
                | Action::AutoAttack
                | Action::AutoWalls
        )));
        assert_eq!(has(&v, "Match found"), ms < 110);
        assert_eq!(has(&v, "Resume search"), ms < 110);
        assert_eq!(has(&v, "Stopping…"), ms >= 110);
        assert_eq!(has(&v, "Stop"), ms < 60);
        if ms < 220 {
            let width = 258. + 146. * (ms as f32 / 220.).powi(2);
            assert!((primary_width(&v) - width).abs() < 0.001);
        }
        let checks = v
            .shapes
            .iter()
            .filter(|shape| matches!(shape, Shape::Icon(Icon::CheckCircleFill, r, _) if r.w == 15.))
            .count();
        assert_eq!(checks, if ms < 60 { 2 } else { 0 });
    }
    while s.model.busy() {
        s.model.update();
        std::thread::yield_now();
    }
    assert_eq!(primary_width(&s.at(110)), 294.5);
    assert_eq!(s.at(50).hit(110., 545.), None);
    assert_eq!(s.at(110).hit(110., 545.), Some(Action::Start));
    assert!(has(&s.at(220), "Start again"));
    Ok(())
}

#[test]
fn the_start_button_shrinks_before_stop_becomes_clickable() -> Result<()> {
    let mut session = Session::new()?;
    session.enter(11, false);
    let early = session.at(50);
    assert_eq!(early.hit(110., 545.), None);
    assert_eq!(early.hit(350., 545.), None);
    assert_eq!(early.hit(198., 291.), None);
    assert_eq!(early.hit(360., 333.), None);
    assert_eq!(minimum_right(&early), 388.);
    assert!(
        !early
            .shapes
            .iter()
            .any(|s| matches!(s, Shape::Icon(Icon::Clock | Icon::PencilSimple, ..)))
    );
    let half = session.at(110);
    assert_eq!(primary_width(&half), 276.25);
    assert_eq!(half.hit(110., 545.), Some(Action::Start));
    assert_eq!(half.hit(350., 545.), None);
    assert_eq!(
        half.shapes
            .iter()
            .filter(|s| matches!(s, Shape::Icon(Icon::LockSimple, ..)))
            .count(),
        2
    );
    assert_eq!(minimum_right(&session.at(125)), 415.125);
    assert_eq!(session.at(130).hit(350., 545.), None);
    assert_eq!(session.at(175).hit(350., 545.), Some(Action::Stop));
    assert_eq!(minimum_right(&session.at(200)), 419.);
    assert_eq!(primary_width(&session.at(220)), 258.);
    Ok(())
}

#[test]
fn readings_switch_as_pairs_and_met_checks_rise_in_order() -> Result<()> {
    let mut session = Session::new()?;
    let readings = |v: view::View| {
        v.shapes
            .into_iter()
            .filter_map(|s| match s {
                Shape::Label(r, text, ..) if r.y == 197. => Some(text),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let checks = |v: view::View| {
        v.shapes
            .into_iter()
            .filter_map(|s| match s {
                Shape::Icon(Icon::CheckCircleFill, r, color) if r.w == 15. => {
                    Some((r.x, r.y, color >> 24))
                }
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    session.enter(2, false);
    assert_eq!(readings(session.at(49)), ["—", "—"]);
    assert_eq!(readings(session.at(50)), ["—", "—"]);
    assert_eq!(readings(session.at(51)), ["817,200", "643,080"]);
    session.start += Duration::from_secs(1);
    session.enter(3, false);
    assert_eq!(readings(session.at(124)), ["817,200", "643,080"]);
    assert_eq!(readings(session.at(125)), ["1,524,800", "1,168,300"]);
    assert!(checks(session.at(50)).is_empty());
    assert_eq!(checks(session.at(100)).len(), 1);
    assert_eq!(checks(session.at(120))[0], (185., 205.375, 223));
    assert_eq!(checks(session.at(170))[1], (387., 205.375, 223));
    assert_eq!(
        checks(session.at(240)),
        [(185., 205., 255), (387., 205., 255)]
    );
    session.start += Duration::from_secs(1);
    session.enter(12, false);
    assert_eq!(session.at(0).hit(350., 545.), None);
    assert_eq!(checks(session.at(30)).len(), 2);
    assert!(checks(session.at(60)).is_empty());
    let half = session.at(110);
    assert!(
        !half
            .shapes
            .iter()
            .any(|s| matches!(s, Shape::Label(_, text, ..) if text == "Paused"))
    );
    assert!(
        half.shapes
            .iter()
            .any(|s| matches!(s, Shape::Icon(Icon::CheckCircleFill, r, _) if r.w == 20.))
    );
    assert_eq!(primary_width(&half), 294.5);
    assert_eq!(half.hit(350., 545.), None);
    assert_eq!(half.hit(110., 545.), Some(Action::Start));
    assert_eq!(session.at(220).hit(350., 545.), Some(Action::Start));
    assert_eq!(minimum_right(&session.at(220)), 388.);
    Ok(())
}

/// HARVESTER_MOTION_CAPTURE_DIR exports the moving frames at the original 872×1168.
/// Frame numbers are zero-based. Still holds can reuse the last settled frame.
#[test]
fn original_session_settles_to_the_reduced_motion_render() -> Result<()> {
    let export = std::env::var_os("HARVESTER_MOTION_CAPTURE_DIR").map(PathBuf::from);
    let mut full = Session::new()?;
    let mut reduced = Session::new()?;
    if let Some(dir) = &export {
        fs::create_dir_all(dir)?;
        full.save(dir, 0, 0)?;
    }
    let mut previous = 0;
    for (screen, first, last, duration) in [
        (7, 60, 71, 180),
        (1, 170, 178, 130),
        (11, 226, 240, 220),
        (2, 290, 296, 100),
        (3, 392, 407, 250),
        (12, 527, 541, 220),
    ] {
        if previous != 0
            && let Some(dir) = &export
        {
            full.save(dir, first - 1, previous)?;
        }
        for session in [&mut full, &mut reduced] {
            session.start += Duration::from_secs_f64(f64::from(first - previous) / 60.);
        }
        previous = first;
        full.enter(screen, false);
        reduced.enter(screen, true);
        if let Some(dir) = &export {
            for frame in first..=last {
                full.save(dir, frame, first)?;
            }
        }
        assert!(!reduced.model.motion.running(reduced.start));
        let end = full.start + Duration::from_millis(duration);
        assert!(full.model.motion.running(end - Duration::from_millis(1)));
        assert!(!full.model.motion.running(end));
        let a = full.at(duration);
        let b = reduced.at(0);
        assert_eq!(a.hits, b.hits, "screen {screen} settled hit regions");
        assert!(
            raster(&a.shapes, &full.fonts, 1)? == raster(&b.shapes, &reduced.fonts, 1)?,
            "screen {screen} differs from the reduced-motion render"
        );
        assert_eq!(
            full.model.cfg.min_gold, 1_250_000,
            "dismissed draft applied"
        );
    }
    Ok(())
}
