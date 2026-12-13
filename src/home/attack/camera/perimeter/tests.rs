use super::*;
use std::path::Path;

#[derive(Default)]
struct RecordedPan {
    frames: std::collections::VecDeque<Frame>,
    drags: Vec<Point>,
}

impl HomeIo for RecordedPan {
    fn frame(&mut self) -> Result<Frame> {
        self.frames
            .pop_front()
            .context("Unexpected capture after the recorded pan")
    }
    fn drag(&mut self, from: Point, to: Point, _: Duration) -> Result<()> {
        self.drags.push([to[0] - from[0], to[1] - from[1]]);
        Ok(())
    }
    fn wait(&mut self, _: Duration) -> Result<()> {
        Ok(())
    }
    fn step(&mut self, _: &'static str) {}
    fn tap(&mut self, _: Point) -> Result<()> {
        unreachable!()
    }
    fn zoom(&mut self, _: Point, _: i16) -> Result<()> {
        bail!("unexpected zoom while returning to a scouted view")
    }
    fn number(&mut self, _: &Frame) -> Result<Option<i64>> {
        unreachable!()
    }
}

#[test]
fn a_settled_scout_pan_waits_for_its_qualifying_name_on_the_same_frame() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/home/attack");
    let terrain = Frame::load(&root.join("return-pan/scout-lower.png"))?.normalize();
    let with_hud = |name: &str| -> Result<Frame> {
        let crop = Frame::load(&root.join(format!("{name}.png")))?;
        let mut f = terrain.clone();
        for (y, row) in crop.bgr.chunks_exact(crop.width * 3).enumerate() {
            let left = y * f.width * 3;
            f.bgr[left..left + row.len()].copy_from_slice(row);
        }
        Ok(f)
    };
    let opponent = Opponent::read(&with_hud("scout-name-before-pan")?)?;
    let wrong = with_hud("opponent-other")?;
    let after = with_hud("scout-name-after-pan")?;
    assert!(opponent.verify(&wrong).is_err());
    let mut io = RecordedPan {
        frames: [wrong.clone(), wrong.clone(), after].into(),
        ..Default::default()
    };
    let (verified, _, _) = settled_view(&mut io, Some(&opponent), |_| Ok([0.; 2]))?;
    opponent.verify(&verified)?;
    assert!(io.frames.is_empty() && io.drags.is_empty());
    io.frames = std::iter::repeat_n(wrong, 18).collect();
    assert!(
        settled_view(&mut io, Some(&opponent), |_| Ok([0.; 2]))
            .unwrap_err()
            .is::<crate::home::attack::OpponentMismatch>()
    );
    Ok(())
}

#[test]
fn battle_uses_the_scouted_sites_after_return_and_resume() -> Result<()> {
    // Replay 1796073723730. The first return reached the original lower view;
    // the next three drags in the log all targeted the same camera limit.
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/home/attack/return-pan");
    let read = |name: &str| {
        Frame::load(&root.join(format!("{name}.png")))
            .unwrap()
            .normalize()
    };
    let [start, lower, upper, battle_upper, returning, battle_lower] = [
        "start",
        "scout-lower",
        "scout-upper",
        "battle-upper",
        "returning",
        "battle-lower",
    ]
    .map(read);
    let mut io = RecordedPan {
        frames: [
            lower.clone(),
            lower,
            upper.clone(),
            upper,
            returning.clone(),
            battle_lower.clone(),
            battle_lower.clone(),
        ]
        .into(),
        ..Default::default()
    };
    let mut survey = Perimeter::survey(&start);
    let lower = survey.position(&mut io, Half::LowerLeft, start)?;
    let lower_sites = survey.points(&lower, Half::LowerLeft, 11, false)?;
    let lower_plan = survey.save_half(
        &lower,
        Half::LowerLeft,
        &[(11, false), (24, true), (5, false)],
    )?;
    let upper = survey.position(&mut io, Half::UpperRight, lower)?;
    let upper_plan = survey.save_half(
        &upper,
        Half::UpperRight,
        &[(12, false), (24, true), (5, false)],
    )?;
    assert_eq!(io.drags.len(), 2);
    let mut battle = BattleMap::new(lower_plan, upper_plan);
    {
        // Holding the 27.93s view reproduces the old corner veto. The complete
        // inward spell route is already visible at that camera position.
        let error = survey
            .half_visible(&returning, Half::LowerLeft)
            .unwrap_err();
        assert!(
            error.to_string().contains("outside the playable view"),
            "{error}"
        );
        let spells = battle.position(
            &mut io,
            Half::LowerLeft,
            returning,
            &[(24, true)],
            |_, _| bail!("unnecessary pan"),
        )?;
        assert_eq!(battle.points(&spells, Half::LowerLeft, 24, true)?.len(), 24);
        assert_eq!(io.drags.len(), 2);
    }
    // A dropped input still showing the opposite view cannot authorize the lower wave.
    let mut stuck = RecordedPan {
        frames: [battle_upper.clone(), battle_upper.clone()].into(),
        ..Default::default()
    };
    assert!(
        battle
            .position(
                &mut stuck,
                Half::LowerLeft,
                battle_upper.clone(),
                &[(11, false)],
                |_, _| Ok(false)
            )
            .is_err()
    );
    assert_eq!(stuck.drags.len(), 1);
    let blank = Frame::solid(battle_upper.width, battle_upper.height, [0; 3]);
    assert!(battle.points(&blank, Half::LowerLeft, 11, false).is_err());
    let arrived = battle.position(
        &mut io,
        Half::LowerLeft,
        battle_upper,
        &[(11, false)],
        |_, _| Ok(false),
    )?;
    assert_eq!(io.drags.len(), 3);
    assert!(io.drags[2][1] < 0.);
    let resumed = battle.position(&mut io, Half::LowerLeft, arrived, &[(11, false)], |_, _| {
        bail!("unnecessary pan after resume")
    })?;
    let actual = battle.points(&resumed, Half::LowerLeft, 11, false)?;
    assert_eq!(actual.len(), 11);
    for (p, expected) in actual.into_iter().zip(lower_sites) {
        assert!(clear_of_hud(p));
        assert!((p[0] - expected[0]).abs() <= 1. / 256.);
        assert!((p[1] - expected[1]).abs() <= 1. / 144.);
    }
    Ok(())
}

fn paving() -> Frame {
    Frame::load(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/home/attack/around-paving.png"),
    )
    .unwrap()
}

#[test]
fn six_sections_split_an_odd_army_and_place_spells_in_front() {
    // The six red sections in the user's diagram are from this captured base.
    // Only the perimeter strips are retained in the fixture.
    let frame = paving();
    let map = Perimeter::survey(&frame);
    let [nw, ne, se, sw] = map.levels().unwrap();
    let center = [
        (nw + se - ne - sw) / (4. * map.slope),
        (nw + ne + se + sw) / 4.,
    ];
    let mut combined = Vec::new();
    for (half, count) in [(Half::UpperRight, 12), (Half::LowerLeft, 11)] {
        let troop = map.points(&frame, half, count, false).unwrap();
        let spells = map.points(&frame, half, count, true).unwrap();
        assert_eq!(troop.len(), count);
        for (i, &[x, y]) in troop.iter().enumerate() {
            assert!(!combined.contains(&[x, y]), "Repeated site on {half:?}");
            combined.push([x, y]);
            let expected = match (half, i) {
                (Half::UpperRight, 0..3) => y + 4. / 3. * x - 0.704,
                (Half::UpperRight, 3..9) => y - 4. / 3. * x + 0.687,
                (Half::UpperRight, _) => y + 4. / 3. * x - 1.649,
                (Half::LowerLeft, 0..3) => y + 4. / 3. * x - 1.649,
                (Half::LowerLeft, 3..8) => y - 4. / 3. * x - 0.369,
                (Half::LowerLeft, _) => y + 4. / 3. * x - 0.704,
            };
            assert!(expected.abs() < 0.12, "{half:?} #{i} ({x},{y})");
            for (axis, outside) in [x, y].into_iter().enumerate() {
                let expected = outside + 0.36 * (center[axis] - outside);
                assert!(
                    (spells[i][axis] - expected).abs() < 1e-8,
                    "{half:?} site {i}"
                );
            }
            assert!(clear_of_hud([x, y]) && clear_of_hud(spells[i]));
        }
    }
    assert_eq!(combined.len(), 23);
}

#[test]
fn scouted_route_survives_troops_covering_its_ground() {
    let frame = paving();
    let map = Perimeter::survey(&frame);
    let half = Half::UpperRight;
    let route = map.points(&frame, half, 12, false).unwrap();
    let lower = map
        .save_half(&frame, Half::LowerLeft, &[(11, false)])
        .unwrap();
    let upper = map.save_half(&frame, half, &[(12, false)]).unwrap();
    let map = BattleMap::new(lower, upper);
    let mut deployed = frame;
    for &[x, y] in &route {
        let cx = (x * deployed.width as f64).round() as usize;
        let cy = (y * deployed.height as f64).round() as usize;
        for row in cy - 6..=cy + 6 {
            for col in cx - 6..=cx + 6 {
                let i = (row * deployed.width + col) * 3;
                deployed.bgr[i..i + 3].copy_from_slice(&[255, 15, 225]);
            }
        }
    }
    assert_eq!(map.points(&deployed, half, 12, false).unwrap(), route);
}

#[test]
fn camera_registration_measures_both_pan_directions_and_rejects_blank_views() {
    let original = thumbnail(
        &Frame::load(
            &Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures/screenshots/Screenshot 2026-11-14 082937.png"),
        )
        .unwrap(),
    );
    for (dx, dy) in [(-28_i32, 17_i32), (32, -21), (-3, -57)] {
        let mut shifted = Frame::solid(original.width, original.height, [0; 3]);
        for y in 0..original.height as i32 {
            for x in 0..original.width as i32 {
                let xx = x + dx;
                let yy = y + dy;
                if xx < 0 || yy < 0 || xx >= original.width as i32 || yy >= original.height as i32 {
                    continue;
                }
                let src = (y as usize * original.width + x as usize) * 3;
                let dst = (yy as usize * original.width + xx as usize) * 3;
                shifted.bgr[dst..dst + 3].copy_from_slice(&original.bgr[src..src + 3]);
            }
        }
        let offset = translation(&original, &shifted).unwrap();
        assert_eq!((offset[0] * original.width as f64).round() as i32, dx);
        assert_eq!((offset[1] * original.height as f64).round() as i32, dy);
    }
    assert!(
        translation(
            &original,
            &Frame::solid(original.width, original.height, [65; 3])
        )
        .is_err()
    );
}

#[test]
fn registers_the_return_pan_after_the_first_troop_wave() {
    // Clean game views at 27.33s and 29.90s in replay 1796072073528.
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/home/attack");
    let upper = Frame::load(&root.join("battle-pan-upper.png")).unwrap();
    let lower = Frame::load(&root.join("battle-pan-lower.png")).unwrap();
    for (before, after, dy) in [(&upper, &lower, -55.), (&lower, &upper, 55.)] {
        let offset = translation(before, after).unwrap();
        assert_eq!(offset, [0., dy / after.height as f64]);
    }
}

#[test]
fn incomplete_sections_still_deploy_on_verified_sites_in_the_requested_half() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/home/attack");
    for name in ["dark-upper-right", "background-scout"] {
        let frame = Frame::load(&root.join(format!("{name}.png"))).unwrap();
        let map = Perimeter::survey(&frame);
        for (half, count) in [(Half::UpperRight, 12), (Half::LowerLeft, 11)] {
            let points = map.points(&frame, half, count, false).unwrap();
            assert_eq!(points.len(), count);
            assert!(points.iter().all(|p| clear_of_hud(*p)));
            assert!(
                points
                    .iter()
                    .all(|p| map.sites.iter().flatten().any(|s| s.world == *p))
            );
            assert!(points.windows(2).any(|pair| pair[0] != pair[1]));
        }
    }
}

#[test]
fn lower_view_of_separated_buildings_requires_a_pan_before_upper_drops() {
    let load = |name: &str| {
        Frame::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join(format!(
            "tests/fixtures/home/attack/split-progress-{name}.png"
        )))
        .unwrap()
        .normalize()
    };
    let first = load("start");
    let lower = load("lower");
    let mut map = Perimeter::survey(&first);
    map.receive(&lower).unwrap();
    let corner = map.corner_on_screen(map.offset, Half::UpperRight).unwrap();
    assert!(corner[1] < 0., "upper corner {corner:?}");
    assert!(map.half_visible(&lower, Half::UpperRight).is_err());
    map.half_visible(&lower, Half::LowerLeft).unwrap();
    let drag = map.pan_delta(Half::UpperRight);
    assert!(
        drag[1] > 0.15 && drag[0].abs() < 0.05,
        "camera drag {drag:?}"
    );
    // Replay a camera that obeys the requested drag. Only pixels available in
    // the recorded starting view are revealed; the battle controls stay fixed.
    struct Camera {
        source: Frame,
        view: Frame,
        offset: Point,
        drags: Vec<Point>,
    }
    impl HomeIo for Camera {
        fn frame(&mut self) -> Result<Frame> {
            Ok(self.view.clone())
        }
        fn drag(&mut self, from: Point, to: Point, _: Duration) -> Result<()> {
            let d = [to[0] - from[0], to[1] - from[1]];
            self.drags.push(d);
            self.offset = [self.offset[0] + d[0], self.offset[1] + d[1]];
            let (w, h) = (self.source.width, self.source.height);
            let (dx, dy) = (
                (self.offset[0] * w as f64).round() as isize,
                (self.offset[1] * h as f64).round() as isize,
            );
            let mut shifted = Frame::solid(w, h, [0; 3]);
            for y in 0..h {
                let src_y = y as isize - dy;
                if (0..h as isize).contains(&src_y) {
                    let left = dx.max(0) as usize;
                    let right = (w as isize + dx).min(w as isize) as usize;
                    let start = (src_y as usize * w + (left as isize - dx) as usize) * 3;
                    shifted.bgr[(y * w + left) * 3..(y * w + right) * 3]
                        .copy_from_slice(&self.source.bgr[start..start + (right - left) * 3]);
                }
                if y > h * 72 / 100 {
                    let range = (y * w) * 3..(y * w + w / 5) * 3;
                    shifted.bgr[range.clone()].copy_from_slice(&self.view.bgr[range]);
                }
            }
            self.view = shifted;
            Ok(())
        }
        fn wait(&mut self, _: Duration) -> Result<()> {
            Ok(())
        }
        fn tap(&mut self, _: Point) -> Result<()> {
            unreachable!()
        }
        fn zoom(&mut self, _: Point, _: i16) -> Result<()> {
            unreachable!()
        }
        fn number(&mut self, _: &Frame) -> Result<Option<i64>> {
            unreachable!()
        }
        fn step(&mut self, _: &'static str) {}
    }
    let mut camera = Camera {
        source: first,
        view: lower.clone(),
        offset: map.offset,
        drags: vec![],
    };
    let upper = map.position(&mut camera, Half::UpperRight, lower).unwrap();
    assert!(camera.drags.iter().any(|d| d[1] > 0.1));
    let upper_drops = map.points(&upper, Half::UpperRight, 12, false).unwrap();
    assert_eq!(upper_drops.len(), 12);
    assert!(upper_drops.iter().all(|p| clear_of_hud(*p)));
}

struct ProbeReplay {
    shown: Frame,
    taps: Vec<Point>,
}
impl HomeIo for ProbeReplay {
    fn frame(&mut self) -> Result<Frame> {
        Ok(self.shown.clone())
    }
    fn tap(&mut self, at: Point) -> Result<()> {
        self.taps.push(at);
        Ok(())
    }
    fn wait(&mut self, _: Duration) -> Result<()> {
        Ok(())
    }
    fn number(&mut self, _: &Frame) -> Result<Option<i64>> {
        Ok(Some(23))
    }
    fn step(&mut self, _: &'static str) {}
    fn drag(&mut self, _: Point, _: Point, _: Duration) -> Result<()> {
        anyhow::bail!("unexpected drag")
    }
    fn zoom(&mut self, _: Point, _: i16) -> Result<()> {
        anyhow::bail!("unexpected zoom")
    }
}

// Simulate the game's first visible border on the same terrain after the HUD tap.
fn border_frames(mut hidden: Frame) -> (Frame, Frame) {
    for y in 270..710 {
        for x in 530..1050 {
            let at = (hidden.width * y + x) * 3;
            hidden.bgr[at..at + 3].copy_from_slice(&[50, 150, 100]);
        }
    }
    let mut shown = hidden.clone();
    for x in 535..1045 {
        let line = 690 - (x - 530) * 3 / 4;
        for y in line - 1..line + 30 {
            let at = (shown.width * y + x) * 3;
            let color = if y <= line + 1 {
                [40, 70, 170]
            } else {
                [45, 135, 116]
            };
            shown.bgr[at..at + 3].copy_from_slice(&color);
        }
    }
    (hidden, shown)
}

fn check_probe(hidden: Frame, shown: Frame) -> Result<()> {
    let mut io = ProbeReplay {
        shown,
        taps: Vec::new(),
    };
    let opponent = Opponent::read(&hidden)?;
    let card = troops::available(&mut io, &hidden, &[])?.context("missing scout troop")?;
    let mut map = Perimeter::empty(&hidden);
    assert!(!map.record(&hidden));
    map.probe = Some(BorderProbe {
        opponent: &opponent,
        card,
        remaining: 3,
    });
    let visible = map.observe(&mut io, hidden.clone())?;
    assert_eq!(io.taps.len(), 1);
    assert!(io.taps[0][0] > 0.96 && io.taps[0][1] < 0.08);
    assert!(map.sites.iter().any(|s| !s.is_empty()));
    map.observe(&mut io, visible)?;
    assert_eq!(io.taps.len(), 1, "a visible boundary needs no probe");
    let partial = map.survey_failure(&mut io, anyhow::anyhow!("incomplete survey"));
    assert!(partial.is::<crate::home::attack::UnmappedScout>());
    assert_eq!(io.taps.len(), 1, "the skip check must not deploy or tap");

    io.shown = hidden.clone();
    io.taps.clear();
    let mut map = Perimeter::empty(&hidden);
    map.probe = Some(BorderProbe {
        opponent: &opponent,
        card,
        remaining: 3,
    });
    let mut covered = hidden.clone();
    for row in 0..115 {
        let start = (row * covered.width + 1750) * 3;
        let end = (row + 1) * covered.width * 3;
        covered.bgr[start..end].fill(0);
    }
    map.observe(&mut io, covered)?;
    assert!(io.taps.is_empty(), "the HUD icon must be visible");
    for _ in 0..2 {
        map.observe(&mut io, hidden.clone())?;
    }
    let error = map.observe(&mut io, hidden).unwrap_err();
    assert!(error.is::<crate::home::attack::UnmappedScout>());
    assert_eq!(io.taps.len(), 3);
    Ok(())
}

#[test]
fn hidden_border_is_refreshed_from_the_scout_hud_before_using_sites() -> Result<()> {
    use crate::home::attack::{fixture_crop, tests::load};
    let mut scene = load("background-scout");
    // Retain landmarks for camera registration while removing red boundary ink.
    for p in scene.bgr.as_chunks_mut::<3>().0 {
        p[2] = p[0];
    }
    for overlay in [
        load("battle-hud"),
        fixture_crop("opponent", 0, 0),
        fixture_crop("selected", 280, 910),
    ] {
        for (dst, src) in scene
            .bgr
            .as_chunks_mut::<3>()
            .0
            .iter_mut()
            .zip(overlay.bgr.as_chunks::<3>().0)
        {
            if *src != [0, 0, 0] {
                *dst = *src;
            }
        }
    }
    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/home");
    for (name, x, y) in [
        ("attack/next.png", 1750, 780),
        ("walls/hud-gold.png", 1852, 17),
    ] {
        let sprite = Frame::load(&assets.join(name))?;
        for (row, pixels) in sprite.bgr.chunks_exact(sprite.width * 3).enumerate() {
            let at = ((y + row) * scene.width + x) * 3;
            scene.bgr[at..at + pixels.len()].copy_from_slice(pixels);
        }
    }
    let (hidden, shown) = border_frames(scene);
    check_probe(hidden, shown)
}
