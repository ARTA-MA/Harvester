use crate::imaging::Frame;
use anyhow::Result;
use std::time::Duration;

pub(crate) mod attack;
mod vision;
pub(crate) mod walls;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum DropMode {
    #[default]
    Batch,
    Individual,
    Held,
}

impl DropMode {
    /// Some receivers accept only the primary touch or sample mouse buttons once per frame.
    fn reconcile(&mut self, sent: usize, accepted: usize) {
        if accepted < sent {
            *self = if *self == Self::Batch && accepted > 0 {
                Self::Individual
            } else {
                Self::Held
            };
        }
    }
}

/// Points are fractions of the full captured window, including any window frame.
pub(crate) trait HomeIo {
    fn frame(&mut self) -> Result<Frame>;
    fn tap(&mut self, point: [f64; 2]) -> Result<()>;
    /// Returns whether the matchmaking button received a foreground touch attempt.
    fn tap_match_button(&mut self, point: [f64; 2], _try_touch: bool) -> Result<bool> {
        self.tap(point)?;
        Ok(false)
    }
    /// Recheck the battle and card if input pacing requires a new capture.
    fn tap_ability(&mut self, point: [f64; 2], _ready: &dyn Fn(&Frame) -> bool) -> Result<bool> {
        self.tap(point)?;
        Ok(true)
    }
    fn deployment_batch(&self, requested: usize) -> usize {
        requested
    }
    fn drops(&mut self, points: &[[f64; 2]], _mode: DropMode) -> Result<()> {
        self.sequential_drops(points)
    }
    fn sequential_drops(&mut self, points: &[[f64; 2]]) -> Result<()> {
        for &p in points {
            self.tap(p)?;
        }
        Ok(())
    }
    fn drag(&mut self, from: [f64; 2], to: [f64; 2], duration: Duration) -> Result<()>;
    fn zoom(&mut self, point: [f64; 2], notches: i16) -> Result<()>;
    fn wait(&mut self, duration: Duration) -> Result<()>;
    fn number(&mut self, crop: &Frame) -> Result<Option<i64>>;
    fn record_result(&mut self) -> Result<()> {
        Ok(())
    }
    fn step(&mut self, description: &'static str);
    fn progress(&mut self, _description: String) {}
}
