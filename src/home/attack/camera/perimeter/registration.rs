use super::{Frame, Point, clear_of_hud, rgb};
use anyhow::{Result, ensure};

struct Landmark {
    x: i32,
    y: i32,
    color: [i16; 3],
}

fn landmarks(frame: &Frame) -> Vec<Landmark> {
    // Retain one textured world feature per cell. A large flat patch or a
    // fixed HUD element should not win a translation vote.
    let mut samples = Vec::new();
    for y in (8..frame.height - 8).step_by(9) {
        for x in (8..frame.width - 8).step_by(12) {
            let mut strongest = 10;
            let mut sample = None;
            for (px, py) in [(x, y), (x + 3, y), (x, y + 3), (x + 3, y + 3)] {
                if !clear_of_hud([
                    px as f64 / frame.width as f64,
                    py as f64 / frame.height as f64,
                ]) {
                    continue;
                }
                let color = rgb(frame, px, py);
                let right = rgb(frame, px + 2, py);
                let down = rgb(frame, px, py + 2);
                let contrast = (0..3)
                    .map(|i| (color[i] - right[i]).abs() + (color[i] - down[i]).abs())
                    .sum::<i16>();
                if contrast > strongest {
                    sample = Some(Landmark {
                        x: px as i32,
                        y: py as i32,
                        color,
                    });
                    strongest = contrast;
                }
            }
            samples.extend(sample);
        }
    }
    samples
}

fn difference(samples: &[Landmark], after: &Frame, dx: i32, dy: i32) -> f64 {
    let mut total = 0_u32;
    let mut count = 0;
    for p in samples {
        let x = p.x + dx;
        let y = p.y + dy;
        if !clear_of_hud([
            x as f64 / after.width as f64,
            y as f64 / after.height as f64,
        ]) {
            continue;
        }
        let color = rgb(after, x as usize, y as usize);
        let diff: u32 = (0..3)
            .map(|i| u32::from((p.color[i] - color[i]).unsigned_abs()))
            .sum();
        total += diff.min(150);
        count += 1;
    }
    if count < 32 || count * 3 < samples.len() {
        f64::INFINITY
    } else {
        f64::from(total) / (count * 3) as f64
    }
}

pub(super) fn stationary(before: &Frame, after: &Frame) -> bool {
    difference(&landmarks(before), after, 0, 0) < 6.
}

pub(super) fn translation(before: &Frame, after: &Frame) -> Result<Point> {
    let samples = landmarks(before);
    ensure!(
        samples.len() >= 40,
        "Too few textured battlefield landmarks to register camera movement"
    );
    let at_rest = difference(&samples, after, 0, 0);
    if at_rest < 5. {
        return Ok([0., 0.]);
    }
    let mut candidates = Vec::new();
    let mut best = (f64::INFINITY, 0, 0);
    for dx in (-80..=80).step_by(2) {
        for dy in (-54..=54).step_by(2) {
            let cost = difference(&samples, after, dx, dy);
            if cost < best.0 {
                best = (cost, dx, dy)
            }
            candidates.push((cost, dx, dy));
        }
    }
    let (_, x, y) = best;
    for dx in x - 1..=x + 1 {
        for dy in y - 1..=y + 1 {
            let cost = difference(&samples, after, dx, dy);
            if cost < best.0 {
                best = (cost, dx, dy)
            }
        }
    }
    let alternate = candidates
        .iter()
        .filter(|(_, dx, dy)| (dx - best.1).abs() + (dy - best.2).abs() >= 7)
        .map(|candidate| candidate.0)
        .fold(f64::INFINITY, f64::min);
    ensure!(
        best.0 < 23. && best.0 < alternate * 0.80,
        "The battlefield landmarks did not identify a unique camera translation (error {:.1}, alternate {:.1})",
        best.0,
        alternate
    );
    Ok([
        best.1 as f64 / after.width as f64,
        best.2 as f64 / after.height as f64,
    ])
}
