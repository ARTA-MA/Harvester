use super::*;
use std::collections::VecDeque;
use std::path::Path;

struct Replay {
    frames: VecDeque<Frame>,
    taps: Vec<Point>,
}

impl HomeIo for Replay {
    fn frame(&mut self) -> Result<Frame> {
        self.frames
            .pop_front()
            .ok_or_else(|| anyhow::anyhow!("replay exhausted its captured frames"))
    }
    fn tap(&mut self, p: Point) -> Result<()> {
        self.taps.push(p);
        Ok(())
    }
    fn drag(&mut self, _: Point, _: Point, _: Duration) -> Result<()> {
        bail!("unexpected drag")
    }
    fn zoom(&mut self, _: Point, _: i16) -> Result<()> {
        bail!("unexpected zoom")
    }
    fn wait(&mut self, duration: Duration) -> Result<()> {
        // Exercise the same time-based portrait transitions in optimized builds.
        std::thread::sleep(duration);
        Ok(())
    }
    fn number(&mut self, _: &Frame) -> Result<Option<i64>> {
        bail!("unexpected number")
    }
    fn step(&mut self, _: &'static str) {}
}

pub(super) fn load(name: &str) -> Frame {
    Frame::load(
        &Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(format!("tests/fixtures/home/attack/{name}.png")),
    )
    .unwrap()
}

#[test]
fn potion_boosted_heroes_each_receive_a_card_tap_and_a_field_tap() -> Result<()> {
    let scout = fixture_crop("support/potion-roster", 270, 895);
    let sites = [[0.2, 0.4], [0.3, 0.4], [0.4, 0.4], [0.5, 0.4], [0.6, 0.4]];
    let mut replay = Replay {
        frames: VecDeque::from([load("result")]),
        taps: Vec::new(),
    };
    let mut session = AttackSession::default();
    support::prepare(&mut replay, &mut session, &scout)?;
    assert!(support::deploy_units(&mut replay, &mut session, &sites, scout)?.is_none());

    assert_eq!(replay.taps.len(), 8, "{:?}", replay.taps);
    for (i, x) in [602, 724, 844, 965].into_iter().enumerate() {
        let [card_x, card_y] = replay.taps[2 * i];
        assert!((card_x * 1920. - f64::from(x)).abs() < 6.);
        assert!((card_y * 1080. - 995.).abs() < 6.);
        assert_eq!(replay.taps[2 * i + 1], sites[i]);
    }
    Ok(())
}

struct WaveReplay {
    frame: Frame,
    taps: Vec<Point>,
    reads: Vec<usize>,
    modes: Vec<DropMode>,
    paced: bool,
    count: fn(&[Point]) -> i64,
}
impl HomeIo for WaveReplay {
    fn deployment_batch(&self, requested: usize) -> usize {
        if self.paced { 1 } else { requested }
    }
    fn drops(&mut self, points: &[Point], mode: DropMode) -> Result<()> {
        self.modes.push(mode);
        self.sequential_drops(points)
    }
    fn frame(&mut self) -> Result<Frame> {
        self.reads.push(self.taps.len());
        Ok(self.frame.clone())
    }
    fn number(&mut self, _: &Frame) -> Result<Option<i64>> {
        Ok(Some((self.count)(&self.taps)))
    }
    fn tap(&mut self, p: Point) -> Result<()> {
        self.taps.push(p);
        Ok(())
    }
    fn wait(&mut self, _: Duration) -> Result<()> {
        bail!("Unexpected deployment sleep")
    }
    fn zoom(&mut self, _: Point, _: i16) -> Result<()> {
        bail!("Unexpected zoom")
    }
    fn drag(&mut self, _: Point, _: Point, _: Duration) -> Result<()> {
        bail!("Unexpected drag")
    }
    fn step(&mut self, _: &'static str) {}
}

#[test]
fn troop_waves_reconcile_partial_bursts_and_verify_each_paced_drop() {
    let mut frame = load("battle-hud");
    for overlay in [
        fixture_crop("opponent", 0, 0),
        fixture_crop("selected", 280, 910),
    ] {
        for (dst, src) in frame.bgr.iter_mut().zip(overlay.bgr) {
            *dst = (*dst).max(src);
        }
    }
    let mut session = AttackSession {
        opponent: Some(opponent::Opponent::read(&frame).unwrap()),
        ..AttackSession::default()
    };
    let mut io = WaveReplay {
        frame: frame.clone(),
        taps: vec![],
        reads: vec![],
        modes: vec![],
        paced: false,
        count: |taps| match taps.len() {
            0 => 23,
            12 => 20,
            21 => 11,
            n => panic!("Unexpected read inside a burst at tap {n}"),
        },
    };
    let card = troops::available(&mut io, &frame, &[]).unwrap().unwrap();
    let points: Vec<_> = (0..12).map(|i| [0.2 + f64::from(i) * 0.03, 0.4]).collect();
    troops::deploy_wave(
        &mut io,
        &mut session,
        card,
        frame.clone(),
        11,
        "test",
        |_, _| Ok(points.clone()),
    )
    .unwrap();
    assert_eq!(&io.taps[..12], &points);
    assert_eq!(&io.taps[12..], &points[3..]);
    io.reads.dedup();
    assert_eq!(io.reads, [12, 21]);
    assert_eq!(io.modes, [DropMode::Batch, DropMode::Individual]);
    assert!(session.accepted && session.pending.is_none());
    io.paced = true;
    io.count = |taps| 23 - taps.len() as i64;
    io.taps.clear();
    io.reads.clear();
    troops::deploy_wave(
        &mut io,
        &mut session,
        card,
        frame.clone(),
        11,
        "paced",
        |_, _| Ok(points.clone()),
    )
    .unwrap();
    assert_eq!(io.taps, points);
    io.reads.dedup();
    assert_eq!(io.reads, (1..=12).collect::<Vec<_>>());

    io.taps.clear();
    io.modes.clear();
    io.count = |taps| 2 - taps.iter().filter(|p| p[0] >= 0.4).count() as i64;
    let mut remaining = card;
    remaining.count = 2;
    let sites = [[0.2, 0.4], [0.3, 0.4], [0.4, 0.4], [0.5, 0.4]];
    troops::deploy_wave(
        &mut io,
        &mut session,
        remaining,
        frame,
        0,
        "resumed",
        |_, _| Ok(sites.to_vec()),
    )
    .unwrap();
    assert_eq!(io.taps, sites);
    assert_eq!(
        io.modes,
        [
            DropMode::Individual,
            DropMode::Held,
            DropMode::Held,
            DropMode::Held
        ]
    );
    assert!(session.pending.is_none());
}

#[test]
fn totem_waves_keep_their_split_and_retry_only_unspent_casts() -> Result<()> {
    use support::SpellWave;
    let mut frame = load("battle-hud");
    let name = fixture_crop("opponent", 0, 0);
    for (dst, src) in frame.bgr.iter_mut().zip(name.bgr) {
        *dst = (*dst).max(src);
    }
    let roster = fixture_crop("support/roster", 297, 895);
    // Use the first Totem card and its selected top border.
    for y in 920..1080 {
        let row = (y * 1920 + 1030) * 3..(y * 1920 + 1140) * 3;
        frame.bgr[row.clone()].copy_from_slice(&roster.bgr[row]);
    }
    let border = (932 * 1920 + 1038) * 3..(932 * 1920 + 1128) * 3;
    frame.bgr[border].fill(255);
    let points: Vec<_> = (0..5).map(|i| [0.2 + f64::from(i) * 0.1, 0.4]).collect();
    for paced in [false, true] {
        let mut io = WaveReplay {
            frame: frame.clone(),
            taps: Vec::new(),
            reads: Vec::new(),
            modes: Vec::new(),
            paced,
            count: |taps| 5 - taps.len() as i64,
        };
        let mut session = AttackSession {
            opponent: Some(opponent::Opponent::read(&frame)?),
            ..Default::default()
        };
        let next = support::cast_totems(
            &mut io,
            &mut session,
            &points,
            SpellWave::First,
            frame.clone(),
        )?
        .unwrap();
        assert_eq!(io.taps, [points[0], points[2], points[4]]);
        support::cast_totems(&mut io, &mut session, &points, SpellWave::Second, next)?;
        assert_eq!(&io.taps[3..], &[points[1], points[3]]);
        io.reads.dedup();
        assert_eq!(
            io.reads,
            if paced {
                vec![1, 2, 3, 4, 5]
            } else {
                vec![3, 5]
            }
        );
        assert!(io.modes.iter().all(|mode| *mode == DropMode::Batch));

        if !paced {
            let mut session = AttackSession {
                opponent: Some(opponent::Opponent::read(&frame)?),
                ..Default::default()
            };
            io.taps.clear();
            io.modes.clear();
            io.count = |taps| match taps.len() {
                0 => 5,
                5 => 4,
                9 => 0,
                n => panic!("Unexpected count read after {n} casts"),
            };
            support::cast_totems(
                &mut io,
                &mut session,
                &points,
                SpellWave::All,
                frame.clone(),
            )?;
            assert_eq!(io.modes, [DropMode::Batch, DropMode::Individual]);
            assert_eq!(&io.taps[..5], &points);
            assert_eq!(&io.taps[5..], &points[1..]);
        }
    }
    Ok(())
}

#[test]
fn active_battle_keeps_qualified_name_across_effects_and_rejects_manual_skip() {
    let original = fixture_crop("opponent", 0, 0);
    let opponent = opponent::Opponent::read(&original).unwrap();
    opponent
        .verify(&fixture_crop("opponent-later", 0, 0))
        .unwrap();
    opponent
        .verify(&fixture_crop("opponent-later", 22, 10))
        .unwrap();
    assert!(
        opponent
            .verify(&fixture_crop("opponent-other", 0, 0))
            .is_err()
    );
}

#[test]
fn identifies_thin_gray_opponent_lettering() {
    let frame = fixture_crop("opponent-thin", 0, 0);
    let opponent = opponent::Opponent::read(&frame).unwrap();
    opponent.verify(&frame).unwrap();
    assert!(
        opponent
            .verify(&fixture_crop("opponent-other", 0, 0))
            .is_err()
    );
}

#[test]
fn short_name_matches_across_the_recorded_pan_in_a_restored_game_window() -> Result<()> {
    // Replay 1796836959231. Restoring the 1920x1080 game on this host used
    // a 1934x1094 window bitmap, which the runtime normalizes before matching.
    let restored = |f: &Frame| {
        let mut window = Frame::solid(f.width + 14, f.height + 14, [0; 3]);
        for (y, row) in f.bgr.chunks_exact(f.width * 3).enumerate() {
            let left = ((y + 7) * window.width + 7) * 3;
            window.bgr[left..left + row.len()].copy_from_slice(row);
        }
        window.normalize()
    };
    let before = fixture_crop("scout-name-before-pan", 0, 0);
    let after = fixture_crop("scout-name-after-pan", 0, 0);
    let opponent = opponent::Opponent::read(&restored(&before))?;
    opponent.verify(&restored(&after))?;
    let mut longer = after.clone();
    for y in 16..53 {
        let row = y * longer.width * 3;
        longer.bgr[row + 120 * 3..row + 156 * 3]
            .copy_from_slice(&after.bgr[row + 83 * 3..row + 119 * 3]);
    }
    assert!(
        opponent.verify(&restored(&longer)).is_err(),
        "name has a new suffix"
    );
    assert!(
        opponent
            .verify(&restored(&fixture_crop("opponent-other", 0, 0)))
            .is_err()
    );
    let scout = load("emoji-scout");
    let mut session = AttackSession::qualified(&scout)?;
    assert!(session.can_requalify_scout(&scout));
    assert!(!session.can_requalify_scout(&after), "no scouting controls");
    session.deployment_started = Some(Instant::now());
    assert!(
        !session.can_requalify_scout(&scout),
        "deployment has already started"
    );
    Ok(())
}

#[test]
fn qualifies_the_recorded_loot_with_an_emoji_only_opponent_name() -> Result<()> {
    use crate::ocr::{Backend, OcrEngine};
    let scout = load("emoji-scout");
    let (wide, narrow) = imaging::loot_crops(&scout)?.unwrap();
    assert_eq!(
        OcrEngine::new(Backend::Cpu)?.read_pair(&wide, &narrow)?,
        Some([1_455_188, 1_120_408])
    );
    let session = AttackSession::qualified(&scout)?;
    assert!(session.same_scout(&scout));

    // Exchange the two orange symbols. The loot, clan and scenery all agree.
    let mut changed = scout.clone();
    for y in 23..51 {
        let row = y * scout.width * 3;
        let first = row + 85 * 3;
        let last = row + 141 * 3;
        changed.bgr[first..first + 27 * 3].copy_from_slice(&scout.bgr[last..last + 27 * 3]);
        changed.bgr[last..last + 27 * 3].copy_from_slice(&scout.bgr[first..first + 27 * 3]);
    }
    assert!(!session.same_scout(&changed));

    for y in 22..52 {
        let row = y * changed.width * 3;
        changed.bgr[row + 82 * 3..row + 171 * 3].fill(0);
    }
    assert!(
        AttackSession::qualified(&changed).is_err(),
        "only the clan name remains"
    );
    let mut dimmed = scout;
    for channel in &mut dimmed.bgr {
        *channel /= 2;
    }
    session.verify_opponent(&dimmed)?;
    Ok(())
}

#[test]
fn posts_battle_find_match_and_army_confirmation_in_order() {
    let scout = Frame::load(
        &Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/screenshots/Screenshot 2026-11-14 082937.png"),
    )
    .unwrap();
    AttackSession::qualified(&scout).unwrap();
    let next = next_button(&scout).unwrap();
    let [next_x, next_y] = next.label;
    assert!((next_x * 1920. - 1814.).abs() < 6. && (next_y * 1080. - 808.).abs() < 6.);
    assert!(next.body[0] < next_x && next.body[1] > next_y);
    let mut replay = Replay {
        frames: VecDeque::from([
            load("home"),
            load("find-match"),
            load("find-match"),
            load("confirm-army"),
            load("confirm-army"),
            scout,
        ]),
        taps: Vec::new(),
    };
    matchmake(&mut replay).unwrap();
    assert_eq!(replay.taps.len(), 3);
    for (point, rect) in replay.taps.iter().zip([
        [5, 862, 192, 1071],
        [70, 675, 432, 810],
        [1475, 860, 1785, 963],
    ]) {
        let [x, y] = [(point[0] * 1920.) as i32, (point[1] * 1080.) as i32];
        assert!((rect[0]..rect[2]).contains(&x) && (rect[1]..rect[3]).contains(&y));
    }
}

#[test]
fn a_sliding_or_temporarily_obscured_match_button_must_settle_before_tapping() {
    let mut previous = None;
    for x in [0.06, 0.10, 0.14] {
        assert!(settled_screen(Some(MatchScreen::Find([x, 0.7])), &mut previous).is_none());
    }
    assert!(settled_screen(None, &mut previous).is_none());
    assert!(settled_screen(Some(MatchScreen::Find([0.14, 0.7])), &mut previous).is_none());
    assert!(matches!(
        settled_screen(Some(MatchScreen::Find([0.141, 0.7])), &mut previous),
        Some(MatchScreen::Find(_))
    ));
}

#[test]
fn waits_through_a_fading_battle_hud_without_sending_input() {
    let mut replay = Replay {
        frames: VecDeque::from([load("battle-hud"), load("result")]),
        taps: Vec::new(),
    };
    let mut session = AttackSession {
        accepted: true,
        opponent: Some(opponent::Opponent::read(&fixture_crop("opponent", 0, 0)).unwrap()),
        ..Default::default()
    };
    assert!(battle_hud(replay.frames.front().unwrap()));
    assert!(
        session
            .verify_opponent(replay.frames.front().unwrap())
            .is_err()
    );
    wait_for_results(&mut replay, &mut session).unwrap();
    assert!(replay.taps.is_empty());
}

#[test]
fn resumed_single_edge_monitors_only_the_deployed_hero_until_results() -> Result<()> {
    let mut battle = load("battle-hud");
    for overlay in [
        fixture_crop("opponent", 0, 0),
        fixture_crop("support/warden-siege", 410, 852),
    ] {
        for (dst, src) in battle.bgr.iter_mut().zip(overlay.bgr) {
            *dst = (*dst).max(src);
        }
    }
    let mut session = AttackSession {
        accepted: true,
        opponent: Some(opponent::Opponent::read(&battle)?),
        ..Default::default()
    };
    let mut replay = Replay {
        frames: VecDeque::new(),
        taps: Vec::new(),
    };
    let scout = fixture_crop("support/warden-scout", 410, 852);
    support::prepare(&mut replay, &mut session, &scout)?;
    // Use a grey version of the same deployed card for the initial cooldown.
    let mut grey = battle.clone();
    for y in 946..1040 {
        for x in 678..786 {
            let at = (y * grey.width + x) * 3;
            let shade = grey.bgr[at + 1];
            grey.bgr[at..at + 3].fill(shade);
        }
    }
    // All four heroes and the siege machine are already deployed.
    replay.frames = std::iter::repeat_n(grey.clone(), 6).collect();
    assert!(
        support::deploy_units(&mut replay, &mut session, &[[0.3, 0.5]], grey.clone())?.is_some()
    );
    assert!(replay.taps.is_empty());

    // Resume without a saved map. Only the Warden regains color.
    session.single_edge_complete = true;
    replay.frames = [
        grey.clone(),
        grey,
        battle.clone(),
        battle.clone(),
        battle,
        load("result"),
        load("result"),
        load("home"),
    ]
    .into();
    deploy_and_return(&mut replay, &mut session)?;
    assert_eq!(replay.taps.len(), 2, "{:?}", replay.taps);
    assert!((replay.taps[0][0] * 1920. - 735.).abs() < 8.);
    assert!(replay.taps[1][1] < 0.90);
    Ok(())
}

#[test]
fn fresh_and_resumed_sessions_require_the_expected_game_screen() {
    let home = load("home");
    let battle = load("battle-hud");
    let mut session = AttackSession::default();
    assert!(battle_view(&home, &session).is_none());
    assert!(battle_view(&battle, &session).is_none());
    session.accepted = true;
    assert!(matches!(
        battle_view(&battle, &session),
        Some(BattleView::Battle)
    ));
    assert!(battle_view(&home, &session).is_none());
    session.returning = true;
    let mut replay = Replay {
        frames: VecDeque::from([home]),
        taps: Vec::new(),
    };
    deploy_and_return(&mut replay, &mut session).unwrap();
    assert!(replay.taps.is_empty());
}

#[test]
fn resumes_on_actual_battle_results_and_verifies_village_after_return() {
    let result = load("result");
    assert!(battle_view(&result, &AttackSession::default()).is_none());
    let mut session = AttackSession {
        accepted: true,
        ..AttackSession::default()
    };
    let mut replay = Replay {
        frames: VecDeque::from([result.clone(), result, load("home")]),
        taps: Vec::new(),
    };
    deploy_and_return(&mut replay, &mut session).unwrap();
    assert_eq!(replay.taps.len(), 1);
    let [x, y] = replay.taps[0];
    assert!((830.0..1092.0).contains(&(x * 1920.)) && (866.0..999.0).contains(&(y * 1080.)));
}

#[test]
fn returning_does_not_click_a_result_button_that_has_already_disappeared() {
    let mut session = AttackSession {
        accepted: true,
        ..Default::default()
    };
    let mut replay = Replay {
        frames: VecDeque::from([
            load("result"),
            Frame::solid(1920, 1080, [0; 3]),
            load("home"),
        ]),
        taps: Vec::new(),
    };
    deploy_and_return(&mut replay, &mut session).unwrap();
    assert!(replay.taps.is_empty());
}

#[test]
fn returning_twice_records_one_battle_even_if_the_first_tap_is_interrupted() {
    struct Results {
        recorded: usize,
        taps: usize,
    }
    impl HomeIo for Results {
        fn record_result(&mut self) -> Result<()> {
            self.recorded += 1;
            Ok(())
        }
        fn tap(&mut self, _: Point) -> Result<()> {
            self.taps += 1;
            if self.taps == 1 {
                bail!("interrupted")
            };
            Ok(())
        }
        fn frame(&mut self) -> Result<Frame> {
            Ok(load(if self.taps < 3 { "result" } else { "home" }))
        }
        fn drag(&mut self, _: Point, _: Point, _: Duration) -> Result<()> {
            unreachable!()
        }
        fn zoom(&mut self, _: Point, _: i16) -> Result<()> {
            unreachable!()
        }
        fn wait(&mut self, _: Duration) -> Result<()> {
            Ok(())
        }
        fn number(&mut self, _: &Frame) -> Result<Option<i64>> {
            unreachable!()
        }
        fn step(&mut self, _: &'static str) {}
    }
    let mut io = Results {
        recorded: 0,
        taps: 0,
    };
    let mut session = AttackSession::default();
    assert!(return_to_village(&mut io, &mut session).is_err());
    return_to_village(&mut io, &mut session).unwrap();
    assert_eq!(io.recorded, 1);
    assert_eq!(io.taps, 3);
}

#[test]
fn dimmed_overlay_keeps_matching_opponent_and_rejects_another() {
    let original = fixture_crop("opponent", 0, 0);
    let opponent = opponent::Opponent::read(&original).unwrap();
    let dim = |src: &Frame| {
        let mut out = src.clone();
        for c in &mut out.bgr {
            *c = (u16::from(*c) * 55 / 100) as u8;
        }
        out
    };
    opponent
        .verify(&dim(&fixture_crop("opponent-later", 0, 0)))
        .unwrap();
    assert!(
        opponent
            .verify(&dim(&fixture_crop("opponent-other", 0, 0)))
            .is_err()
    );
}

#[test]
fn top_edge_loot_icons_never_fail_with_empty_crop() {
    // Place a gold-colored square at y=2 and an elixir-colored square below it.
    let mut frame = Frame::solid(1920, 1080, [0, 0, 0]);
    for y in 2..32 {
        for x in 40..70 {
            let i = (y * frame.width + x) * 3;
            frame.bgr[i..i + 3].copy_from_slice(&[30, 210, 250]); // HSV gold
        }
    }
    for y in 52..82 {
        for x in 40..70 {
            let i = (y * frame.width + x) * 3;
            frame.bgr[i..i + 3].copy_from_slice(&[230, 40, 230]); // HSV elixir
        }
    }
    let boxes = imaging::loot_boxes(&frame).expect("top-edge icons should produce clamped boxes");
    assert_eq!(boxes[0][1], 0);
    assert!(imaging::loot_crops(&frame).unwrap().is_some());
}
