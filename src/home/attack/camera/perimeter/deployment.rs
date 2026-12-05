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

// A short drag can coast farther than its input distance. Use the last
// measured displacement per axis to avoid oscillating across the scout view.
fn return_drag(shift: Point, last_motion: Option<(Point, Point)>) -> Point {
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

    pub(in crate::home::attack) fn position(
        &mut self,
        io: &mut impl HomeIo,
        half: Half,
        mut frame: Frame,
        requests: &[(usize, bool)],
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
        let mut drags = 0;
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
            if stopped || near_anchor || drags == 4 {
                // Inertia can keep the map moving around the requested view.
                // At the drag limit, use the same verified partial-route check
                // as a stationary endpoint before sending another deployment.
                let other_shift = other.shift(offset);
                ensure!(
                    near_anchor || shift[0].hypot(shift[1]) <= other_shift[0].hypot(other_shift[1]),
                    "Camera stopped short of the scouted {half:?} view (view displacement {shift:?})"
                );
                for route in routes {
                    route.visible_points(shift)?;
                }
                return Ok(frame);
            }
            let travel = return_drag(shift, last_motion);
            let (next, image, next_offset) =
                settled_pan(io, half, travel, offset, |now| self.locate(now, half))?;
            let movement = [next_offset[0] - offset[0], next_offset[1] - offset[1]];
            stopped = movement[0].abs() + movement[1].abs() <= 0.018;
            last_motion = Some((travel, movement));
            drags += 1;
            self.last_pan = Some(CameraView {
                image,
                offset: next_offset,
            });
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
            .visible_points(view.shift(offset))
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

    fn visible_points(&self, offset: Point) -> Result<Vec<Point>> {
        let visible: Vec<_> = self.on_screen(offset).collect();
        if visible.len() == self.points.len() {
            return Ok(visible);
        }
        // Preserve enough of the original scouted half to distribute the wave.
        // Reuse only those verified sites that project clear of the HUD.
        ensure!(
            visible.len() >= self.points.len().div_ceil(2).max(1),
            "Only {} of {} scouted sites are visible (view displacement {offset:?})",
            visible.len(),
            self.points.len()
        );
        Ok((0..self.points.len())
            .map(|i| visible[i * visible.len() / self.points.len()])
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn return_pan_accounts_for_recorded_vertical_overshoot() {
        // Replay 1796297300745 sent a 120px upward drag on a 1080px view,
        // then needed 105px in the opposite direction. Repeating the full
        // correction bounced between the same two displacements.
        let initial_shift = [0., 120. / 1080.];
        let first = return_drag(initial_shift, None);
        let remaining = [0., -105. / 1080.];
        let movement = [0., remaining[1] - initial_shift[1]];
        let second = return_drag(remaining, Some((first, movement)));
        assert_eq!(second[0], 0.);
        assert!((second[1] * 1080. - 56.).abs() < 0.01);
        let measured_gain = movement[1] / first[1];
        assert!((remaining[1] + second[1] * measured_gain).abs() < 1. / 1080.);
    }
}
