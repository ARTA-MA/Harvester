use super::{
    CameraChange, HomeIo, Motion, Point, battle_hud, boundary_ridges, camera_change,
    confirmed_view, rgb, same_surface,
};
use crate::imaging::{Frame, resize_area};
use anyhow::{Context, Result, bail, ensure};
use std::time::Duration;

mod registration;
use registration::translation;
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::home::attack) enum Half {
    UpperRight,
    LowerLeft,
}

pub(super) fn clear_of_hud([x, y]: Point) -> bool {
    (0.026..0.975).contains(&x)
        && (0.025..0.810).contains(&y)
        && !(x < 0.215 && y < 0.295
            || x > 0.76 && y < 0.245
            || (0.385..0.615).contains(&x) && y < 0.136
            || x < 0.41 && y > 0.735
            || x > 0.80 && y > 0.665)
}

fn maximum_zoom(io: &mut impl HomeIo, mut frame: Frame) -> Result<Frame> {
    let mut saw_zoom_out = false;
    for _ in 0..7 {
        io.step("Around the Base / verify maximum zoom-out");
        io.zoom([0.5, 0.46], -2)?;
        match camera_change(io, &frame, Motion::ZoomOut)? {
            CameraChange::Moved(next) => {
                frame = next;
                saw_zoom_out = true;
            }
            CameraChange::Stationary(next) if saw_zoom_out => return Ok(next),
            CameraChange::Stationary(next) | CameraChange::Unclassified(next) => {
                // Scenery can obscure a fractional last wheel step. Establish a
                // known zoom-in from the settled view, then prove zoom-out and its limit.
                io.step("Around the Base / verify zoom works at its limit");
                io.zoom([0.5, 0.46], 2)?;
                frame = confirmed_view(io, &next, Motion::ZoomIn)?
                    .context("Both zoom directions remained stationary on the scouting map")?;
                saw_zoom_out = false;
            }
        }
    }
    bail!("The zoom-out endpoint was not verified after seven camera checks")
}

// All sites use the maximum-zoom scouting map's coordinate system. The two
// camera views have different screen centers, but a site's side and half do not change.
#[derive(Clone, Copy)]
struct Site {
    world: Point,
    ground: [i16; 3],
}

const NW: usize = 0;
const NE: usize = 1;
const SE: usize = 2;
const SW: usize = 3;
const TOTEM_INSET: f64 = 0.36;

struct Route {
    half: Half,
    inward: bool,
    world: Vec<Point>,
}

impl Route {
    fn project(&self, offset: Point) -> Result<Vec<Point>> {
        self.world
            .iter()
            .map(|p| {
                let at = [p[0] + offset[0], p[1] + offset[1]];
                ensure!(
                    clear_of_hud(at),
                    "Scouted placement is outside the visible battlefield"
                );
                Ok(at)
            })
            .collect()
    }

    fn visible_points(&self, offset: Point) -> Result<Vec<Point>> {
        if let Ok(all) = self.project(offset) {
            return Ok(all);
        }
        let visible: Vec<_> = self
            .world
            .iter()
            .filter_map(|p| {
                let at = [p[0] + offset[0], p[1] + offset[1]];
                clear_of_hud(at).then_some(at)
            })
            .collect();
        // Preserve enough of the original scouted half to distribute the wave.
        // Reuse only those verified sites that project clear of the HUD.
        ensure!(
            visible.len() >= self.world.len().div_ceil(2).max(1),
            "Too little of the scouted perimeter is visible"
        );
        Ok((0..self.world.len())
            .map(|i| visible[i * visible.len() / self.world.len()])
            .collect())
    }
}

pub(in crate::home::attack) struct Perimeter {
    routes: Vec<Route>,
    sites: [Vec<Site>; 4],
    slope: f64,
    offset: Point,
    reference: Frame,
    half: Option<Half>,
}

fn thumbnail(frame: &Frame) -> Frame {
    resize_area(frame, 256, 144)
}

impl Perimeter {
    pub(in crate::home::attack) fn start(io: &mut impl HomeIo, frame: Frame) -> Result<Self> {
        ensure!(
            battle_hud(&frame),
            "The battle HUD disappeared before camera setup"
        );
        let frame = maximum_zoom(io, frame)?;
        ensure!(
            battle_hud(&frame),
            "Maximum zoom did not leave a readable battle HUD"
        );
        Ok(Self::survey(&frame))
    }

    fn survey(frame: &Frame) -> Self {
        let mut map = Self {
            routes: Vec::new(),
            sites: Default::default(),
            slope: 0.75 * frame.width as f64 / frame.height as f64,
            offset: [0., 0.],
            reference: thumbnail(frame),
            half: None,
        };
        map.record(frame);
        map
    }

    fn record(&mut self, frame: &Frame) {
        for run in boundary_ridges(frame, true) {
            let edge = match (run.slope > 0., run.outward < 0) {
                (false, true) => NW,
                (true, true) => NE,
                (false, false) => SE,
                (true, false) => SW,
            };
            self.sites[edge].extend(
                run.points
                    .into_iter()
                    .filter(|p| clear_of_hud(*p))
                    .map(|p| {
                        let x = (p[0] * frame.width as f64).round() as usize;
                        let y = (p[1] * frame.height as f64).round() as usize;
                        Site {
                            world: [p[0] - self.offset[0], p[1] - self.offset[1]],
                            ground: rgb(frame, x, y),
                        }
                    }),
            );
        }
        for sites in &mut self.sites {
            sites.sort_by(|a, b| {
                a.world[0]
                    .total_cmp(&b.world[0])
                    .then(a.world[1].total_cmp(&b.world[1]))
            });
            sites.dedup_by(|a, b| {
                (a.world[0] - b.world[0]).abs() < 0.0015 && (a.world[1] - b.world[1]).abs() < 0.005
            });
        }
    }

    fn signed_slope(&self, edge: usize) -> f64 {
        if edge == NW || edge == SE {
            -self.slope
        } else {
            self.slope
        }
    }

    fn levels(&self) -> Option<[f64; 4]> {
        // On progress bases long rows inside the base can outnumber the outer
        // boundary. Prefer the outermost band supported along a stretch of ground.
        let mut levels = [0.; 4];
        for (edge, sites) in self.sites.iter().enumerate() {
            let slope = self.signed_slope(edge);
            let outward = if edge == NW || edge == NE { 1. } else { -1. };
            let mut samples: Vec<_> = sites
                .iter()
                .map(|site| {
                    let [x, y] = site.world;
                    ((y - slope * x) * outward, x)
                })
                .collect();
            samples.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut first = 0;
            let mut strongest = 0..0;
            for end in 0..samples.len() {
                while samples[end].0 - samples[first].0 > 0.105 {
                    first += 1;
                }
                if end + 1 - first > strongest.len() {
                    strongest = first..end + 1;
                }
            }
            if strongest.len() < 5 {
                return None;
            }
            let needed = strongest.len().div_ceil(4).max(8);
            let mut end = 0;
            let mut chosen = strongest;
            for start in 0..samples.len() {
                while end < samples.len() && samples[end].0 - samples[start].0 <= 0.105 {
                    end += 1;
                }
                if end - start < needed {
                    continue;
                }
                let band = &samples[start..end];
                let (lo, hi) = band
                    .iter()
                    .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), &(_, x)| {
                        (lo.min(x), hi.max(x))
                    });
                if hi - lo >= 0.045 {
                    chosen = start..end;
                    break;
                }
            }
            levels[edge] = samples[chosen.start + chosen.len() / 2].0 * outward;
        }
        let a = levels[SE] - levels[NW];
        let b = levels[SW] - levels[NE];
        (a > 0.35 && b > 0.35 && (0.45..2.2).contains(&(a / b))).then_some(levels)
    }

    fn frame_offset(&self, frame: &Frame) -> Result<Point> {
        let delta = translation(&self.reference, &thumbnail(frame))?;
        Ok([self.offset[0] + delta[0], self.offset[1] + delta[1]])
    }

    fn receive(&mut self, frame: &Frame) -> Result<()> {
        self.offset = self.frame_offset(frame)?;
        self.reference = thumbnail(frame);
        self.record(frame);
        Ok(())
    }

    fn pan(&mut self, io: &mut impl HomeIo, half: Half) -> Result<(Frame, bool)> {
        let step = match half {
            Half::UpperRight => "Around the Base / pan to upper-right",
            Half::LowerLeft => "Around the Base / pan to lower-left",
        };
        let travel = self.pan_delta(half);
        let from = [0.5, 0.46];
        let to = [from[0] + travel[0], from[1] + travel[1]];
        io.step(step);
        io.drag(from, to, Duration::from_millis(120))?;
        let mut previous = None;
        for _ in 0..18 {
            io.wait(Duration::from_millis(35))?;
            let frame = io.frame()?;
            if !battle_hud(&frame) {
                previous = None;
                continue;
            }
            let now = thumbnail(&frame);
            let still = previous
                .as_ref()
                .is_some_and(|last| registration::stationary(last, &now));
            previous = Some(now.clone());
            if !still {
                continue;
            }
            let Ok(delta) = translation(&self.reference, &now) else {
                continue;
            };
            ensure!(
                (0..2).all(|axis| travel[axis].abs() < 0.01
                    || delta[axis] * travel[axis].signum() >= -0.014),
                "The map moved opposite to the requested camera drag"
            );
            self.offset = [self.offset[0] + delta[0], self.offset[1] + delta[1]];
            self.reference = now;
            self.record(&frame);
            return Ok((frame, delta[0].abs() + delta[1].abs() > 0.018));
        }
        bail!("The requested camera drag did not produce a settled, registered battlefield")
    }

    fn corner_on_screen(&self, offset: Point, half: Half) -> Option<Point> {
        let side = self.levels()?;
        let (a, b) = match half {
            Half::UpperRight => (NW, NE),
            Half::LowerLeft => (SE, SW),
        };
        Some([
            (side[a] - side[b]) / (2. * self.slope) + offset[0],
            (side[a] + side[b]) * 0.5 + offset[1],
        ])
    }

    fn pan_delta(&self, half: Half) -> Point {
        if let Some([x, y]) = self.corner_on_screen(self.offset, half)
            && (!(0.025..0.975).contains(&x) || !(0.055..0.81).contains(&y))
        {
            // Bring the clipped corner inside the field without sweeping a
            // horizontally centered map sideways on every vertical drag.
            let dy = match half {
                Half::UpperRight => 0.21,
                Half::LowerLeft => 0.66,
            };
            return [
                (x.clamp(0.22, 0.78) - x).clamp(-0.17, 0.17),
                (dy - y).clamp(-0.20, 0.20),
            ];
        }
        match half {
            Half::UpperRight => [-0.17, 0.17],
            Half::LowerLeft => [0.17, -0.17],
        }
    }

    pub(in crate::home::attack) fn half_visible(&self, frame: &Frame, half: Half) -> Result<()> {
        let offset = self.frame_offset(frame)?;
        let [x, y] = self
            .corner_on_screen(offset, half)
            .context("Could not locate the deployment perimeter")?;
        ensure!(
            (0.025..0.975).contains(&x) && (0.055..0.81).contains(&y),
            "The {half:?} end of the deployment perimeter is outside the playable view"
        );
        if self.routes.iter().any(|route| route.half == half) {
            for route in self.routes.iter().filter(|r| r.half == half) {
                route.visible_points(offset)?;
            }
            return Ok(());
        }
        self.points(frame, half, 6, false)
            .context("Scouting the troop line")?;
        self.points(frame, half, 6, true)
            .context("Scouting the Totem line")?;
        Ok(())
    }

    pub(in crate::home::attack) fn position(
        &mut self,
        io: &mut impl HomeIo,
        half: Half,
        frame: Frame,
    ) -> Result<Frame> {
        ensure!(
            battle_hud(&frame),
            "Battle controls disappeared before positioning the camera"
        );
        if self.half_visible(&frame, half).is_ok() {
            return Ok(frame);
        }
        self.receive(&frame)?;
        let mut moved = false;
        let mut surveyed_opposite = false;
        for _ in 0..4 {
            let (frame, shift) = self.pan(io, half)?;
            moved |= shift;
            if self.half.is_none() && !surveyed_opposite && self.levels().is_none() {
                // The first view may clip an entire side. Record the missing
                // landmarks while scouting, then return to the requested half.
                let other = if half == Half::UpperRight {
                    Half::LowerLeft
                } else {
                    Half::UpperRight
                };
                for _ in 0..3 {
                    let (_, changed) = self.pan(io, other)?;
                    if self.levels().is_some() || !changed {
                        break;
                    }
                }
                surveyed_opposite = true;
                moved = false;
                continue;
            }
            if self.half_visible(&frame, half).is_ok() {
                if !moved {
                    // A camera already against the edge must still accept a
                    // gesture. Prove a move away and back before using this view.
                    let other = if half == Half::UpperRight {
                        Half::LowerLeft
                    } else {
                        Half::UpperRight
                    };
                    let (_, away) = self.pan(io, other)?;
                    ensure!(away, "The map stayed stationary in both pan directions");
                    let (restored, back) = self.pan(io, half)?;
                    ensure!(back, "The map did not move back toward the deployment half");
                    self.half_visible(&restored, half)?;
                    self.half = Some(half);
                    return Ok(restored);
                }
                self.half = Some(half);
                return Ok(frame);
            }
            if !shift {
                return self.half_visible(&frame, half).map(|_| frame);
            }
        }
        bail!("The requested half of the perimeter could not be verified after four camera drags")
    }

    pub(in crate::home::attack) fn remember(
        &mut self,
        frame: &Frame,
        half: Half,
        count: usize,
        inward: bool,
    ) -> Result<()> {
        if count == 0
            || self
                .routes
                .iter()
                .any(|r| r.half == half && r.inward == inward && r.world.len() == count)
        {
            return Ok(());
        }
        let offset = self.frame_offset(frame)?;
        let world = self
            .points(frame, half, count, inward)?
            .into_iter()
            .map(|p| [p[0] - offset[0], p[1] - offset[1]])
            .collect();
        self.routes.push(Route {
            half,
            inward,
            world,
        });
        Ok(())
    }

    pub(in crate::home::attack) fn points(
        &self,
        frame: &Frame,
        half: Half,
        count: usize,
        inward: bool,
    ) -> Result<Vec<Point>> {
        if count == 0 {
            return Ok(Vec::new());
        }
        if let Some(route) = self
            .routes
            .iter()
            .find(|r| r.half == half && r.inward == inward && r.world.len() == count)
        {
            return route.visible_points(self.frame_offset(frame)?);
        }
        let levels = self
            .levels()
            .context("Could not register evidence for all four deployment sides")?;
        let offset = self.frame_offset(frame)?;
        let corner = |negative: usize, positive: usize| {
            (levels[negative] - levels[positive]) / (2. * self.slope)
        };
        let (top, right, bottom, left) = (
            corner(NW, NE),
            corner(SE, NE),
            corner(SE, SW),
            corner(NW, SW),
        );
        let ranges = [(left, top), (top, right), (bottom, right), (left, bottom)];
        let mut sections: [Vec<(f64, Point)>; 3] = Default::default();
        let center = [
            (left + right) * 0.5,
            (levels[NW] + levels[SE] + levels[NE] + levels[SW]) * 0.25,
        ];
        for (edge, sites) in self.sites.iter().enumerate() {
            let slope = self.signed_slope(edge);
            let (first, last) = ranges[edge];
            for site in sites {
                let [x, y] = site.world;
                if (y - slope * x - levels[edge]).abs() > 0.115 {
                    continue;
                }
                let t = (x - first) / (last - first);
                if !(-0.05..=1.05).contains(&t) {
                    continue;
                }
                let (section, along) = match (half, edge) {
                    (Half::UpperRight, NW) if t >= 0.5 => (0, t - 0.5),
                    (Half::UpperRight, NE) => (1, 0.5 + t),
                    (Half::UpperRight, SE) if t >= 0.5 => (2, 2.5 - t),
                    (Half::LowerLeft, SE) if t < 0.5 => (0, 0.5 - t),
                    (Half::LowerLeft, SW) => (1, 1.5 - t),
                    (Half::LowerLeft, NW) if t < 0.5 => (2, 1.5 + t),
                    _ => continue,
                };
                let exterior = [x + offset[0], y + offset[1]];
                if !clear_of_hud(exterior) {
                    continue;
                }
                let (px, py) = (
                    (exterior[0] * frame.width as f64).round() as usize,
                    (exterior[1] * frame.height as f64).round() as usize,
                );
                let pad = (frame.height / 360).max(1);
                if ![
                    (px, py),
                    (px - pad, py),
                    (px + pad, py),
                    (px, py - pad),
                    (px, py + pad),
                ]
                .into_iter()
                .any(|(x, y)| same_surface(site.ground, rgb(frame, x, y), 44))
                {
                    continue;
                }
                let p = if inward {
                    [
                        exterior[0] + (center[0] - x) * TOTEM_INSET,
                        exterior[1] + (center[1] - y) * TOTEM_INSET,
                    ]
                } else {
                    exterior
                };
                if clear_of_hud(p) {
                    sections[section].push((along, p))
                }
            }
        }
        for section in &mut sections {
            section.sort_by(|a, b| a.0.total_cmp(&b.0));
        }
        let spans = sections.each_ref().map(|s| {
            s.last()
                .zip(s.first())
                .map_or(0., |(last, first)| last.0 - first.0)
        });
        ensure!(
            spans.iter().sum::<f64>() >= 0.28,
            "Insufficient verified open ground across the {half:?} perimeter"
        );
        let all_sites: Vec<_> = sections.iter().flatten().copied().collect();
        let mut chosen = Vec::with_capacity(count);
        let mut placed_at: Vec<f64> = Vec::with_capacity(count);
        for i in 0..count {
            let target = (i as f64 + 0.5) * 2. / count as f64;
            let group = if target < 0.5 {
                0
            } else if target < 1.5 {
                1
            } else {
                2
            };
            // Obstacles can interrupt an edge. Use a different verified site
            // when several equally spaced targets land in the same interruption.
            let pool = if spans[group] > if group == 1 { 0.22 } else { 0.06 } {
                &sections[group]
            } else {
                &all_sites
            };
            let nearest = [0.6 / count as f64, 0.002, 0.]
                .into_iter()
                .find_map(|separation| {
                    pool.iter()
                        .filter(|candidate| {
                            placed_at
                                .iter()
                                .all(|previous| (candidate.0 - previous).abs() >= separation)
                        })
                        .min_by(|a, b| (a.0 - target).abs().total_cmp(&(b.0 - target).abs()))
                })
                .unwrap();
            placed_at.push(nearest.0);
            chosen.push(nearest.1);
        }
        Ok(chosen)
    }
}
