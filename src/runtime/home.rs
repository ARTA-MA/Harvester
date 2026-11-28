use super::{NativeFlow, Outcome, RuntimeEvent, SearchState, inspect_base};
use crate::{
    config::{AttackType, Config},
    home::{HomeIo, attack, walls},
    imaging::Frame,
    platform::{self, GameWindow, WindowGesture},
};
use anyhow::{Context, Result, ensure};
use std::{
    thread,
    time::{Duration, Instant},
};

pub(super) fn mode(cfg: &Config, game: GameWindow) -> &'static str {
    if !cfg.stay_visible {
        "Hidden"
    } else if platform::game_focused(game) {
        "Visible, focused"
    } else {
        "Visible, background"
    }
}

struct NativeHome<'a, 'b> {
    io: &'a mut NativeFlow<'b>,
    report: &'a mut dyn FnMut(RuntimeEvent),
    step: &'a mut &'static str,
    size: Option<[usize; 2]>,
    last_press: Option<Instant>,
}

impl NativeHome<'_, '_> {
    fn active(&self) -> Result<()> {
        ensure!(self.io.control.is_active(), "session interrupted");
        Ok(())
    }

    fn point(&self, point: [f64; 2]) -> Result<[i32; 2]> {
        let size = self.size.context("Gesture requested before a capture")?;
        ensure!(
            point.iter().all(|v| (0.0..1.0).contains(v)),
            "Gesture is outside the captured window"
        );
        Ok([
            (point[0] * size[0] as f64) as i32,
            (point[1] * size[1] as f64) as i32,
        ])
    }

    fn next_contact(&self) -> Result<()> {
        // Preserve the selection-to-placement interval even across input batches.
        while self
            .last_press
            .is_some_and(|t| t.elapsed() < Duration::from_millis(14))
        {
            self.active()?;
            if unsafe { windows_sys::Win32::Graphics::Dwm::DwmFlush() } < 0 {
                thread::yield_now();
            }
        }
        Ok(())
    }

    fn send(&mut self, gesture: WindowGesture, start: [i32; 2]) -> Result<()> {
        self.active()?;
        let size = self.size.context("Missing game capture dimensions")?;
        let game = self.io.target.game;
        let target = platform::gesture_target(game, size, start)?;
        let dragging = matches!(gesture, WindowGesture::Drag { .. });
        if dragging {
            (self.report)(RuntimeEvent::Step(format!("{} / dragging", self.step)));
        }
        let delivered = platform::dispatch_gesture(game, target, size, gesture, || {
            self.io.control.is_active()
        })?;
        ensure!(delivered, "session interrupted");
        if dragging {
            (self.report)(RuntimeEvent::Step(format!("{} / drag finished", self.step)));
        }
        Ok(())
    }
}

impl HomeIo for NativeHome<'_, '_> {
    fn frame(&mut self) -> Result<Frame> {
        self.active()?;
        ensure!(self.io.target.game.is_open(), "Selected game window closed");
        let frame = self.io.target.capture.frame()?;
        self.size = Some([frame.width, frame.height]);
        Ok(if frame.height == 1080 {
            frame
        } else {
            frame.normalize()
        })
    }
    fn tap(&mut self, point: [f64; 2]) -> Result<()> {
        let at = self.point(point)?;
        self.send(WindowGesture::Tap(at), at)?;
        self.last_press = Some(Instant::now());
        Ok(())
    }
    fn drops(&mut self, points: &[[f64; 2]]) -> Result<()> {
        let size = self.size.context("Missing game capture dimensions")?;
        for batch in points.chunks(256) {
            self.active()?;
            let pixels = batch
                .iter()
                .map(|&p| self.point(p))
                .collect::<Result<Vec<_>>>()?;
            self.next_contact()?;
            let touched = platform::touch_frame(self.io.target.game, size, &pixels, || {
                self.io.control.is_active()
            })?;
            if touched {
                self.last_press = Some(Instant::now());
            } else {
                self.sequential_drops(batch)?;
            }
            if batch.len() > 1 {
                let input = if touched {
                    "simultaneous Windows contacts"
                } else {
                    "window-targeted taps"
                };
                self.progress(format!("Auto Attack / {} {input}", batch.len()));
            }
        }
        Ok(())
    }
    fn sequential_drops(&mut self, points: &[[f64; 2]]) -> Result<()> {
        for &point in points {
            self.next_contact()?;
            self.tap(point)?;
        }
        Ok(())
    }
    fn drag(&mut self, from: [f64; 2], to: [f64; 2], duration: Duration) -> Result<()> {
        let from = self.point(from)?;
        let to = self.point(to)?;
        self.send(WindowGesture::Drag { from, to, duration }, from)
    }
    fn zoom(&mut self, point: [f64; 2], notches: i16) -> Result<()> {
        let at = self.point(point)?;
        self.send(WindowGesture::Zoom { at, notches }, at)
    }
    fn wait(&mut self, duration: Duration) -> Result<()> {
        let end = Instant::now() + duration;
        loop {
            self.active()?;
            let remaining = end.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Ok(());
            }
            thread::sleep(remaining.min(Duration::from_millis(16)));
        }
    }
    fn number(&mut self, crop: &Frame) -> Result<Option<i64>> {
        self.active()?;
        self.io.ocr.read_verified_number(crop)
    }
    fn step(&mut self, description: &'static str) {
        *self.step = description;
        (self.report)(RuntimeEvent::Step(description.into()));
    }
    fn progress(&mut self, description: String) {
        (self.report)(RuntimeEvent::Step(description));
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Matchmaking,
    Scouting,
    Deployment,
    Walls,
}

pub(super) struct Session {
    phase: Phase,
    pub step: &'static str,
    walls: walls::Round,
    attack: attack::AttackSession,
    recheck: bool,
    finished: bool,
}

impl Session {
    pub fn new(cfg: &Config) -> Option<Self> {
        (cfg.auto_attack || cfg.auto_wall_upgrades).then(|| Self {
            phase: if cfg.auto_attack {
                Phase::Matchmaking
            } else {
                Phase::Walls
            },
            step: "Home Village / prepare",
            walls: walls::Round::default(),
            attack: attack::AttackSession::default(),
            recheck: false,
            finished: false,
        })
    }
    pub fn interrupted(&mut self) {
        self.recheck = self.phase == Phase::Deployment;
    }
    pub fn just_finished(&self) -> bool {
        self.finished
    }

    fn finish_cycle(
        &mut self,
        cfg: &Config,
        reason: String,
        report: &mut impl FnMut(RuntimeEvent),
    ) -> Outcome {
        if cfg.auto_attack {
            self.phase = Phase::Matchmaking;
            if cfg.attack_type == AttackType::AroundTheBase {
                report(RuntimeEvent::Step(reason));
                return Outcome::Continue;
            }
        }
        self.finished = true;
        Outcome::Pause(reason)
    }

    fn returned_home(
        &mut self,
        cfg: &Config,
        state: &mut SearchState,
        report: &mut impl FnMut(RuntimeEvent),
    ) -> Outcome {
        // Only the session's confirmed skip total and wall purchases carry into another battle.
        self.attack = attack::AttackSession::default();
        *state = SearchState {
            total: state.total,
            ..SearchState::default()
        };
        let reason = "Auto Attack returned to Home Village".to_owned();
        if cfg.auto_wall_upgrades {
            report(RuntimeEvent::Step(reason));
            self.phase = Phase::Walls;
            return Outcome::Continue;
        }
        self.finish_cycle(cfg, reason, report)
    }

    pub fn advance(
        &mut self,
        io: &mut NativeFlow<'_>,
        cfg: &Config,
        state: &mut SearchState,
        report: &mut impl FnMut(RuntimeEvent),
    ) -> Result<Outcome> {
        self.finished = false;
        if self.recheck {
            if attack::scout_visible(&io.target.sample_frame()?) {
                self.phase = Phase::Scouting;
            }
            self.recheck = false;
        }
        if self.phase == Phase::Scouting {
            if self.step != "Auto Attack / inspect opponent loot and confirm Next" {
                self.step = "Auto Attack / inspect opponent loot and confirm Next";
                report(RuntimeEvent::Step(self.step.into()));
            }
            return match inspect_base(io, cfg, state, report)? {
                Outcome::Matched { progress: None, .. } => {
                    self.attack = attack::AttackSession::qualified(
                        io.last_frame
                            .as_ref()
                            .context("Missing the qualifying opponent capture")?,
                    )?;
                    self.phase = Phase::Deployment;
                    Ok(Outcome::Continue)
                }
                other => Ok(other),
            };
        }
        let mut home = NativeHome {
            io,
            report,
            step: &mut self.step,
            size: None,
            last_press: None,
        };
        match self.phase {
            Phase::Matchmaking => {
                attack::matchmake(&mut home)?;
                self.phase = Phase::Scouting;
            }
            Phase::Deployment => {
                match cfg.attack_type {
                    AttackType::SingleEdge => {
                        attack::deploy_and_return(&mut home, &mut self.attack)?
                    }
                    AttackType::AroundTheBase => {
                        attack::deploy_around_and_return(&mut home, &mut self.attack)?
                    }
                }
                return Ok(self.returned_home(cfg, state, report));
            }
            Phase::Walls => {
                walls::run(&mut home, cfg.wall_storage_percent, &mut self.walls)?;
                let reason = format!(
                    "Auto Wall Upgrades finished ({} confirmed). {}",
                    self.walls.completed(),
                    self.step
                );
                return Ok(self.finish_cycle(cfg, reason, report));
            }
            Phase::Scouting => unreachable!(),
        }
        Ok(Outcome::Continue)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_attack_starts_a_fresh_search_after_each_verified_return() {
        let mut cfg = Config {
            auto_attack: true,
            attack_type: AttackType::AroundTheBase,
            ..Config::default()
        };
        let mut session = Session::new(&cfg).unwrap();
        let mut state = SearchState::default();
        let mut observed = Vec::new();
        for _ in 0..2 {
            state.confirmed(42, 0., &mut |_| {});
            session.phase = Phase::Deployment;
            assert!(matches!(
                session.returned_home(&cfg, &mut state, &mut |e| observed.push(e)),
                Outcome::Continue
            ));
            assert!(session.phase == Phase::Matchmaking && !session.just_finished());
            assert_eq!(state.budget.skips, 0);
            assert!(state.cached_target.is_none() && state.pending.is_none());
        }
        assert_eq!(state.total, 2);
        assert_eq!(observed.len(), 2);

        cfg.auto_wall_upgrades = true;
        assert!(matches!(
            session.returned_home(&cfg, &mut state, &mut |_| {}),
            Outcome::Continue
        ));
        assert!(session.phase == Phase::Walls);
        assert!(matches!(
            session.finish_cycle(&cfg, "Walls finished".into(), &mut |_| {}),
            Outcome::Continue
        ));
        assert!(session.phase == Phase::Matchmaking);

        cfg.auto_wall_upgrades = false;
        cfg.attack_type = AttackType::SingleEdge;
        assert!(matches!(
            session.returned_home(&cfg, &mut state, &mut |_| {}),
            Outcome::Pause(_)
        ));
        assert!(session.just_finished());
    }
}
