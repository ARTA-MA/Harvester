use crate::config::Config;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Read {
    pub value: Option<i64>,
    pub confidence: f64,
}
impl Default for Read {
    fn default() -> Self {
        Self {
            value: None,
            confidence: 0.0,
        }
    }
}

pub fn vote(runs: &[(String, Read)]) -> Read {
    let mut values: Vec<(i64, Vec<f64>)> = Vec::new();
    for (_, r) in runs {
        if let Some(v) = r.value {
            if let Some((_, cs)) = values.iter_mut().find(|(x, _)| *x == v) {
                cs.push(r.confidence);
            } else {
                values.push((v, vec![r.confidence]));
            }
        }
    }
    let Some(max) = values.iter().map(|(_, c)| c.len()).max() else {
        return Read::default();
    };
    let tops: Vec<i64> = values
        .iter()
        .filter(|(_, cs)| cs.len() == max)
        .map(|(v, _)| *v)
        .collect();
    let best = if tops.len() > 1 {
        ["color", "narrow", "otsu", "raw"].iter().find_map(|tag| {
            runs.iter()
                .find(|(t, r)| t == tag && r.value.is_some_and(|v| tops.contains(&v)))
                .and_then(|(_, r)| r.value)
        })
    } else {
        tops.first().copied()
    };
    if let Some((v, cs)) = values.iter().find(|(v, _)| Some(*v) == best) {
        Read {
            value: Some(*v),
            confidence: cs.iter().sum::<f64>() / cs.len() as f64,
        }
    } else {
        Read::default()
    }
}

pub fn decode_ctc(
    probabilities: &[f32],
    steps: usize,
    classes: usize,
    chars: &[String],
) -> anyhow::Result<Read> {
    anyhow::ensure!(
        classes == chars.len() + 1 && probabilities.len() == steps * classes,
        "CTC tensor/dictionary shape mismatch"
    );
    let mut previous = usize::MAX;
    let mut digits = String::new();
    let mut sum = 0.0f32;
    let mut count = 0;
    for row in probabilities.chunks_exact(classes) {
        let mut best = 0;
        let mut score = f32::NEG_INFINITY;
        for (i, &p) in row.iter().enumerate() {
            let allowed = i == 0
                || chars[i - 1].chars().all(|c| c.is_ascii_digit()) && chars[i - 1].len() == 1;
            let masked = if allowed { p } else { p - 1e9 };
            if masked > score {
                score = masked;
                best = i;
            }
        }
        if best != 0 && best != previous {
            digits.push_str(&chars[best - 1]);
            sum += row[best];
            count += 1;
        }
        previous = best;
    }
    if digits.is_empty() {
        Ok(Read::default())
    } else {
        Ok(Read {
            value: Some(digits.parse()?),
            confidence: (sum / count as f32) as f64,
        })
    }
}

#[derive(Clone, Debug)]
pub struct StableReader {
    start: f64,
    first: f64,
    last: Option<[i64; 2]>,
    count: usize,
    span: f64,
    timeout: f64,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub enum StableStep {
    Pending,
    Stable([i64; 2]),
    Timeout,
    Cancelled,
}
impl StableReader {
    pub fn new(now: f64, span: f64, timeout: f64) -> Self {
        Self {
            start: now,
            first: now,
            last: None,
            count: 0,
            span,
            timeout,
        }
    }
    pub fn step(&mut self, now: f64, pair: Option<[i64; 2]>, alive: bool) -> StableStep {
        if !alive {
            return StableStep::Cancelled;
        }
        if pair.is_none() {
            self.last = None;
            self.count = 0;
        } else if pair == self.last {
            self.count += 1;
            if self.count >= 3 && now - self.first >= self.span {
                return StableStep::Stable(pair.unwrap_or([0, 0]));
            }
        } else {
            self.last = pair;
            self.first = now;
            self.count = 1;
        }
        if now - self.start > self.timeout {
            StableStep::Timeout
        } else {
            StableStep::Pending
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Budget {
    pub skips: i64,
    pub unstable: u32,
    pub last_next: Option<f64>,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Decision {
    Retry,
    PauseUnstable,
    Match,
    Progress,
    PauseBudget,
    Skip,
}
impl Budget {
    pub fn decide(&mut self, cfg: &Config, pair: Option<[i64; 2]>, progress: bool) -> Decision {
        let Some(pair) = pair else {
            self.unstable += 1;
            return if self.unstable >= 6 {
                self.unstable = 0;
                Decision::PauseUnstable
            } else {
                Decision::Retry
            };
        };
        self.unstable = 0;
        if cfg.auto_attack && cfg.stop_on_progress_base && progress {
            self.skips = 0;
            return Decision::Progress;
        }
        if cfg.matches(pair) {
            self.skips = 0;
            return Decision::Match;
        }
        self.skip(cfg.max_skips)
    }
    pub(crate) fn skip(&mut self, max_skips: i64) -> Decision {
        if self.skips >= max_skips {
            self.skips = 0;
            return Decision::PauseBudget;
        }
        Decision::Skip
    }
    pub fn next_due(&self, now: f64, interval: f64) -> f64 {
        self.last_next
            .map_or(0.0, |t| (interval - (now - t)).max(0.0))
    }
    pub fn clicked(&mut self, now: f64) {
        self.last_next = Some(now);
        self.skips += 1;
    }
}

pub fn client_lparam(screen: [i32; 2], origin: [i32; 2]) -> isize {
    let x = screen[0].wrapping_sub(origin[0]) as u16 as u32;
    let y = screen[1].wrapping_sub(origin[1]) as u16 as u32;
    ((y << 16) | x) as isize
}

pub fn format_number(value: i64) -> String {
    let digits = value.unsigned_abs().to_string();
    let mut text = String::new();
    if value < 0 {
        text.push('-');
    }
    for (index, digit) in digits.char_indices() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn formatted_values() {
        assert_eq!(format_number(1_650_000), "1,650,000");
        assert_eq!(format_number(-12_500), "-12,500");
        assert_eq!(format_number(-100), "-100");
        assert_eq!(format_number(i64::MIN), "-9,223,372,036,854,775,808");
    }
    #[test]
    fn vote_tie_and_mean() {
        let rs = vec![
            (
                "raw".into(),
                Read {
                    value: Some(12),
                    confidence: 0.9,
                },
            ),
            (
                "color".into(),
                Read {
                    value: Some(14),
                    confidence: 0.5,
                },
            ),
        ];
        assert_eq!(vote(&rs).value, Some(14));
    }
    #[test]
    fn ctc_blank_repeat_mask() -> anyhow::Result<()> {
        let c = vec!["1".into(), "2".into(), "x".into()];
        let p = [
            0., 0.9, 0., 1., 0., 0.9, 0., 1., 1., 0., 0., 2., 0., 0.9, 0., 1., 0., 0., 0.8, 1.,
        ];
        assert_eq!(decode_ctc(&p, 5, 4, &c)?.value, Some(112));
        Ok(())
    }
    #[test]
    fn stable_span_reset_cancel() {
        let mut s = StableReader::new(0., 0.4, 2.);
        assert_eq!(s.step(0., Some([1, 2]), true), StableStep::Pending);
        assert_eq!(s.step(0.1, Some([1, 2]), true), StableStep::Pending);
        assert_eq!(s.step(0.2, Some([1, 2]), true), StableStep::Pending);
        assert_eq!(s.step(0.4, Some([1, 2]), true), StableStep::Stable([1, 2]));
        assert_eq!(s.step(0.5, Some([1, 2]), false), StableStep::Cancelled);
    }
    #[test]
    fn budget_resumes_fresh() {
        let c = Config {
            max_skips: 2,
            ..Config::default()
        };
        let mut b = Budget::default();
        b.clicked(1.);
        b.clicked(5.);
        assert_eq!(b.decide(&c, Some([0, 0]), false), Decision::PauseBudget);
        assert_eq!(b.decide(&c, Some([0, 0]), false), Decision::Skip);
        assert_eq!(b.next_due(7., 4.), 2.);
        for _ in 0..5 {
            assert_eq!(b.decide(&c, None, false), Decision::Retry);
        }
        assert_eq!(b.decide(&c, None, false), Decision::PauseUnstable);
    }
    #[test]
    fn progress_override_requires_both_options() {
        for auto_attack in [false, true] {
            for enabled in [false, true] {
                let cfg = Config {
                    auto_attack,
                    stop_on_progress_base: enabled,
                    ..Config::default()
                };
                let decision = Budget::default().decide(&cfg, Some([0, 0]), true);
                assert_eq!(
                    decision,
                    if auto_attack && enabled {
                        Decision::Progress
                    } else {
                        Decision::Skip
                    }
                );
            }
        }
    }

    #[test]
    fn signed_click_coordinates() {
        assert_eq!(client_lparam([90, 180], [100, 200]) as u32, 0xffecfff6);
    }
}
