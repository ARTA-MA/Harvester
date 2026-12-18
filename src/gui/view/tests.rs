use super::*;
use anyhow::Result;
use harvester::config::Config;

fn model(tab: Tab) -> Result<Dashboard> {
    let mut model = Dashboard::new(
        Config::default(),
        "view-test-config-never-written.json".into(),
        super::super::paint::Fonts::new()?,
    );
    model.motion.reduced = true;
    model.tab = tab;
    model.motion.navigate(tab);
    Ok(model)
}

fn label(scene: &View, name: &str) -> Rect {
    scene
        .shapes
        .iter()
        .find_map(|shape| match shape {
            Shape::Label(rect, text, ..) if text == name => Some(*rect),
            _ => None,
        })
        .unwrap_or_else(|| panic!("Missing label {name:?}"))
}

fn assert_control(scene: &View, name: &str, expected: Option<Action>) {
    let rect = label(scene, name);
    assert_eq!(
        scene.hit(rect.x + rect.w / 2., rect.y + rect.h / 2.),
        expected,
        "{name}"
    );
}

#[test]
fn home_controls_have_separated_forty_four_pixel_tabs_and_sliders() -> Result<()> {
    let m = model(Tab::Home)?;
    let view = render(&m);
    for (tab, x) in Tab::ALL.into_iter().zip([20., 112., 223., 332.]) {
        for y in [44., 65., 87.] {
            assert_eq!(view.hit(x, y), Some(Action::Tab(tab)));
        }
        assert_eq!(view.hit(x, 88.), None);
    }
    for (field, y) in [(Field::Gold, 318.), (Field::Elixir, 372.)] {
        assert_eq!(view.hit(350., y + 29.), Some(Action::Edit(field)));
        for x in [TRACK_X, W / 2., TRACK_X + TRACK_W] {
            for offset in [30., 41., 53.] {
                assert_eq!(view.hit(x, y + offset), Some(Action::Slider(field)));
            }
        }
    }
    Ok(())
}

#[test]
fn first_run_disclosure_keeps_game_picker_accessible() -> Result<()> {
    let mut m = model(Tab::Settings)?;
    for expanded in [false, true] {
        m.limits_open = expanded;
        let scene = render(&m);
        assert_control(
            &scene,
            "Choose window",
            Some(Action::Select(Choice::Window)),
        );
        assert_control(&scene, "Automatic", Some(Action::Select(Choice::Backend)));
        assert_control(&scene, "Instant Replay", Some(Action::Replay));
        assert_control(&scene, "Automation and limits", Some(Action::Limits));
        if expanded {
            assert_eq!(scene.hit(210., 225.), Some(Action::Replay));
            for (field, y) in [
                (Field::AttackDelay, 409.),
                (Field::Skips, 453.),
                (Field::Timeout, 497.),
                (Field::PanelTimeout, 541.),
            ] {
                assert_eq!(scene.hit(350., y), Some(Action::Edit(field)));
            }
        } else {
            assert!(
                !scene
                    .hits
                    .iter()
                    .any(|(_, a)| matches!(a, Action::Edit(_) | Action::Progress))
            );
        }
    }
    Ok(())
}

#[test]
fn text_editor_keeps_exact_large_and_utf16_caret_positions() -> Result<()> {
    let mut m = model(Tab::Home)?;
    m.edit = Some(Field::Gold);
    m.motion.set_editor(true);
    for draft in ["9,999,999,999", "2515005", "1🟢2", "-100"] {
        m.edit_changed(draft.into());
        let scene = render(&m);
        let drawn = label(&scene, draft);
        let rect = edit_rect(&m);
        assert!(rect.contains(drawn.x, drawn.y + drawn.h / 2.));
        for (i, _) in draft.char_indices() {
            let prefix = &draft[..i];
            let x = drawn.x + measure(prefix, 16., SemiBold, 0.);
            assert_eq!(
                edit_index_at(&m, x),
                prefix.encode_utf16().count(),
                "{draft:?} at {i}"
            );
        }
        assert_eq!(
            edit_index_at(&m, rect.x + rect.w),
            draft.encode_utf16().count()
        );
    }
    Ok(())
}

#[test]
fn invalid_drafts_disable_save_without_changing_configuration() -> Result<()> {
    let mut m = model(Tab::Home)?;
    m.motion.set_editor(true);
    let original = m.cfg.as_json();
    for (field, invalid, valid) in [
        (Field::Gold, "-100", "9,999,999,999"),
        (Field::Elixir, "9223372036854775808", "0"),
        (Field::Skips, "", "0"),
        (Field::WallStorage, "101", "100"),
        (Field::AttackDelay, "5001", "5000"),
        (Field::Timeout, "NaN", "0.5"),
        (Field::PanelTimeout, "0", "20"),
    ] {
        m.edit = Some(field);
        for (draft, valid) in [(invalid, false), (valid, true)] {
            m.edit_changed(draft.into());
            assert_eq!(m.edit_error.is_none(), valid, "{field:?} {draft:?}");
            let scene = render(&m);
            assert_control(&scene, "Save", valid.then_some(Action::Save));
            assert_control(&scene, "Cancel", Some(Action::Dismiss));
            assert!(scene.hits.iter().all(|(_, a)| matches!(
                a,
                Action::Dismiss | Action::Save | Action::Minimize | Action::Close
            )));
            assert_eq!(m.cfg.as_json(), original);
        }
    }
    Ok(())
}

#[test]
fn visible_result_checks_require_each_resource_to_meet_its_threshold() -> Result<()> {
    let mut m = model(Tab::Home)?;
    m.fixture_session("Match found", 138);
    m.cfg.min_gold = 1_275_000;
    m.cfg.min_elixir = 1_000_000;
    for (gold, elixir, summary, gold_check, elixir_check) in [
        (
            1_275_000,
            1_000_000,
            "Both minimums met. View activity.",
            true,
            true,
        ),
        (
            1_524_800,
            999_999,
            "Gold minimum met. View activity.",
            true,
            false,
        ),
        (
            1_274_999,
            1_168_300,
            "Elixir minimum met. View activity.",
            false,
            true,
        ),
        (
            817_200,
            643_080,
            "Match found. View activity.",
            false,
            false,
        ),
    ] {
        m.gold = Some(gold);
        m.elixir = Some(elixir);
        let scene = render(&m);
        assert_control(&scene, summary, Some(Action::Tab(Tab::Activity)));
        for (amount, expected, left) in [(gold, gold_check, true), (elixir, elixir_check, false)] {
            let rect = label(&scene, &format_number(amount));
            let checked = scene.shapes.iter().any(|s| matches!(s, Shape::Icon(Icon::CheckCircleFill, icon, _) if (icon.x < W / 2.) == left && (rect.y..rect.y + rect.h).contains(&icon.y)));
            assert_eq!(checked, expected, "{amount} in {summary}");
        }
    }
    Ok(())
}

#[test]
fn active_and_paused_sessions_lock_settings_and_preserve_session_controls() -> Result<()> {
    let mut m = model(Tab::Home)?;
    m.fixture_session("Searching", 10);
    m.limits_open = true;
    for paused in [false, true] {
        if paused {
            m.start();
            m.note = "paused by user".into();
        }
        m.tab = Tab::Home;
        let home = render(&m);
        assert_control(
            &home,
            if paused {
                "Resume search"
            } else {
                "Pause search"
            },
            Some(Action::Start),
        );
        assert_control(&home, "Stop", Some(Action::Stop));
        if paused {
            assert_control(
                &home,
                "Stop the search to change your minimums.",
                Some(Action::Tab(Tab::Activity)),
            );
        }
        assert!(!home.hits.iter().any(|(_, a)| matches!(
            a,
            Action::Select(_)
                | Action::Slider(_)
                | Action::Edit(_)
                | Action::AutoAttack
                | Action::AutoWalls
        )));
        m.tab = Tab::Settings;
        let settings = render(&m);
        assert!(!settings.hits.iter().any(|(_, a)| matches!(
            a,
            Action::Select(_) | Action::Edit(_) | Action::Progress | Action::Test
        )));
        assert_control(&settings, "Instant Replay", Some(Action::Replay));
    }
    m.tab = Tab::Home;
    m.stop();
    let stopping = render(&m);
    assert!(
        !stopping
            .hits
            .iter()
            .any(|(_, a)| matches!(a, Action::Start | Action::Stop))
    );
    Ok(())
}
