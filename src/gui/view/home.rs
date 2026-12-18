use super::*;
use crate::gui::{
    app::SessionAction,
    motion::{Phase, SessionFrame},
};

// Brilliant keeps matched text layers in place, changing their content at
// half time while the geometry and colors follow each phase's easing curve.
fn previous_copy(frame: SessionFrame) -> bool {
    match frame.phase {
        Phase::Start | Phase::Stop => frame.elapsed_ms < 110.,
        Phase::Match => frame.elapsed_ms < 125.,
        // The first reading and its title change just after the midpoint.
        Phase::Running => frame.elapsed_ms <= 50.,
    }
}

fn displayed_status(m: &Dashboard, frame: Option<SessionFrame>) -> &str {
    if m.closing || needs_attention(&m.status) {
        return &m.status;
    }
    let (status, frame) = match (&m.stop_origin, frame) {
        (Some(source), Some(f)) if f.phase == Phase::Stop && previous_copy(f) => {
            (source.status.as_str(), source.frame)
        }
        _ => (m.status.as_str(), frame),
    };
    match frame {
        Some(f) if f.phase == Phase::Start && previous_copy(f) => {
            if f.restarting {
                "Stopped"
            } else {
                "Ready"
            }
        }
        Some(f) if f.phase == Phase::Start => "Loading OCR",
        Some(f) if f.phase == Phase::Running && previous_copy(f) => "Loading OCR",
        Some(f) if f.phase == Phase::Stop && f.from_match && previous_copy(f) => "Match found",
        Some(f)
            if f.phase == Phase::Stop && f.from == SessionAction::Resume && previous_copy(f) =>
        {
            "Paused"
        }
        Some(f) if previous_copy(f) => {
            if m.cfg.auto_attack || m.cfg.auto_wall_upgrades {
                "Running"
            } else {
                "Searching"
            }
        }
        _ => status,
    }
}

fn threshold(m: &Dashboard, f: Field) -> i64 {
    if f == Field::Gold {
        m.cfg.min_gold
    } else {
        m.cfg.min_elixir
    }
}

fn needs_attention(status: &str) -> bool {
    matches!(
        status,
        "Save failed"
            | "Needs attention"
            | "Check settings"
            | "Window closed"
            | "Edit failed"
            | "No open windows"
    )
}

fn checks(m: &Dashboard, frame: Option<SessionFrame>) -> (bool, bool) {
    if frame.is_some_and(|f| f.phase == Phase::Stop)
        && let Some(source) = &m.stop_origin
    {
        return source.met;
    }
    m.minimums_met()
}

fn match_summary(m: &Dashboard, frame: Option<SessionFrame>) -> &'static str {
    match checks(m, frame) {
        (true, true) => "Both minimums met. View activity.",
        (true, false) => "Gold minimum met. View activity.",
        (false, true) => "Elixir minimum met. View activity.",
        _ => "Match found. View activity.",
    }
}

impl View {
    pub(super) fn home(&mut self, m: &Dashboard) {
        self.overview(m);
        self.label(
            R::new(17., 251., 183., 19.),
            "Search mode",
            13.,
            Medium,
            MUTED,
        );
        self.picker(
            m,
            R::new(16., 274., 196., 34.),
            if m.cfg.stay_visible {
                "Visible"
            } else {
                "Hidden"
            },
            Choice::Mode,
        );
        self.label(
            R::new(225., 251., 183., 19.),
            "Match rule",
            13.,
            Medium,
            MUTED,
        );
        self.picker(
            m,
            R::new(224., 274., 196., 34.),
            if m.cfg.require == "either" {
                "Either resource"
            } else {
                "Both resources"
            },
            Choice::Rule,
        );
        self.slider(m, Field::Gold);
        self.slider(m, Field::Elixir);
        self.automation(m);
        self.actions(m);
    }
    fn overview(&mut self, m: &Dashboard) {
        let frame = m.motion.session(self.now);
        let found = m.status == "Match found";
        let stopped = matches!(m.status.as_str(), "Stopped" | "Stopping");
        let status = displayed_status(m, frame);
        let leaving_match = frame.is_some_and(|f| f.phase == Phase::Stop && f.from_match);
        let old_match = interrupted(m, Phase::Match);
        let old_start = interrupted(m, Phase::Start);
        let initial_match = old_match.map_or(1., |f| f.progress);
        let match_blend = match frame {
            Some(f) if f.phase == Phase::Match => f.progress,
            Some(f) if leaving_match => initial_match * (1. - f.progress),
            _ => u8::from(found) as f32,
        };
        let scene = if found {
            Art::MatchValley
        } else if stopped {
            Art::StoppedValley
        } else if m.searching() {
            Art::SearchValley
        } else {
            Art::Valley
        };
        self.panel(
            R::new(16., 102., 404., 138.),
            12.,
            CARD,
            mix(0xff2b3946, 0xff31745d, match_blend),
        );
        let landscape = R::new(16., 102., 404., 70.);
        let old_scene = match frame {
            Some(f) if f.phase == Phase::Start => Some(if f.restarting {
                Art::StoppedValley
            } else {
                Art::Valley
            }),
            Some(f) if f.phase == Phase::Match => Some(Art::SearchValley),
            Some(f) if f.phase == Phase::Stop => Some(if f.from_match {
                Art::MatchValley
            } else {
                Art::SearchValley
            }),
            _ => None,
        };
        if let (Some(f), Some(previous)) = (frame, old_scene) {
            if f.phase == Phase::Stop
                && let Some(old) = old_match.or(old_start)
            {
                let base = if old.phase == Phase::Match {
                    Art::SearchValley
                } else if old.restarting {
                    Art::StoppedValley
                } else {
                    Art::Valley
                };
                self.art(base, landscape);
                self.shapes.push(Shape::BeginOpacity(old.progress));
                self.art(previous, landscape);
                self.shapes.push(Shape::EndOpacity);
            } else {
                self.art(previous, landscape);
            }
            self.shapes.push(Shape::BeginOpacity(f.progress));
            self.art(scene, landscape);
            self.shapes.push(Shape::EndOpacity);
        } else {
            self.art(scene, landscape);
        }
        let (title, color, glyph) = match status {
            "Match found" => ("Match found", GOOD, Some(Icon::CheckCircleFill)),
            "Paused" => ("Paused", GOLD, Some(Icon::PauseCircleFill)),
            "Stopping" => ("Stopping session", 0xffbbd4dc, Some(Icon::StopCircleFill)),
            "Stopped" => ("Session stopped", 0xffbbd4dc, Some(Icon::StopCircleFill)),
            "Ready" => ("Ready to search", TEXT, None),
            "Loading OCR" => ("Preparing search", TEXT, None),
            "Choose game window" => ("Choose a window", TEXT, Some(Icon::Monitor)),
            "Test passed" => ("Test passed", GOOD, Some(Icon::CheckCircleFill)),
            _ if needs_attention(status) => (status, ERROR, Some(Icon::Info)),
            _ => (status, TEXT, None),
        };
        let color = match frame {
            Some(f) if f.phase == Phase::Match => mix(TEXT, GOOD, f.progress),
            Some(f) if f.phase == Phase::Stop => mix(
                if f.from_match {
                    mix(TEXT, GOOD, initial_match)
                } else if f.from == SessionAction::Resume {
                    GOLD
                } else {
                    TEXT
                },
                0xffbbd4dc,
                f.progress,
            ),
            _ => color,
        };
        match frame {
            Some(f) if f.phase == Phase::Match => {
                self.session_icon(None, TEXT, f.exit(70));
                self.session_icon(Some(Icon::CheckCircleFill), GOOD, f.enter(0, 100));
            }
            Some(f) if f.phase == Phase::Stop && f.from_match => {
                // The exported sequence keeps the disc visible until the final glyph swap.
                if let Some(old) = old_match {
                    self.session_icon(None, TEXT, old.exit(70) * f.exit(70));
                }
                let alpha = old_match.map_or(1., |old| old.enter(0, 100));
                self.session_icon(
                    Some(Icon::CheckCircleFill),
                    mix(GOOD, 0xffbbd4dc, f.progress),
                    alpha,
                );
                self.session_icon(
                    Some(Icon::StopCircleFill),
                    0xffbbd4dc,
                    (1. - alpha) * f.enter(100, 120),
                );
            }
            Some(f) if f.phase == Phase::Stop => {
                let (old, tint) = if f.from == SessionAction::Resume {
                    (Some(Icon::PauseCircleFill), GOLD)
                } else {
                    (None, TEXT)
                };
                self.session_icon(old, tint, f.exit(70));
                self.session_icon(Some(Icon::StopCircleFill), 0xffbbd4dc, f.enter(100, 120));
            }
            _ => self.session_icon(glyph, color, 1.),
        }
        self.text(
            R::new(59., 111., 200., 29.),
            title,
            19.,
            Bold,
            color,
            (Left, -0.45),
        );
        // Clear the outgoing badge before the wider stopped title appears.
        let badge = match frame {
            Some(f) if leaving_match => initial_match * f.exit(100),
            _ if found && m.main_button() == "RESUME" => match_blend,
            _ => 0.,
        };
        if badge > 0. {
            self.shapes.push(Shape::BeginOpacity(badge));
            self.panel(R::new(182., 114., 79., 23.), 11.5, 0xff25443e, 0xff487365);
            self.icon(Icon::PauseFill, R::new(192., 120., 10., 10.9), 0xffd7f5e6);
            self.label(
                R::new(208., 114., 52., 23.),
                "Paused",
                12.5,
                SemiBold,
                0xffd7f5e6,
            );
            self.shapes.push(Shape::EndOpacity);
        }
        let (source_alpha, clock_alpha) = match frame {
            Some(f) if f.phase == Phase::Start && !f.restarting => (f.exit(50), f.enter(70, 100)),
            Some(f)
                if f.phase == Phase::Stop
                    && let Some(old) = old_start
                    && !old.restarting =>
            {
                (
                    old.exit(50) * f.exit(50),
                    1. - (1. - old.enter(70, 100)) * f.exit(100),
                )
            }
            _ if m.searching() || stopped || found => (0., 1.),
            _ => (1., 0.),
        };
        if clock_alpha > 0. {
            self.icon(
                Icon::Clock,
                R::new(33., 144., 15., 15.),
                opacity(0xffbcd1d9, clock_alpha),
            );
            let time = m.time_label();
            let clock_w = measure(&time, 13., SemiBold, 0.).max(40.);
            self.label(
                R::new(55., 140., clock_w + 3., 24.),
                time,
                13.,
                SemiBold,
                opacity(0xffdce8ee, clock_alpha),
            );
            let sep = 67. + clock_w;
            self.fill(
                R::new(sep, 150., 3., 3.),
                1.5,
                opacity(0xff85a2ac, clock_alpha),
            );
            let skipped = if m.cfg.max_skips > 0 {
                format!("{} of {} skipped", m.skips, m.cfg.max_skips)
            } else {
                format!("{} skipped", m.skips)
            };
            self.label(
                R::new(sep + 14., 140., 254. - sep, 24.),
                skipped,
                13.,
                Medium,
                opacity(0xffc0d0dc, clock_alpha),
            );
        }
        if source_alpha > 0. {
            let source = if m.game.is_none() {
                "Select a window in Settings"
            } else if m.cfg.auto_attack || m.cfg.auto_wall_upgrades {
                "Start from Home Village"
            } else {
                &m.cfg.window_title
            };
            self.icon(
                Icon::Monitor,
                R::new(33., 146., 13.65, 12.6),
                opacity(MUTED, source_alpha),
            );
            self.label(
                R::new(57., 140., 202., 24.),
                source,
                13.,
                Medium,
                opacity(0xffbfd1dc, source_alpha),
            );
        }
        self.fill(R::new(217., 185., 1., 42.), 0., EDGE);
        self.art(Art::Gold, R::new(32., 190., 29.12, 29.12));
        self.art(Art::Elixir, R::new(234., 193., 27.3, 27.3));
        let met = checks(m, frame);
        let checks = m.motion.checks(self.now);
        let heights = frame
            .filter(|_| leaving_match)
            .map_or(checks, |f| f.initial_checks);
        let (gold, elixir) = m.displayed_readings(self.now);
        for (x, name, amount, met, accent, alpha, height) in [
            (
                73.,
                if status == "Stopped" {
                    "Last gold reading"
                } else {
                    "Gold available"
                },
                gold,
                met.0,
                GOLD,
                checks.0,
                heights.0,
            ),
            (
                275.,
                if status == "Stopped" {
                    "Last elixir reading"
                } else {
                    "Elixir available"
                },
                elixir,
                met.1,
                ELIXIR,
                checks.1,
                heights.1,
            ),
        ] {
            self.label(R::new(x, 181., 132., 18.), name, 13., Medium, MUTED);
            let ok = (found || (leaving_match && alpha > 0.)) && met;
            self.value(
                R::new(x, 197., if ok { 108. } else { 132. }, 34.),
                amount.map(format_number).unwrap_or_else(|| "—".into()),
                22.,
                if amount.is_some() { accent } else { 0xff8493a7 },
                -0.6,
                Left,
            );
            if ok && alpha > 0. {
                let rise = 3. * (1. - height);
                self.icon(
                    Icon::CheckCircleFill,
                    R::new(x + 112., 205. + rise, 15., 15.),
                    opacity(GOOD, alpha),
                );
            }
        }
    }
    fn session_icon(&mut self, glyph: Option<Icon>, color: Color, alpha: f32) {
        if alpha <= 0. {
            return;
        }
        if let Some(icon) = glyph {
            self.icon(icon, R::new(32., 116., 20., 20.), opacity(color, alpha));
        } else {
            self.fill(R::new(32., 117., 18., 18.), 9., opacity(0xff21504f, alpha));
            self.fill(R::new(37., 122., 8., 8.), 4., opacity(TEAL, alpha));
        }
    }
    pub(super) fn amount_anchor(&mut self, m: &Dashboard, f: Field, editing: bool) {
        let frame = m.motion.session(self.now).filter(|_| !editing);
        let locked = frame.map_or(0., SessionFrame::locked);
        let shift = frame.map_or(0., SessionFrame::value_shift);
        let pencil = match frame {
            Some(t) if t.phase == Phase::Start => t.exit(50),
            Some(t) if t.phase == Phase::Stop => {
                let old = interrupted(m, Phase::Start).map_or(0., |old| old.exit(50));
                old + (1. - old) * t.enter(160, 60)
            }
            _ => 1.,
        };
        let y = f.row_top();
        let accent = if f == Field::Gold { GOLD } else { ELIXIR };
        let active = editing || m.saved == Some(f);
        let value = format_number(threshold(m, f));
        let width = (measure(&value, 14., SemiBold, 0.) + 33.).clamp(118., 240.);
        let r = R::new(420. - width, y, width, 30.);
        let bg = if active {
            if f == Field::Gold {
                0xff342f25
            } else {
                0xff392638
            }
        } else {
            CONTROL
        };
        if locked < 1. {
            self.panel(
                r,
                6.,
                opacity(bg, 1. - locked),
                opacity(if active { accent } else { EDGE }, 1. - locked),
            );
        }
        // Right edge slides from x=388 to x=419 while the text remains live.
        let x = r.x + 1. + (183. - r.x - 1.) * shift;
        self.value(
            R::new(x, y, 388. + 31. * shift - x, 30.),
            value,
            14.,
            mix(accent, MUTED, shift),
            0.,
            Right,
        );
        if pencil > 0. {
            self.icon(
                Icon::PencilSimple,
                R::new(396., y + 9., 12., 12.),
                opacity(if editing { accent } else { MUTED }, pencil),
            );
        }
        if !editing && !m.busy() {
            self.hitbox(r, Action::Edit(f));
        }
    }
    fn slider(&mut self, m: &Dashboard, f: Field) {
        let y = f.row_top();
        let amount = threshold(m, f);
        let blend = lock_blend(m, m.motion.session(self.now));
        let (start, end, locked, dimmed) = if f == Field::Gold {
            (0xffd89326, GOLD, 0xffab8643, 0xffd0ab63)
        } else {
            (0xffb45694, ELIXIR, 0xff985478, 0xffb86590)
        };
        self.label(
            R::new(17., y, 160., 30.),
            f.name(),
            13.5,
            SemiBold,
            mix(TEXT, MUTED, blend),
        );
        if m.busy() && blend == 1. {
            self.value(
                R::new(183., y, 236., 30.),
                format_number(amount),
                14.,
                MUTED,
                0.,
                Right,
            );
        } else {
            self.amount_anchor(m, f, false);
        }
        let fill = TRACK_W * (amount as f32 / SLIDER_MAX as f32).clamp(0., 1.);
        let x = TRACK_X + fill;
        self.fill(R::new(TRACK_X, y + 39., TRACK_W, 4.), 0., 0xff505d70);
        if fill > 0. {
            let track = R::new(TRACK_X, y + 39., fill, 4.);
            if blend == 1. {
                self.fill(track, 2., locked);
            } else {
                self.shapes.push(Shape::Gradient(
                    track,
                    2.,
                    mix(start, locked, blend),
                    mix(end, locked, blend),
                    false,
                ));
            }
        }
        let thumb = R::new(x - 10., y + 31., 20., 20.);
        self.shapes
            .push(Shape::Shadow(thumb, 10., 0x40000000, 1., 4.));
        self.fill(thumb, 10., mix(BG, 0xff1c232f, blend));
        self.fill(
            R::new(x - 8., y + 33., 16., 16.),
            8.,
            mix(end, dimmed, blend),
        );
        if !m.busy() {
            let a = Action::Slider(f);
            let (hover, press) = m.motion.highlight(a, self.now);
            if m.focused == Some(a) || hover > 0. || press > 0. {
                let alpha = if m.focused == Some(a) {
                    1.
                } else {
                    (hover * 0.45).max(press)
                };
                self.border(
                    R::new(x - 12., y + 29., 24., 24.),
                    12.,
                    opacity(FOCUS, alpha),
                    2.,
                );
            }
            self.hitbox(R::new(TRACK_X - 10., y + 30., TRACK_W + 20., 24.), a);
        }
    }
    fn automation(&mut self, m: &Dashboard) {
        let blend = lock_blend(m, m.motion.session(self.now));
        self.panel(R::new(16., 435., 404., 42.), 8., CONTROL, EDGE);
        self.fill(R::new(208., 445., 1., 22.), 0., EDGE);
        for (x, w, tx, knob, label, on, action) in [
            (
                16.,
                192.,
                29.,
                161.,
                "Auto Attack",
                m.cfg.auto_attack,
                Action::AutoAttack,
            ),
            (
                209.,
                211.,
                220.,
                373.,
                "Auto Wall Upgrades",
                m.cfg.auto_wall_upgrades,
                Action::AutoWalls,
            ),
        ] {
            self.text(
                R::new(tx, 435., knob - tx - 3., 42.),
                label,
                13.,
                SemiBold,
                mix(TEXT, MUTED, blend),
                (Left, -0.08),
            );
            self.switch(R::new(knob, 446., 35., 20.), on, 0xff57657a);
            if !m.busy() {
                self.hitbox(R::new(x, 435., w, 42.), action);
            }
        }
        let options = m.cfg.auto_attack || m.cfg.auto_wall_upgrades;
        let problem = needs_attention(&m.status);
        // The same row carries transient slider feedback and the unlocked automation settings.
        let slider_hint = !m.busy() && matches!(m.focused, Some(Action::Slider(_)));
        let saved = matches!(m.saved, Some(Field::Gold | Field::Elixir));
        if options && !m.busy() && !problem && m.game.is_some() && !slider_hint && !saved {
            if m.cfg.auto_attack {
                self.picker(
                    m,
                    R::new(16., 484., 196., 31.),
                    m.cfg.attack_type.label(),
                    Choice::AttackType,
                );
            }
            if m.cfg.auto_wall_upgrades {
                let r = R::new(
                    if m.cfg.auto_attack { 224. } else { 16. },
                    Field::WallStorage.row_top(),
                    196.,
                    31.,
                );
                self.panel(
                    r,
                    7.,
                    CONTROL,
                    if m.saved == Some(Field::WallStorage) {
                        TEAL
                    } else {
                        0xff344050
                    },
                );
                self.icon(Icon::Wall, R::new(r.x + 12., r.y + 8.5, 16., 12.3), MUTED);
                self.label(
                    R::new(r.x + 36., r.y, 80., 31.),
                    "Wall trigger",
                    13.,
                    SemiBold,
                    TEXT,
                );
                self.text(
                    R::new(r.x + 117., r.y, 38., 31.),
                    format!("{}%", m.cfg.wall_storage_percent),
                    13.,
                    SemiBold,
                    TEXT,
                    (Right, 0.),
                );
                self.icon(
                    Icon::PencilSimple,
                    R::new(r.x + 171., r.y + 9., 12., 12.),
                    MUTED,
                );
                self.hitbox(r, Action::Edit(Field::WallStorage));
            }
        } else {
            self.guidance(m, problem, slider_hint);
        }
    }
    fn guidance(&mut self, m: &Dashboard, problem: bool, slider_hint: bool) {
        let frame = m.motion.session(self.now);
        let (text, color, link): (String, Color, bool) = match displayed_status(m, frame) {
            _ if problem => (m.note.clone(), ERROR, true),
            _ if slider_hint => (
                "← / → adjust by 10,000. Enter edits the amount.".into(),
                MUTED,
                false,
            ),
            _ if let Some(f @ (Field::Gold | Field::Elixir)) = m.saved => {
                (format!("{} saved.", f.name()), GOOD, false)
            }
            "Match found" => (match_summary(m, frame).into(), GOOD, true),
            "Stopped" => (
                format!(
                    "{} {} skipped. View activity.",
                    m.skips,
                    if m.skips == 1 { "base" } else { "bases" }
                ),
                MUTED,
                true,
            ),
            "Stopping" => ("Waiting for the session to finish.".into(), MUTED, true),
            "Loading OCR" => ("Setting up gold and elixir detection.".into(), MUTED, true),
            "Searching" if m.cfg.require == "either" => {
                ("Checking for either minimum.".into(), MUTED, true)
            }
            "Searching" => ("Checking both minimums.".into(), MUTED, true),
            "Paused" if matches!(m.note.as_str(), "" | "MATCH" | "paused by user") => (
                "Stop the search to change your minimums.".into(),
                MUTED,
                true,
            ),
            "Paused" if m.note.starts_with("hit max_skips=") => {
                ("Skip limit reached. View activity.".into(), MUTED, true)
            }
            "Running" if m.note.is_empty() => {
                ("Home Village session in progress.".into(), MUTED, true)
            }
            "Running" | "Paused" | "Testing OCR" => (m.note.clone(), MUTED, true),
            "Test passed" => (m.note.clone(), GOOD, true),
            _ if m.game.is_none() => (
                "Choose your game window in Settings first.".into(),
                MUTED,
                false,
            ),
            _ => (
                "Open an opponent’s base before starting.".into(),
                MUTED,
                false,
            ),
        };
        let (color, info, confirmation) = match frame {
            Some(f) if f.phase == Phase::Match => {
                (mix(MUTED, GOOD, f.progress), f.exit(70), f.enter(90, 120))
            }
            Some(f) if f.phase == Phase::Stop && f.from_match => {
                let (color, info, check) =
                    interrupted(m, Phase::Match).map_or((GOOD, 0., 1.), |old| {
                        (
                            mix(MUTED, GOOD, old.progress),
                            old.exit(70),
                            old.enter(90, 120),
                        )
                    });
                (
                    mix(color, MUTED, f.progress),
                    info + (1. - info) * f.enter(100, 120),
                    check * f.exit(70),
                )
            }
            _ if color == GOOD => (color, 0., 1.),
            _ => (color, 1., 0.),
        };
        let glyph = R::new(17., 492., 15., 15.);
        if info > 0. {
            self.icon(Icon::Info, glyph, opacity(color, info));
        }
        if confirmation > 0. {
            self.icon(Icon::CheckCircle, glyph, opacity(color, confirmation));
        }
        self.label(R::new(39., 481., 355., 36.), text, 13., Medium, color);
        if link {
            self.icon(Icon::CaretRight, R::new(408., 494., 5., 9.16), MUTED);
            self.hitbox(R::new(16., 481., 404., 36.), Action::Tab(Tab::Activity));
        }
    }
    fn actions(&mut self, m: &Dashboard) {
        let searching = m.searching();
        let action = m.session_action();
        let pending_resume = action == SessionAction::Resume
            && !matches!(m.status.as_str(), "Paused" | "Match found");
        let stopping = action == SessionAction::Stopping;
        let ready = !m.busy() || (searching && !stopping);
        let frame = m.motion.session(self.now);
        let exiting = frame.is_some_and(|f| f.phase == Phase::Stop);
        let layout = frame.map_or(
            u8::from(searching && !stopping) as f32,
            SessionFrame::locked,
        );
        let r = R::new(16., 523., 404. - 146. * layout, 45.);
        let press = m.motion.highlight(Action::Start, self.now).1;
        let start = if m.cfg.auto_attack || m.cfg.auto_wall_upgrades {
            (Icon::PlayFill, "Start session", 141., 165.)
        } else {
            (Icon::PlayFill, "Start search", 145., 170.)
        };
        let again = (Icon::PlayFill, "Start again", 151., 175.);
        let pause = (Icon::PauseFill, "Pause search", 44., 68.);
        let resume = (Icon::PlayFill, "Resume search", 38., 62.);
        let target = match action {
            SessionAction::Pause => pause,
            SessionAction::Resume if pending_resume => pause,
            SessionAction::Resume => resume,
            SessionAction::Stopping => (Icon::StopFill, "Stopping…", again.2, again.3),
            _ if m.testing() => (Icon::Clock, "Testing OCR…", 133., 157.),
            _ if m.game.is_none() => (Icon::Monitor, "Choose game window", 108., 132.),
            _ if m.status == "Stopped" => again,
            _ => start,
        };
        type Label = (Icon, &'static str, f32, f32);
        let tween = |prior: Label, next: Label, f: SessionFrame, travel: f32| {
            // In the exported sequence the icon moves with the label, then
            // resolves to its new glyph on the settled frame.
            (
                prior.0,
                if previous_copy(f) { prior.1 } else { next.1 },
                prior.2 + (next.2 - prior.2) * travel,
                prior.3 + (next.3 - prior.3) * travel,
            )
        };
        let entering = |f: SessionFrame, next| match f.phase {
            Phase::Start => tween(
                if f.restarting { again } else { start },
                next,
                f,
                f.locked(),
            ),
            Phase::Match => tween(pause, next, f, f.progress),
            _ => next,
        };
        let interrupted = m.stop_origin.as_ref().and_then(|source| source.frame);
        let (icon, text, ix, tx) = if let Some(f) = frame {
            if exiting {
                let from = if f.from == SessionAction::Resume {
                    resume
                } else {
                    pause
                };
                let prior = interrupted.map_or(from, |old| entering(old, from));
                tween(prior, target, f, f.progress)
            } else {
                entering(f, target)
            }
        } else {
            target
        };
        let fg = if ready || exiting {
            self.shapes.push(Shape::Gradient(
                r,
                9.,
                mix(0xff6af0d9, 0xff38cdb6, press),
                mix(0xff40d8c2, 0xff23bba5, press),
                true,
            ));
            self.border(r, 9., 0xff7af4e1, 1.);
            // A click on an outgoing Pause or Resume label must never start
            // another session. Reserve the Stop area while the button shrinks.
            if ready
                && !pending_resume
                && !frame.is_some_and(|f| previous_copy(f) && f.from != action)
            {
                self.hitbox(
                    if searching {
                        R::new(16., 523., 258., 45.)
                    } else {
                        r
                    },
                    Action::Start,
                );
            }
            INK
        } else {
            self.panel(r, 9., CONTROL, EDGE);
            MUTED
        };
        self.icon(
            icon,
            R::new(
                16. + ix,
                538.,
                if icon == Icon::PauseFill { 13.75 } else { 12.7 },
                15.,
            ),
            fg,
        );
        self.text(
            R::new(16. + tx, 523., r.w - tx - 4., 45.),
            text,
            15.,
            Bold,
            fg,
            (Left, -0.08),
        );
        let start_alpha = |f: SessionFrame| (f.enter(130, 90), f.enter(140, 80));
        let (stop_alpha, pause_alpha) = match frame {
            Some(f) if f.phase == Phase::Start => start_alpha(f),
            Some(f) if exiting => {
                let (stop, pause) = interrupted
                    .filter(|old| old.phase == Phase::Start)
                    .map_or((1., 1.), start_alpha);
                (stop * f.exit(60), pause * f.exit(60))
            }
            _ if searching && !stopping => (1., 1.),
            _ => (0., 0.),
        };
        if stop_alpha > 0. {
            let stop = R::new(284., 523., 136., 45.);
            self.panel(
                stop,
                9.,
                opacity(0xff252d3a, stop_alpha),
                opacity(0xff374251, stop_alpha),
            );
            self.icon(
                Icon::StopFill,
                R::new(301., 539., 13., 13.),
                opacity(0xfff0f3f9, stop_alpha),
            );
            self.label(
                R::new(324., 523., 49., 45.),
                "Stop",
                14.,
                SemiBold,
                opacity(TEXT, stop_alpha),
            );
            if ready || exiting {
                for (x, key, bg, fg, alpha) in [
                    (231., "F6", 0xff3cc6b2, INK, pause_alpha),
                    (376., "F7", 0xff343f50, 0xffcfd8e6, stop_alpha),
                ] {
                    if alpha <= 0. {
                        continue;
                    }
                    let cap = R::new(x, 534., 31., 23.);
                    self.fill(cap, 5., opacity(bg, alpha));
                    self.text(cap, key, 12., SemiBold, opacity(fg, alpha), (Center, 0.));
                }
                if ready && searching {
                    self.hitbox(stop, Action::Stop);
                }
            }
        }
    }
}
