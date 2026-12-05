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
    fn wait(&mut self, _: Duration) -> Result<()> {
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
fn troop_waves_reconcile_partial_bursts_and_verify_each_paced_drop() {
    struct Battle {
        frame: Frame,
        taps: Vec<Point>,
        reads: Vec<usize>,
        paced: bool,
    }
    impl HomeIo for Battle {
        fn deployment_batch(&self, requested: usize) -> usize {
            if self.paced { 1 } else { requested }
        }
        fn frame(&mut self) -> Result<Frame> {
            self.reads.push(self.taps.len());
            Ok(self.frame.clone())
        }
        fn number(&mut self, _: &Frame) -> Result<Option<i64>> {
            if self.paced {
                return Ok(Some(23 - self.taps.len() as i64));
            }
            Ok(Some(match self.taps.len() {
                0 => 23,
                12 => 20, // The game accepted three of the first twelve.
                21 => 11,
                n => panic!("Unexpected read inside a burst at tap {n}"),
            }))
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
    let mut io = Battle {
        frame: frame.clone(),
        taps: vec![],
        reads: vec![],
        paced: false,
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
    assert!(session.accepted && session.pending.is_none());
    io.paced = true;
    io.taps.clear();
    io.reads.clear();
    troops::deploy_wave(&mut io, &mut session, card, frame, 11, "paced", |_, _| {
        Ok(points.clone())
    })
    .unwrap();
    assert_eq!(io.taps, points);
    io.reads.dedup();
    assert_eq!(io.reads, (1..=12).collect::<Vec<_>>());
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
fn posts_battle_find_match_and_army_confirmation_in_order() {
    let scout = Frame::load(
        &Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/screenshots/Screenshot 2026-11-14 082937.png"),
    )
    .unwrap();
    AttackSession::qualified(&scout).unwrap();
    let [next_x, next_y] = next_button(&scout).unwrap();
    assert!((next_x * 1920. - 1814.).abs() < 6. && (next_y * 1080. - 808.).abs() < 6.);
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
    let session = AttackSession {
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
    wait_for_results(&mut replay, &session).unwrap();
    assert!(replay.taps.is_empty());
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
