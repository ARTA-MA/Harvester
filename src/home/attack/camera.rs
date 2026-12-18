use super::{HomeIo, Point, battle_hud};
use crate::imaging::{Frame, resize_area};
use anyhow::{Context, Result, bail};
use std::time::Duration;

mod perimeter;
pub(super) use perimeter::{BattleMap, Half, Perimeter};

fn rgb(frame: &Frame, x: usize, y: usize) -> [i16; 3] {
    let i = (y * frame.width + x) * 3;
    [
        frame.bgr[i + 2] as i16,
        frame.bgr[i + 1] as i16,
        frame.bgr[i] as i16,
    ]
}

fn flank_color(frame: &Frame, x: usize, y: i32, direction: i32, flank: i32) -> [i16; 3] {
    let samples = [flank + 1, 2 * flank, 3 * flank]
        .map(|distance| rgb(frame, x, (y + direction * distance) as usize));
    std::array::from_fn(|channel| {
        let mut values = samples.map(|pixel| pixel[channel]);
        values.sort_unstable();
        values[1]
    })
}

fn red_share([r, g, b]: [i16; 3]) -> i16 {
    (255 * i32::from(r) / i32::from((r + g + b).max(1))) as i16
}

fn same_surface(a: [i16; 3], b: [i16; 3], tolerance: i16) -> bool {
    a.into_iter()
        .zip(b)
        .all(|(a, b)| (a - b).abs() <= tolerance)
}

fn open_ground(
    frame: &Frame,
    x: i32,
    y: i32,
    flank: i32,
    outside: [i16; 3],
    inside: [i16; 3],
) -> bool {
    // On grass and paving the inner band is the same surface under a faint
    // red overlay. A wall, building or scenery border can have a red ridge too.
    let [r, g, b] = outside;
    let tinted = [(9 * r + 255) / 10, 9 * g / 10, 9 * b / 10];
    if !same_surface(tinted, inside, 32) {
        return false;
    }
    let target = rgb(frame, x as usize, y as usize);
    if target.into_iter().max().unwrap_or(0) < 45 || !same_surface(outside, target, 43) {
        return false;
    }
    let neighboring_ground = [(0, -flank), (0, flank), (-flank, 0), (flank, 0)]
        .into_iter()
        .filter(|(dx, dy)| {
            let neighbor = rgb(frame, (x + dx) as usize, (y + dy) as usize);
            same_surface(outside, neighbor, 43)
        })
        .count();
    neighboring_ground >= 2
}

// The deployment boundary is a narrow red isometric line. Accumulate evidence
// across distinct columns; buildings and decorations also contain short red edges.
struct Ridge {
    slope: f64,
    outward: i32,
    points: Vec<Point>,
}

fn boundary_ridges(frame: &Frame, survey: bool) -> Vec<Ridge> {
    let (w, h) = (frame.width, frame.height);
    if h < 160 || w < h {
        return Vec::new();
    }
    let step = (h / if survey { 300 } else { 150 }).max(2);
    let flank = (h / 270).max(1);
    let bin = (h / 270).max(2) as i32;
    let limit = (h + 2 * w) / bin as usize + 4;
    let offset = w as i32;
    let mut runs = Vec::new();
    let mut ridges = Vec::new();
    let (left, right, top, bottom) = if survey {
        (3, 97, 3, 81)
    } else {
        (10, 90, 14, 72)
    };
    for x in (w * left / 100..w * right / 100).step_by(step) {
        for y in h * top / 100..h * bottom / 100 {
            if (x < w * 21 / 100 && y < h * 3 / 10) || (x > w * 77 / 100 && y < h * 26 / 100) {
                continue;
            }
            if survey && !perimeter::clear_of_hud([x as f64 / w as f64, y as f64 / h as f64]) {
                continue;
            }
            let [r, g, b] = rgb(frame, x, y);
            if r <= 65 || r - b <= 14 {
                continue;
            }
            let above @ [ru, gu, _] = rgb(frame, x, y - flank);
            let below @ [rd, gd, _] = rgb(frame, x, y + flank);
            // The red overlay crosses one continuous ground texture. A
            // wall's bright edge usually separates two different surfaces.
            if r - g > ru - gu + 23
                && r - g > rd - gd + 23
                && gu > g + 8
                && gd > g + 8
                && above
                    .into_iter()
                    .zip(below)
                    .all(|(a, b)| (a - b).abs() < 48)
            {
                ridges.push((x as i32, y as i32));
            }
        }
    }
    for slope in [-0.75, 0.75] {
        for phase in [0, bin / 2] {
            let mut votes = vec![Vec::<i32>::new(); limit];
            for &(x, y) in &ridges {
                let key = (y - (slope * x as f64).round() as i32 + offset + phase) / bin;
                let columns = &mut votes[key as usize];
                if columns.last() != Some(&x) {
                    columns.push(x);
                }
            }
            for (key, columns) in votes.into_iter().enumerate() {
                if columns.len() < if survey { 9 } else { 16 } {
                    continue;
                }
                let intercept = (key as i32 * bin - offset - phase + bin / 2) as f64;
                // The restricted side has a translucent red fill. Camera panning
                // can put the screen center on either side of the same edge.
                let samples: Vec<_> = columns
                    .into_iter()
                    .map(|x| {
                        let y = (x as f64 * slope + intercept).round() as i32;
                        let below = flank_color(frame, x as usize, y, 1, flank as i32);
                        let above = flank_color(frame, x as usize, y, -1, flank as i32);
                        (x, y, red_share(below) - red_share(above), above, below)
                    })
                    .collect();
                let above_is_open = samples.iter().filter(|(_, _, tint, ..)| *tint >= 6).count();
                let below_is_open = samples
                    .iter()
                    .filter(|(_, _, tint, ..)| *tint <= -6)
                    .count();
                if above_is_open.max(below_is_open) * 5 < samples.len() * 3 {
                    continue;
                }
                let direction = if above_is_open > below_is_open { -1 } else { 1 };
                let offset = direction * (h as f64 * 0.013).round() as i32;
                let points: Vec<_> = samples
                    .into_iter()
                    .filter_map(|(x, y, tint, above, below)| {
                        let y = y + offset;
                        let (outside, inside) = if direction == -1 {
                            (above, below)
                        } else {
                            (below, above)
                        };
                        if i32::from(tint) * direction > -4
                            || !open_ground(frame, x, y, flank as i32, outside, inside)
                        {
                            return None;
                        }
                        let point = [x as f64 / w as f64, y as f64 / h as f64];
                        if slope > 0. && direction > 0 && perimeter::shoreline_water(frame, point) {
                            return None;
                        }
                        Some(point)
                    })
                    .collect();
                if points.len() < if survey { 7 } else { 13 } {
                    continue;
                }
                // Isolated matches can occur on separate buildings along the
                // same diagonal. Each usable tap has neighboring line support.
                let supported: Vec<_> = points
                    .windows(5)
                    .filter(|group| (group[4][0] - group[0][0]) * w as f64 <= step as f64 * 12.0)
                    .map(|group| group[2])
                    .collect();
                if supported.len() >= if survey { 3 } else { 10 }
                    && (supported[supported.len() - 1][0] - supported[0][0]) * w as f64
                        > if survey { 0.025 } else { 0.14 } * h as f64
                {
                    runs.push(Ridge {
                        slope,
                        outward: direction,
                        points: supported,
                    });
                }
            }
        }
    }
    runs
}

pub(super) fn deployment_line(frame: &Frame) -> Option<Vec<Point>> {
    let mut best = Vec::new();
    for run in boundary_ridges(frame, false) {
        if run.points.len() > best.len() {
            best = run.points;
        }
    }
    if best.is_empty() {
        return None;
    }
    let middle = best.len() / 2;

    let mut order: Vec<usize> = (0..best.len()).collect();
    order.sort_by_key(|i| i.abs_diff(middle));
    Some(order.into_iter().map(|index| best[index]).collect())
}

#[derive(Clone)]
pub(super) struct Deployment {
    points: Vec<Point>,
    view: Frame,
}

impl Deployment {
    pub(super) fn at(frame: &Frame) -> Option<Self> {
        Some(Self {
            points: deployment_line(frame)?,
            view: resize_area(frame, 112, 64),
        })
    }

    /// Selection, a GPG window resize, or manual game input can move the
    /// camera. Coordinates remain usable only while the battlefield aligns.
    pub(super) fn current(&mut self, frame: &Frame) -> Result<&[Point]> {
        let now = resize_area(frame, 112, 64);
        if distance(&self.view, &now, 1., 0., 0.) > 12. {
            self.points = deployment_line(frame).context(
                "The battlefield moved and its deployment boundary could not be reacquired",
            )?;
            self.view = now;
        }
        Ok(&self.points)
    }
}

#[derive(Clone, Copy)]
pub(super) enum Motion {
    ZoomOut,
    ZoomIn,
    Pan,
}

fn distance(first: &Frame, second: &Frame, scale: f64, dx: f64, dy: f64) -> f64 {
    let (w, h) = (first.width as f64, first.height as f64);
    let mut sum = 0;
    let mut count = 0;
    for y in (10..first.height * 68 / 100).step_by(3) {
        for x in (first.width / 5..first.width * 4 / 5).step_by(3) {
            let xx = ((x as f64 - w / 2.) * scale + w / 2. + dx).round();
            let yy = ((y as f64 - h * 0.46) * scale + h * 0.46 + dy).round();
            if yy < h * 0.13 || yy >= h * 0.73 || xx < w * 0.12 || xx >= w * 0.88 {
                continue;
            }
            let a = rgb(first, x, y);
            let b = rgb(second, xx as usize, yy as usize);
            sum += a
                .into_iter()
                .zip(b)
                .map(|(a, b)| i32::from((a - b).abs().min(75)))
                .sum::<i32>();
            count += 3;
        }
    }
    if count < 90 {
        f64::INFINITY
    } else {
        sum as f64 / count as f64
    }
}

fn pan_error(before: &Frame, after: &Frame, scale: f64) -> f64 {
    let mut best = (f64::INFINITY, 0, 0);
    for dx in (0..=46).step_by(2) {
        for dy in (0..=30).step_by(2) {
            if dx + dy < 6 {
                continue;
            }
            let error = distance(before, after, scale, f64::from(dx), f64::from(dy));
            if error < best.0 {
                best = (error, dx, dy);
            }
        }
    }
    let (mut error, x, y) = best;
    for dx in (x - 1).max(0)..=x + 1 {
        for dy in (y - 1).max(0)..=y + 1 {
            if dx + dy >= 6 {
                error = error.min(distance(before, after, scale, f64::from(dx), f64::from(dy)));
            }
        }
    }
    error
}

// Near the zoom limit, matching integer pixels loses most of the displacement
// in a 112x64 thumbnail. Sample between pixels for these centered wheel motions.
fn subpixel_error(before: &Frame, after: &Frame, scale: f64, dx: f64, dy: f64) -> f64 {
    let (cx, cy) = (before.width as f64 * 0.5, before.height as f64 * 0.46);
    let mut difference = 0.;
    let mut channels = 0;
    for y in (10..before.height * 68 / 100).step_by(3) {
        for x in (before.width / 5..before.width * 4 / 5).step_by(3) {
            let xx = (x as f64 - cx) * scale + cx + dx;
            let yy = (y as f64 - cy) * scale + cy + dy;
            let (left, top) = (xx.floor() as usize, yy.floor() as usize);
            let (fx, fy) = (xx.fract(), yy.fract());
            let p = rgb(before, x, y);
            let [a, b, c, d] = [
                (left, top),
                (left + 1, top),
                (left, top + 1),
                (left + 1, top + 1),
            ]
            .map(|(i, j)| rgb(after, i, j));
            for k in 0..3 {
                let upper = f64::from(a[k]) + fx * f64::from(b[k] - a[k]);
                let lower = f64::from(c[k]) + fx * f64::from(d[k] - c[k]);
                difference += (f64::from(p[k]) - (upper + fy * (lower - upper)))
                    .abs()
                    .min(75.);
            }
            channels += 3;
        }
    }
    difference / f64::from(channels)
}

fn moved(before: &Frame, after: &Frame, motion: Motion) -> bool {
    let unchanged = distance(before, after, 1., 0., 0.);
    if unchanged < 6. {
        return false;
    }
    let limit = (unchanged * 0.72).min(26.);
    let scales: &[f64] = match motion {
        Motion::ZoomOut => &[
            0.45, 0.50, 0.55, 0.60, 0.65, 0.70, 0.75, 0.80, 0.84, 0.88, 0.92, 0.95,
        ],
        Motion::ZoomIn => &[1.04, 1.08, 1.12, 1.16, 1.20, 1.25, 1.30, 1.40, 1.50],
        Motion::Pan => {
            // A drag can overlap the tail of the previous wheel animation.
            // Require a directional translation that also beats zoom alone.
            let scales = [1., 0.96, 0.92, 0.88, 0.84, 0.80, 1.04];
            let zoom_only = scales
                .iter()
                .map(|&s| distance(before, after, s, 0., 0.))
                .fold(f64::INFINITY, f64::min);
            let limit = limit.min(zoom_only * 0.72);
            return scales
                .into_iter()
                .any(|s| pan_error(before, after, s) < limit);
        }
    };
    if scales.iter().any(|&scale| {
        (-2..=2).any(|dx| {
            (-2..=2).any(|dy| distance(before, after, scale, f64::from(dx), f64::from(dy)) < limit)
        })
    }) {
        return true;
    }
    // A wheel step can travel only a few percent before the camera hits its
    // limit. Accept a centered change only if it also beats translation alone.
    let translation = (-2..=2)
        .flat_map(|dx| (-2..=2).map(move |dy| (dx, dy)))
        .map(|(dx, dy)| distance(before, after, 1., f64::from(dx), f64::from(dy)))
        .fold(f64::INFINITY, f64::min);
    let translation = [-0.5, 0., 0.5]
        .into_iter()
        .flat_map(|dx| [-0.5, 0., 0.5].map(|dy| subpixel_error(before, after, 1., dx, dy)))
        .fold(translation, f64::min);
    let direction = if matches!(motion, Motion::ZoomOut) {
        -1.
    } else {
        1.
    };
    [0.015, 0.02, 0.025, 0.03, 0.04].into_iter().any(|step| {
        subpixel_error(before, after, 1. + direction * step, 0., 0.) < limit.min(translation * 0.78)
    })
}

enum CameraChange {
    Moved(Frame),
    Stationary(Frame),
    Unclassified(Frame),
}

fn camera_change(io: &mut impl HomeIo, before: &Frame, motion: Motion) -> Result<CameraChange> {
    let before = resize_area(before, 112, 64);
    let mut previous = None;
    let mut directional = false;
    let mut stationary = 0;
    for attempt in 1..=18 {
        io.wait(Duration::from_millis(150))?;
        let frame = io.frame()?;
        if !battle_hud(&frame) {
            stationary = 0;
            previous = None;
            directional = false;
            continue;
        }
        let now = resize_area(&frame, 112, 64);
        let settled = previous
            .as_ref()
            .is_some_and(|last| distance(last, &now, 1., 0., 0.) < 6.);
        if directional && settled {
            return Ok(CameraChange::Moved(frame));
        }
        if distance(&before, &now, 1., 0., 0.) < 6. {
            stationary += 1;
            directional = false;
        } else {
            stationary = 0;
            directional = moved(&before, &now, motion);
        }
        if attempt >= 9 && stationary >= 3 {
            return Ok(CameraChange::Stationary(frame));
        }
        if attempt == 18 {
            if stationary >= 2 {
                return Ok(CameraChange::Stationary(frame));
            }
            if settled {
                return Ok(CameraChange::Unclassified(frame));
            }
        }
        previous = Some(now);
    }
    bail!("Battle view did not show a settled camera movement in the requested direction")
}

pub(super) fn confirmed_view(
    io: &mut impl HomeIo,
    before: &Frame,
    motion: Motion,
) -> Result<Option<Frame>> {
    match camera_change(io, before, motion)? {
        CameraChange::Moved(frame) => Ok(Some(frame)),
        CameraChange::Stationary(_) => Ok(None),
        CameraChange::Unclassified(_) => {
            bail!("The settled camera movement could not be verified in the requested direction")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn last_three_percent_before_zoom_limit_are_directional() {
        let dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/home/attack");
        for prefix in ["zoom-limit", "zoom-two-percent"] {
            let before = Frame::load(&dir.join(format!("{prefix}-start.png"))).unwrap();
            let after = Frame::load(&dir.join(format!("{prefix}-end.png"))).unwrap();
            assert!(moved(&before, &after, Motion::ZoomOut));
            assert!(!moved(&before, &after, Motion::ZoomIn));
            assert!(moved(&after, &before, Motion::ZoomIn));
            assert!(!moved(&after, &before, Motion::ZoomOut));
            assert!(!moved(&after, &after, Motion::ZoomOut));
        }
    }
    #[test]
    fn live_pan_after_zoom_is_distinct_from_zoom_alone_and_a_stationary_limit() {
        let dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/home/attack");
        let start = Frame::load(&dir.join("camera-start.png")).unwrap();
        let end = Frame::load(&dir.join("camera-end.png")).unwrap();
        assert!(moved(&start, &end, Motion::Pan));
        assert!(!moved(&start, &end, Motion::ZoomOut));
        assert!(!moved(&end, &end, Motion::Pan));
        let small = resize_area(&start, 90, 51);
        let mut zoomed = Frame::solid(112, 64, [0; 3]);
        for y in 0..small.height {
            let i = ((y + 6) * zoomed.width + 11) * 3;
            let row = y * small.width * 3;
            zoomed.bgr[i..i + small.width * 3]
                .copy_from_slice(&small.bgr[row..row + small.width * 3]);
        }
        assert!(moved(&start, &zoomed, Motion::ZoomOut));
        assert!(moved(&zoomed, &start, Motion::ZoomIn));
        assert!(!moved(&start, &zoomed, Motion::Pan));
    }
    #[test]
    fn chooses_outer_stadium_boundary_over_interior_wall_on_gold_ground() {
        let frame = super::super::fixture_crop("stadium-edges", 1008, 165);
        let points = deployment_line(&frame).unwrap();
        assert!(points.len() >= 15);
        for [x, y] in points {
            let line = x * 1920. * 0.75 - 760.;
            let outward = line - y * 1080.;
            assert!((outward - 14.).abs() < 5., "{x} {y} {outward}");
        }
    }
    #[test]
    fn panned_boundary_through_screen_center_uses_the_open_side() {
        let frame = super::super::fixture_crop("panned-grass-edge", 810, 260);
        let points = deployment_line(&frame).unwrap();
        assert!(points.len() >= 30);
        for [x, y] in points {
            let boundary = 1246. - 0.75 * x * 1920.;
            assert!((boundary - y * 1080. - 14.).abs() < 4.);
        }
    }
    #[test]
    fn teal_scenery_uses_grass_outside_the_tinted_boundary() {
        let frame = super::super::fixture_crop("teal-grass-edge", 1270, 255);
        let points = deployment_line(&frame).unwrap();
        assert!(points.len() >= 25);
        for [x, y] in points {
            let boundary = 0.75 * x * 1920. - 676.;
            assert!((boundary - y * 1080. - 14.).abs() < 4.);
        }
    }
    #[test]
    fn neutral_paving_reveals_exterior_points_and_rejects_occupied_walls() {
        let exterior = super::super::fixture_crop("paving-edge", 235, 275);
        let points = deployment_line(&exterior).unwrap();
        assert!(points.len() >= 10);
        for [x, y] in points {
            let boundary = 777. - 0.75 * x * 1920.;
            assert!((boundary - y * 1080. - 14.).abs() < 4.);
        }
        let interior = super::super::fixture_crop("paving-walls", 620, 280);
        assert!(deployment_line(&interior).is_none());
    }
    #[test]
    fn camera_evidence_requires_directional_map_motion() {
        let mut original = Frame::solid(112, 64, [0; 3]);
        for y in 0..64 {
            for x in 0..112 {
                let p = (y * 112 + x) * 3;
                original.bgr[p..p + 3].copy_from_slice(&[
                    ((x * 13 + y * 17) % 251) as u8,
                    ((x * 7 + y * 9) % 247) as u8,
                    ((x * 29 + y * 3) % 243) as u8,
                ]);
            }
        }
        let mut pan = Frame::solid(112, 64, [0; 3]);
        for y in 5..64 {
            let i = (y * 112 + 8) * 3;
            let old = (y - 5) * 112 * 3;
            pan.bgr[i..i + 104 * 3].copy_from_slice(&original.bgr[old..old + 104 * 3]);
        }
        assert!(!moved(&original, &original, Motion::Pan));
        assert!(moved(&original, &pan, Motion::Pan));
        assert!(!moved(&pan, &original, Motion::ZoomOut));
    }
}
