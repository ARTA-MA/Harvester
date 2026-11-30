use super::app::{Action, Choice, Dashboard, Field, Tab, compact};
use super::paint::{Align, Color, Icon, Rect, Shape};
use Rect as R;
use harvester::logic::format_number;
use std::time::Instant;
pub const W: f32 = 436.;
pub const H: f32 = 584.;
pub const TRACK_X: f32 = 32.;
pub const TRACK_W: f32 = W - 64.;
pub const SLIDER_MAX: i64 = 2_000_000;
const BG: Color = 0xff151515;
const BAR: Color = 0xff171819;
const CARD: Color = 0xff1e1e1e;
const ROW: Color = 0xff232323;
const INSET: Color = 0xff191919;
const INPUT: Color = 0xff222224;
const EDGE: Color = 0xff2d2d2f;
const CYAN: Color = 0xff29eff6;
const TEAL: Color = 0xff26b4b8;
const TEXT: Color = 0xfff4f4f4;
const MUTED: Color = 0xffc6c6c6;
const DIM: Color = 0xff888c8d;
pub struct View {
    pub shapes: Vec<Shape>,
    pub hits: Vec<(Rect, Action)>,
    now: Instant,
}
impl View {
    fn new() -> Self {
        Self {
            shapes: Vec::new(),
            hits: Vec::new(),
            now: Instant::now(),
        }
    }
    pub fn hit(&self, x: f32, y: f32) -> Option<Action> {
        self.hits
            .iter()
            .rev()
            .find(|(r, _)| r.contains(x, y))
            .map(|v| v.1)
    }
    fn fill(&mut self, r: Rect, radius: f32, color: Color) {
        self.shapes.push(Shape::Fill(r, radius, color));
    }
    fn border(&mut self, r: Rect, radius: f32, color: Color, width: f32) {
        self.shapes.push(Shape::Border(r, radius, color, width));
    }
    fn text(&mut self, r: Rect, s: impl Into<String>, size: f32, a: Align, c: Color) {
        self.shapes
            .push(Shape::Text(r, s.into(), size, a, c, false));
    }
    fn hitbox(&mut self, r: Rect, a: Action) {
        self.hits.push((r, a));
    }
    fn icon(&mut self, icon: Icon, r: Rect, color: Color) {
        self.shapes.push(Shape::Icon(icon, r, color));
    }
    fn button(
        &mut self,
        m: &Dashboard,
        r: Rect,
        label: &str,
        a: Action,
        primary: bool,
        enabled: bool,
    ) {
        let press = if enabled {
            m.motion.highlight(a, self.now).1
        } else {
            0.
        };
        let face = R::new(
            r.x + 2. * press,
            r.y + press,
            r.w - 4. * press,
            r.h - 2. * press,
        );
        self.fill(
            face,
            5.,
            if !enabled {
                ROW
            } else if primary {
                TEAL
            } else {
                0xff2b2c2d
            },
        );
        self.text(
            face,
            label,
            if r.h >= 38. { 15. } else { 12.5 },
            Align::Center,
            if !enabled {
                DIM
            } else if primary {
                0xff101316
            } else {
                TEXT
            },
        );
        if enabled {
            self.hitbox(r, a);
        }
    }
    fn picker(&mut self, m: &Dashboard, r: Rect, name: &str, choice: Choice) {
        self.fill(r, 3., INPUT);
        self.border(r, 3., EDGE, 1.);
        self.text(
            R::new(r.x + 7., r.y, r.w - 28., r.h),
            name,
            12.5,
            Align::Left,
            if m.busy() { DIM } else { CYAN },
        );
        self.icon(
            Icon::Down,
            R::new(r.x + r.w - 20., r.y + (r.h - 12.) / 2., 12., 12.),
            DIM,
        );
        if !m.busy() {
            self.hitbox(r, Action::Select(choice));
        }
    }
    fn toggle(&mut self, m: &Dashboard, row: Rect, label: &str, on: bool, action: Action) {
        self.fill(row, 5., ROW);
        self.text(
            R::new(row.x + 8., row.y, row.w - 54., row.h),
            label,
            13.,
            Align::Left,
            MUTED,
        );
        let r = R::new(row.x + row.w - 42., row.y + (row.h - 16.) / 2., 30., 16.);
        self.fill(r, 8., if on { TEAL } else { INSET });
        self.border(r, 8., if m.busy() { DIM } else { CYAN }, 1.);
        self.fill(
            R::new(r.x + if on { 16. } else { 3. }, r.y + 2.5, 11., 11.),
            5.5,
            if on { 0xff131819 } else { TEAL },
        );
        if !m.busy() {
            self.hitbox(row, action);
        }
    }
    fn field_row(&mut self, m: &Dashboard, y: f32, label: &str, display: String, f: Field) {
        let r = R::new(31., y, W - 62., 37.);
        self.fill(r, 5., ROW);
        self.text(R::new(39., y, 205., 37.), label, 13., Align::Left, MUTED);
        self.text(
            R::new(242., y, W - 291., 37.),
            display,
            13.,
            Align::Right,
            if m.busy() { DIM } else { CYAN },
        );
        if !m.busy() {
            self.hitbox(r, Action::Edit(f));
        }
    }
    fn slider(&mut self, m: &Dashboard, y: f32, label: &str, f: Field, value: i64) {
        self.text(R::new(31., y, 245., 22.), label, 13., Align::Left, TEXT);
        let val = R::new(W - 124., y, 93., 22.);
        self.text(
            val,
            compact(value),
            13.,
            Align::Right,
            if m.busy() { DIM } else { 0xff31c4c8 },
        );
        let x = TRACK_X + TRACK_W * (value as f32 / SLIDER_MAX as f32).clamp(0., 1.);
        let track_y = y + 28.;
        self.fill(R::new(TRACK_X, track_y, TRACK_W, 3.), 1.5, BG);
        self.fill(
            R::new(TRACK_X, track_y, x - TRACK_X, 3.),
            1.5,
            if m.busy() { DIM } else { CYAN },
        );
        self.fill(R::new(x - 7., track_y - 5.5, 14., 14.), 7., 0xff3a404d);
        self.fill(
            R::new(x - 4.5, track_y - 3., 9., 9.),
            4.5,
            if m.busy() { DIM } else { CYAN },
        );
        if !m.busy() {
            self.hitbox(val, Action::Edit(f));
            self.hitbox(
                R::new(TRACK_X - 6., track_y - 8., TRACK_W + 12., 19.),
                Action::Slider(f),
            );
        }
    }
    fn caption(&mut self, m: &Dashboard) {
        self.fill(R::new(0., 0., W, H), 0., BG);
        self.fill(R::new(0., 0., W, 36.), 0., BAR);
        self.shapes.push(Shape::AppIcon(R::new(7., 5., 24., 24.)));
        self.shapes.push(Shape::Text(
            R::new(47., 0., W - 94., 35.),
            "HARVESTER".into(),
            12.6,
            Align::Center,
            TEXT,
            true,
        ));
        for (x, kind, action) in [
            (W - 56., Icon::Minimize, Action::Minimize),
            (W - 28., Icon::Close, Action::Close),
        ] {
            let r = R::new(x, 0., 28., 34.);
            self.icon(kind, R::new(x + 5., 7., 19., 19.), CYAN);
            self.hitbox(r, action);
        }
        let gap = 5.;
        let width = (W - 32. - 3. * gap) / 4.;
        let mut x = 16.;
        for (tab, icon) in [
            (Tab::Home, Icon::Home),
            (Tab::Settings, Icon::Gear),
            (Tab::Attack, Icon::Target),
            (Tab::Activity, Icon::Log),
        ] {
            let active = m.tab == tab;
            let r = R::new(x, 66., width, 44.);
            self.fill(r, 8., if active { ROW } else { CARD });
            self.icon(
                icon,
                R::new(x + 9., 78., 18., 18.),
                if active { CYAN } else { MUTED },
            );
            self.text(
                R::new(x + 30., 66., width - 32., 44.),
                tab.name(),
                12.5,
                Align::Left,
                if active { TEXT } else { MUTED },
            );
            self.hitbox(r, Action::Tab(tab));
            x += width + gap;
        }
        let indicator = 16. + m.motion.tab.value(self.now) * (width + gap);
        self.fill(R::new(indicator + 9., 106., width - 18., 2.5), 1.25, CYAN);
        self.fill(R::new(16., 122., W - 32., H - 130.), 12., CARD);
    }
    fn home(&mut self, m: &Dashboard) {
        for (i, (label, value, pick)) in [
            (
                "Search mode",
                if m.cfg.stay_visible {
                    "Visible"
                } else {
                    "Hidden"
                },
                Choice::Mode,
            ),
            (
                "Match rule",
                if m.cfg.require == "either" {
                    "Either resource"
                } else {
                    "Both resources"
                },
                Choice::Rule,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let y = 137. + i as f32 * 34.;
            self.text(R::new(31., y, 190., 26.), label, 13., Align::Left, MUTED);
            self.picker(m, R::new(W - 179., y, 147., 26.), value, pick);
        }
        let (guide, button) = if m.game.is_none() {
            (
                "Choose your game window in Settings first.",
                "CHOOSE GAME WINDOW",
            )
        } else if m.cfg.needs_calibration() {
            ("Calibrate the game's Next button in Attack.", "OPEN ATTACK")
        } else if m.cfg.auto_attack || m.cfg.auto_wall_upgrades {
            ("Start with Home Village open in the game.", "START")
        } else {
            (m.cfg.window_title.as_str(), "START")
        };
        self.text(
            R::new(31., 206., W - 62., 24.),
            guide,
            12.5,
            Align::Left,
            DIM,
        );
        self.slider(m, 240., "Minimum gold", Field::Gold, m.cfg.min_gold);
        self.slider(m, 283., "Minimum elixir", Field::Elixir, m.cfg.min_elixir);
        self.toggle(
            m,
            R::new(30., 330., 164., 32.),
            "Auto Attack",
            m.cfg.auto_attack,
            Action::AutoAttack,
        );
        self.toggle(
            m,
            R::new(200., 330., W - 230., 32.),
            "Auto Wall Upgrades",
            m.cfg.auto_wall_upgrades,
            Action::AutoWalls,
        );
        self.text(
            R::new(31., 363., 162., 18.),
            "Attack type",
            12.,
            Align::Left,
            MUTED,
        );
        self.picker(
            m,
            R::new(30., 381., 164., 25.),
            m.cfg.attack_type.label(),
            Choice::AttackType,
        );
        let threshold = R::new(200., 381., W - 230., 25.);
        self.text(
            R::new(threshold.x + 1., 363., threshold.w - 2., 18.),
            "Wall trigger (% full)",
            12.,
            Align::Left,
            MUTED,
        );
        self.fill(threshold, 3., INPUT);
        self.text(
            R::new(W - 114., threshold.y, 78., threshold.h),
            m.cfg.wall_storage_percent.to_string(),
            13.,
            Align::Right,
            if m.busy() { DIM } else { CYAN },
        );
        if !m.busy() {
            self.hitbox(threshold, Action::Edit(Field::WallStorage));
        }
        if m.searching() {
            self.button(
                m,
                R::new(30., 411., 254., 32.),
                m.main_button(),
                Action::Start,
                true,
                true,
            );
            self.button(
                m,
                R::new(294., 411., W - 324., 32.),
                "STOP",
                Action::Stop,
                false,
                true,
            );
        } else {
            self.button(
                m,
                R::new(30., 411., W - 60., 32.),
                button,
                Action::Start,
                true,
                !m.busy(),
            );
        }
        let has_note = !m.note.is_empty()
            && matches!(
                m.status.as_str(),
                "Paused" | "Running" | "Save failed" | "Needs attention" | "Check settings"
            );
        if has_note {
            let r = R::new(32., 444., W - 64., 19.);
            self.text(r, &m.note, 12., Align::Center, MUTED);
            self.hitbox(r, Action::Tab(Tab::Activity));
        } else {
            self.text(
                R::new(31., 444., W - 62., 19.),
                "CURRENT SESSION",
                12.5,
                Align::Center,
                CYAN,
            );
        }
        self.fill(R::new(30., 464., W - 60., 102.), 10., INSET);
        for (i, (label, v, color)) in [
            (
                "GOLD",
                m.gold.map(format_number).unwrap_or_else(|| "0".into()),
                0xffffd953,
            ),
            (
                "ELIXIR",
                m.elixir.map(format_number).unwrap_or_else(|| "0".into()),
                0xfff643c2,
            ),
            ("BASES SKIPPED", m.skips.to_string(), CYAN),
            ("STATUS", m.status.clone(), CYAN),
            ("TIME ELAPSED", m.time_label(), MUTED),
        ]
        .into_iter()
        .enumerate()
        {
            let y = 467. + i as f32 * 19.;
            self.text(R::new(46., y, 150., 20.), label, 12.3, Align::Left, TEXT);
            self.text(R::new(180., y, W - 228., 20.), v, 12.6, Align::Right, color);
        }
        self.hitbox(R::new(30., 524., W - 60., 19.), Action::Tab(Tab::Activity));
    }
    fn settings(&mut self, m: &Dashboard) {
        self.text(
            R::new(34., 139., 102., 26.),
            "Game window",
            13.,
            Align::Left,
            MUTED,
        );
        self.picker(
            m,
            R::new(141., 139., W - 173., 26.),
            if m.game.is_some() {
                &m.cfg.window_title
            } else {
                "Choose window…"
            },
            Choice::Window,
        );
        self.text(
            R::new(32., 173., W - 64., 21.),
            if m.game.is_none() {
                "Open the game, then choose its window above."
            } else {
                "Changing windows clears the saved Next position."
            },
            12.5,
            Align::Left,
            if m.game.is_none() { CYAN } else { MUTED },
        );
        if m.game.is_none() {
            self.text(
                R::new(32., 193., W - 64., 20.),
                "Loot searches and Auto Attack use Next calibration.",
                12.5,
                Align::Left,
                MUTED,
            );
        }
        self.button(
            m,
            R::new(31., 264., W - 62., 32.),
            if m.testing() {
                "Testing…"
            } else {
                "Test OCR"
            },
            Action::Test,
            false,
            !m.busy(),
        );
        self.text(
            R::new(34., 226., 190., 25.),
            "OCR backend",
            13.,
            Align::Left,
            MUTED,
        );
        self.picker(
            m,
            R::new(W - 179., 225., 147., 26.),
            match m.cfg.ocr_backend.as_str() {
                "gpu" => "DirectML GPU",
                "cpu" => "CPU",
                _ => "Automatic",
            },
            Choice::Backend,
        );
        self.toggle(
            m,
            R::new(31., 311., W - 62., 38.),
            "Attack progress bases (ignore loot minimums)",
            m.cfg.stop_on_progress_base,
            Action::Progress,
        );
        self.field_row(
            m,
            355.,
            "Attack speed (click delay)",
            format!("{} ms", m.cfg.attack_click_delay_ms),
            Field::AttackDelay,
        );
        self.field_row(
            m,
            398.,
            "Maximum skips",
            format_number(m.cfg.max_skips),
            Field::Skips,
        );
        self.field_row(
            m,
            441.,
            "Read stability timeout",
            format!("{} s", m.cfg.stable_timeout),
            Field::Timeout,
        );
        self.field_row(
            m,
            484.,
            "Loot detection timeout",
            format!("{} s", m.cfg.panel_timeout),
            Field::PanelTimeout,
        );
        self.text(
            R::new(32., 524., W - 64., 25.),
            if m.busy() && !m.testing() {
                "Stop the session to change settings."
            } else {
                &m.note
            },
            12.,
            Align::Left,
            CYAN,
        );
    }
    fn calibration(&mut self, m: &Dashboard) {
        if m.game.is_none() {
            self.text(
                R::new(32., 145., W - 64., 25.),
                "NEXT BUTTON",
                12.5,
                Align::Left,
                CYAN,
            );
            self.text(
                R::new(32., 186., W - 64., 28.),
                "Choose the game window first.",
                15.,
                Align::Left,
                TEXT,
            );
            self.text(
                R::new(32., 220., W - 64., 24.),
                "Select it in Settings, then return here to calibrate.",
                13.,
                Align::Left,
                MUTED,
            );
            self.button(
                m,
                R::new(30., 268., W - 60., 40.),
                "OPEN SETTINGS",
                Action::Tab(Tab::Settings),
                true,
                true,
            );
            return;
        }
        self.text(
            R::new(32., 137., W - 64., 27.),
            "NEXT BUTTON",
            12.5,
            Align::Left,
            CYAN,
        );
        self.text(
            R::new(32., 171., W - 64., 26.),
            &m.cfg.window_title,
            15.,
            Align::Left,
            TEXT,
        );
        self.text(
            R::new(32., 205., W - 64., 23.),
            "In the game, open Attack and find a multiplayer base.",
            13.,
            Align::Left,
            MUTED,
        );
        self.text(
            R::new(32., 229., W - 64., 23.),
            "Choose Calibrate Next below, then click the center of Next.",
            13.,
            Align::Left,
            MUTED,
        );
        self.text(
            R::new(32., 253., W - 64., 23.),
            "That click also skips the current base.",
            13.,
            Align::Left,
            MUTED,
        );
        self.fill(R::new(30., 300., W - 60., 93.), 9., INSET);
        self.icon(Icon::Target, R::new(46., 328., 32., 32.), CYAN);
        self.text(
            R::new(97., 311., W - 146., 29.),
            if m.cfg.regions.next.is_some() || m.cfg.regions.next_client.is_some() {
                "Saved calibration"
            } else {
                "Calibration needed"
            },
            14.,
            Align::Left,
            TEXT,
        );
        let pos = if let Some(a) = m.cfg.regions.next_client {
            format!(
                "Client {}, {}   ·   {} × {}",
                a.point[0], a.point[1], a.size[0], a.size[1]
            )
        } else if let Some(p) = m.cfg.regions.next {
            format!("Screen {}, {}   ·   legacy", p[0], p[1])
        } else {
            "No Next button point saved".into()
        };
        self.text(
            R::new(97., 343., W - 145., 29.),
            pos,
            13.,
            Align::Left,
            MUTED,
        );
        self.button(
            m,
            R::new(30., 418., W - 60., 40.),
            if m.calibrating() {
                "CANCEL CALIBRATION"
            } else {
                "CALIBRATE NEXT"
            },
            Action::Calibrate,
            true,
            !m.busy() || m.calibrating(),
        );
        self.field_row(
            m,
            469.,
            "Delay between attack clicks",
            format!("{} ms", m.cfg.attack_click_delay_ms),
            Field::AttackDelay,
        );
        for (i, line) in wrapped(&m.note, 54).into_iter().take(2).enumerate() {
            self.text(
                R::new(32., 512. + 19. * i as f32, W - 64., 21.),
                line,
                12.5,
                Align::Left,
                CYAN,
            );
        }
    }
    fn activity(&mut self, m: &Dashboard) {
        self.text(
            R::new(32., 140., 200., 28.),
            "SESSION ACTIVITY",
            12.5,
            Align::Left,
            CYAN,
        );
        self.button(
            m,
            R::new(W - 105., 139., 73., 26.),
            "Clear",
            Action::Clear,
            false,
            !m.history.is_empty(),
        );
        self.fill(R::new(30., 183., W - 60., 376.), 9., INSET);
        if m.history.is_empty() {
            self.text(
                R::new(45., 201., W - 90., 27.),
                "No session events yet.",
                13.,
                Align::Left,
                MUTED,
            );
            return;
        }
        let mut y = 193.;
        for (time, entry) in m.history.iter().skip(m.scroll) {
            let lines = wrapped(entry, 46);
            self.text(R::new(41., y, 49., 22.), time, 12., Align::Left, CYAN);
            for line in lines {
                if y > 525. {
                    return;
                }
                self.text(R::new(93., y, W - 143., 22.), line, 13., Align::Left, TEXT);
                y += 20.;
            }
            y += 7.;
            if y > 527. {
                break;
            }
            self.fill(R::new(44., y, W - 88., 1.), 0., EDGE);
            y += 6.;
        }
    }
}
fn wrapped(text: &str, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        if !line.is_empty() && line.chars().count() + 1 + word.chars().count() > width {
            lines.push(std::mem::take(&mut line));
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}
pub const EDIT_RECT: Rect = R::new(53., 266., W - 106., 31.);
pub fn render(m: &Dashboard) -> View {
    let mut v = View::new();
    v.caption(m);
    match m.tab {
        Tab::Home => v.home(m),
        Tab::Settings => v.settings(m),
        Tab::Attack => v.calibration(m),
        Tab::Activity => v.activity(m),
    }
    if let Some(p) = &m.popup {
        let anchor = v
            .hits
            .iter()
            .find(|(_, a)| *a == Action::Select(p.choice))
            .map(|(r, _)| *r)
            .unwrap_or_default();
        v.hits.clear();
        v.hitbox(R::new(0., 0., W, H), Action::Dismiss);
        let width = if p.choice == Choice::Window {
            W - 92.
        } else {
            anchor.w
        };
        let x = anchor.x.min(W - width - 28.);
        let y = anchor.y + anchor.h + 3.;
        let n = p.options.len().min(6);
        let panel = R::new(x, y, width, n as f32 * 28. + 6.);
        v.fill(panel, 5., 0xff252627);
        v.border(panel, 5., 0xff414647, 1.);
        for (j, item) in p.options.iter().enumerate().skip(p.offset).take(n) {
            let r = R::new(
                x + 3.,
                y + 3. + (j - p.offset) as f32 * 28.,
                width - 6.,
                28.,
            );
            if j == p.highlighted {
                v.fill(r, 3., 0xff264144);
            }
            v.text(
                R::new(r.x + 4., r.y, r.w - 8., r.h),
                item,
                12.5,
                Align::Left,
                if j == p.highlighted { CYAN } else { TEXT },
            );
            v.hitbox(r, Action::Option(j));
        }
    }
    if let Some(field) = m.edit {
        v.hits.clear();
        v.fill(R::new(0., 36., W, H - 36.), 0., 0xa6000000);
        v.fill(R::new(35., 209., W - 70., 183.), 10., ROW);
        v.border(R::new(35., 209., W - 70., 183.), 10., EDGE, 1.);
        v.text(
            R::new(52., 222., W - 104., 30.),
            field.name(),
            15.,
            Align::Left,
            TEXT,
        );
        if let Some(e) = &m.edit_error {
            v.text(
                R::new(52., 303., W - 104., 24.),
                e,
                12.,
                Align::Left,
                0xffffac85,
            );
        }
        v.button(
            m,
            R::new(52., 342., 148., 31.),
            "Cancel",
            Action::Dismiss,
            false,
            true,
        );
        v.button(
            m,
            R::new(212., 342., W - 264., 31.),
            "Save",
            Action::Save,
            true,
            true,
        );
    }
    if let Some(f) = m.focused
        && let Some((r, _)) = v.hits.iter().find(|(_, a)| *a == f)
    {
        v.border(*r, 4., 0xff4f9094, 1.);
    }
    for &(r, action) in &v.hits {
        if r.w == W && r.h == H {
            continue;
        }
        let (hover, press) = m.motion.highlight(action, v.now);
        let alpha = (hover * 22. + press * 46.) as u32;
        if alpha > 0 {
            v.shapes
                .push(Shape::Fill(r, 4., (alpha << 24) | 0x00dbffff));
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use harvester::config::Config;

    #[test]
    fn settings_exposes_and_saves_attack_delay_before_window_selection() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("config.json");
        let mut model = Dashboard::new(Config::default(), file.clone());
        let view = render(&model);
        assert_eq!(view.hit(330., 373.), Some(Action::Edit(Field::AttackDelay)));
        assert_eq!(view.hit(330., 329.), Some(Action::Progress));
        model.apply_text(Field::AttackDelay, "250")?;
        assert_eq!(Config::load(&file)?.attack_click_delay_ms, 250);
        Ok(())
    }
}
