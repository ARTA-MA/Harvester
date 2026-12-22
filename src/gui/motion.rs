use super::app::{Action, SessionAction, Tab};
use std::time::{Duration, Instant};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
};

fn prefer_reduced_motion(text: Option<&str>, windows_reduced: impl FnOnce() -> bool) -> bool {
    let setting = text
        .unwrap_or_default()
        .trim_start_matches('\u{feff}')
        .trim();
    // Full motion is the default. Only an explicit "system" opts into Windows changes.
    setting.eq_ignore_ascii_case("reduced")
        || (setting.eq_ignore_ascii_case("system") && windows_reduced())
}

fn reduced_motion() -> bool {
    let setting = std::env::current_exe()
        .and_then(|exe| std::fs::read_to_string(exe.with_file_name("Harvester.motion.txt")))
        .ok();
    prefer_reduced_motion(setting.as_deref(), windows_reduced_motion)
}

fn windows_reduced_motion() -> bool {
    let mut enabled = 1_i32;
    // Windows Settings > Accessibility > Visual effects > Animation effects.
    let success = unsafe {
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut enabled).cast(), 0)
    };
    success != 0 && enabled == 0
}

#[derive(Clone, Copy)]
pub struct Transition {
    from: f32,
    to: f32,
    start: Instant,
    duration: Duration,
}

impl Transition {
    fn new(from: f32, to: f32, start: Instant, millis: u64) -> Self {
        Self {
            from,
            to,
            start,
            duration: Duration::from_millis(millis),
        }
    }

    fn fraction(self, now: Instant) -> f32 {
        if self.duration.is_zero() {
            return 1.;
        }
        now.saturating_duration_since(self.start)
            .div_duration_f32(self.duration)
            .min(1.)
    }

    fn linear(self, now: Instant) -> f32 {
        self.from + (self.to - self.from) * self.fraction(now)
    }

    pub fn value(self, now: Instant) -> f32 {
        self.to + (self.from - self.to) * (1. - self.fraction(now)).powi(3)
    }

    fn running(self, now: Instant) -> bool {
        self.from != self.to && now.saturating_duration_since(self.start) < self.duration
    }
}

// Durations and offsets below come from the four session transitions in
// Harvester session.bm. All tracks sample the same monotonic frame time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Phase {
    Start,
    Running,
    Match,
    Stop,
}

impl Phase {
    fn duration(self) -> Duration {
        Duration::from_millis(match self {
            Self::Start | Self::Stop => 220,
            Self::Running => 100,
            Self::Match => 250,
        })
    }
}

#[derive(Clone, Copy)]
struct Session {
    phase: Phase,
    start: Instant,
    from: SessionAction,
    from_match: bool,
    restarting: bool,
    running_queued: bool,
    initial_lock: f32,
    initial_shift: f32,
    initial_checks: (f32, f32),
}

#[derive(Clone, Copy)]
pub(super) struct SessionFrame {
    pub phase: Phase,
    pub elapsed_ms: f32,
    pub progress: f32,
    pub from: SessionAction,
    pub from_match: bool,
    pub restarting: bool,
    initial_lock: f32,
    initial_shift: f32,
    pub initial_checks: (f32, f32),
}

impl SessionFrame {
    pub fn enter(self, delay_ms: u64, duration_ms: u64) -> f32 {
        ((self.elapsed_ms - delay_ms as f32) / duration_ms as f32).clamp(0., 1.)
    }

    pub fn exit(self, duration_ms: u64) -> f32 {
        1. - self.enter(0, duration_ms)
    }

    pub fn locked(self) -> f32 {
        match self.phase {
            Phase::Start => self.initial_lock + (1. - self.initial_lock) * self.progress,
            Phase::Stop => self.initial_lock * (1. - self.progress),
            _ => 1.,
        }
    }

    pub fn value_shift(self) -> f32 {
        match self.phase {
            Phase::Start => 1. - (1. - self.initial_shift) * (1. - self.enter(50, 150)).powi(3),
            Phase::Stop => self.initial_shift * (1. - self.progress),
            _ => 1.,
        }
    }
}

impl Session {
    fn frame(self, now: Instant) -> Option<SessionFrame> {
        let mut phase = self.phase;
        let mut elapsed = now.saturating_duration_since(self.start);
        if self.running_queued && elapsed >= phase.duration() {
            elapsed -= phase.duration();
            phase = Phase::Running;
        }
        if elapsed >= phase.duration() {
            return None;
        }
        let t = elapsed.div_duration_f32(phase.duration());
        let progress = match phase {
            Phase::Start => 1. - (1. - t).powi(3),
            Phase::Running => 1. - (1. - t).powi(2),
            Phase::Match if t < 0.5 => 2. * t * t,
            Phase::Match => 1. - 2. * (1. - t).powi(2),
            Phase::Stop => t * t,
        };
        Some(SessionFrame {
            phase,
            elapsed_ms: elapsed.div_duration_f32(Duration::from_millis(1)),
            progress,
            from: if phase == Phase::Running {
                SessionAction::Pause
            } else {
                self.from
            },
            from_match: self.from_match,
            restarting: self.restarting,
            initial_lock: self.initial_lock,
            initial_shift: self.initial_shift,
            initial_checks: self.initial_checks,
        })
    }
}

pub struct Motion {
    pub tab: Transition,
    pub reduced: bool,
    editor: Transition,
    shade: Transition,
    offset: Transition,
    session: Option<Session>,
    #[cfg(test)]
    hide_checks: bool,
    hover: Vec<(Action, Transition)>,
    press: Option<(Action, Transition)>,
}

impl Motion {
    pub fn new(tab: Tab) -> Self {
        let position = tab as u8 as f32;
        Self {
            tab: Transition::new(position, position, Instant::now(), 200),
            reduced: reduced_motion(),
            editor: Transition::new(0., 0., Instant::now(), 0),
            shade: Transition::new(0., 0., Instant::now(), 0),
            offset: Transition::new(0., 0., Instant::now(), 0),
            session: None,
            #[cfg(test)]
            hide_checks: false,
            hover: Vec::new(),
            press: None,
        }
    }

    pub fn navigate(&mut self, tab: Tab) {
        let now = Instant::now();
        let end = tab as u8 as f32;
        if self.tab.to != end {
            self.tab = Transition::new(
                self.tab.value(now),
                end,
                now,
                if self.reduced { 0 } else { 180 },
            );
        }
    }

    pub fn refresh_preferences(&mut self) {
        self.set_reduced_motion(reduced_motion());
    }

    fn set_reduced_motion(&mut self, reduced: bool) {
        self.reduced = reduced;
        if self.reduced {
            self.tab.duration = Duration::ZERO;
            self.editor.duration = Duration::ZERO;
            self.shade.duration = Duration::ZERO;
            self.offset.duration = Duration::ZERO;
            self.session = None;
            for (_, fade) in &mut self.hover {
                fade.duration = Duration::ZERO;
            }
            if let Some((_, fade)) = &mut self.press {
                fade.duration = Duration::ZERO;
            }
        }
    }

    pub fn set_editor(&mut self, open: bool) {
        self.set_editor_at(open, Instant::now());
    }

    pub(super) fn set_editor_at(&mut self, open: bool, now: Instant) {
        // Reverse an interrupted transition at its sampled position and opacity.
        let panel = self.editor(now);
        let shade = self.shade(now);
        let offset = if open && panel == 0. {
            -8.
        } else {
            self.editor_offset(now)
        };
        let target = if open { 1. } else { 0. };
        let ms = |duration| if self.reduced { 0 } else { duration };
        let delay = ms(if open && panel == 0. { 30 } else { 0 });
        let start = now + Duration::from_millis(delay);
        let length = ms(if open { 150 } else { 130 });
        self.editor = Transition::new(panel, target, start, length);
        self.shade = Transition::new(shade, target, now, ms(if open { 120 } else { 130 }));
        self.offset = Transition::new(offset, if open { 0. } else { -6. }, start, length);
    }

    pub fn editor(&self, now: Instant) -> f32 {
        let opacity = self.editor.linear(now);
        if self.editor.to == 0. {
            // The closing panel also fades with its quadratic travel.
            opacity * (1. - self.editor.fraction(now).powi(2))
        } else {
            opacity
        }
    }

    pub fn shade(&self, now: Instant) -> f32 {
        self.shade.linear(now)
    }

    pub fn editor_offset(&self, now: Instant) -> f32 {
        let offset = self.offset;
        if self.editor.to == 1. {
            offset.value(now)
        } else {
            offset.from + (offset.to - offset.from) * offset.fraction(now).powi(2)
        }
    }

    pub(super) fn session(&self, now: Instant) -> Option<SessionFrame> {
        self.session?.frame(now)
    }

    pub(super) fn cancel_session(&mut self) {
        self.session = None;
    }

    pub(super) fn begin(&mut self, phase: Phase, from: SessionAction, now: Instant) {
        self.begin_from(phase, from, from == SessionAction::Resume, false, now);
    }

    pub(super) fn begin_from(
        &mut self,
        phase: Phase,
        from: SessionAction,
        from_match: bool,
        restarting: bool,
        now: Instant,
    ) {
        if self.reduced {
            self.session = None;
            return;
        }
        let previous = self.session(now);
        // OCR may be ready before the buttons finish changing. Let that motion
        // finish without delaying any updates to actual readings or controls.
        if phase == Phase::Running
            && previous.is_some_and(|f| f.phase == Phase::Start)
            && let Some(session) = &mut self.session
        {
            session.running_queued = true;
            return;
        }
        let initial = if phase == Phase::Start { 0. } else { 1. };
        self.session = Some(Session {
            phase,
            start: now,
            from,
            from_match,
            restarting,
            running_queued: false,
            initial_lock: previous.map_or(initial, SessionFrame::locked),
            initial_shift: previous.map_or(initial, SessionFrame::value_shift),
            initial_checks: self.checks(now),
        });
    }

    pub fn matched(&mut self) {
        self.begin(Phase::Match, SessionAction::Pause, Instant::now());
    }

    #[cfg(test)]
    pub(super) fn hold_before_checks(&mut self) {
        self.hide_checks = true;
        self.cancel_session();
    }

    pub fn checks(&self, now: Instant) -> (f32, f32) {
        #[cfg(test)]
        if self.hide_checks {
            return (0., 0.);
        }
        match self.session(now) {
            Some(f) if f.phase == Phase::Match => {
                let rise = |delay| 1. - (1. - f.enter(delay, 140)).powi(3);
                (rise(50), rise(100))
            }
            Some(f) if f.phase == Phase::Stop && f.from_match => {
                let (gold, elixir) = f.initial_checks;
                (gold * f.exit(60), elixir * f.exit(60))
            }
            _ => (1., 1.),
        }
    }

    pub fn hover(&mut self, old: Option<Action>, new: Option<Action>) {
        let now = Instant::now();
        self.hover
            .retain(|(_, fade)| fade.to > 0. || fade.running(now));
        for (action, target) in [(old, 0.), (new, 1.)] {
            if let Some(action) = action {
                if let Some((_, fade)) = self.hover.iter_mut().find(|(a, _)| *a == action) {
                    *fade = Transition::new(
                        fade.value(now),
                        target,
                        now,
                        if self.reduced { 0 } else { 140 },
                    );
                } else if target > 0. {
                    self.hover.push((
                        action,
                        Transition::new(0., target, now, if self.reduced { 0 } else { 140 }),
                    ));
                }
            }
        }
    }

    pub fn press(&mut self, action: Action) {
        self.press = Some((action, Transition::new(1., 1., Instant::now(), 0)));
    }

    pub fn release(&mut self) {
        if let Some((_, fade)) = &mut self.press
            && fade.to > 0.
        {
            let now = Instant::now();
            *fade = Transition::new(fade.value(now), 0., now, if self.reduced { 0 } else { 90 });
        }
    }

    pub fn running(&self, now: Instant) -> bool {
        self.tab.running(now)
            || self.editor.running(now)
            || self.shade.running(now)
            || self.session(now).is_some()
            || self.hover.iter().any(|(_, fade)| fade.running(now))
            || self.press.is_some_and(|(_, fade)| fade.running(now))
    }

    pub fn highlight(&self, action: Action, now: Instant) -> (f32, f32) {
        let hover = self
            .hover
            .iter()
            .find(|(a, _)| *a == action)
            .map_or(0., |(_, fade)| fade.value(now));
        let press = self
            .press
            .filter(|(a, _)| *a == action)
            .map_or(0., |(_, fade)| fade.value(now));
        (hover, press)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_rise_with_staggered_cubic_easing_after_the_match() {
        let mut motion = Motion::new(Tab::Home);
        motion.set_reduced_motion(false);
        let start = Instant::now();
        motion.begin(Phase::Match, SessionAction::Pause, start);
        let at = |ms| start + Duration::from_millis(ms);
        assert_eq!(motion.checks(at(50)), (0., 0.));
        assert_eq!(motion.checks(at(120)).0, 0.875);
        assert_eq!(motion.checks(at(170)).1, 0.875);
        assert_eq!(motion.checks(at(240)), (1., 1.));
        assert!(motion.running(at(249)));
        assert!(!motion.running(at(250)));

        motion.hold_before_checks();
        assert_eq!(motion.checks(at(120_000)), (0., 0.));
        assert!(!motion.running(at(120_000)));
    }

    #[test]
    fn only_system_motion_consults_windows() {
        let unexpected = || panic!("Windows should only be queried in system mode");
        for setting in [None, Some(""), Some("unknown"), Some("\u{feff}FULL\r\n")] {
            assert!(!prefer_reduced_motion(setting, unexpected));
        }
        assert!(prefer_reduced_motion(Some(" reduced "), unexpected));
        assert!(prefer_reduced_motion(Some("\u{feff}System\r\n"), || true));
        assert!(!prefer_reduced_motion(Some("system"), || false));
    }

    #[test]
    fn disabling_windows_animations_does_not_interrupt_default_motion() {
        let mut motion = Motion::new(Tab::Home);
        motion.set_reduced_motion(prefer_reduced_motion(None, || false));
        let start = Instant::now();
        motion.set_editor_at(true, start);
        motion.set_reduced_motion(prefer_reduced_motion(None, || true));
        let halfway = start + Duration::from_millis(105);
        assert_eq!(motion.editor(halfway), 0.5);
        assert!(motion.running(halfway));
        assert!(!motion.running(start + Duration::from_millis(180)));
    }

    #[test]
    fn fast_ocr_keeps_the_start_transition_and_early_stop_reverses_it() {
        let mut motion = Motion::new(Tab::Home);
        motion.set_reduced_motion(false);
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        motion.begin(Phase::Start, SessionAction::Start, start);
        motion.begin(Phase::Running, SessionAction::Pause, at(15));
        let halfway = motion.session(at(110)).unwrap();
        assert_eq!(halfway.phase, Phase::Start);
        assert_eq!(halfway.locked(), 0.875);
        assert_eq!(motion.session(at(220)).unwrap().phase, Phase::Running);
        assert_eq!(motion.session(at(270)).unwrap().progress, 0.75);
        assert!(!motion.running(at(320)));

        motion.begin(Phase::Stop, SessionAction::Pause, at(110));
        let reversed = motion.session(at(110)).unwrap();
        assert_eq!(halfway.locked(), reversed.locked());
        assert_eq!(halfway.value_shift(), reversed.value_shift());
        assert!(motion.session(at(220)).unwrap().locked() < reversed.locked());
        assert!(!motion.running(at(330)));
    }

    #[test]
    fn editor_staggers_and_reverses_without_a_jump() {
        let mut motion = Motion::new(Tab::Home);
        motion.set_reduced_motion(false);
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        motion.set_editor_at(true, start);
        assert_eq!(motion.editor(at(30)), 0.);
        assert_eq!(motion.shade(at(60)), 0.5);
        assert_eq!(motion.editor(at(105)), 0.5);
        assert_eq!(motion.editor_offset(at(105)), -1.);
        motion.set_editor_at(false, at(105));
        assert_eq!(motion.editor(at(105)), 0.5);
        assert_eq!(motion.editor_offset(at(105)), -1.);
        assert_eq!(motion.editor(at(170)), 0.1875);
        assert_eq!(motion.editor_offset(at(170)), -2.25);
        assert!(!motion.running(at(235)));
    }

    #[test]
    fn closing_editor_fades_ahead_of_the_shade_and_can_reopen_midway() {
        let mut motion = Motion::new(Tab::Home);
        motion.set_reduced_motion(false);
        let start = Instant::now();
        motion.set_editor_at(true, start);
        let close = start + Duration::from_millis(180);
        motion.set_editor_at(false, close);
        // Save and Cancel contrast in reference frames 170–178, at 60 Hz.
        let opacity = [1., 0.865, 0.682, 0.529, 0.359, 0.218, 0.088, 0.012, 0.];
        for (i, expected) in opacity.into_iter().enumerate() {
            let now = close + Duration::from_secs_f64(i as f64 / 60.);
            assert!((motion.editor(now) - expected).abs() < 0.013);
        }
        let mid = close + Duration::from_millis(65);
        for reopen in [false, true] {
            if reopen {
                motion.set_editor_at(true, mid);
            }
            assert_eq!(motion.editor(mid), 0.375);
            assert_eq!(motion.shade(mid), 0.5);
            assert_eq!(motion.editor_offset(mid), -1.5);
        }
    }

    #[test]
    fn enabling_reduced_motion_settles_transitions_and_keeps_held_feedback() {
        let mut motion = Motion::new(Tab::Home);
        motion.set_reduced_motion(false);
        motion.navigate(Tab::Settings);
        motion.set_editor(true);
        motion.matched();
        motion.hover(None, Some(Action::Save));
        motion.press(Action::Save);
        motion.set_reduced_motion(true);

        let now = Instant::now();
        assert_eq!(motion.tab.value(now), Tab::Settings as u8 as f32);
        assert_eq!(motion.editor(now), 1.);
        assert_eq!(motion.checks(now), (1., 1.));
        assert_eq!(motion.highlight(Action::Save, now), (1., 1.));
        assert!(!motion.running(now));
        motion.release();
        assert_eq!(motion.highlight(Action::Save, now), (1., 0.));
        motion.set_reduced_motion(false);
        assert!(!motion.running(now));
    }
}
