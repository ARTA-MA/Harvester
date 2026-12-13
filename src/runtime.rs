use crate::{
    config::Config,
    imaging::{self, Frame},
    logic::{Budget, Decision, format_number},
    ocr::OcrEngine,
    platform::{
        self, GameWindow, Hotkey, Hotkeys, VirtualDesktop, WindowCapture, desktop::GameDesktop,
    },
    statistics::{Statistics, StatsStore},
};
use anyhow::{Context, Result, ensure};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::Foundation::HWND;

mod flow;
mod home;
use flow::{ClickResult, FlowIo, NextRoute, ProgressCheck, Sample, Scan};

#[derive(Clone)]
pub struct RuntimeControl {
    active: Arc<AtomicBool>,
    quit: Arc<AtomicBool>,
}
impl RuntimeControl {
    pub fn new(active: bool) -> Self {
        Self {
            active: Arc::new(AtomicBool::new(active)),
            quit: Arc::new(AtomicBool::new(false)),
        }
    }
    pub fn start(&self) {
        if !self.is_stopped() {
            self.active.store(true, Ordering::SeqCst);
        }
    }
    pub fn pause(&self) {
        self.active.store(false, Ordering::SeqCst);
    }
    pub fn stop(&self) {
        self.quit.store(true, Ordering::SeqCst);
        self.pause();
    }
    pub fn is_active(&self) -> bool {
        self.active.load(Ordering::SeqCst) && !self.is_stopped()
    }
    pub fn is_stopped(&self) -> bool {
        self.quit.load(Ordering::SeqCst)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuntimeEvent {
    Statistics(Statistics),
    Running,
    Step(String),
    Paused(String),
    Reading {
        gold: i64,
        elixir: i64,
    },
    Skipped {
        total: u64,
    },
    Match {
        gold: i64,
        elixir: i64,
        reason: String,
    },
    Stopped,
}

struct Target {
    game: GameWindow,
    capture: WindowCapture,
    frame_size: [usize; 2],
    focused: bool,
}
impl Target {
    fn sample_frame(&mut self) -> Result<Frame> {
        ensure!(
            self.game.is_open(),
            "The selected game window closed. Choose its new window before starting another search"
        );
        let focused = platform::game_focused(self.game);
        if focused != self.focused {
            self.capture = WindowCapture::new(self.game.hwnd())?;
            self.focused = focused;
        }
        let frame = self.capture.frame()?;
        self.frame_size = [frame.width, frame.height];
        Ok(if frame.height == 1080 {
            frame
        } else {
            frame.normalize()
        })
    }
}
struct NativeFlow<'a> {
    target: &'a mut Target,
    stats: &'a StatsStore,
    ocr: &'a mut OcrEngine,
    control: &'a RuntimeControl,
    clock: Instant,
    check_progress: bool,
    // Set only while skipping a verified, still-unstarted scout with no border.
    skip_only: Option<crate::home::attack::AttackSession>,
    reveal: flow::Reveal,
    clicked_scout: Option<crate::home::attack::AttackSession>,
    visible_next: Option<([usize; 2], crate::home::attack::NextButton)>,
    last_frame: Option<Frame>,
    last_input: Option<([i64; 2], [[Frame; 2]; 2])>,
}
impl FlowIo for NativeFlow<'_> {
    fn now(&self) -> f64 {
        self.clock.elapsed().as_secs_f64()
    }
    fn alive(&self) -> bool {
        self.control.is_active()
    }
    fn sleep(&mut self, seconds: f64) {
        thread::sleep(Duration::from_secs_f64(seconds));
    }
    fn ready_for_next(&mut self, expected: [i64; 2]) -> Result<bool> {
        if !self.control.is_active() {
            return Ok(false);
        }
        Ok(
            self.sample(Some(expected))? == Sample::Panel(Some(expected))
                && self.skip_only.as_ref().is_none_or(|scout| {
                    self.last_frame
                        .as_ref()
                        .is_some_and(|frame| scout.same_scout(frame))
                }),
        )
    }
    fn sample(&mut self, unchanged: Option<[i64; 2]>) -> Result<Sample> {
        platform::wait_for_game_click(self.target.game, || self.control.is_active());
        let frame = self.target.sample_frame()?;
        self.visible_next = None;
        let Some((wide, narrow)) = imaging::loot_crops(&frame)? else {
            self.reveal.ready(self.now(), false);
            return Ok(Sample::NoPanel);
        };
        let Some(button) = crate::home::attack::next_button(&frame) else {
            self.reveal.ready(self.now(), false);
            return Ok(Sample::NoNext);
        };
        // At reveal time the icon boxes grow with saturation, clipping trailing
        // digits across multiple captures. Allow the HUD transition to finish.
        if !self.reveal.ready(self.now(), true) || !self.alive() {
            return Ok(Sample::Panel(None));
        }
        let size = self.target.frame_size;
        self.visible_next = Some((size, button));
        let crops = [wide, narrow];
        // During click confirmation, unchanged pixels still depict the previous loot.
        // A replacement pair always receives three independent OCR calls.
        if let Some((previous, old)) = &self.last_input
            && unchanged == Some(*previous)
            && crops
                .iter()
                .flatten()
                .zip(old.iter().flatten())
                .all(|(a, b)| a.width == b.width && a.height == b.height && a.bgr == b.bgr)
        {
            self.last_frame = Some(frame);
            return Ok(Sample::Panel(Some(*previous)));
        }
        let pair = match self.ocr.read_pair(&crops[0], &crops[1]) {
            Ok(pair) => pair,
            Err(error) => {
                eprintln!("[ocr] read failed: {error:#}");
                crate::diagnostics::emit(|| {
                    crate::diagnostics::Observation::Warning(format!("OCR read failed: {error:#}"))
                });
                None
            }
        };
        if pair.is_some() {
            self.last_frame = Some(frame);
        }
        self.last_input = pair.map(|pair| (pair, crops));
        Ok(Sample::Panel(pair))
    }
    fn progress_base(&mut self) -> Result<ProgressCheck> {
        if !self.check_progress || self.skip_only.is_some() {
            return Ok(ProgressCheck::Ordinary);
        }
        let Some(frame) = self.last_frame.as_ref() else {
            return Ok(ProgressCheck::Ordinary);
        };
        let first = imaging::progress_scores(frame);
        if !first.hit() {
            return Ok(ProgressCheck::Ordinary);
        }
        let Ok(scout) = crate::home::attack::AttackSession::qualified(frame) else {
            return Ok(ProgressCheck::Ordinary);
        };
        for _ in 0..2 {
            self.sleep(0.10);
            if !self.alive() {
                return Ok(ProgressCheck::Changed);
            }
            let fresh = self.target.sample_frame()?;
            if !scout.same_scout(&fresh) {
                return Ok(ProgressCheck::Changed);
            }
            let next = imaging::progress_scores(&fresh);
            if !first.consistent_with(&next) {
                return Ok(ProgressCheck::Ordinary);
            }
            self.last_frame = Some(fresh);
        }
        Ok(ProgressCheck::Verified(first.reason()))
    }
    fn replacement_verified(&self) -> bool {
        self.clicked_scout
            .as_ref()
            .zip(self.last_frame.as_ref())
            .is_some_and(|(previous, frame)| {
                crate::home::attack::AttackSession::qualified(frame).is_ok()
                    && !previous.same_scout(frame)
            })
    }
    fn foreground_available(&self) -> bool {
        platform::foreground_input_available(self.target.game)
    }
    fn click(&mut self, route: NextRoute) -> Result<bool> {
        let game = self.target.game;
        if platform::wait_for_game_click(game, || self.control.is_active()) {
            return Ok(false);
        }
        let active = || self.control.is_active();
        let Some((size, button)) = self.visible_next.take() else {
            return Ok(false);
        };
        let at = match route {
            NextRoute::ForegroundMouse => button.body,
            _ => button.label,
        };
        let point = std::array::from_fn(|axis| (at[axis] * size[axis] as f64) as i32);
        self.clicked_scout = self
            .last_frame
            .as_ref()
            .and_then(|frame| crate::home::attack::AttackSession::qualified(frame).ok());
        match route {
            NextRoute::ForegroundTouch => platform::foreground_touch_tap(game, size, point, active),
            NextRoute::ForegroundMouse => platform::foreground_tap(game, size, point, active),
            NextRoute::WindowTap(target) => platform::dispatch_gesture(
                game,
                target as HWND,
                size,
                platform::WindowGesture::Tap(point),
                active,
            ),
            NextRoute::WindowHold(target) => {
                let anchor = platform::frame_anchor(game, size, point)?;
                crate::diagnostics::input("hold", "window", size, &[point], 0, || {
                    platform::dispatch_next(game, target as HWND, anchor, active)
                })
            }
        }
    }
}

#[derive(Default)]
struct SearchState {
    skips_before_match: i64,
    rechecked_identity: bool,
    unmappable: Option<crate::home::attack::AttackSession>,
    budget: Budget,
    total: u64,
    cached_target: Option<usize>,
    pending: Option<PendingSkip>,
    retried_next: Option<[i64; 2]>,
}
struct PendingSkip {
    scout: Option<crate::home::attack::AttackSession>,
    target: usize,
    pair: [i64; 2],
}
impl SearchState {
    fn confirmed(&mut self, target: usize, now: f64, report: &mut impl FnMut(RuntimeEvent)) {
        self.rechecked_identity = false;
        self.unmappable = None;
        self.retried_next = None;
        self.cached_target = Some(target);
        self.budget.clicked(now);
        self.total += 1;
        report(RuntimeEvent::Skipped { total: self.total });
    }
}
enum Outcome {
    Continue,
    Failure(String),
    Pause(String),
    Matched {
        pair: [i64; 2],
        progress: Option<String>,
    },
}

fn inspect_base(
    io: &mut NativeFlow<'_>,
    cfg: &Config,
    state: &mut SearchState,
    report: &mut impl FnMut(RuntimeEvent),
) -> Result<Outcome> {
    let scan = flow::scan(io, cfg.stable_timeout, cfg.panel_timeout)?;
    if !io.alive() {
        return Ok(Outcome::Continue);
    }
    let (mut pair, saw_clouds) = match scan {
        Scan::Stable { pair, saw_clouds } => (pair, saw_clouds),
        Scan::Cancelled => return Ok(Outcome::Continue),
        Scan::MissingPanel => {
            if let Some(pending) = state.pending.take() {
                state.confirmed(pending.target, io.now(), report);
            }
            return Ok(Outcome::Failure(format!(
                "Loot panel did not appear within {} s",
                cfg.panel_timeout
            )));
        }
        Scan::MissingNext => {
            return Ok(Outcome::Failure(format!(
                "Scouting timed out after {} s. Harvester could not confirm the Next button on the last visible loot panel",
                cfg.panel_timeout
            )));
        }
        Scan::Unstable => {
            return Ok(Outcome::Failure(format!(
                "Could not detect stable loot values within {} s",
                cfg.panel_timeout
            )));
        }
    };
    if let Some(pending) = state.pending.take() {
        let same_scout = pending
            .scout
            .as_ref()
            .zip(io.last_frame.as_ref())
            .is_some_and(|(scout, frame)| scout.same_scout(frame));
        if !saw_clouds && same_scout && pair != pending.pair {
            // The input was posted, but the same opponent now has a corrected
            // loot reading. Evaluate it without charging the skip budget.
            state.retried_next = None;
        } else if !saw_clouds && pair == pending.pair {
            if state.retried_next == Some(pair) {
                return Ok(Outcome::Failure(
                    "Next still has no visible effect after retry".into(),
                ));
            }
            state.retried_next = Some(pair);
            state.cached_target = None;
        } else {
            state.confirmed(pending.target, io.now(), report);
        }
    }
    while io.alive() {
        report(RuntimeEvent::Reading {
            gold: pair[0],
            elixir: pair[1],
        });
        let skip_unmapped = state.unmappable.as_ref().is_some_and(|scout| {
            io.last_frame
                .as_ref()
                .is_some_and(|frame| scout.same_scout(frame))
        });
        if !skip_unmapped {
            state.unmappable = None;
        }
        let progress = if skip_unmapped || cfg.matches(pair) {
            None
        } else {
            match io.progress_base()? {
                ProgressCheck::Ordinary => None,
                ProgressCheck::Verified(reason) => Some(reason),
                ProgressCheck::Changed => return Ok(Outcome::Continue),
            }
        };
        if !io.alive() {
            return Ok(Outcome::Continue);
        }
        let prior_skips = state.budget.skips;
        let decision = if skip_unmapped {
            state.budget.skip(cfg.max_skips)
        } else {
            state.budget.decide(cfg, Some(pair), progress.is_some())
        };
        match decision {
            Decision::Progress | Decision::Match => {
                state.skips_before_match = prior_skips;
                return Ok(Outcome::Matched { pair, progress });
            }
            Decision::PauseBudget => {
                return Ok(Outcome::Pause(format!("hit max_skips={}", cfg.max_skips)));
            }
            Decision::Skip => {}
            _ => return Ok(Outcome::Continue),
        }
        let mut targets: Vec<usize> = platform::click_targets(io.target.game.hwnd())
            .into_iter()
            .map(|h| h as usize)
            .collect();
        if let Some(index) = targets.iter().position(|&h| Some(h) == state.cached_target) {
            targets[..=index].rotate_right(1);
        }
        io.skip_only = state.unmappable.take();
        let click = flow::click_and_confirm(io, &targets, pair, state.retried_next == Some(pair));
        state.unmappable = io.skip_only.take();
        match click? {
            ClickResult::Accepted(target) => {
                state.confirmed(target, io.now(), report);
                break;
            }
            ClickResult::NextBase {
                target,
                pair: replacement,
            } => {
                state.confirmed(target, io.now(), report);
                pair = replacement;
            }
            ClickResult::Changed(target) | ClickResult::Cancelled(target) => {
                state.pending = target.map(|target| PendingSkip {
                    scout: io.clicked_scout.take(),
                    target,
                    pair,
                });
                break;
            }
            ClickResult::Progress(reason) => {
                state.skips_before_match = state.budget.skips;
                return Ok(Outcome::Matched {
                    pair,
                    progress: Some(reason),
                });
            }
            ClickResult::Rejected if state.retried_next != Some(pair) => {
                state.retried_next = Some(pair);
                state.cached_target = None;
                report(RuntimeEvent::Step(
                    "Next unchanged; rechecking opponent and input surface".into(),
                ));
                return Ok(Outcome::Continue);
            }
            ClickResult::Rejected => {
                return Ok(Outcome::Failure(
                    "Next remained visible on the same opponent after input retries. Resume when the Next button is visible".into(),
                ));
            }
        }
    }
    Ok(Outcome::Continue)
}

pub fn run(cfg: &Config, ocr: &mut OcrEngine, stats: &StatsStore) -> Result<()> {
    let control = RuntimeControl::new(false);
    let _console_cancel =
        platform::ConsoleCancel::start(control.active.clone(), control.quit.clone())?;
    let game = GameWindow::from_title(&cfg.window_title)?;
    let keys = Hotkeys::start(control.active.clone(), control.quit.clone())?;
    println!("[bot] F6 = start/pause, F7 = menu.");
    run_controlled(cfg, ocr, &control, game, stats, |event| match event {
        RuntimeEvent::Statistics(_) => {}
        RuntimeEvent::Running => println!("[bot] RUNNING"),
        RuntimeEvent::Step(step) => println!("[bot] {step}"),
        RuntimeEvent::Paused(reason) => println!("[bot] paused: {reason}. F6 to resume."),
        RuntimeEvent::Reading { gold, elixir } => println!(
            "[bot] gold={} elixir={}",
            format_number(gold),
            format_number(elixir)
        ),
        RuntimeEvent::Skipped { total } => println!("[bot] Next confirmed (skips={total})"),
        RuntimeEvent::Match { reason, .. } => {
            println!("[bot] {reason} - paused. F6 to resume.")
        }
        RuntimeEvent::Stopped => println!("[bot] stopped"),
    })?;
    while let Some(event) = keys.try_recv() {
        ensure!(event != Hotkey::Failed, "F6/F7 hotkey listener stopped");
    }
    Ok(())
}

pub fn run_controlled(
    cfg: &Config,
    ocr: &mut OcrEngine,
    control: &RuntimeControl,
    game: GameWindow,
    stats: &StatsStore,
    mut events: impl FnMut(RuntimeEvent),
) -> Result<()> {
    let mut started: Option<Instant> = None;
    let mut clock_error = None;
    let result = search(cfg, ocr, control, game, stats, &mut |event| {
        let now = Instant::now();
        let paused = matches!(event, RuntimeEvent::Paused(_) | RuntimeEvent::Match { .. });
        if let Some(since) = started
            && (paused
                || !matches!(event, RuntimeEvent::Statistics(_))
                    && now.duration_since(since) >= Duration::from_secs(20))
        {
            match stats.add_runtime(now.duration_since(since).as_millis() as u64) {
                Ok(totals) => events(RuntimeEvent::Statistics(totals)),
                Err(e) => {
                    clock_error = Some(e);
                    control.stop();
                }
            }
            started = (!paused).then_some(now);
        }
        if event == RuntimeEvent::Running {
            started.get_or_insert(now);
        }
        events(event);
    });
    let final_time = started
        .map(|since| stats.add_runtime(since.elapsed().as_millis() as u64))
        .transpose();
    if let Ok(Some(totals)) = &final_time {
        events(RuntimeEvent::Statistics(*totals));
    }
    control.stop();
    events(RuntimeEvent::Stopped);
    result?;
    if let Some(error) = clock_error {
        return Err(error);
    }
    final_time.map(|_| ())
}

fn search(
    cfg: &Config,
    ocr: &mut OcrEngine,
    control: &RuntimeControl,
    game: GameWindow,
    stats: &StatsStore,
    events: &mut impl FnMut(RuntimeEvent),
) -> Result<()> {
    cfg.validate_runtime()?;
    if control.is_stopped() {
        return Ok(());
    }
    let vd = if cfg.stay_visible {
        None
    } else {
        Some(
            VirtualDesktop::new()
                .context("Hidden mode could not access Windows virtual desktops")
                .inspect_err(|e| {
                    crate::diagnostics::emit(|| {
                        crate::diagnostics::Observation::Failure(format!("{e:#}"))
                    })
                })?,
        )
    };
    let mut placement = vd.as_ref().map(|vd| GameDesktop::new(vd, game));
    let clock = Instant::now();
    let mut target: Option<Target> = None;
    let mut state = SearchState::default();
    let mut home = home::Session::new(cfg);
    let mut was_active = false;
    let mut failure_reported = false;
    let result = (|| -> Result<()> {
        loop {
            if control.is_stopped() {
                break;
            }
            if !control.is_active() {
                target.take();
                if let Some(placement) = placement.as_mut() {
                    placement.restore()?;
                }
                if was_active {
                    if let Some(session) = home.as_mut() {
                        session.interrupted();
                    }
                    events(RuntimeEvent::Paused("paused by user".into()));
                }
                was_active = false;
                thread::sleep(Duration::from_millis(25));
                continue;
            }
            if !was_active {
                failure_reported = false;
                events(RuntimeEvent::Running);
                was_active = true;
            }
            ensure!(
                game.is_open(),
                "The selected game window closed. Choose its new window before starting another search"
            );
            if target.is_none() {
                let mut prepare = || -> Result<Target> {
                    let target = Target {
                        game,
                        frame_size: [0; 2],
                        focused: platform::game_focused(game),
                        capture: WindowCapture::new(game.hwnd())?,
                    };
                    if let Some(placement) = placement.as_mut() {
                        placement.hide()?;
                    }
                    Ok(target)
                };
                match prepare() {
                    Ok(bound) => target = Some(bound),
                    Err(error) => {
                        let reason = format!(
                            "Could not prepare the selected game window ({}): {error:#}",
                            home::mode(cfg, game)
                        );
                        crate::diagnostics::emit(|| {
                            crate::diagnostics::Observation::Failure(reason.clone())
                        });
                        failure_reported = true;
                        control.pause();
                        if let Some(placement) = placement.as_mut() {
                            placement.restore()?;
                        }
                        events(RuntimeEvent::Paused(reason));
                        was_active = false;
                        platform::beep(500, 400);
                        continue;
                    }
                }
            }
            let mut io = NativeFlow {
                stats,
                target: target.as_mut().context("Capture context was lost")?,
                ocr,
                control,
                clock,
                check_progress: cfg.auto_attack && cfg.stop_on_progress_base,
                skip_only: None,
                reveal: Default::default(),
                clicked_scout: None,
                visible_next: None,
                last_frame: None,
                last_input: None,
            };
            let outcome = if let Some(session) = home.as_mut() {
                let result = session.advance(&mut io, cfg, &mut state, events);
                if !control.is_active() {
                    session.interrupted();
                    continue;
                }
                match result {
                    Ok(Outcome::Pause(reason)) if !session.just_finished() => {
                        session.interrupted();
                        Outcome::Pause(format!(
                            "{} ({}): {reason}",
                            session.step,
                            home::mode(cfg, game)
                        ))
                    }
                    Ok(Outcome::Failure(reason)) => {
                        session.interrupted();
                        Outcome::Failure(format!(
                            "{} ({}): {reason}",
                            session.step,
                            home::mode(cfg, game)
                        ))
                    }
                    Err(error) if session.can_retry(&mut io) => {
                        events(RuntimeEvent::Step(format!(
                            "{} / same game state verified; resuming ({error:#})",
                            session.step
                        )));
                        Outcome::Continue
                    }
                    Err(error) => {
                        session.interrupted();
                        Outcome::Failure(format!(
                            "{} ({}): {error:#}",
                            session.step,
                            home::mode(cfg, game)
                        ))
                    }
                    Ok(other) => {
                        session.advanced();
                        other
                    }
                }
            } else {
                match inspect_base(&mut io, cfg, &mut state, events) {
                    Ok(other) => other,
                    Err(error) => Outcome::Failure(format!(
                        "Loot search / read opponent and confirm Next ({}): {error:#}",
                        home::mode(cfg, game)
                    )),
                }
            };
            if let Outcome::Failure(reason) = &outcome {
                if !control.is_active() {
                    continue;
                }
                crate::diagnostics::emit(|| {
                    crate::diagnostics::Observation::Failure(reason.clone())
                });
                failure_reported = true;
            }
            match outcome {
                Outcome::Continue => {}
                Outcome::Pause(reason) | Outcome::Failure(reason) => {
                    control.pause();
                    target.take();
                    if let Some(placement) = placement.as_mut() {
                        placement.restore()?;
                    }
                    events(RuntimeEvent::Paused(reason));
                    was_active = false;
                    platform::beep(500, 400);
                }
                Outcome::Matched { pair, .. } => {
                    control.pause();
                    was_active = false;
                    target.take();
                    if let Some(placement) = placement.as_mut() {
                        placement.restore()?;
                    }
                    events(RuntimeEvent::Match {
                        gold: pair[0],
                        elixir: pair[1],
                        reason: "MATCH".into(),
                    });
                    platform::beep(1200, 200);
                    platform::beep(1600, 300);
                }
            }
        }
        Ok(())
    })();
    if let Err(error) = &result
        && !failure_reported
        && !control.is_stopped()
    {
        crate::diagnostics::emit(|| crate::diagnostics::Observation::Failure(format!("{error:#}")));
    }
    control.stop();
    drop(target);
    let cleanup = placement.as_mut().map_or(Ok(()), GameDesktop::restore);
    match (result, cleanup) {
        (Err(error), Err(cleanup)) => {
            Err(error.context(format!("Desktop restoration also failed: {cleanup:#}")))
        }
        (result, cleanup) => result.and(cleanup),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shared_gui_and_hotkey_state_supports_resume_pause_and_terminal_stop() {
        let ui = RuntimeControl::new(true);
        let worker = ui.clone();
        assert!(worker.is_active());
        ui.pause();
        assert!(!worker.is_active());
        worker.active.fetch_xor(true, Ordering::SeqCst);
        assert!(ui.is_active());
        ui.pause();
        ui.start();
        assert!(worker.is_active());
        worker.stop();
        ui.start();
        assert!(ui.is_stopped() && !ui.is_active());
    }
}
