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

impl Perimeter {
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
            if stopped || near_anchor {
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
            if drags == 4 {
                bail!(
                    "Could not reach the scouted {half:?} sites after four drags (view displacement {shift:?})"
                );
            }
            let travel = [
                (-shift[0]).clamp(-0.17, 0.17),
                (-shift[1]).clamp(-0.20, 0.20),
            ];
            let (next, image, next_offset) =
                settled_pan(io, half, travel, offset, |now| self.locate(now, half))?;
            stopped =
                (next_offset[0] - offset[0]).abs() + (next_offset[1] - offset[1]).abs() <= 0.018;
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
