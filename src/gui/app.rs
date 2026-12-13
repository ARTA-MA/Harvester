use super::{motion::Motion, paint::Fonts};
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
pub struct Popup {
    pub choice: Choice,
    pub options: Vec<String>,
    pub highlighted: usize,
    pub offset: usize,
}
impl Popup {
    pub fn scroll(&mut self, delta: isize) {
        self.highlighted = self
            .highlighted
            .saturating_add_signed(delta)
            .min(self.options.len().saturating_sub(1));
        if self.highlighted < self.offset {
            self.offset = self.highlighted;
        }
        if self.highlighted >= self.offset + 6 {
            self.offset = self.highlighted - 5;
        }
    }
}
enum Event {
    Runtime(RuntimeEvent, Option<String>),
    TestResult(String),
    Error(String),
}
enum Task {
    Search(RuntimeControl),
    Test,
}
struct Worker {
    task: Task,
    thread: JoinHandle<()>,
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
    epoch: Instant,
    session_start: Option<Instant>,
    elapsed: Duration,
    tx: Sender<Event>,
    rx: Receiver<Event>,
    worker: Option<Worker>,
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
            skips: 0,
            history: VecDeque::new(),
            scroll: 0,
            windows: Vec::new(),
            game: None,
            focused: Some(Action::Select(Choice::Window)),
            hovered: None,
            motion: Motion::new(Tab::Settings),
            dragged: None,
            closing: false,
            dirty: true,
            edit_error: None,
            epoch: Instant::now(),
            session_start: None,
            elapsed: Duration::ZERO,
            tx,
            rx,
            worker: None,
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
    pub fn main_button(&self) -> &'static str {
        if let Some(Worker {
            task: Task::Search(c),
            ..
        }) = &self.worker
        {
            if c.is_stopped() {
                "STOPPING"
            } else if c.is_active() {
                "PAUSE"
            } else {
                "RESUME"
            }
        } else {
            "START"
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
        self.scroll = 0;
        self.dirty = true;
    }
    pub fn feedback(&mut self, status: &str, note: impl Into<String>) {
        self.status = status.into();
        self.note = note.into();
        self.record(self.note.clone());
    }
    pub fn time_label(&self) -> String {
        let secs = self
            .session_start
            .map_or(self.elapsed, |s| s.elapsed())
            .as_secs();
        if secs >= 3600 {
            format!("{}h {:02}m", secs / 3600, secs / 60 % 60)
        } else if secs >= 60 {
            format!("{}m {:02}s", secs / 60, secs % 60)
        } else {
            format!("{secs}s")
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
        self.recorder.configure(&self.cfg, self.game, &self.path);
        if let Err(e) = self.cfg.save(&self.path) {
            self.feedback("Save failed", format!("{e:#}"));
        } else {
            self.dirty = true;
        }
    }
    pub fn field_value(&self, f: Field) -> String {
        match f {
            Field::Gold => self.cfg.min_gold.to_string(),
            Field::Elixir => self.cfg.min_elixir.to_string(),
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
    pub fn apply_text(&mut self, f: Field, value: &str) -> Result<()> {
        let s = value.trim();
        match f {
            Field::AttackDelay => {
                let ms = s
                    .parse::<u32>()
                    .ok()
                    .filter(|n| *n <= Config::MAX_ATTACK_DELAY_MS);
                self.cfg.attack_click_delay_ms = ms.ok_or_else(|| {
                    anyhow::anyhow!("Enter 0 to {} milliseconds", Config::MAX_ATTACK_DELAY_MS)
                })?;
            }
            Field::WallStorage => {
                let threshold = s
                    .replace([',', ' '], "")
                    .parse::<u8>()
                    .ok()
                    .filter(|n| (1..=100).contains(n));
                self.cfg.wall_storage_percent = threshold
                    .ok_or_else(|| anyhow::anyhow!("Enter a storage percentage from 1 to 100"))?;
            }
            Field::Timeout | Field::PanelTimeout => {
                let v = s.parse::<f64>()?;
                ensure!(
                    v.is_finite() && v > 0.0,
                    "Enter a positive number of seconds"
                );
                if f == Field::PanelTimeout {
                    self.cfg.panel_timeout = v;
                } else {
                    self.cfg.stable_timeout = v;
                }
            }
            _ => {
                let v = s.replace([',', ' '], "").parse::<i64>()?;
                ensure!(v >= 0, "Enter zero or a positive whole number");
                match f {
                    Field::Gold => self.cfg.min_gold = v,
                    Field::Elixir => self.cfg.min_elixir = v,
                    Field::Skips => self.cfg.max_skips = v,
                    _ => unreachable!(),
                }
            }
        }
        self.save();
        Ok(())
    }
    fn select_game(&mut self, index: usize) {
        let Some((game, title)) = self.windows.get(index) else {
            return;
        };
        if !game.is_open() {
            self.feedback(
                "Window closed",
                "Open the game and choose its window again.",
            );
            return;
        }
        self.game = Some(*game);
        self.cfg.window_title.clone_from(title);
        self.switch_tab(Tab::Home);
        self.focused = Some(Action::Start);
        self.feedback("Ready", "Game window selected.");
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
        if self.busy() {
            return;
        }
        let (options, current) = match choice {
            Choice::Mode => (
                vec!["Visible".into(), "Hidden".into()],
                usize::from(!self.cfg.stay_visible),
            ),
            Choice::Rule => (
                vec!["Either resource".into(), "Both resources".into()],
                usize::from(self.cfg.require != "either"),
            ),
            Choice::AttackType => (
                AttackType::ALL
                    .iter()
                    .map(|kind| kind.label().into())
                    .collect(),
                self.cfg.attack_type as usize,
            ),
            Choice::Backend => (
                vec!["Automatic".into(), "CPU".into(), "DirectML GPU".into()],
                match self.cfg.ocr_backend.as_str() {
                    "cpu" => 1,
                    "gpu" => 2,
                    _ => 0,
                },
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
                            format!("{title}  ·  {:#x}", game.hwnd() as usize)
                        } else {
                            title.clone()
                        }
                    })
                    .collect();
                let current = self
                    .windows
                    .iter()
                    .position(|(game, _)| Some(*game) == self.game)
                    .unwrap_or(0);
                (options, current)
            }
        };
        self.popup = Some(Popup {
            choice,
            options,
            highlighted: current,
            offset: current.saturating_sub(5),
        });
        self.dirty = true;
    }
    pub fn select(&mut self, index: usize) {
        let Some(p) = self.popup.take() else { return };
        if index >= p.options.len() {
            return;
        }
        match p.choice {
            Choice::Mode => self.cfg.stay_visible = index == 0,
            Choice::Rule => self.cfg.require = (if index == 0 { "either" } else { "both" }).into(),
            Choice::AttackType => self.cfg.attack_type = AttackType::ALL[index],
            Choice::Backend => self.cfg.ocr_backend = ["auto", "cpu", "gpu"][index].into(),
            Choice::Window => self.select_game(index),
        }
        self.save();
    }
    pub fn stop(&mut self) {
        if let Some(w) = &self.worker {
            match &w.task {
                Task::Search(c) => c.stop(),
                Task::Test => {}
            }
        }
    }
    pub fn start(&mut self) {
        if let Some(w) = &self.worker {
            if let Task::Search(c) = &w.task {
                if c.is_active() {
                    c.pause();
                    self.status = "Paused".into();
                } else if !c.is_stopped() {
                    c.start();
                    self.status = "Searching".into();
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
        self.gold = None;
        self.elixir = None;
        self.skips = 0;
        self.session_start = Some(Instant::now());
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
                if !worker_control.is_stopped() {
                    runtime::run_controlled(&cfg, &mut ocr, &worker_control, game, &stats, |e| {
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
                            RuntimeEvent::Step(s)
                            | RuntimeEvent::Paused(s)
                            | RuntimeEvent::Match { reason: s, .. } => Some(s.clone()),
                            RuntimeEvent::Reading { gold, elixir } => Some(format!(
                                "Gold {}  ·  Elixir {}",
                                format_number(*gold),
                                format_number(*elixir)
                            )),
                            RuntimeEvent::Skipped { total } => {
                                Some(format!("Skipped base {total}"))
                            }
                            RuntimeEvent::Stopped => Some("Search stopped".into()),
                        };
                        if let Some(text) = &entry {
                            activity.activity(text);
                        }
                        let _ = tx.send(Event::Runtime(e, entry));
                    })?;
                }
                Ok(())
            };
            if let Err(e) = harvester::diagnostics::observe(
                move || enabled.enabled(),
                move |event| listener.observe(event),
                work,
            ) {
                let _ = tx.send(Event::Error(format!("{e:#}")));
            }
        });
        self.worker = Some(Worker {
            task: Task::Search(control),
            thread,
        });
    }
    pub fn test_ocr(&mut self) {
        if self.busy() {
            return;
        }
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
                Err(e) => Event::Error(format!("{e:#}")),
            });
        });
        self.worker = Some(Worker {
            task: Task::Test,
            thread,
        });
    }
    fn receive(&mut self, event: Event) {
        match event {
            Event::Runtime(e, entry) => {
                match e {
                    RuntimeEvent::Statistics(totals) => {
                        self.statistics = totals;
                        self.stats_error = None;
                    }
                    RuntimeEvent::Running => {
                        if self.cfg.auto_attack || self.cfg.auto_wall_upgrades {
                            self.status = "Running".into();
                            self.note.clone_from(entry.as_ref().unwrap());
                        } else {
                            self.status = "Searching".into();
                            self.note.clear();
                        }
                    }
                    RuntimeEvent::Paused(reason) => {
                        self.status = "Paused".into();
                        self.note = reason;
                    }
                    RuntimeEvent::Step(step) => {
                        self.status = "Running".into();
                        self.note = step;
                    }
                    RuntimeEvent::Reading { gold, elixir } => {
                        self.gold = Some(gold);
                        self.elixir = Some(elixir);
                    }
                    RuntimeEvent::Skipped { total } => self.skips = total,
                    RuntimeEvent::Match {
                        gold,
                        elixir,
                        reason,
                    } => {
                        self.gold = Some(gold);
                        self.elixir = Some(elixir);
                        self.status = "Match found".into();
                        self.note = reason;
                    }
                    RuntimeEvent::Stopped => self.status = "Stopped".into(),
                }
                if let Some(entry) = entry {
                    self.record_history(entry);
                }
                self.dirty = true;
            }
            Event::TestResult(s) => self.feedback("Test passed", s),
            Event::Error(s) => self.feedback("Needs attention", s),
        }
    }
    pub fn update(&mut self) {
        while let Ok(message) = self.recorder.messages.try_recv() {
            self.has_replays = super::replay::Recorder::folder(&self.path).is_dir();
            self.record(message);
        }
        // Join first when finished so the final message cannot arrive after cleanup.
        if self.worker.as_ref().is_some_and(|w| w.thread.is_finished()) {
            let w = self.worker.take().unwrap();
            if matches!(w.task, Task::Search(_))
                && let Some(s) = self.session_start.take()
            {
                self.elapsed = s.elapsed();
            }
            if w.thread.join().is_err() {
                self.feedback("Stopped", "The worker exited unexpectedly.");
            }
            self.dirty = true;
        }
        while let Ok(event) = self.rx.try_recv() {
            self.receive(event);
        }
    }
}
pub fn compact(v: i64) -> String {
    if v >= 1_000_000 && v % 100_000 == 0 {
        format!("{:.1}M", v as f64 / 1_000_000.)
    } else if v >= 1000 && v % 1000 == 0 {
        format!("{}k", v / 1000)
    } else {
        format_number(v)
    }
}
