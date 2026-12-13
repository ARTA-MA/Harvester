use super::*;

struct CameraView {
    image: Frame,
    offset: Point,
}

impl CameraView {
    fn locate(&self, now: &Frame) -> Result<Point> {
        let delta = translation(&self.image, now)?;
        Ok([self.offset[0] + delta[0], self.offset[1] + delta[1]])
    }
}

pub(in crate::home::attack) struct ScoutedHalf {
    camera: CameraView,
    routes: Vec<Route>,
}

impl Perimeter<'_> {
    pub(in crate::home::attack) fn save_half(
        &self,
        frame: &Frame,
        half: Half,
        requests: &[(usize, bool)],
    ) -> Result<ScoutedHalf> {
        let mut routes: Vec<Route> = Vec::new();
        for &(count, inward) in requests {
            if count > 0
                && !routes
                    .iter()
                    .any(|r| r.inward == inward && r.points.len() == count)
            {
                routes.push(Route {
                    inward,
                    points: self.points(frame, half, count, inward)?,
                });
            }
        }
        Ok(ScoutedHalf {
            camera: CameraView {
                image: thumbnail(frame),
                offset: self.frame_offset(frame)?,
            },
            routes,
        })
    }
}

impl ScoutedHalf {
    fn route(&self, count: usize, inward: bool) -> Result<&Route> {
        self.routes
            .iter()
            .find(|r| r.inward == inward && r.points.len() == count)
            .context("Missing scouted deployment route")
    }
    fn shift(&self, offset: Point) -> Point {
        [
            offset[0] - self.camera.offset[0],
            offset[1] - self.camera.offset[1],
        ]
    }
}

// Use the measured displacement per axis to avoid overshooting the scouted view.
fn return_travel(shift: Point, last_motion: Option<(Point, Point)>) -> Point {
    std::array::from_fn(|axis| {
        let scale = last_motion.map_or(1., |(travel, movement)| {
            if movement[axis].abs() > 0.018 && movement[axis] * travel[axis] > 0. {
                (travel[axis] / movement[axis]).clamp(0.25, 1.)
            } else {
                1.
            }
        });
        let limit = [0.17, 0.20][axis];
        (-shift[axis] * scale).clamp(-limit, limit)
    })
}

// The boundary disappears when troops deploy. Keep the scout images and their actual
// tap positions for the entire battle, including across retries.
pub(in crate::home::attack) struct BattleMap {
    lower: ScoutedHalf,
    upper: ScoutedHalf,
    last_pan: Option<CameraView>,
}

impl BattleMap {
    pub(in crate::home::attack) fn new(lower: ScoutedHalf, upper: ScoutedHalf) -> Self {
        Self {
            lower,
            upper,
            last_pan: None,
        }
    }

    fn views(&self, half: Half) -> (&ScoutedHalf, &ScoutedHalf) {
        match half {
            Half::LowerLeft => (&self.lower, &self.upper),
            Half::UpperRight => (&self.upper, &self.lower),
        }
    }

    fn locate(&self, now: &Frame, half: Half) -> Result<Point> {
        let (target, other) = self.views(half);
        target
            .camera
            .locate(now)
            .or_else(|_| other.camera.locate(now))
            .or_else(|err| {
                self.last_pan
                    .as_ref()
                    .map_or(Err(err), |view| view.locate(now))
            })
    }

    pub(in crate::home::attack) fn position<I: HomeIo>(
        &mut self,
        io: &mut I,
        half: Half,
        mut frame: Frame,
        requests: &[(usize, bool)],
        mut before_drag: impl FnMut(&mut I, &Frame) -> Result<bool>,
    ) -> Result<Frame> {
        ensure!(
            battle_hud(&frame),
            "Battle controls disappeared before positioning the camera"
        );
        if requests.is_empty() {
            return Ok(frame);
        }
        let mut offset = self.locate(&thumbnail(&frame), half)?;
        let mut stopped = false;
        let mut pans = 0;
        let mut last_motion = None;
        loop {
            let (target, other) = self.views(half);
            let shift = target.shift(offset);
            let routes = requests
                .iter()
                .map(|&(n, inward)| target.route(n, inward))
                .collect::<Result<Vec<_>>>()?;
            if routes
                .iter()
                .all(|r| r.on_screen(shift).count() == r.points.len())
            {
                return Ok(frame);
            }
            let near_anchor = shift[0].abs() <= 1. / target.camera.image.width as f64
                && shift[1].abs() <= 1. / target.camera.image.height as f64;
            if stopped || near_anchor || pans == 4 {
                // A camera limit can leave only part of the scouted route visible.
                let other_shift = other.shift(offset);
                ensure!(
                    near_anchor || shift[0].hypot(shift[1]) <= other_shift[0].hypot(other_shift[1]),
                    "Camera stopped short of the scouted {half:?} view (view displacement {shift:?})"
                );
                for route in routes {
                    route.visible_points(&frame, shift)?;
                }
                return Ok(frame);
            }
            let travel = return_travel(shift, last_motion);
            io.step(half.pan_step());
            let from = if before_drag(io, &frame)? {
                // Prefer the resource HUD when a Totem is armed. A tap at
                // the origin of an interrupted field drag can cast a spell.
                vision::find(
                    &frame,
                    include_bytes!("../../../../../assets/home/walls/hud-gold.png"),
                    [0.92, 0., 1., 0.105],
                    0.87,
                )
                .map(|hit| hit.center)
                .filter(|p| (0..2).all(|a| (0.005..0.995).contains(&(p[a] + travel[a]))))
            } else {
                None
            }
            .unwrap_or([0.5, 0.46]);
            io.drag(
                from,
                [from[0] + travel[0], from[1] + travel[1]],
                Duration::from_millis(120),
            )?;
            let (next, image, next_offset) = settled_view(io, None, |now| self.locate(now, half))?;
            let movement = pan_movement(offset, next_offset, travel)?;
            self.last_pan = Some(CameraView {
                image,
                offset: next_offset,
            });
            stopped = movement[0].abs() + movement[1].abs() <= 0.018;
            last_motion = Some((travel, movement));
            pans += 1;
            frame = next;
            offset = next_offset;
        }
    }

    pub(in crate::home::attack) fn points(
        &self,
        frame: &Frame,
        half: Half,
        count: usize,
        inward: bool,
    ) -> Result<Vec<Point>> {
        let (view, _) = self.views(half);
        let offset = self.locate(&thumbnail(frame), half)?;
        view.route(count, inward)?
            .visible_points(frame, view.shift(offset))
    }
}

struct Route {
    inward: bool,
    points: Vec<Point>,
}

impl Route {
    fn on_screen(&self, offset: Point) -> impl Iterator<Item = Point> + '_ {
        self.points
            .iter()
            .map(move |p| [p[0] + offset[0], p[1] + offset[1]])
            .filter(|p| clear_of_hud(*p))
    }

    fn visible_points(&self, frame: &Frame, offset: Point) -> Result<Vec<Point>> {
        let mut visible: Vec<_> = self.on_screen(offset).collect();
        // Preserve enough of the original scouted half to distribute the wave.
        // Reuse only those verified sites that project clear of the HUD.
        ensure!(
            visible.len() >= self.points.len().div_ceil(2).max(1),
            "Only {} of {} scouted sites are visible (view displacement {offset:?})",
            visible.len(),
            self.points.len()
        );
        if !self.inward {
            visible.retain(|&p| !shoreline_water(frame, p));
            ensure!(
                !visible.is_empty(),
                "All visible scouted sites are in the water"
            );
        }
        if visible.len() == self.points.len() {
            return Ok(visible);
        }
        Ok((0..self.points.len())
            .map(|i| visible[i * visible.len() / self.points.len()])
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projected_troop_sites_on_the_recorded_shore_use_remaining_land() -> Result<()> {
        let frame = crate::home::attack::fixture_crop("classic-shore", 45, 275);
        let point = |x, y| [x / 1920., y / 1080.];
        let land = point(303., 371.);
        let water = [point(63., 413.), point(279., 583.)];
        let mut route = Route {
            inward: false,
            points: vec![water[0], land, water[1]],
        };
        assert_eq!(route.visible_points(&frame, [0.; 2])?, [land; 3]);
        route.points = water.to_vec();
        assert!(route.visible_points(&frame, [0.; 2]).is_err());
        Ok(())
    }

    #[test]
    fn return_pan_accounts_for_recorded_vertical_overshoot() {
        // Replay 1796297300745 sent a 120px upward drag on a 1080px view,
        // then needed 105px in the opposite direction. Repeating the full
        // correction bounced between the same two displacements.
        let initial_shift = [0., 120. / 1080.];
        let first = return_travel(initial_shift, None);
        let remaining = [0., -105. / 1080.];
        let movement = [0., remaining[1] - initial_shift[1]];
        let second = return_travel(remaining, Some((first, movement)));
        assert_eq!(second[0], 0.);
        assert!((second[1] * 1080. - 56.).abs() < 0.01);
        let measured_gain = movement[1] / first[1];
        assert!((remaining[1] + second[1] * measured_gain).abs() < 1. / 1080.);
    }
}
