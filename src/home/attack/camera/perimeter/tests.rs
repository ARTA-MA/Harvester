use super::*;
use std::path::Path;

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
    let mut map = Perimeter::survey(&frame);
    let half = Half::UpperRight;
    let route = map.points(&frame, half, 12, false).unwrap();
    map.remember(&frame, half, 12, false).unwrap();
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
    assert!(map.routes[0].project([1., 0.]).is_err());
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
    for (dx, dy) in [(-28_i32, 17_i32), (32, -21)] {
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
