mod capture;
mod export;
mod overlay;

use super::paint::Fonts;
use anyhow::{Context, Result};
use harvester::{
    config::Config,
    diagnostics::{Input, Observation},
    platform::{GameWindow, replay_bounds},
};
use serde::Serialize;
use std::{
    collections::VecDeque,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const WINDOW: u64 = 30_000;
const RING_BYTES: usize = 48 * 1024 * 1024;

#[derive(Clone)]
struct VideoFrame {
    ms: u64,
    key: bool,
    bytes: Arc<[u8]>,
}

#[derive(Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Entry {
    Activity {
        text: String,
    },
    Clear,
    Input {
        input: Input,
        play_rect: [i32; 4],
    },
    Warning {
        text: String,
    },
    Backend {
        name: String,
        frame_size: [i32; 2],
        play_rect: [i32; 4],
    },
    Failure {
        text: String,
    },
}
#[derive(Clone)]
struct Timed {
    ms: u64,
    entry: Entry,
}

#[derive(Default)]
struct Ring {
    frames: VecDeque<VideoFrame>,
    bytes: usize,
    events: VecDeque<Timed>,
    baseline: VecDeque<String>,
    preceding_backend: Option<Timed>,
}
impl Ring {
    fn push(&mut self, frame: VideoFrame) {
        let cutoff = frame.ms.saturating_sub(WINDOW + 2200);
        self.bytes += frame.bytes.len();
        self.frames.push_back(frame);
        while self.bytes > RING_BYTES || self.frames.front().is_some_and(|f| f.ms < cutoff) {
            self.bytes -= self.frames.pop_front().unwrap().bytes.len();
        }
    }
    fn record(&mut self, event: Timed) {
        let cutoff = event.ms.saturating_sub(WINDOW + 2200);
        self.events.push_back(event);
        while self.events.len() > 8192 || self.events.front().is_some_and(|e| e.ms < cutoff) {
            let old = self.events.pop_front().unwrap();
            apply_activity(&mut self.baseline, &old);
            if matches!(old.entry, Entry::Backend { .. }) {
                self.preceding_backend = Some(old);
            }
        }
    }
    fn clip(&self, start: u64, end: u64) -> Vec<VideoFrame> {
        let begin = self
            .frames
            .iter()
            .rposition(|f| f.key && f.ms <= start)
            .or_else(|| self.frames.iter().position(|f| f.key && f.ms <= end));
        begin.map_or_else(Vec::new, |n| {
            self.frames
                .iter()
                .skip(n)
                .take_while(|f| f.ms <= end)
                .cloned()
                .collect()
        })
    }
}
fn apply_activity(history: &mut VecDeque<String>, e: &Timed) {
    match &e.entry {
        Entry::Activity { text } | Entry::Failure { text } => {
            history.push_front(format!(
                "{:02}:{:02}  {text}",
                e.ms / 60000,
                e.ms / 1000 % 60
            ));
            history.truncate(20);
        }
        Entry::Clear => history.clear(),
        _ => {}
    }
}
struct Recording {
    fonts: Fonts,
    game: GameWindow,
    start: Instant,
    unix_us: u64,
    stop: AtomicBool,
    ring: Mutex<Ring>,
    cfg: Mutex<Config>,
    folder: PathBuf,
    ffmpeg: PathBuf,
    notify: mpsc::Sender<String>,
    exports: Arc<AtomicUsize>,
    export_lock: Arc<Mutex<()>>,
}
impl Recording {
    fn at(&self, t: Instant) -> u64 {
        t.saturating_duration_since(self.start).as_millis() as u64
    }
    fn record(&self, time: Instant, entry: Entry) {
        self.ring.lock().unwrap().record(Timed {
            ms: self.at(time),
            entry,
        });
    }
    fn fail(self: &Arc<Self>, reason: String) {
        let end = self.at(Instant::now());
        self.ring.lock().unwrap().record(Timed {
            ms: end,
            entry: Entry::Failure {
                text: reason.clone(),
            },
        });
        let this = Arc::clone(self);
        let cfg = self.cfg.lock().unwrap().clone();
        self.exports.fetch_add(1, Ordering::AcqRel);
        thread::spawn(move || {
            struct Pending(Arc<AtomicUsize>);
            impl Drop for Pending {
                fn drop(&mut self) {
                    self.0.fetch_sub(1, Ordering::AcqRel);
                }
            }
            let _pending = Pending(this.exports.clone());
            // Allow the low-latency encoder to finish frames captured before the trigger.
            thread::sleep(Duration::from_millis(300));
            let result = export::save(&this, end, reason, cfg);
            let message = match result {
                Ok(path) => format!("Replay saved: {}", path.display()),
                Err(e) => format!("Replay export: {e:#}"),
            };
            let _ = this.notify.send(message);
        });
    }
}

#[derive(Clone, Default)]
pub(super) struct Listener(Arc<Mutex<Option<Arc<Recording>>>>);
impl Listener {
    pub fn enabled(&self) -> bool {
        self.0.lock().unwrap().is_some()
    }
    fn current(&self) -> Option<Arc<Recording>> {
        self.0.lock().unwrap().clone()
    }
    pub fn observe(&self, event: Observation) {
        let Some(r) = self.current() else { return };
        match event {
            Observation::Failure(text) => r.fail(text),
            Observation::Warning(text) => r.record(Instant::now(), Entry::Warning { text }),
            Observation::Input(at, input) => {
                let rect = replay_bounds(r.game).map(|(_, _, p)| p).unwrap_or([
                    0,
                    0,
                    input.frame_size[0] as i32,
                    input.frame_size[1] as i32,
                ]);
                r.record(
                    at,
                    Entry::Input {
                        input,
                        play_rect: rect,
                    },
                );
            }
        }
    }
    pub fn activity(&self, text: &str) {
        if let Some(r) = self.current() {
            r.record(Instant::now(), Entry::Activity { text: text.into() })
        }
    }
    pub fn clear(&self) {
        if let Some(r) = self.current() {
            r.record(Instant::now(), Entry::Clear)
        }
    }
}
pub(super) struct Recorder {
    fonts: Fonts,
    pub listener: Listener,
    capture: Option<JoinHandle<()>>,
    notify: mpsc::Sender<String>,
    pub messages: mpsc::Receiver<String>,
    exports: Arc<AtomicUsize>,
    export_lock: Arc<Mutex<()>>,
}
impl Recorder {
    pub fn new(fonts: Fonts) -> Self {
        let (notify, messages) = mpsc::channel();
        Self {
            fonts,
            listener: Listener::default(),
            capture: None,
            notify,
            messages,
            exports: Arc::default(),
            export_lock: Arc::default(),
        }
    }
    pub fn folder(path: &Path) -> PathBuf {
        path.parent().unwrap_or(Path::new(".")).join("replays")
    }
    pub fn exporting(&self) -> bool {
        self.exports.load(Ordering::Acquire) > 0
    }
    pub fn configure(&mut self, cfg: &Config, game: Option<GameWindow>, path: &Path) {
        let game = game.filter(|_| cfg.instant_replay);
        if let Some(current) = self.listener.current()
            && Some(current.game) == game
        {
            current.cfg.lock().unwrap().clone_from(cfg);
            return;
        }
        self.stop();
        let Some(game) = game else { return };
        let ffmpeg = std::env::current_exe()
            .ok()
            .and_then(|exe| Some(exe.parent()?.join("ffmpeg.exe")))
            .filter(|p| p.is_file())
            .unwrap_or_else(|| "ffmpeg.exe".into());
        let r = Arc::new(Recording {
            fonts: self.fonts.clone(),
            game,
            start: Instant::now(),
            unix_us: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_micros() as u64,
            stop: AtomicBool::new(false),
            ring: Mutex::default(),
            cfg: Mutex::new(cfg.clone()),
            folder: Self::folder(path),
            ffmpeg,
            notify: self.notify.clone(),
            exports: self.exports.clone(),
            export_lock: self.export_lock.clone(),
        });
        *self.listener.0.lock().unwrap() = Some(r.clone());
        self.capture = Some(thread::spawn(move || {
            if let Err(e) = capture::run(&r) {
                let text = format!("Instant Replay unavailable: {e:#}");
                r.record(Instant::now(), Entry::Warning { text: text.clone() });
                let _ = r.notify.send(text);
            }
        }));
    }
    fn stop(&mut self) {
        if let Some(r) = self.listener.0.lock().unwrap().take() {
            r.stop.store(true, Ordering::Release);
        }
        if let Some(worker) = self.capture.take() {
            let _ = worker.join();
        }
    }
}
impl Drop for Recorder {
    fn drop(&mut self) {
        self.stop();
    }
}
fn codec(path: &Path) -> Command {
    let mut cmd = Command::new(path);
    cmd.creation_flags(0x08000000)
        .args(["-hide_banner", "-loglevel", "error", "-nostdin"]);
    cmd
}
