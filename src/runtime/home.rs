use super::{
    NativeFlow, Outcome, RuntimeEvent, SearchState,
    flow::{FlowIo, Sample},
    inspect_base,
};
use crate::{
    config::{AttackType, Config},
    home::{DropMode, HomeIo, attack, walls},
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
    pacing: &'a mut AttackPacing,
}

#[derive(Default)]
struct AttackPacing {
    interval: Duration,
    last_start: Option<Instant>,
}

impl AttackPacing {
    fn remaining(&self, now: Instant) -> Duration {
        self.last_start.map_or(Duration::ZERO, |start| {
            self.interval.saturating_sub(now.duration_since(start))
        })
    }
}

impl NativeHome<'_, '_> {
    fn active(&self) -> Result<()> {
        ensure!(self.io.control.is_active(), "session interrupted");
        Ok(())
    }

    fn yield_to_pointer(&self) -> Result<()> {
        platform::wait_for_game_click(self.io.target.game, || self.io.control.is_active());
        self.active()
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

    fn prepare_tap(&mut self, allowed: impl FnOnce(&Frame) -> bool) -> Result<bool> {
        if !self.pacing.interval.is_zero() && self.pacing.last_start.is_some() {
            self.wait(self.pacing.remaining(Instant::now()))?;
            // Battle results can appear while a paced sequence is waiting.
            if !allowed(&self.frame()?) {
                return Ok(false);
            }
        }
        self.yield_to_pointer()?;
        self.pacing.last_start = Some(Instant::now());
        Ok(true)
    }

    fn mouse_tap(&mut self, point: [f64; 2], quick: bool) -> Result<()> {
        if !self.prepare_tap(|frame| attack::deployment_tap_visible(frame, point))? {
            return Ok(());
        }
        let at = self.point(point)?;
        let size = self.size.context("Missing game capture dimensions")?;
        if !platform::foreground_mouse_tap(self.io.target.game, size, at, quick, || {
            self.io.control.is_active()
        })? {
            let gesture = if quick {
                WindowGesture::QuickTap(at)
            } else {
                WindowGesture::Tap(at)
            };
            self.send(gesture, at)?;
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
        self.yield_to_pointer()?;
        let previous_focus = self.io.target.focused;
        let frame = self.io.target.sample_frame()?;
        if self.io.target.focused != previous_focus {
            let state = if self.io.target.focused {
                "foreground"
            } else {
                "background"
            };
            self.progress(format!(
                "Game moved to {state}; refreshed capture and input route"
            ));
        }
        self.size = Some(self.io.target.frame_size);
        Ok(frame)
    }
    fn tap(&mut self, point: [f64; 2]) -> Result<()> {
        self.mouse_tap(point, false)
    }
    fn tap_match_button(&mut self, point: [f64; 2], try_touch: bool) -> Result<bool> {
        let game = self.io.target.game;
        if try_touch && platform::foreground_input_available(game) {
            self.yield_to_pointer()?;
            let at = self.point(point)?;
            if platform::foreground_touch_tap(game, self.io.target.frame_size, at, || {
                self.io.control.is_active()
            })? {
                return Ok(true);
            }
        }
        self.tap(point)?;
        Ok(false)
    }
    fn tap_ability(&mut self, point: [f64; 2], ready: &dyn Fn(&Frame) -> bool) -> Result<bool> {
        if !self.prepare_tap(ready)? {
            return Ok(false);
        }
        let size = self.size.context("Missing game capture dimensions")?;
        let at = self.point(point)?;
        let game = self.io.target.game;
        let target = platform::gesture_target(game, size, at)?;
        if platform::foreground_tap(game, size, at, || self.io.control.is_active())? {
            return Ok(true);
        }
        let anchor = platform::frame_anchor(game, size, at)?;
        ensure!(
            crate::diagnostics::input("hold", "window", size, &[at], 0, || {
                platform::dispatch_held_tap(game, target, anchor, || self.io.control.is_active())
            })?,
            "Hero ability input was interrupted"
        );
        Ok(true)
    }
    fn deployment_batch(&self, requested: usize) -> usize {
        if self.pacing.interval.is_zero() {
            requested
        } else {
            requested.min(1)
        }
    }
    fn drops(&mut self, points: &[[f64; 2]], mode: DropMode) -> Result<()> {
        if mode == DropMode::Held {
            return self.sequential_drops(points);
        }
        let size = self.size.context("Missing game capture dimensions")?;
        for batch in points.chunks(256) {
            if mode == DropMode::Batch
                && self.pacing.interval.is_zero()
                && batch.len() > 1
                && platform::foreground_input_available(self.io.target.game)
            {
                self.yield_to_pointer()?;
                let pixels = batch
                    .iter()
                    .map(|&p| self.point(p))
                    .collect::<Result<Vec<_>>>()?;
                let start = Instant::now();
                if platform::touch_frame(self.io.target.game, size, &pixels, || {
                    self.io.control.is_active()
                })? {
                    self.pacing.last_start = Some(start);
                    self.progress(format!(
                        "Auto Attack / {} simultaneous Windows contacts",
                        batch.len()
                    ));
                    continue;
                }
            }
            for &point in batch {
                self.mouse_tap(point, true)?;
            }
            if batch.len() > 1 {
                self.progress(format!("Auto Attack / {} individual taps", batch.len()));
            }
        }
        Ok(())
    }
    fn drag(&mut self, from: [f64; 2], to: [f64; 2], duration: Duration) -> Result<()> {
        self.yield_to_pointer()?;
        let from = self.point(from)?;
        let to = self.point(to)?;
        let size = self.size.context("Missing game capture dimensions")?;
        if platform::touch_drag(self.io.target.game, size, from, to, duration, || {
            self.io.control.is_active()
        })? {
            return Ok(());
        }
        self.send(WindowGesture::Drag { from, to, duration }, from)
    }
    fn zoom(&mut self, point: [f64; 2], notches: i16) -> Result<()> {
        let at = self.point(point)?;
        self.yield_to_pointer()?;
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
    fn record_result(&mut self) -> Result<()> {
        // Return Home can appear while the rewards are still counting up.
        self.wait(Duration::from_millis(1000))?;
        let began = Instant::now();
        let mut previous = None;
        loop {
            let frame = self.frame()?;
            let reading = attack::rewards::read(&frame, |crop| self.number(crop))?;
            if let Some(reward) = reading
                && previous == reading
            {
                self.active()?;
                let amounts = reward.total();
                let totals = self.io.stats.record_battle(Some(amounts))?;
                (self.report)(RuntimeEvent::Statistics(totals));
                self.progress(format!(
                    "Battle rewards saved · {} gold · {} elixir · {} dark elixir",
                    amounts[0], amounts[1], amounts[2]
                ));
                return Ok(());
            }
            previous = reading;
            if began.elapsed() >= Duration::from_secs(6) {
                self.active()?;
                let totals = self.io.stats.record_battle(None)?;
                (self.report)(RuntimeEvent::Statistics(totals));
                self.progress("Attack counted. Reward amounts were unreadable.".into());
                return Ok(());
            }
            self.wait(Duration::from_millis(250))?;
        }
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
    initial_wall_check: bool,
    pub step: &'static str,
    walls: walls::Round,
    attack: attack::AttackSession,
    pacing: AttackPacing,
    recheck: bool,
    recoveries: u8,
    finished: bool,
}

impl SearchState {
    fn requalify_scout(&mut self, attack: &mut attack::AttackSession, frame: &Frame) -> bool {
        if self.rechecked_identity || !attack.can_requalify_scout(frame) {
            return false;
        }
        self.rechecked_identity = true;
        self.budget.skips = self.skips_before_match;
        *attack = attack::AttackSession::default();
        true
    }
}

impl Session {
    pub fn new(cfg: &Config) -> Option<Self> {
        (cfg.auto_attack || cfg.auto_wall_upgrades).then(|| Self {
            phase: if cfg.auto_wall_upgrades {
                Phase::Walls
            } else {
                Phase::Matchmaking
            },
            initial_wall_check: cfg.auto_wall_upgrades && cfg.auto_attack,
            step: "Home Village / prepare",
            walls: walls::Round::default(),
            attack: attack::AttackSession::default(),
            pacing: AttackPacing::default(),
            recheck: false,
            recoveries: 0,
            finished: false,
        })
    }
    pub fn advanced(&mut self) {
        self.recoveries = 0;
    }

    pub fn can_retry(&mut self, io: &mut NativeFlow<'_>) -> bool {
        if self.recoveries >= 2 || !io.control.is_active() {
            return false;
        }
        for _ in 0..2 {
            platform::wait_for_game_click(io.target.game, || io.control.is_active());
            if !io.control.is_active() {
                return false;
            }
            thread::sleep(Duration::from_millis(100));
            let Ok(frame) = io.target.sample_frame() else {
                return false;
            };
            let recognized = match self.phase {
                Phase::Deployment => {
                    self.attack.same_battle(&frame) || self.attack.results_visible(&frame)
                }
                Phase::Walls => self.walls.can_resume_from(&frame),
                Phase::Scouting => attack::scout_visible(&frame),
                Phase::Matchmaking => attack::matchmaking_recognized(&frame),
            };
            if !recognized {
                return false;
            }
        }
        self.recoveries += 1;
        true
    }

    pub fn interrupted(&mut self) {
        self.recoveries = 0;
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
                Outcome::Matched { pair, progress } => {
                    let Ok(qualified) = attack::AttackSession::qualified(
                        io.last_frame
                            .as_ref()
                            .context("Missing the qualifying opponent capture")?,
                    ) else {
                        state.budget.skips = state.skips_before_match;
                        return Ok(Outcome::Continue);
                    };
                    // Loot can already be legible while the rest of the HUD is fading in.
                    // Keep the search phase active until a later capture confirms both.
                    io.sleep(0.25);
                    if !io.alive() || io.sample(None)? != Sample::Panel(Some(pair)) {
                        state.budget.skips = state.skips_before_match;
                        return Ok(Outcome::Continue);
                    }
                    let revealed = io
                        .last_frame
                        .as_ref()
                        .context("Missing the revealed opponent capture")?;
                    if !qualified.same_scout(revealed) {
                        state.budget.skips = state.skips_before_match;
                        return Ok(Outcome::Continue);
                    }
                    let Ok(session) = attack::AttackSession::qualified(revealed) else {
                        state.budget.skips = state.skips_before_match;
                        return Ok(Outcome::Continue);
                    };
                    self.attack = session;
                    self.pacing.last_start = None;
                    if let Some(reason) = progress {
                        report(RuntimeEvent::Step(format!(
                            "Auto Attack / progress base overrides loot minimum: {reason}"
                        )));
                    }
                    self.phase = Phase::Deployment;
                    Ok(Outcome::Continue)
                }
                other => Ok(other),
            };
        }
        self.pacing.interval = if self.phase == Phase::Deployment {
            Duration::from_millis(cfg.attack_click_delay_ms.into())
        } else {
            Duration::ZERO
        };
        let mut home = NativeHome {
            io,
            report,
            step: &mut self.step,
            size: None,
            pacing: &mut self.pacing,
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
                        if let Err(error) =
                            attack::deploy_around_and_return(&mut home, &mut self.attack)
                        {
                            if error.is::<attack::OpponentMismatch>()
                                && state.requalify_scout(&mut self.attack, &home.frame()?)
                            {
                                self.phase = Phase::Scouting;
                                home.progress("Rechecking the opponent and loot after the scout name became unreadable or changed".into());
                                return Ok(Outcome::Continue);
                            }
                            if !error.is::<attack::UnmappedScout>()
                                || !self.attack.same_scout(&home.frame()?)
                            {
                                return Err(error);
                            }
                            state.budget.skips = state.skips_before_match;
                            state.unmappable = Some(std::mem::take(&mut self.attack));
                            self.phase = Phase::Scouting;
                            report(RuntimeEvent::Step(
                                "Deployment routes unavailable on this scout; looking for the next base"
                                    .into(),
                            ));
                            return Ok(Outcome::Continue);
                        }
                    }
                }
                return Ok(self.returned_home(cfg, state, report));
            }
            Phase::Walls => {
                if self.initial_wall_check
                    && !self.walls.active()
                    && attack::matchmaking_in_progress(&home.frame()?)
                {
                    self.initial_wall_check = false;
                    self.phase = Phase::Matchmaking;
                    return Ok(Outcome::Continue);
                }
                walls::run(&mut home, cfg.wall_storage_percent, &mut self.walls)?;
                let reason = format!(
                    "Auto Wall Upgrades finished ({} confirmed). {}",
                    self.walls.completed(),
                    self.step
                );
                if self.initial_wall_check {
                    self.initial_wall_check = false;
                    self.phase = Phase::Matchmaking;
                    report(RuntimeEvent::Step(reason));
                    return Ok(Outcome::Continue);
                }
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
    fn native_deployment_sends_zero_delay_and_paced_drops_and_honors_pause() -> Result<()> {
        use crate::{
            ocr::{Backend, OcrEngine},
            platform::WindowCapture,
            runtime::{RuntimeControl, Target},
            statistics::StatsStore,
        };
        let hud = Frame::load(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures/home/attack/battle-hud.png"),
        )?;
        let points: Vec<_> = (0..12).map(|i| [0.20 + 0.02 * f64::from(i), 0.4]).collect();
        let control = RuntimeControl::new(true);
        let dir = tempfile::tempdir()?;
        let stats = StatsStore::beside(&dir.path().join("config.json"));
        let mut ocr = OcrEngine::new(Backend::Cpu)?;
        let clicks = platform::fixture::with_battle_window(&hud, |game| {
            let mut target = Target {
                game,
                capture: WindowCapture::new(game.hwnd())?,
                frame_size: [0; 2],
                focused: false,
            };
            let mut flow = NativeFlow {
                target: &mut target,
                stats: &stats,
                ocr: &mut ocr,
                control: &control,
                clock: Instant::now(),
                check_progress: false,
                skip_only: None,
                reveal: Default::default(),
                clicked_scout: None,
                visible_next: None,
                last_frame: None,
                last_input: None,
            };
            let mut home = NativeHome {
                io: &mut flow,
                report: &mut |_| {},
                step: &mut "deployment",
                size: None,
                pacing: &mut AttackPacing::default(),
            };
            assert!(attack::deployment_tap_visible(&home.frame()?, points[0]));
            assert_eq!(home.deployment_batch(points.len()), points.len());
            let start = Instant::now();
            home.drops(&points, DropMode::Batch)?;
            println!(
                "{} zero-delay placements submitted in {:?}",
                points.len(),
                start.elapsed()
            );

            home.pacing.interval = Duration::from_millis(100);
            assert_eq!(home.deployment_batch(points.len()), 1);
            for point in &points[..3] {
                let previous = home.pacing.last_start.unwrap();
                home.drops(&[*point], DropMode::Individual)?;
                assert!(home.pacing.last_start.unwrap() - previous >= home.pacing.interval);
            }
            control.pause();
            assert!(home.drops(&points[..1], DropMode::Held).is_err());
            home.pacing.interval = Duration::ZERO;
            assert!(home.drops(&points, DropMode::Batch).is_err());
            Ok(())
        })?;
        assert_eq!(clicks, points.len() + 3);
        Ok(())
    }

    #[test]
    fn attack_click_interval_credits_delivery_and_verification_time() {
        let start = Instant::now();
        let ms = Duration::from_millis;
        let mut pacing = AttackPacing {
            interval: ms(250),
            last_start: None,
        };
        assert_eq!(pacing.remaining(start), Duration::ZERO);
        pacing.last_start = Some(start);
        assert_eq!(pacing.remaining(start + ms(85)), ms(165));
        assert_eq!(pacing.remaining(start + ms(400)), Duration::ZERO);
        pacing.interval = Duration::ZERO;
        assert_eq!(pacing.remaining(start), Duration::ZERO);
    }

    #[test]
    fn a_scout_name_recheck_discards_the_survey_and_restores_the_skip_budget_once() -> Result<()> {
        let frame = Frame::load(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures/home/attack/emoji-scout.png"),
        )?;
        let mut attack = attack::AttackSession::qualified(&frame)?;
        let mut state = SearchState {
            skips_before_match: 37,
            ..SearchState::default()
        };
        assert!(state.requalify_scout(&mut attack, &frame));
        assert!(!attack.same_scout(&frame));
        assert_eq!((state.total, state.budget.skips), (0, 37));
        attack = attack::AttackSession::qualified(&frame)?;
        assert!(!state.requalify_scout(&mut attack, &frame));
        state.confirmed(1, 2., &mut |_| {});
        assert!(state.requalify_scout(&mut attack, &frame));
        Ok(())
    }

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
