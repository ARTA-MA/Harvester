use crate::imaging::Frame;
use anyhow::Result;
use std::time::Duration;

pub(crate) mod attack;
mod vision;
pub(crate) mod walls;

/// Points are fractions of the full captured window, including any window frame.
pub(crate) trait HomeIo {
    fn frame(&mut self) -> Result<Frame>;
    fn tap(&mut self, point: [f64; 2]) -> Result<()>;
    fn tap_ability(&mut self, point: [f64; 2]) -> Result<()> {
        self.tap(point)
    }
    fn deployment_batch(&self, requested: usize) -> usize {
        requested
    }
    fn drops(&mut self, points: &[[f64; 2]]) -> Result<()> {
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
