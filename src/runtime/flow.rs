use crate::logic::{StableReader, StableStep};
use anyhow::Result;

const FRAME_PERIOD: f64 = 1.0 / 60.0;
const CLICK_TIMEOUT: f64 = 2.5;

#[derive(Default)]
pub(crate) struct Reveal {
    since: Option<f64>,
}
impl Reveal {
    pub(crate) fn ready(&mut self, now: f64, next_visible: bool) -> bool {
        if !next_visible {
            self.since = None;
            return false;
        }
        now - *self.since.get_or_insert(now) >= 0.25
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Sample {
    NoPanel,
    Panel(Option<[i64; 2]>),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) enum ProgressCheck {
    #[default]
    Ordinary,
    Verified(String),
    Changed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum NextRoute {
    Foreground,
    WindowHold(usize),
    WindowTap(usize),
}

pub(super) trait FlowIo {
    fn now(&self) -> f64;
    fn alive(&self) -> bool;
    fn progress_base(&mut self) -> Result<ProgressCheck>;
    fn sleep(&mut self, seconds: f64);
    fn ready_for_next(&mut self, expected: [i64; 2]) -> Result<bool>;
    fn sample(&mut self, unchanged: Option<[i64; 2]>) -> Result<Sample>;
    fn replacement_verified(&self) -> bool;
    fn foreground_available(&self) -> bool;
    fn click(&mut self, route: NextRoute) -> Result<bool>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Scan {
    Stable { pair: [i64; 2], saw_clouds: bool },
    MissingPanel,
    Unstable,
    Cancelled,
}

// Only wait when the last capture/inference finished faster than the display poll rate.
fn next_frame(io: &mut impl FlowIo, frame_started: f64, deadline: f64) {
    let remaining = (frame_started + FRAME_PERIOD).min(deadline) - io.now();
    if remaining > 0.0 && io.alive() {
        io.sleep(remaining);
    }
}

pub(super) fn scan(io: &mut impl FlowIo, stable_timeout: f64, panel_timeout: f64) -> Result<Scan> {
    let deadline = io.now() + panel_timeout;
    let mut reader = None;
    let mut saw_panel = false;
    let mut saw_clouds = false;
    while io.alive() {
        let started = io.now();
        let sample = io.sample(None)?;
        if !io.alive() {
            break;
        }
        let now = io.now();
        match sample {
            Sample::NoPanel => {
                if !saw_clouds {
                    println!("[bot] loot panel not visible (clouds/reveal) - waiting");
                }
                saw_clouds = true;
                reader = None;
            }
            Sample::Panel(pair) => {
                saw_panel = true;
                let reading =
                    reader.get_or_insert_with(|| StableReader::new(started, 0.0, stable_timeout));
                match reading.step(now, pair, true) {
                    StableStep::Stable(pair) => return Ok(Scan::Stable { pair, saw_clouds }),
                    // Start a fresh agreement window under the same overall detection deadline.
                    StableStep::Timeout => reader = None,
                    StableStep::Pending => {}
                    StableStep::Cancelled => unreachable!("cancellation was checked after capture"),
                }
            }
        }
        if now >= deadline {
            return Ok(if saw_panel {
                Scan::Unstable
            } else {
                Scan::MissingPanel
            });
        }
        next_frame(io, started, deadline);
    }
    Ok(Scan::Cancelled)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum ClickResult {
    Accepted(usize),
    NextBase { target: usize, pair: [i64; 2] },
    Changed(Option<usize>),
    Cancelled(Option<usize>),
    Progress(String),
    Rejected,
}

pub(super) fn click_and_confirm(
    io: &mut impl FlowIo,
    targets: &[usize],
    expected: [i64; 2],
    retry: bool,
) -> Result<ClickResult> {
    let mut last_posted = None;
    // Alt+Tab may change focus between attempts. Check again on the verified retry.
    let foreground = targets
        .first()
        .copied()
        .filter(|_| io.foreground_available())
        .map(|target| (target, NextRoute::Foreground));
    // A queued hold can leave both the panel and loot unchanged. On the
    // verified retry, use the short tap also used by the matchmaking menus.
    let window_route = if retry {
        NextRoute::WindowTap
    } else {
        NextRoute::WindowHold
    };
    let windows = targets.iter().map(|&target| (target, window_route(target)));
    for (attempt, (target, route)) in foreground.into_iter().chain(windows).enumerate() {
        if !io.alive() {
            return Ok(ClickResult::Cancelled(last_posted));
        }
        if attempt > 0 {
            // A late response may arrive between candidate input surfaces.
            match io.sample(None)? {
                Sample::NoPanel => {
                    return Ok(
                        last_posted.map_or(ClickResult::Changed(None), ClickResult::Accepted)
                    );
                }
                Sample::Panel(Some(pair)) if pair == expected => match io.progress_base()? {
                    ProgressCheck::Verified(reason) => return Ok(ClickResult::Progress(reason)),
                    ProgressCheck::Changed => return Ok(ClickResult::Changed(last_posted)),
                    ProgressCheck::Ordinary => {}
                },
                Sample::Panel(_) => return Ok(ClickResult::Changed(last_posted)),
            }
        }
        if !io.ready_for_next(expected)? {
            return Ok(ClickResult::Changed(last_posted));
        }
        if !io.alive() {
            return Ok(ClickResult::Cancelled(last_posted));
        }
        if !io.click(route)? {
            continue;
        }
        last_posted = Some(target);
        let start = io.now();
        let deadline = start + CLICK_TIMEOUT;
        let mut replacement = StableReader::new(start, 0.0, CLICK_TIMEOUT);
        while io.alive() {
            let started = io.now();
            let sample = io.sample(Some(expected))?;
            if !io.alive() {
                break;
            }
            let Sample::Panel(pair) = sample else {
                return Ok(ClickResult::Accepted(target));
            };
            let changed = pair.filter(|value| *value != expected);
            if let StableStep::Stable(pair) = replacement.step(io.now(), changed, true) {
                if io.replacement_verified() {
                    return Ok(ClickResult::NextBase { target, pair });
                }
                // A correction on the same opponent may be followed by clouds
                // from the original click. Wait out that input before rescanning.
                if io.now() >= deadline {
                    return Ok(ClickResult::Changed(None));
                }
            }
            if started >= deadline {
                break;
            }
            next_frame(io, started, deadline);
        }
        if !io.alive() {
            return Ok(ClickResult::Cancelled(last_posted));
        }
    }
    if !io.alive() {
        return Ok(ClickResult::Cancelled(last_posted));
    }
    Ok(ClickResult::Rejected)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    #[derive(Default)]
    struct Fake {
        time: f64,
        read_cost: f64,
        cancel_at: Option<f64>,
        fail_capture: bool,
        samples: VecDeque<Sample>,
        transition: VecDeque<Sample>,
        reads_at: Vec<f64>,
        clicks: Vec<(usize, f64)>,
        accepted: Option<usize>,
        hides_at: Option<f64>,
        progress: ProgressCheck,
        decline_first_click: bool,
        try_foreground: bool,
        foreground_clicks: usize,
        routes: Vec<NextRoute>,
        reveal_at: f64,
        preflight_lost: bool,
        same_opponent: bool,
    }
    impl FlowIo for Fake {
        fn now(&self) -> f64 {
            self.time
        }
        fn alive(&self) -> bool {
            self.cancel_at.is_none_or(|at| self.time < at)
        }
        fn progress_base(&mut self) -> Result<ProgressCheck> {
            Ok(self.progress.clone())
        }
        fn sleep(&mut self, seconds: f64) {
            self.time += seconds;
        }
        fn ready_for_next(&mut self, _expected: [i64; 2]) -> Result<bool> {
            anyhow::ensure!(!self.fail_capture, "injected capture failure");
            Ok(!self.preflight_lost
                && self.time >= self.reveal_at
                && self.hides_at.is_none_or(|time| self.time < time))
        }
        fn sample(&mut self, unchanged: Option<[i64; 2]>) -> Result<Sample> {
            if !self.ready_for_next([0; 2])? {
                return Ok(Sample::NoPanel);
            }
            self.reads_at.push(self.time);
            self.time += self.read_cost;
            if let Some(expected) = unchanged {
                return Ok(self
                    .transition
                    .pop_front()
                    .unwrap_or(Sample::Panel(Some(expected))));
            }
            Ok(self
                .samples
                .pop_front()
                .unwrap_or(Sample::Panel(Some([12, 34]))))
        }
        fn replacement_verified(&self) -> bool {
            !self.same_opponent
        }
        fn foreground_available(&self) -> bool {
            self.try_foreground
        }
        fn click(&mut self, route: NextRoute) -> Result<bool> {
            self.routes.push(route);
            let target = match route {
                NextRoute::WindowHold(target) | NextRoute::WindowTap(target) => target,
                NextRoute::Foreground => {
                    self.foreground_clicks += 1;
                    return Ok(true);
                }
            };
            self.clicks.push((target, self.time));
            if self.decline_first_click && self.clicks.len() == 1 {
                return Ok(false);
            }
            if self.accepted == Some(target) {
                self.hides_at = Some(self.time);
            }
            Ok(true)
        }
    }

    #[test]
    fn fading_controls_reset_reveal_and_cancel_a_stale_first_skip() -> Result<()> {
        let mut reveal = Reveal::default();
        assert!(!reveal.ready(0., true));
        assert!(!reveal.ready(0.20, false));
        assert!(!reveal.ready(0.21, true));
        assert!(reveal.ready(0.47, true));
        let mut io = Fake {
            preflight_lost: true,
            ..Fake::default()
        };
        assert_eq!(
            click_and_confirm(&mut io, &[1, 2], [12, 34], false)?,
            ClickResult::Changed(None)
        );
        assert!(io.clicks.is_empty());
        Ok(())
    }

    #[test]
    fn corrected_loot_for_the_same_opponent_does_not_count_as_a_new_base() -> Result<()> {
        let mut io = Fake {
            same_opponent: true,
            transition: [Sample::Panel(Some([120, 340])); 200].into(),
            ..Fake::default()
        };
        assert_eq!(
            click_and_confirm(&mut io, &[1, 2], [12, 34], false)?,
            ClickResult::Changed(None)
        );
        assert_eq!(io.clicks.len(), 1);
        Ok(())
    }

    #[test]
    fn one_configured_deadline_covers_missing_unreadable_and_flickering_panels() -> Result<()> {
        let limit = 0.6;
        let mut absent = Fake {
            reveal_at: f64::INFINITY,
            ..Fake::default()
        };
        assert_eq!(scan(&mut absent, 0.05, limit)?, Scan::MissingPanel);
        assert_eq!(absent.time, limit);

        for samples in [
            vec![Sample::Panel(None); 100],
            [Sample::NoPanel, Sample::Panel(Some([1, 2]))].repeat(100),
        ] {
            let mut unreadable = Fake {
                samples: samples.into(),
                ..Fake::default()
            };
            assert_eq!(scan(&mut unreadable, 0.05, limit)?, Scan::Unstable);
            assert_eq!(unreadable.time, limit);
            assert!(unreadable.clicks.is_empty());
        }
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn search_keeps_reading_and_confirming_during_a_long_task_switch() -> Result<()> {
        use windows_sys::Win32::UI::{
            Input::KeyboardAndMouse::{GetKeyboardState, SetKeyboardState, VK_MENU, VK_TAB},
            WindowsAndMessaging::{MSG, PM_NOREMOVE, PeekMessageW},
        };
        // Use this test thread's keyboard state only. No system input or actual
        // task switching is needed to keep Alt and Tab down for the simulated run.
        let mut msg = MSG::default();
        unsafe {
            PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_NOREMOVE);
        }
        struct Keyboard([u8; 256]);
        impl Drop for Keyboard {
            fn drop(&mut self) {
                unsafe { SetKeyboardState(self.0.as_ptr()) };
            }
        }
        let mut original = Keyboard([0; 256]);
        assert_ne!(unsafe { GetKeyboardState(original.0.as_mut_ptr()) }, 0);
        let mut held = original.0;
        held[VK_MENU as usize] = 0x80;
        held[VK_TAB as usize] = 0x80;
        assert_ne!(unsafe { SetKeyboardState(held.as_ptr()) }, 0);
        let mut io = Fake {
            accepted: Some(1),
            ..Fake::default()
        };
        for _ in 0..33 {
            io.hides_at = None;
            io.reveal_at = io.time + 1.0;
            assert!(matches!(scan(&mut io, 0.5, 2.0)?, Scan::Stable { .. }));
            assert_eq!(
                click_and_confirm(&mut io, &[1], [12, 34], false)?,
                ClickResult::Accepted(1)
            );
        }
        assert!(io.time > 32.0 && io.clicks.len() == 33);
        Ok(())
    }

    #[test]
    fn changed_opponent_after_manual_input_prevents_stale_next() -> Result<()> {
        for (sample, progress) in [
            (Sample::Panel(Some([99, 88])), ProgressCheck::Ordinary),
            (Sample::Panel(Some([12, 34])), ProgressCheck::Changed),
        ] {
            let mut io = Fake {
                decline_first_click: true,
                samples: [sample].into(),
                progress,
                ..Fake::default()
            };
            assert_eq!(
                click_and_confirm(&mut io, &[1, 2], [12, 34], false)?,
                ClickResult::Changed(None)
            );
            assert_eq!(io.clicks, [(1, 0.0)]);
        }
        Ok(())
    }

    #[test]
    fn ignored_foreground_mouse_falls_back_to_the_window_after_verification() -> Result<()> {
        let mut io = Fake {
            try_foreground: true,
            accepted: Some(1),
            ..Fake::default()
        };
        assert_eq!(
            click_and_confirm(&mut io, &[1], [12, 34], false)?,
            ClickResult::Accepted(1)
        );
        assert_eq!(io.foreground_clicks, 1);
        assert_eq!(io.clicks.len(), 1);
        assert!(io.clicks[0].1 >= CLICK_TIMEOUT);

        let mut late = Fake {
            try_foreground: true,
            transition: [Sample::NoPanel].into(),
            ..Fake::default()
        };
        assert_eq!(
            click_and_confirm(&mut late, &[1], [12, 34], false)?,
            ClickResult::Accepted(1)
        );
        assert!(late.clicks.is_empty());
        Ok(())
    }

    #[test]
    fn alt_tab_into_game_uses_foreground_on_retry_and_stops_after_transition() -> Result<()> {
        let mut io = Fake::default();
        assert_eq!(
            click_and_confirm(&mut io, &[1], [12, 34], false)?,
            ClickResult::Rejected
        );
        assert_eq!(io.routes, [NextRoute::WindowHold(1)]);
        io.try_foreground = true;
        io.transition.push_back(Sample::NoPanel);
        assert_eq!(
            click_and_confirm(&mut io, &[1], [12, 34], true)?,
            ClickResult::Accepted(1)
        );
        assert_eq!(io.routes, [NextRoute::WindowHold(1), NextRoute::Foreground]);
        Ok(())
    }

    #[test]
    fn unchanged_holds_retry_with_short_taps_and_stop_on_transition_or_cancel() -> Result<()> {
        let expected = [12, 34];
        let mut io = Fake {
            try_foreground: true,
            ..Fake::default()
        };
        assert_eq!(
            click_and_confirm(&mut io, &[1, 2], expected, false)?,
            ClickResult::Rejected
        );
        assert_eq!(
            io.routes,
            [
                NextRoute::Foreground,
                NextRoute::WindowHold(1),
                NextRoute::WindowHold(2)
            ]
        );
        io.routes.clear();
        io.accepted = Some(1);
        assert_eq!(
            click_and_confirm(&mut io, &[1, 2], expected, true)?,
            ClickResult::Accepted(1)
        );
        assert_eq!(io.routes, [NextRoute::Foreground, NextRoute::WindowTap(1)]);

        let mut cancelled = Fake {
            cancel_at: Some(0.1),
            ..Fake::default()
        };
        assert_eq!(
            click_and_confirm(&mut cancelled, &[1, 2], expected, true)?,
            ClickResult::Cancelled(Some(1))
        );
        assert_eq!(cancelled.routes, [NextRoute::WindowTap(1)]);
        Ok(())
    }

    #[test]
    fn progress_during_confirmation_prevents_fallback_click() -> Result<()> {
        let mut io = Fake {
            progress: ProgressCheck::Verified("progress base".into()),
            ..Fake::default()
        };
        assert_eq!(
            click_and_confirm(&mut io, &[1, 2], [12, 34], false)?,
            ClickResult::Progress("progress base".into())
        );
        assert_eq!(io.clicks, [(1, 0.0)]);
        Ok(())
    }
    #[test]
    fn first_visible_frame_starts_ocr_and_third_agreement_can_skip() -> Result<()> {
        let mut io = Fake {
            reveal_at: 0.10,
            read_cost: 0.060,
            accepted: Some(1),
            ..Fake::default()
        };
        assert_eq!(
            scan(&mut io, 2.0, 20.0)?,
            Scan::Stable {
                pair: [12, 34],
                saw_clouds: true
            }
        );
        assert!(io.reads_at[0] < 0.10 + FRAME_PERIOD);
        assert_eq!(io.reads_at.len(), 3);
        assert!((io.reads_at[2] - io.reads_at[0] - 0.120).abs() < 1.0e-8);
        let decision_at = io.time;
        assert_eq!(
            click_and_confirm(&mut io, &[1, 2], [12, 34], false)?,
            ClickResult::Accepted(1)
        );
        assert_eq!(io.clicks, [(1, decision_at)]);
        assert_eq!(io.time, decision_at);
        Ok(())
    }

    #[test]
    fn idle_clouds_timeout_cancel_and_visible_frames_are_rate_limited() -> Result<()> {
        let mut absent = Fake {
            reveal_at: f64::INFINITY,
            ..Fake::default()
        };
        assert_eq!(scan(&mut absent, 2.0, 20.0)?, Scan::MissingPanel);
        assert!(absent.time >= 20.0 && absent.time < 20.0 + FRAME_PERIOD);
        assert!(absent.reads_at.is_empty() && absent.clicks.is_empty());
        let mut cancel = Fake {
            reveal_at: f64::INFINITY,
            cancel_at: Some(0.09),
            ..Fake::default()
        };
        assert_eq!(scan(&mut cancel, 2.0, 20.0)?, Scan::Cancelled);
        assert!(cancel.time < 0.09 + FRAME_PERIOD);
        let mut visible = Fake::default();
        assert_eq!(
            scan(&mut visible, 2.0, 20.0)?,
            Scan::Stable {
                pair: [12, 34],
                saw_clouds: false
            }
        );
        assert_eq!(visible.reads_at, [0.0, FRAME_PERIOD, 2.0 * FRAME_PERIOD]);
        Ok(())
    }

    #[test]
    fn unstable_and_disappearing_reads_reset_agreement() -> Result<()> {
        let p = |a| Sample::Panel(Some([a, 2]));
        let mut io = Fake {
            samples: [
                p(1),
                p(1),
                Sample::NoPanel,
                p(1),
                Sample::Panel(None),
                p(2),
                p(2),
                p(2),
            ]
            .into(),
            ..Fake::default()
        };
        assert_eq!(
            scan(&mut io, 2.0, 20.0)?,
            Scan::Stable {
                pair: [2, 2],
                saw_clouds: true
            }
        );
        assert_eq!(io.reads_at.len(), 8);
        let mut timed = Fake {
            samples: [Sample::Panel(None); 20].into(),
            ..Fake::default()
        };
        assert_eq!(scan(&mut timed, 0.05, 0.05)?, Scan::Unstable);
        Ok(())
    }

    #[test]
    fn delayed_transition_never_posts_a_second_click() -> Result<()> {
        let mut io = Fake {
            hides_at: Some(2.499),
            ..Fake::default()
        };
        assert_eq!(
            click_and_confirm(&mut io, &[1, 2], [12, 34], false)?,
            ClickResult::Accepted(1)
        );
        assert_eq!(io.clicks, [(1, 0.0)]);
        let mut cancelled = Fake {
            cancel_at: Some(0.1),
            ..Fake::default()
        };
        assert_eq!(
            click_and_confirm(&mut cancelled, &[1, 2], [12, 34], false)?,
            ClickResult::Cancelled(Some(1))
        );
        assert_eq!(cancelled.clicks, [(1, 0.0)]);
        Ok(())
    }
    #[test]
    fn continuous_panel_can_confirm_a_new_base_with_three_fresh_reads() -> Result<()> {
        let replacement = Sample::Panel(Some([80, 90]));
        let mut io = Fake {
            transition: [
                replacement,
                Sample::Panel(None),
                replacement,
                replacement,
                replacement,
            ]
            .into(),
            read_cost: 0.045,
            ..Fake::default()
        };
        assert_eq!(
            click_and_confirm(&mut io, &[1, 2], [12, 34], false)?,
            ClickResult::NextBase {
                target: 1,
                pair: [80, 90]
            }
        );
        assert_eq!(io.clicks, [(1, 0.0)]);
        assert_eq!(io.reads_at.len(), 5);
        assert!(io.time < 0.23);
        Ok(())
    }
    #[test]
    fn consecutive_reveals_do_not_add_a_skip_interval() -> Result<()> {
        let mut io = Fake {
            accepted: Some(1),
            ..Fake::default()
        };
        for _ in 0..2 {
            io.hides_at = None;
            io.reveal_at = io.time + 0.09;
            assert_eq!(
                scan(&mut io, 2.0, 20.0)?,
                Scan::Stable {
                    pair: [12, 34],
                    saw_clouds: true
                }
            );
            assert_eq!(
                click_and_confirm(&mut io, &[1, 2], [12, 34], false)?,
                ClickResult::Accepted(1)
            );
        }
        assert_eq!(io.clicks.len(), 2);
        assert!(io.clicks[1].1 - io.clicks[0].1 < 0.15);
        Ok(())
    }

    #[test]
    fn target_retry_requires_the_same_visible_loot() -> Result<()> {
        let mut changed = Fake {
            samples: [Sample::Panel(Some([99, 99]))].into(),
            ..Fake::default()
        };
        assert_eq!(
            click_and_confirm(&mut changed, &[1, 2], [12, 34], false)?,
            ClickResult::Changed(Some(1))
        );
        assert_eq!(changed.clicks, [(1, 0.0)]);
        let mut absent = Fake {
            reveal_at: 1.0,
            ..Fake::default()
        };
        assert_eq!(
            click_and_confirm(&mut absent, &[1], [12, 34], false)?,
            ClickResult::Changed(None)
        );
        assert!(absent.clicks.is_empty());
        let mut retry = Fake {
            accepted: Some(2),
            ..Fake::default()
        };
        assert_eq!(
            click_and_confirm(&mut retry, &[1, 2], [12, 34], false)?,
            ClickResult::Accepted(2)
        );
        assert_eq!(retry.clicks, [(1, 0.0), (2, 2.5)]);
        let mut fails = Fake {
            fail_capture: true,
            ..Fake::default()
        };
        assert!(scan(&mut fails, 2.0, 20.0).is_err() && fails.clicks.is_empty());
        Ok(())
    }
}
