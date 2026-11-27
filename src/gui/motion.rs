use super::app::{Action, Tab};
use std::time::{Duration, Instant};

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

    pub fn value(self, now: Instant) -> f32 {
        let t = (now.saturating_duration_since(self.start).as_secs_f32()
            / self.duration.as_secs_f32())
        .min(1.);
        self.to + (self.from - self.to) * (1. - t).powi(3)
    }

    fn running(self, now: Instant) -> bool {
        self.from != self.to && now.saturating_duration_since(self.start) < self.duration
    }
}

pub struct Motion {
    pub tab: Transition,
    hover: Vec<(Action, Transition)>,
    press: Option<(Action, Transition)>,
}

impl Motion {
    pub fn new(tab: Tab) -> Self {
        let position = tab as u8 as f32;
        Self {
            tab: Transition::new(position, position, Instant::now(), 200),
            hover: Vec::new(),
            press: None,
        }
    }

    pub fn navigate(&mut self, tab: Tab) {
        let now = Instant::now();
        let end = tab as u8 as f32;
        if self.tab.to != end {
            self.tab = Transition::new(self.tab.value(now), end, now, 200);
        }
    }

    pub fn hover(&mut self, old: Option<Action>, new: Option<Action>) {
        let now = Instant::now();
        self.hover
            .retain(|(_, fade)| fade.to > 0. || fade.running(now));
        for (action, target) in [(old, 0.), (new, 1.)] {
            if let Some(action) = action {
                if let Some((_, fade)) = self.hover.iter_mut().find(|(a, _)| *a == action) {
                    *fade = Transition::new(fade.value(now), target, now, 140);
                } else if target > 0. {
                    self.hover
                        .push((action, Transition::new(0., target, now, 140)));
                }
            }
        }
    }

    pub fn press(&mut self, action: Action) {
        self.press = Some((action, Transition::new(0.45, 1., Instant::now(), 90)));
    }

    pub fn release(&mut self) {
        if let Some((_, fade)) = &mut self.press
            && fade.to > 0.
        {
            let now = Instant::now();
            *fade = Transition::new(fade.value(now).max(0.65), 0., now, 180);
        }
    }

    pub fn running(&self, now: Instant) -> bool {
        self.tab.running(now)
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
