use super::*;

const LIMITS: &str = "Automation and limits";
const ROW: f32 = 44.;
const LINE: f32 = 19.;

impl Dashboard {
    fn activity_height(&self) -> f32 {
        if self.has_replays { 361. } else { 417. }
    }

    /// Count whole events, allowing wrapped messages to occupy multiple lines.
    fn activity_rows<'a>(&self, entries: impl Iterator<Item = &'a (String, String)>) -> usize {
        let mut available = self.activity_height() - 9.;
        let mut count = 0;
        for (_, text) in entries {
            if available < ROW {
                break;
            }
            let height = ActivityEntry::new(text, self.activity_height() - 9.).height();
            if height > available {
                break;
            }
            count += 1;
            available -= height;
        }
        count
    }

    pub(in crate::gui) fn activity_scroll_limit(&self) -> usize {
        self.history.len() - self.activity_rows(self.history.iter().rev())
    }
}

struct ActivityEntry<'a> {
    matched: bool,
    reading: Option<(&'a str, &'a str)>,
    stacked: bool,
    lines: Vec<String>,
}

impl<'a> ActivityEntry<'a> {
    fn new(text: &'a str, available: f32) -> Self {
        let text = if text == "MATCH" { "Match found" } else { text };
        let reading = text
            .strip_prefix("Gold ")
            .and_then(|s| s.split_once("  ·  Elixir "))
            .filter(|(a, b)| !a.is_empty() && !b.is_empty());
        let stacked = reading.is_some_and(|(a, b)| {
            measure(a, 13.5, SemiBold, 0.) > 103. || measure(b, 13.5, SemiBold, 0.) > 122.
        });
        let lines = if reading.is_some() {
            Vec::new()
        } else {
            lines(
                text,
                260.,
                13.5,
                SemiBold,
                1 + ((available - ROW) / LINE) as usize,
            )
        };
        Self {
            matched: text.starts_with("Match found"),
            reading,
            stacked,
            lines,
        }
    }

    fn height(&self) -> f32 {
        if self.stacked {
            ROW + 24.
        } else {
            ROW + self.lines.len().saturating_sub(1) as f32 * LINE
        }
    }
}

impl View {
    pub(super) fn settings(&mut self, m: &Dashboard) {
        let backend = match m.cfg.ocr_backend.as_str() {
            "gpu" => "DirectML GPU",
            "cpu" => "CPU",
            _ => "Automatic",
        };
        if m.game.is_none() && !m.limits_open {
            self.first_launch(m, backend);
            return;
        }
        self.text(
            R::new(17., 100., 167., 27.),
            "Game and capture",
            16.,
            Bold,
            TEXT,
            (Left, -0.35),
        );
        self.panel(R::new(16., 137., 404., 144.), 11., CARD, 0xff293241);
        self.label(
            R::new(31., 143., 114., 44.),
            "Game window",
            13.5,
            Medium,
            TEXT,
        );
        self.picker(
            m,
            R::new(170., 149., 235., 33.),
            if m.game.is_some() {
                &m.cfg.window_title
            } else {
                "Choose window"
            },
            Choice::Window,
        );
        self.fill(R::new(31., 190., 374., 1.), 0., 0xff293240);
        self.label(
            R::new(31., 194., 109., 39.),
            "Instant Replay",
            13.5,
            Medium,
            TEXT,
        );
        self.label(
            R::new(138., 194., 184., 39.),
            "Last 30 seconds",
            12.5,
            Medium,
            MUTED,
        );
        self.switch(
            R::new(370., 204., 35., 20.),
            m.cfg.instant_replay,
            0xff424d60,
        );
        self.hitbox(R::new(24., 193., 388., 39.), Action::Replay);
        self.label(
            R::new(31., 229., 124., 41.),
            "OCR backend",
            13.5,
            Medium,
            TEXT,
        );
        self.picker(m, R::new(170., 234., 141., 33.), backend, Choice::Backend);
        let test = R::new(319., 234., 86., 33.);
        self.panel(test, 8., 0xff1c3a3d, 0xff2e625e);
        self.text(
            test,
            if m.testing() {
                "Testing…"
            } else {
                "Test OCR"
            },
            12.5,
            SemiBold,
            if m.busy() { MUTED } else { TEAL },
            (Center, 0.),
        );
        if !m.busy() {
            self.hitbox(test, Action::Test);
        }
        self.text(
            R::new(17., 294., 289., 27.),
            LIMITS,
            16.,
            Bold,
            TEXT,
            (Left, -0.35),
        );
        if m.game.is_none() {
            self.text(
                R::new(305., 294., 106., 27.),
                "Collapse",
                13.,
                SemiBold,
                TEAL,
                (Right, 0.),
            );
            self.hitbox(R::new(16., 288., 404., 39.), Action::Limits);
        }
        self.panel(R::new(16., 331., 404., 237.), 11., CARD, 0xff293241);
        self.label(
            R::new(31., 339., 306., 22.),
            "Attack progress bases",
            13.5,
            SemiBold,
            if m.busy() { MUTED } else { TEXT },
        );
        self.label(
            R::new(31., 359., 330., 20.),
            "Ignore loot minimums for these bases.",
            12.5,
            Medium,
            MUTED,
        );
        self.switch(
            R::new(370., 349., 35., 20.),
            m.cfg.stop_on_progress_base,
            0xff424d60,
        );
        if !m.busy() {
            self.hitbox(R::new(24., 333., 388., 54.), Action::Progress);
        }
        for (f, label, value) in [
            (
                Field::AttackDelay,
                "Attack click delay",
                format!("{} ms", m.cfg.attack_click_delay_ms),
            ),
            (
                Field::Skips,
                "Maximum skips",
                format_number(m.cfg.max_skips),
            ),
            (
                Field::Timeout,
                "Read stability timeout",
                format!("{} s", m.cfg.stable_timeout),
            ),
            (
                Field::PanelTimeout,
                "Loot detection timeout",
                format!("{} s", m.cfg.panel_timeout),
            ),
        ] {
            let y = f.row_top();
            self.fill(R::new(31., y, 374., 1.), 0., 0xff2b3341);
            let color = if m.busy() { MUTED } else { TEXT };
            self.label(R::new(31., y, 192., 44.), label, 13.5, Medium, color);
            let width = (measure(&value, 13., SemiBold, 0.) + 40.).clamp(107., 185.);
            self.panel(
                R::new(405. - width, y + 7., width, 30.),
                8.,
                0xff131923,
                if m.saved == Some(f) { TEAL } else { 0xff303c4b },
            );
            self.value(
                R::new(413. - width, y + 7., width - 40., 30.),
                value,
                13.,
                color,
                0.,
                Right,
            );
            self.icon(
                if m.busy() {
                    Icon::LockSimple
                } else {
                    Icon::PencilSimple
                },
                R::new(384., y + 16., 12., 12.),
                MUTED,
            );
            if !m.busy() {
                self.hitbox(R::new(24., y, 388., 44.), Action::Edit(f));
            }
        }
        let (note, color) = match m.status.as_str() {
            "Test passed" => (m.note.as_str(), GOOD),
            "Testing OCR" => ("Testing OCR…", MUTED),
            "Save failed" | "Needs attention" | "Check settings" | "Window closed"
            | "Edit failed" | "No open windows" => (m.status.as_str(), ERROR),
            _ if m.busy() => ("Stop to change settings", MUTED),
            _ => return,
        };
        self.text(
            R::new(180., 100., 221., 27.),
            note,
            12.5,
            Medium,
            color,
            (Right, 0.),
        );
        self.icon(Icon::CaretRight, R::new(411., 109., 5., 10.), MUTED);
        self.hitbox(R::new(178., 96., 242., 35.), Action::Tab(Tab::Activity));
    }
    fn first_launch(&mut self, m: &Dashboard, backend: &str) {
        self.panel(R::new(16., 102., 404., 188.), 11., 0xff192c35, 0xff30605f);
        self.icon(Icon::Monitor, R::new(32., 119., 20., 18.46), TEAL);
        self.label(
            R::new(65., 112., 329., 32.),
            "Choose a game window",
            17.,
            Bold,
            TEXT,
        );
        self.label(
            R::new(32., 150., 382., 21.),
            "Open Clash of Clans in Google Play Games.",
            13.,
            Medium,
            0xffc9d9e3,
        );
        self.label(
            R::new(32., 171., 380., 20.),
            "Then choose its window to get started.",
            13.,
            Medium,
            0xffc9d9e3,
        );
        let choose = R::new(32., 204., 372., 42.);
        self.fill(choose, 8., if m.busy() { MUTED } else { TEAL });
        self.icon(Icon::AppWindow, R::new(46., 216., 18., 15.24), INK);
        self.label(
            R::new(76., 204., 258., 42.),
            "Choose window",
            14.,
            SemiBold,
            INK,
        );
        self.icon(Icon::CaretDown, R::new(374., 222., 13., 7.09), INK);
        if !m.busy() {
            self.hitbox(choose, Action::Select(Choice::Window));
        }
        let problem = matches!(
            m.status.as_str(),
            "No open windows" | "Window closed" | "Save failed" | "Needs attention"
        );
        let hint = if problem {
            &m.note
        } else {
            "The list refreshes each time you open it."
        };
        self.label(
            R::new(32., 253., 372., 24.),
            hint,
            12.5,
            Medium,
            if problem { ERROR } else { MUTED },
        );
        self.panel(R::new(16., 304., 404., 132.), 10., CARD, EDGE);
        self.label(
            R::new(31., 311., 170., 46.),
            "Instant Replay",
            13.,
            SemiBold,
            TEXT,
        );
        self.label(
            R::new(143., 311., 170., 46.),
            "Last 30 seconds",
            12.5,
            Medium,
            MUTED,
        );
        self.switch(
            R::new(368., 324., 35., 20.),
            m.cfg.instant_replay,
            0xff424d60,
        );
        self.hitbox(R::new(24., 310., 388., 48.), Action::Replay);
        self.fill(R::new(31., 363., 374., 1.), 0., EDGE);
        self.label(
            R::new(31., 371., 160., 50.),
            "OCR backend",
            13.,
            SemiBold,
            TEXT,
        );
        self.picker(m, R::new(244., 381., 160., 32.), backend, Choice::Backend);
        let limits = R::new(16., 451., 404., 50.);
        self.panel(limits, 8., CARD, EDGE);
        self.label(R::new(31., 451., 300., 50.), LIMITS, 13.5, SemiBold, TEXT);
        self.icon(Icon::CaretDown, R::new(381., 472., 13., 7.09), MUTED);
        self.hitbox(limits, Action::Limits);
        self.icon(Icon::Info, R::new(18., 521., 15., 15.), MUTED);
        self.label(
            R::new(42., 513., 372., 32.),
            "Harvester detects the Next button automatically.",
            13.,
            Medium,
            MUTED,
        );
    }
    pub(super) fn statistics(&mut self, m: &Dashboard) {
        let banner = R::new(16., 102., 404., 78.);
        self.art(Art::StatsValley, banner);
        self.border(banner, 11., 0xff2b3946, 1.);
        self.text(
            R::new(32., 112., 230., 33.),
            "Lifetime statistics",
            20.,
            Bold,
            TEXT,
            (Left, -0.5),
        );
        self.icon(Icon::HouseLine, R::new(33., 149., 15., 12.5), 0xffbbd4db);
        self.label(
            R::new(56., 145., 187., 24.),
            "Home Village",
            13.,
            Medium,
            0xffbcd2dc,
        );
        self.panel(R::new(16., 193., 404., 236.), 11., CARD, 0xff293241);
        if let Some(message) = &m.stats_error {
            self.label(
                R::new(32., 208., 372., 28.),
                "Couldn’t load statistics",
                16.,
                SemiBold,
                ERROR,
            );
            for (i, line) in lines(message, 368., 13., Medium, 8).iter().enumerate() {
                self.label(
                    R::new(32., 241. + i as f32 * 21., 372., 21.),
                    line,
                    13.,
                    Medium,
                    TEXT,
                );
            }
            return;
        }
        let totals = m.statistics;
        for (i, (art, rect, caption, value, color)) in [
            (
                Art::Gold,
                R::new(29., 212., 34.84, 34.84),
                "Gold collected",
                totals.gold,
                GOLD,
            ),
            (
                Art::Elixir,
                R::new(31., 294., 32.76, 32.76),
                "Elixir collected",
                totals.elixir,
                ELIXIR,
            ),
            (
                Art::DarkElixir,
                R::new(31., 372., 32.76, 32.76),
                "Dark elixir collected",
                totals.dark_elixir,
                0xffbea1ff,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let y = 193. + i as f32 * 78.;
            if i > 0 {
                self.fill(R::new(32., y, 372., 1.), 0., 0xff2c3644);
            }
            self.art(art, rect);
            self.label(R::new(77., y, 141., 78.), caption, 13.5, Medium, 0xffc6d0df);
            self.value(
                R::new(220., y, 183., 78.),
                format_number(value),
                21.,
                color,
                -0.65,
                Right,
            );
        }
        self.panel(R::new(16., 442., 404., 126.), 11., CARD, 0xff293241);
        self.fill(R::new(217., 460., 1., 90.), 0., 0xff2d3644);
        self.icon(Icon::Sword, R::new(33., 459., 20., 20.), TEAL);
        self.icon(Icon::Timer, R::new(235., 459., 17.14, 20.), TEAL);
        let minutes = totals.active_ms / 60000;
        let runtime = if minutes == 0 {
            format!("{}s", totals.active_ms / 1000)
        } else if minutes < 60 {
            format!("{minutes}m")
        } else {
            format!("{}h {:02}m", minutes / 60, minutes % 60)
        };
        for (x, label, value) in [
            (33., "Total attacks", format_number(totals.attacks)),
            (235., "Active runtime", runtime),
        ] {
            self.label(R::new(x, 483., 165., 27.), label, 13., Medium, MUTED);
            self.value(R::new(x, 507., 176., 40.), value, 27., TEXT, -0.8, Left);
        }
        if totals.unreadable_attacks > 0 {
            self.label(
                R::new(33., 543., 176., 20.),
                format!("{} unreadable", totals.unreadable_attacks),
                12.,
                Medium,
                GOLD,
            );
        }
    }
    pub(super) fn activity(&mut self, m: &Dashboard) {
        self.text(
            R::new(17., 106., 292., 27.),
            "Session activity",
            16.,
            Bold,
            TEXT,
            (Left, -0.35),
        );
        let clear = R::new(324., 104., 96., 32.);
        self.panel(clear, 8., CONTROL, EDGE);
        self.text(
            clear,
            "Clear log",
            13.,
            SemiBold,
            if m.history.is_empty() {
                MUTED
            } else {
                0xffd2d8e2
            },
            (Center, 0.),
        );
        if !m.history.is_empty() {
            self.hitbox(clear, Action::Clear);
        }
        let height = m.activity_height();
        self.panel(R::new(16., 151., 404., height), 11., CARD, 0xff293241);
        if m.history.is_empty() {
            self.label(
                R::new(32., 167., 372., 30.),
                "No session events yet.",
                13.5,
                Medium,
                MUTED,
            );
        }
        let mut y = 156.;
        let end = 151. + height - 4.;
        let limit = m.activity_scroll_limit();
        let scroll = m.scroll.min(limit);
        let mut visible = 0;
        let mut previous: Option<(f32, bool)> = None;
        let mut track_top = 159.;
        for (time, entry) in m.history.iter().skip(scroll) {
            if y + ROW > end {
                break;
            }
            let row = ActivityEntry::new(entry, height - 9.);
            let row_height = row.height();
            if y + row_height > end {
                break;
            }
            let ActivityEntry {
                matched,
                reading,
                stacked,
                lines: parts,
            } = row;
            if let Some((bottom, was_match)) = previous {
                let top = if matched { y + 1. } else { y + 18. };
                self.fill(R::new(88., bottom, 1., top - bottom), 0., 0xff384555);
                if !was_match && !matched {
                    self.fill(R::new(113., y - 1., 286., 1.), 0., 0xff29313d);
                }
            }
            previous = Some((
                if matched {
                    y + row_height - 1.
                } else {
                    y + 27.
                },
                matched,
            ));
            if matched {
                self.fill(R::new(22., y + 1., 392., row_height - 2.), 7., 0xff193932);
                if visible == 0 && row_height == ROW {
                    track_top = y + row_height + 10.;
                }
            }
            self.label(
                R::new(30., y, 50., 44.),
                time,
                12.5,
                Medium,
                if matched { GOOD } else { MUTED },
            );
            self.panel(
                R::new(84., y + 18., 9., 9.),
                4.5,
                if matched {
                    GOOD
                } else if reading.is_some() {
                    0xff7a8da7
                } else {
                    0xff44526a
                },
                CARD,
            );
            if let Some((gold, elixir)) = reading {
                self.art(Art::Gold, R::new(111., y + 12., 19.76, 19.76));
                let (x, second_y) = if stacked { (140., y + 24.) } else { (278., y) };
                self.label(
                    R::new(140., y, if stacked { 260. } else { 103. }, 44.),
                    gold,
                    13.5,
                    SemiBold,
                    GOLD,
                );
                self.art(Art::Elixir, R::new(x - 27., second_y + 13., 18.98, 18.98));
                self.label(
                    R::new(x, second_y, 400. - x, 44.),
                    elixir,
                    13.5,
                    SemiBold,
                    ELIXIR,
                );
            } else {
                let (icon, w) = if matched {
                    (Icon::CheckCircleFill, 16.)
                } else if entry.starts_with("Skipped base ") {
                    (Icon::SkipForward, 13.34)
                } else {
                    (Icon::Info, 16.)
                };
                self.icon(
                    icon,
                    R::new(113., y + 14., w, 16.),
                    if matched { GOOD } else { MUTED },
                );
                for (i, line) in parts.into_iter().enumerate() {
                    let top = y + i as f32 * LINE;
                    self.label(
                        R::new(140., top, 261., 44.),
                        line,
                        13.5,
                        SemiBold,
                        if matched { GOOD } else { 0xffd9e0ec },
                    );
                }
            }
            visible += 1;
            y += row_height;
        }
        if limit > 0 {
            let range = end - 4. - track_top;
            let thumb = (range * visible as f32 / m.history.len() as f32)
                .max(24.)
                .round();
            let t = scroll as f32 / limit as f32;
            self.fill(
                R::new(412., track_top + (range - thumb) * t, 3., thumb),
                1.5,
                0xff435167,
            );
        }
        if m.has_replays {
            let folder = R::new(16., 525., 404., 43.);
            self.panel(folder, 8., CONTROL, EDGE);
            self.icon(Icon::FolderOpen, R::new(132., 537., 18., 13.5), TEAL);
            self.label(
                R::new(160., 525., 211., 43.),
                "Open replays folder",
                13.5,
                SemiBold,
                TEXT,
            );
            self.hitbox(folder, Action::OpenReplays);
        }
    }
}

/// Wrap free-form runtime errors, including paths with no spaces.
fn lines(text: &str, width: f32, size: f32, weight: Weight, limit: usize) -> Vec<String> {
    let mut result = Vec::new();
    let mut line = String::new();
    'words: for word in text.split_whitespace() {
        if !line.is_empty() {
            if measure(&format!("{line} {word}"), size, weight, 0.) > width {
                result.push(std::mem::take(&mut line));
            } else {
                line.push(' ');
            }
        }
        if result.len() == limit {
            break;
        }
        if measure(word, size, weight, 0.) <= width {
            line.push_str(word);
        } else {
            for c in word.chars() {
                if measure(&format!("{line}{c}"), size, weight, 0.) > width {
                    result.push(std::mem::take(&mut line));
                }
                if result.len() == limit {
                    break 'words;
                }
                line.push(c);
            }
        }
    }
    if result.len() == limit
        && let Some(last) = result.last_mut()
    {
        while measure(&format!("{last}…"), size, weight, 0.) > width && !last.is_empty() {
            last.pop();
        }
        last.push('…');
    } else if !line.is_empty() {
        result.push(line);
    }
    result
}
