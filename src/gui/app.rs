use super::{
    motion::{Motion, Phase, SessionFrame},
    paint::Fonts,
};
use anyhow::{Result, ensure};
use harvester::{
    config::{AttackType, Config},
    logic::format_number,
    ocr::OcrEngine,
    platform::GameWindow,
    runtime::{self, RuntimeControl, RuntimeEvent},
    statistics::{Statistics, StatsStore},
};
use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::mpsc::{self, Receiver, Sender},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Home,
    Settings,
    Statistics,
    Activity,
}
impl Tab {
    pub const ALL: [Self; 4] = [Self::Home, Self::Settings, Self::Statistics, Self::Activity];
    pub fn name(self) -> &'static str {
        match self {
            Self::Home => "Home",
            Self::Settings => "Settings",
            Self::Statistics => "Statistics",
            Self::Activity => "Activity",
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Mode,
    Rule,
    AttackType,
    Backend,
    Window,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Gold,
    Elixir,
    Skips,
    WallStorage,
    AttackDelay,
    Timeout,
    PanelTimeout,
}
impl Field {
    pub fn name(self) -> &'static str {
        match self {
            Self::Gold => "Minimum gold",
            Self::Elixir => "Minimum elixir",
            Self::Skips => "Maximum skips",
            Self::AttackDelay => "Delay between attack clicks (ms)",
            Self::WallStorage => "Wall trigger (% full)",
            Self::Timeout => "Read stability timeout (seconds)",
            Self::PanelTimeout => "Loot detection timeout (seconds)",
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Tab(Tab),
    Select(Choice),
    Option(usize),
    Slider(Field),
    Edit(Field),
    Progress,
    Replay,
    OpenReplays,
    Limits,
    AutoAttack,
    AutoWalls,
    Test,
    Start,
    Stop,
    Clear,
    Minimize,
    Close,
    Dismiss,
    Save,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SessionAction {
    Start,
    Pause,
    Resume,
    Stopping,
}
pub struct Popup {
    pub choice: Choice,
    pub options: Vec<String>,
    pub highlighted: usize,
    pub offset: usize,
}
impl Popup {
    pub const VISIBLE: usize = 6;

    pub fn scroll(&mut self, delta: isize) {
        self.highlighted = self
            .highlighted
            .saturating_add_signed(delta)
            .min(self.options.len().saturating_sub(1));
        if self.highlighted < self.offset {
            self.offset = self.highlighted;
        }
        if self.highlighted >= self.offset + Self::VISIBLE {
            self.offset = self.highlighted + 1 - Self::VISIBLE;
        }
    }
}
enum Event {
    Runtime(RuntimeEvent, Option<String>, Instant),
    TestResult(String),
    Error(String, Instant),
}
enum Task {
    Search(RuntimeControl),
    Test,
}
struct Worker {
    task: Task,
    thread: JoinHandle<()>,
}
pub(super) struct StopOrigin {
    pub status: String,
    pub frame: Option<SessionFrame>,
    pub met: (bool, bool),
    readings: (Option<i64>, Option<i64>),
}
pub struct Dashboard {
    pub(super) recorder: super::replay::Recorder,
    pub has_replays: bool,
    pub cfg: Config,
    pub statistics: Statistics,
    pub stats_error: Option<String>,
    path: PathBuf,
    pub tab: Tab,
    pub popup: Option<Popup>,
    pub edit: Option<Field>,
    pub status: String,
    pub note: String,
    pub gold: Option<i64>,
    pub elixir: Option<i64>,
    previous_readings: (Option<i64>, Option<i64>),
    pub skips: u64,
    pub history: VecDeque<(String, String)>,
    pub scroll: usize,
    pub windows: Vec<(GameWindow, String)>,
    pub game: Option<GameWindow>,
    pub focused: Option<Action>,
    pub hovered: Option<Action>,
    pub motion: Motion,
    pub dragged: Option<Field>,
    pub closing: bool,
    pub dirty: bool,
    pub edit_error: Option<String>,
    pub edit_text: String,
    pub edit_selection: (usize, usize),
    pub edit_caret: bool,
    pub exiting_edit: Option<Field>,
    pub limits_open: bool,
    pub saved: Option<Field>,
    saved_at: Option<Instant>,
    epoch: Instant,
    session_start: Option<Instant>,
    elapsed: Duration,
    tx: Sender<Event>,
    rx: Receiver<Event>,
    worker: Option<Worker>,
    // Outgoing visuals belong to the command, independently of worker teardown.
    pub(super) stop_origin: Option<StopOrigin>,
}
impl Dashboard {
    pub fn new(cfg: Config, path: PathBuf, fonts: Fonts) -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            recorder: super::replay::Recorder::new(fonts),
            has_replays: super::replay::Recorder::folder(&path).is_dir(),
            statistics: Statistics::default(),
            stats_error: None,
            cfg,
            path,
            tab: Tab::Settings,
            popup: None,
            edit: None,
            status: "Choose game window".into(),
            note: String::new(),
            gold: None,
            elixir: None,
            previous_readings: (None, None),
            skips: 0,
            history: VecDeque::new(),
            scroll: 0,
            windows: Vec::new(),
            game: None,
            focused: None,
            hovered: None,
            motion: Motion::new(Tab::Settings),
            dragged: None,
            closing: false,
            dirty: true,
            edit_error: None,
            edit_text: String::new(),
            edit_selection: (0, 0),
            edit_caret: false,
            exiting_edit: None,
            limits_open: false,
            saved: None,
            saved_at: None,
            epoch: Instant::now(),
            session_start: None,
            elapsed: Duration::ZERO,
            tx,
            rx,
            worker: None,
            stop_origin: None,
        }
    }
    pub fn restore_game(&mut self, windows: &[(GameWindow, String)]) {
        if !self.cfg.window_title.trim().is_empty() {
            let mut matches = windows
                .iter()
                .filter(|(_, title)| title == &self.cfg.window_title);
            if let (Some((game, _)), None) = (matches.next(), matches.next()) {
                self.game = Some(*game);
                self.tab = Tab::Home;
                self.motion = Motion::new(self.tab);
                self.status = "Ready".into();
                self.focused = None;
                self.recorder.configure(&self.cfg, self.game, &self.path);
            }
        }
    }
    pub fn busy(&self) -> bool {
        self.worker.is_some()
    }
    pub fn searching(&self) -> bool {
        matches!(self.worker.as_ref().map(|w| &w.task), Some(Task::Search(_)))
    }
    pub fn testing(&self) -> bool {
        matches!(self.worker.as_ref().map(|w| &w.task), Some(Task::Test))
    }
    #[cfg(test)]
    pub(super) fn fixture_session(&mut self, status: &str, seconds: u64) {
        self.elapsed = Duration::from_secs(seconds);
        self.status = status.into();
        if status == "Stopped" {
            self.worker = None;
        } else {
            let control =
                RuntimeControl::new(matches!(status, "Searching" | "Loading OCR" | "Running"));
            if status == "Stopping" {
                control.stop();
            }
            self.worker = Some(Worker {
                task: Task::Search(control),
                thread: thread::spawn(|| {}),
            });
        }
    }
    pub(super) fn session_action(&self) -> SessionAction {
        if let Some(Worker {
            task: Task::Search(c),
            ..
        }) = &self.worker
        {
            if c.is_stopped() {
                SessionAction::Stopping
            } else if c.is_active() {
                SessionAction::Pause
            } else {
                SessionAction::Resume
            }
        } else {
            SessionAction::Start
        }
    }
    pub fn main_button(&self) -> &'static str {
        match self.session_action() {
            SessionAction::Start => "START",
            SessionAction::Pause => "PAUSE",
            SessionAction::Resume => "RESUME",
            SessionAction::Stopping => "STOPPING",
        }
    }
    fn record(&mut self, text: impl Into<String>) {
        let text = text.into();
        self.recorder.listener.activity(&text);
        self.record_history(text);
    }
    fn record_history(&mut self, text: String) {
        let s = self.epoch.elapsed().as_secs();
        self.history
            .push_front((format!("{:02}:{:02}", s / 60, s % 60), text));
        self.history.truncate(150);
        if self.scroll > 0 {
            self.scroll = (self.scroll + 1).min(self.activity_scroll_limit());
        }
        self.dirty = true;
    }
    pub fn feedback(&mut self, status: &str, note: impl Into<String>) {
        self.saved = None;
        self.status = status.into();
        self.note = note.into();
        self.record(self.note.clone());
    }
    fn pause_clock(&mut self, at: Instant) {
        if let Some(start) = self.session_start.take() {
            self.elapsed += at.duration_since(start);
        }
    }
    pub fn time_label(&self) -> String {
        let secs =
            (self.elapsed + self.session_start.map_or(Duration::ZERO, |s| s.elapsed())).as_secs();
        if secs >= 3600 {
            format!("{}h{:02}m", secs / 3600, secs / 60 % 60)
        } else {
            format!("{:02}:{:02}", secs / 60, secs % 60)
        }
    }
    pub fn switch_tab(&mut self, tab: Tab) {
        if tab == Tab::Statistics {
            match StatsStore::beside(&self.path).load() {
                Ok(totals) => {
                    self.statistics = totals;
                    self.stats_error = None;
                }
                Err(error) => self.stats_error = Some(format!("{error:#}")),
            }
        }
        self.motion.navigate(tab);
        self.exiting_edit = None;
        self.saved = None;
        self.tab = tab;
        self.popup = None;
        self.focused = None;
        self.hover(None);
        self.dirty = true;
    }
    pub fn hover(&mut self, action: Option<Action>) {
        if self.hovered != action {
            self.motion.hover(self.hovered, action);
            self.hovered = action;
            self.dirty = true;
        }
    }
    pub fn save(&mut self) {
        self.saved = None;
        self.recorder.configure(&self.cfg, self.game, &self.path);
        if let Err(e) = self.cfg.save(&self.path) {
            self.feedback("Save failed", format!("{e:#}"));
        } else {
            self.saved_config();
        }
    }
    fn saved_config(&mut self) {
        if self.status == "Save failed" {
            self.status = if self.game.is_some() {
                "Ready"
            } else {
                "Choose game window"
            }
            .into();
            self.note.clear();
        }
        self.dirty = true;
    }
    pub fn field_value(&self, f: Field) -> String {
        match f {
            Field::Gold => format_number(self.cfg.min_gold),
            Field::Elixir => format_number(self.cfg.min_elixir),
            Field::Skips => self.cfg.max_skips.to_string(),
            Field::AttackDelay => self.cfg.attack_click_delay_ms.to_string(),
            Field::WallStorage => self.cfg.wall_storage_percent.to_string(),
            Field::Timeout => self.cfg.stable_timeout.to_string(),
            Field::PanelTimeout => self.cfg.panel_timeout.to_string(),
        }
    }
    pub fn open_replays(&mut self) {
        let folder = super::replay::Recorder::folder(&self.path);
        if let Err(e) = std::process::Command::new("explorer.exe")
            .arg(folder)
            .spawn()
        {
            self.record(format!("Could not open replays folder: {e}"));
        }
    }
    // Validate a draft without mutating live configuration, saving or starting a recorder.
    fn edited_config(&self, f: Field, value: &str) -> Result<Config> {
        let mut cfg = self.cfg.clone();
        let s = value.trim();
        match f {
            Field::AttackDelay => {
                let ms = s
                    .replace([',', ' '], "")
                    .parse::<u32>()
                    .ok()
                    .filter(|n| *n <= Config::MAX_ATTACK_DELAY_MS);
                cfg.attack_click_delay_ms = ms.ok_or_else(|| {
                    anyhow::anyhow!("Enter 0 to {} milliseconds", Config::MAX_ATTACK_DELAY_MS)
                })?;
            }
            Field::WallStorage => {
                let threshold = s
                    .replace([',', ' '], "")
                    .parse::<u8>()
                    .ok()
                    .filter(|n| (1..=100).contains(n));
                cfg.wall_storage_percent = threshold
                    .ok_or_else(|| anyhow::anyhow!("Enter a storage percentage from 1 to 100"))?;
            }
            Field::Timeout | Field::PanelTimeout => {
                let v = s.parse::<f64>().unwrap_or(f64::NAN);
                ensure!(
                    v.is_finite() && v > 0.0,
                    "Enter a positive number of seconds"
                );
                if f == Field::PanelTimeout {
                    cfg.panel_timeout = v;
                } else {
                    cfg.stable_timeout = v;
                }
            }
            _ => {
                let v = s
                    .replace([',', ' '], "")
                    .parse::<i64>()
                    .ok()
                    .filter(|n| *n >= 0)
                    .ok_or_else(|| anyhow::anyhow!("Enter zero or a positive whole number."))?;
                match f {
                    Field::Gold => cfg.min_gold = v,
                    Field::Elixir => cfg.min_elixir = v,
                    Field::Skips => cfg.max_skips = v,
                    _ => unreachable!(),
                }
            }
        }
        Ok(cfg)
    }
    pub fn edit_changed(&mut self, text: String) {
        if let Some(f) = self.edit {
            self.edit_error = self.edited_config(f, &text).err().map(|e| e.to_string());
            self.edit_text = text;
            self.dirty = true;
        }
    }
    pub fn apply_text(&mut self, f: Field, value: &str) -> Result<()> {
        let cfg = self.edited_config(f, value)?;
        cfg.save(&self.path)?;
        self.cfg = cfg;
        self.recorder.configure(&self.cfg, self.game, &self.path);
        self.saved = Some(f);
        self.saved_at = Some(Instant::now());
        self.saved_config();
        Ok(())
    }
    fn select_game(&mut self, index: usize) -> bool {
        let Some((game, title)) = self.windows.get(index) else {
            return false;
        };
        if !game.is_open() {
            self.feedback(
                "Window closed",
                "Open the game and choose its window again.",
            );
            return false;
        }
        if self.game != Some(*game) {
            self.gold = None;
            self.elixir = None;
            self.skips = 0;
            self.elapsed = Duration::ZERO;
        }
        self.game = Some(*game);
        self.limits_open = false;
        self.cfg.window_title.clone_from(title);
        self.switch_tab(Tab::Home);
        self.focused = Some(Action::Start);
        self.feedback("Ready", "Game window selected.");
        true
    }
    fn live_game(&mut self) -> Option<GameWindow> {
        if let Some(game) = self.game.filter(|g| g.is_open()) {
            return Some(game);
        }
        self.game = None;
        self.recorder.configure(&self.cfg, None, &self.path);
        self.switch_tab(Tab::Settings);
        self.focused = Some(Action::Select(Choice::Window));
        self.feedback(
            "Choose game window",
            "Open the game and choose its window in Settings.",
        );
        None
    }
    pub fn open_picker(&mut self, choice: Choice) {
        self.exiting_edit = None;
        if self.busy() || self.closing || self.edit.is_some() {
            return;
        }
        let (options, selected) = match choice {
            Choice::Mode => (
                vec!["Visible".into(), "Hidden".into()],
                Some(usize::from(!self.cfg.stay_visible)),
            ),
            Choice::Rule => (
                vec!["Either resource".into(), "Both resources".into()],
                Some(usize::from(self.cfg.require != "either")),
            ),
            Choice::AttackType => (
                AttackType::ALL
                    .iter()
                    .map(|kind| kind.label().into())
                    .collect(),
                AttackType::ALL
                    .iter()
                    .position(|&kind| kind == self.cfg.attack_type),
            ),
            Choice::Backend => (
                vec!["Automatic".into(), "CPU".into(), "DirectML GPU".into()],
                ["auto", "cpu", "gpu"]
                    .iter()
                    .position(|&key| key == self.cfg.ocr_backend),
            ),
            Choice::Window => {
                if self.windows.is_empty() {
                    self.feedback(
                        "No open windows",
                        "Open the game, then choose its window here.",
                    );
                    return;
                }
                let options = self
                    .windows
                    .iter()
                    .map(|(game, title)| {
                        if self
                            .windows
                            .iter()
                            .filter(|(_, other)| other == title)
                            .count()
                            > 1
                        {
                            // Keep the unique part visible when the title is ellipsized.
                            format!("{:#x}  ·  {title}", game.hwnd() as usize)
                        } else {
                            title.clone()
                        }
                    })
                    .collect();
                let current = self
                    .windows
                    .iter()
                    .position(|(game, _)| Some(*game) == self.game);
                (options, current)
            }
        };
        let highlighted = selected.unwrap_or(0);
        self.popup = Some(Popup {
            choice,
            options,
            highlighted,
            offset: highlighted.saturating_sub(Popup::VISIBLE - 1),
        });
        self.dirty = true;
    }
    pub fn select(&mut self, index: usize) {
        let Some(p) = self.popup.take() else { return };
        self.dirty = true;
        if self.busy() || self.closing || index >= p.options.len() {
            return;
        }
        match p.choice {
            Choice::Mode => self.cfg.stay_visible = index == 0,
            Choice::Rule => self.cfg.require = (if index == 0 { "either" } else { "both" }).into(),
            Choice::AttackType => self.cfg.attack_type = AttackType::ALL[index],
            Choice::Backend => self.cfg.ocr_backend = ["auto", "cpu", "gpu"][index].into(),
            Choice::Window => {
                if !self.select_game(index) {
                    return;
                }
            }
        }
        self.save();
    }
    pub fn stop(&mut self) {
        self.stop_at(Instant::now());
    }
    pub(super) fn stop_at(&mut self, now: Instant) {
        if let Some(Worker {
            task: Task::Search(control),
            ..
        }) = &self.worker
            && !control.is_stopped()
        {
            control.stop();
            self.begin_stop(now);
            self.status = if self.closing { "Closing" } else { "Stopping" }.into();
            self.dirty = true;
        }
    }
    fn begin_stop(&mut self, now: Instant) {
        if self.closing {
            self.motion.cancel_session();
            return;
        }
        if self.stop_origin.is_some() {
            return;
        }
        // A pause can precede its worker message. Freeze what the panel has
        // presented, even if a final reading or match is already in the queue.
        let matched = self.status == "Match found";
        let from = if matched || self.status == "Paused" {
            SessionAction::Resume
        } else {
            SessionAction::Pause
        };
        self.stop_origin = Some(StopOrigin {
            status: self.status.clone(),
            frame: self.motion.session(now),
            met: self.minimums_met(),
            readings: self.displayed_readings(now),
        });
        self.motion
            .begin_from(Phase::Stop, from, matched, false, now);
    }
    pub fn start(&mut self) {
        self.apply_session_action(self.session_action());
    }
    pub(super) fn apply_session_action(&mut self, action: SessionAction) {
        if self.closing
            || self.edit.is_some()
            || self.popup.is_some()
            || self.dragged.is_some()
            || action == SessionAction::Stopping
            // The worker can pause just before its match message reaches the UI.
            || (action == SessionAction::Resume && !matches!(self.status.as_str(), "Paused" | "Match found"))
            || action != self.session_action()
        {
            return;
        }
        self.saved = None;
        self.exiting_edit = None;
        if let Some(w) = &self.worker {
            if let Task::Search(c) = &w.task {
                self.motion.cancel_session();
                if action == SessionAction::Pause {
                    c.pause();
                    self.status = "Paused".into();
                    self.note = "paused by user".into();
                } else if !c.is_stopped() {
                    c.start();
                    self.status = if self.session_start.is_none() && self.elapsed.is_zero() {
                        "Loading OCR"
                    } else if self.cfg.auto_attack || self.cfg.auto_wall_upgrades {
                        "Running"
                    } else {
                        "Searching"
                    }
                    .into();
                    self.note.clear();
                }
                self.dirty = true;
            }
            return;
        }
        let Some(game) = self.live_game() else { return };
        if let Err(e) = self.cfg.validate_runtime() {
            self.feedback("Check settings", format!("{e:#}"));
            return;
        }
        let restarting = self.status == "Stopped";
        self.stop_origin = None;
        self.previous_readings = (None, None);
        self.gold = None;
        self.elixir = None;
        self.skips = 0;
        self.session_start = None;
        self.elapsed = Duration::ZERO;
        self.note.clear();
        self.status = "Loading OCR".into();
        self.record("Search started");
        let cfg = self.cfg.clone();
        let control = RuntimeControl::new(true);
        let worker_control = control.clone();
        let stats = StatsStore::beside(&self.path);
        let tx = self.tx.clone();
        let listener = self.recorder.listener.clone();
        let enabled = listener.clone();
        let activity = listener.clone();
        let thread = thread::spawn(move || {
            let work = || -> Result<()> {
                let mut ocr = OcrEngine::new(cfg.ocr_backend.parse()?)?;
                let mut report = |e| {
                    let at = Instant::now();
                    let entry = match &e {
                        RuntimeEvent::Statistics(_) => None,
                        RuntimeEvent::Running => Some(
                            if cfg.auto_attack || cfg.auto_wall_upgrades {
                                "Home Village session started"
                            } else {
                                "Searching for a base"
                            }
                            .into(),
                        ),
                        RuntimeEvent::Step(s) | RuntimeEvent::Paused(s) => Some(s.clone()),
                        RuntimeEvent::Match { reason, .. } => Some(if reason == "MATCH" {
                            "Match found".into()
                        } else {
                            format!("Match found · {reason}")
                        }),
                        RuntimeEvent::Reading { gold, elixir } => Some(format!(
                            "Gold {}  ·  Elixir {}",
                            format_number(*gold),
                            format_number(*elixir)
                        )),
                        RuntimeEvent::Skipped { total } => Some(format!("Skipped base {total}")),
                        RuntimeEvent::Stopped => Some("Search stopped".into()),
                    };
                    if let Some(text) = &entry {
                        activity.activity(text);
                    }
                    let _ = tx.send(Event::Runtime(e, entry, at));
                };
                if worker_control.is_stopped() {
                    report(RuntimeEvent::Stopped);
                } else {
                    runtime::run_controlled(
                        &cfg,
                        &mut ocr,
                        &worker_control,
                        game,
                        &stats,
                        &mut report,
                    )?;
                }
                Ok(())
            };
            if let Err(e) = harvester::diagnostics::observe(
                move || enabled.enabled(),
                move |event| listener.observe(event),
                work,
            ) {
                let _ = tx.send(Event::Error(format!("{e:#}"), Instant::now()));
            }
        });
        self.worker = Some(Worker {
            task: Task::Search(control),
            thread,
        });
        self.motion
            .begin_from(Phase::Start, action, false, restarting, Instant::now());
    }
    pub fn test_ocr(&mut self) {
        if self.busy() || self.closing || self.edit.is_some() || self.popup.is_some() {
            return;
        }
        self.motion.cancel_session();
        self.feedback("Testing OCR", "Reading the three bundled loot samples…");
        let backend = self.cfg.ocr_backend.clone();
        let tx = self.tx.clone();
        let thread = thread::spawn(move || {
            let result = (|| -> Result<String> {
                let mut ocr = OcrEngine::new(backend.parse()?)?;
                ensure!(
                    super::super::selftest(&mut ocr)?,
                    "One or more OCR samples did not match"
                );
                Ok(format!(
                    "3 of 3 samples matched on {}.",
                    ocr.backend().to_uppercase()
                ))
            })();
            let _ = tx.send(match result {
                Ok(s) => Event::TestResult(s),
                Err(e) => Event::Error(format!("{e:#}"), Instant::now()),
            });
        });
        self.worker = Some(Worker {
            task: Task::Test,
            thread,
        });
    }
    pub(super) fn set_readings(&mut self, gold: i64, elixir: i64) {
        self.previous_readings = (self.gold, self.elixir);
        self.gold = Some(gold);
        self.elixir = Some(elixir);
    }
    pub(super) fn minimums_met(&self) -> (bool, bool) {
        (
            self.gold.is_some_and(|v| v >= self.cfg.min_gold),
            self.elixir.is_some_and(|v| v >= self.cfg.min_elixir),
        )
    }
    pub(super) fn displayed_readings(&self, now: Instant) -> (Option<i64>, Option<i64>) {
        // The two text layers swap together. Actual readings and threshold
        // decisions always use the newest sample, including during this frame.
        let frame = self.motion.session(now);
        if frame.is_some_and(|f| f.phase == Phase::Stop && f.elapsed_ms < 110.)
            && let Some(source) = &self.stop_origin
        {
            return source.readings;
        }
        if let Some(f) = frame
            && ((f.phase == Phase::Match && f.elapsed_ms < 125.)
                || ((f.phase == Phase::Start
                    || (f.phase == Phase::Running && f.elapsed_ms <= 50.))
                    && self.previous_readings.0.is_none()))
        {
            return self.previous_readings;
        }
        (self.gold, self.elixir)
    }
    fn receive(&mut self, event: Event) {
        match event {
            Event::Runtime(e, entry, at) => {
                // A keyboard command may have overtaken a queued worker event.
                // Record the reading and timestamp, but keep the latest control state.
                let action = self.session_action();
                let stopping = self.stop_origin.is_some() || action == SessionAction::Stopping;
                let active = !stopping && action != SessionAction::Resume;
                let paused = !stopping && action != SessionAction::Pause;
                match e {
                    RuntimeEvent::Statistics(totals) => {
                        self.statistics = totals;
                        self.stats_error = None;
                    }
                    RuntimeEvent::Running => {
                        self.session_start.get_or_insert(at);
                        if active {
                            if self.status == "Loading OCR" {
                                self.motion.begin(
                                    Phase::Running,
                                    SessionAction::Pause,
                                    Instant::now(),
                                );
                            }
                            if self.cfg.auto_attack || self.cfg.auto_wall_upgrades {
                                self.status = "Running".into();
                                self.note.clone_from(entry.as_ref().unwrap());
                            } else {
                                self.status = "Searching".into();
                                self.note.clear();
                            }
                        }
                    }
                    RuntimeEvent::Paused(reason) => {
                        self.pause_clock(at);
                        if paused {
                            self.motion.cancel_session();
                            self.status = "Paused".into();
                            self.note = reason;
                        }
                    }
                    RuntimeEvent::Step(step) => {
                        if active {
                            self.status = "Running".into();
                            self.note = step;
                        }
                    }
                    RuntimeEvent::Reading { gold, elixir } => {
                        self.set_readings(gold, elixir);
                    }
                    RuntimeEvent::Skipped { total } => self.skips = total,
                    RuntimeEvent::Match {
                        gold,
                        elixir,
                        reason,
                    } => {
                        self.pause_clock(at);
                        self.set_readings(gold, elixir);
                        if paused {
                            self.status = "Match found".into();
                            self.motion.matched();
                            self.note = reason;
                        }
                    }
                    RuntimeEvent::Stopped => {
                        // Worker-initiated stops also get one exit. A user stop
                        // has already started it, even if its 220 ms have elapsed.
                        self.begin_stop(Instant::now());
                        self.pause_clock(at);
                        if !self.closing {
                            self.status = if self.busy() { "Stopping" } else { "Stopped" }.into();
                        }
                    }
                }
                if let Some(entry) = entry {
                    self.record_history(entry);
                }
                self.dirty = true;
            }
            Event::TestResult(s) => self.feedback("Test passed", s),
            Event::Error(s, at) => {
                self.motion.cancel_session();
                self.pause_clock(at);
                self.feedback("Needs attention", s);
            }
        }
    }
    pub fn update(&mut self) {
        let now = Instant::now();
        if self.exiting_edit.is_some()
            && self.motion.editor(now) == 0.
            && self.motion.shade(now) == 0.
        {
            self.exiting_edit = None;
            self.dirty = true;
        }
        if self
            .saved_at
            .is_some_and(|time| time.elapsed() >= Duration::from_millis(1500))
        {
            self.saved = None;
            self.saved_at = None;
            self.dirty = true;
        }
        while let Ok(message) = self.recorder.messages.try_recv() {
            self.has_replays = super::replay::Recorder::folder(&self.path).is_dir();
            self.record(message);
        }
        // Join first when finished so the final message cannot arrive after cleanup.
        let finished = self
            .worker
            .take_if(|w| w.thread.is_finished())
            .map(|w| w.thread.join());
        let presented = self.displayed_readings(now);
        while let Ok(event) = self.rx.try_recv() {
            // Reading and Match often arrive in the same poll. The outgoing
            // pair is what the user saw before that poll, never a queued sample.
            let matched = matches!(event, Event::Runtime(RuntimeEvent::Match { .. }, _, _));
            self.receive(event);
            if matched {
                self.previous_readings = presented;
            }
        }
        if let Some(result) = finished {
            // A panicking worker may have queued Running without a final Stopped.
            self.pause_clock(Instant::now());
            if result.is_err() {
                self.motion.cancel_session();
                self.feedback("Stopped", "The worker exited unexpectedly.");
            } else if self.status == "Stopping" {
                self.status = "Stopped".into();
            }
            self.dirty = true;
        }
    }
}

#[test]
fn late_session_events_keep_the_latest_command_and_measurements() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut model = Dashboard::new(
        Config::default(),
        dir.path().join("config.json"),
        Fonts::new()?,
    );
    model.motion.reduced = false;
    model.fixture_session("Loading OCR", 0);
    let now = Instant::now();
    let event = |e| Event::Runtime(e, Some(String::new()), now);
    model.apply_session_action(SessionAction::Pause);
    model.receive(event(RuntimeEvent::Running));
    assert_eq!(model.status, "Paused");
    model.apply_session_action(SessionAction::Resume);
    model.receive(event(RuntimeEvent::Match {
        gold: 11,
        elixir: 12,
        reason: "MATCH".into(),
    }));
    assert_ne!(model.status, "Match found");
    assert_eq!((model.gold, model.elixir), (Some(11), Some(12)));
    model.stop();
    model.receive(event(RuntimeEvent::Step("Search".into())));
    assert_eq!(model.status, "Stopping");
    assert_eq!(model.session_action(), SessionAction::Stopping);
    assert_eq!(model.motion.session(now).unwrap().phase, Phase::Stop);
    Ok(())
}

#[test]
fn worker_confirmation_never_replays_a_completed_exit_or_hides_an_error() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let fonts = Fonts::new()?;
    for reduced in [true, false] {
        for failure in [true, false] {
            let mut m = Dashboard::new(
                Config::default(),
                dir.path().join("config.json"),
                fonts.clone(),
            );
            m.motion.reduced = reduced;
            m.fixture_session("Searching", 1);
            m.set_readings(10, 20);
            let start = Instant::now() - Duration::from_secs(1);
            m.stop_at(start);
            m.receive(Event::Runtime(
                RuntimeEvent::Match {
                    gold: 30,
                    elixir: 40,
                    reason: "MATCH".into(),
                },
                None,
                start,
            ));
            assert_eq!((m.gold, m.elixir), (Some(30), Some(40)));
            assert_eq!(m.motion.session(start).is_none(), reduced);
            if !reduced {
                assert_eq!(m.displayed_readings(start), (Some(10), Some(20)));
            }
            m.tx.send(Event::Runtime(RuntimeEvent::Stopped, None, Instant::now()))
                .unwrap();
            if failure {
                m.tx.send(Event::Error("shutdown failed".into(), Instant::now()))
                    .unwrap();
            }
            while m.busy() {
                m.update();
                thread::yield_now();
            }
            assert!(m.motion.session(Instant::now()).is_none());
            assert_eq!(
                m.status,
                if failure {
                    "Needs attention"
                } else {
                    "Stopped"
                }
            );
            if failure {
                assert_eq!(m.note, "shutdown failed");
            }
        }
    }
    Ok(())
}

#[test]
fn session_readings_swap_as_a_pair_while_live_data_is_immediate() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut model = Dashboard::new(
        Config::default(),
        dir.path().join("config.json"),
        Fonts::new()?,
    );
    model.motion.reduced = false;
    let start = Instant::now();
    let at = |ms| start + Duration::from_millis(ms);
    model.set_readings(1, 2);
    model
        .motion
        .begin(Phase::Running, SessionAction::Pause, start);
    assert_eq!(model.displayed_readings(at(49)), (None, None));
    assert_eq!(model.displayed_readings(at(50)), (None, None));
    assert_eq!(model.displayed_readings(at(51)), (Some(1), Some(2)));
    model.set_readings(11, 12);
    model
        .motion
        .begin(Phase::Match, SessionAction::Pause, at(120));
    assert_eq!((model.gold, model.elixir), (Some(11), Some(12)));
    assert_eq!(model.displayed_readings(at(244)), (Some(1), Some(2)));
    assert_eq!(model.displayed_readings(at(245)), (Some(11), Some(12)));
    Ok(())
}

#[test]
fn session_clock_counts_only_active_intervals() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut model = Dashboard::new(
        Config::default(),
        dir.path().join("config.json"),
        Fonts::new()?,
    );
    let start = Instant::now();
    let at = |seconds| start + Duration::from_secs(seconds);
    let event = |seconds, e| Event::Runtime(e, Some(String::new()), at(seconds));
    model.receive(event(5, RuntimeEvent::Running));
    model.receive(event(8, RuntimeEvent::Running));
    model.receive(event(15, RuntimeEvent::Paused("user".into())));
    assert_eq!(model.time_label(), "00:10");

    model.receive(event(50, RuntimeEvent::Running));
    model.receive(event(
        80,
        RuntimeEvent::Match {
            gold: 10,
            elixir: 10,
            reason: "MATCH".into(),
        },
    ));
    assert_eq!(model.time_label(), "00:40");
    model.receive(event(100, RuntimeEvent::Running));
    model.receive(event(125, RuntimeEvent::Stopped));
    model.receive(Event::Error("failed".into(), at(130)));
    assert_eq!(model.time_label(), "01:05");
    assert!(model.session_start.is_none());

    model.receive(event(150, RuntimeEvent::Running));
    model.receive(Event::Error("failed while running".into(), at(154)));
    assert_eq!(model.time_label(), "01:09");
    assert!(model.session_start.is_none());
    Ok(())
}
