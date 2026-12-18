#![cfg(windows)]
use anyhow::{Context, Result, ensure};
use harvester::{config::Config, platform::game_windows};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    UI::WindowsAndMessaging::*,
};

struct App(Child);
impl Drop for App {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
fn window(app: &Child) -> Result<HWND> {
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        // EnumWindows includes the dashboard which the game's public picker deliberately filters.
        struct Find {
            pid: u32,
            hwnd: HWND,
        }
        unsafe extern "system" fn visit(h: HWND, p: isize) -> i32 {
            let f = unsafe { &mut *(p as *mut Find) };
            let mut pid = 0;
            unsafe {
                GetWindowThreadProcessId(h, &mut pid);
            }
            if pid == f.pid
                && unsafe { IsWindowVisible(h) } != 0
                && unsafe { GetWindowTextLengthW(h) } > 0
            {
                f.hwnd = h;
                return 0;
            }
            1
        }
        let mut find = Find {
            pid: app.id(),
            hwnd: std::ptr::null_mut(),
        };
        unsafe {
            EnumWindows(Some(visit), (&mut find as *mut Find) as isize);
        }
        if !find.hwnd.is_null() {
            return Ok(find.hwnd);
        }
        ensure!(Instant::now() < until, "Fixture window timed out");
        thread::sleep(Duration::from_millis(80));
    }
}
// Centres of the 436 x 584 dashboard controls. Start and Start again share a target.
const HOME_TAB: (i32, i32) = (62, 66);
const SETTINGS_TAB: (i32, i32) = (159, 66);
const INSTANT_REPLAY: (i32, i32) = (388, 214);
const START: (i32, i32) = (218, 545);
const STOP: (i32, i32) = (352, 545);

fn click(hwnd: HWND, (x, y): (i32, i32)) {
    let mut rect = RECT::default();
    unsafe {
        GetClientRect(hwnd, &mut rect);
    }
    let point = ((y * rect.bottom / 584) << 16) | (x * rect.right / 436);
    unsafe {
        SendMessageW(hwnd, WM_LBUTTONDOWN, 1, point as isize);
        SendMessageW(hwnd, WM_LBUTTONUP, 0, point as isize);
    }
    // Allow the 180 ms tab indicator movement and the next paint to settle.
    thread::sleep(Duration::from_millis(220));
}
fn bundles(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<_> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "zip"))
        .collect();
    files.sort();
    files
}

#[test]
#[ignore = "uses owned Windows on an interactive desktop, FFmpeg and ffprobe"]
fn gameplay_failure_saves_gpu_replay() -> Result<()> {
    let exe = env!("CARGO_BIN_EXE_harvester");
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("config.json");
    let fixture = App(Command::new(exe)
        .arg("--fixture-window")
        .env("COC_FIXTURE_STUCK_NEXT", "1")
        .stdout(Stdio::null())
        .spawn()?);
    let game = window(&fixture.0)?;
    let title = game_windows()
        .into_iter()
        .find(|(g, _)| g.hwnd() == game)
        .context("Owned game was missing")?
        .1;
    let cfg = Config {
        window_title: title,
        stay_visible: std::env::var_os("COC_REPLAY_HIDDEN").is_none(),
        min_gold: 10_000_000,
        min_elixir: 10_000_000,
        ocr_backend: "cpu".into(),
        panel_timeout: 4.,
        ..Default::default()
    };
    cfg.save(&path)?;
    let dashboard = App(Command::new(exe)
        .args(["--gui", "--config"])
        .arg(&path)
        .spawn()?);
    let hwnd = window(&dashboard.0)?;
    thread::sleep(Duration::from_millis(500));
    let folder = tmp.path().join("replays");
    click(hwnd, SETTINGS_TAB);
    click(hwnd, INSTANT_REPLAY);
    ensure!(
        Config::load(&path)?.instant_replay,
        "Settings did not enable replay"
    );
    click(hwnd, HOME_TAB);
    click(hwnd, START);
    for count in 1..=2 {
        let began = Instant::now();
        let zip_path = loop {
            let files = bundles(&folder);
            if files.len() == count {
                break files[count - 1].clone();
            }
            ensure!(
                began.elapsed() < Duration::from_secs(100),
                "Gameplay failure timed out ({count})"
            );
            thread::sleep(Duration::from_millis(200));
        };
        let mut zip = zip::ZipArchive::new(fs::File::open(&zip_path)?)?;
        let mut log = String::new();
        zip.by_name("events.jsonl")?.read_to_string(&mut log)?;
        if let Ok(dest) = std::env::var("COC_REPLAY_EVIDENCE") {
            fs::create_dir_all(&dest)?;
            fs::copy(
                &zip_path,
                Path::new(&dest).join(format!("failure-{count}.zip")),
            )?;
        }
        let mut lines = log.lines().map(serde_json::from_str::<serde_json::Value>);
        let meta = lines.next().context("Replay metadata missing")??;
        eprintln!("Replay {count}: {meta}");
        ensure!(
            meta["trigger"]
                .as_str()
                .unwrap_or_default()
                .contains("Next"),
            "Expected a failed Next retry"
        );
        let trigger = meta["trigger_ms"].as_u64().unwrap();
        ensure!(
            trigger > 0 && trigger <= 30_000 && (count == 1 || trigger == 30_000),
            "Unexpected clip length {trigger}"
        );
        ensure!(
            log.contains("\"type\":\"input\""),
            "No input events in replay"
        );
        let video = tmp.path().join("verify.mp4");
        if let Ok(mut why) = zip.by_name("export-error.txt") {
            let mut text = String::new();
            why.read_to_string(&mut text)?;
            anyhow::bail!("{text}\n{log}");
        }
        std::io::copy(
            &mut zip.by_name("replay.mp4")?,
            &mut fs::File::create(&video)?,
        )?;
        let result = Command::new("ffprobe")
            .args([
                "-v",
                "error",
                "-select_streams",
                "v:0",
                "-show_entries",
                "stream=width,height,duration,codec_name",
                "-of",
                "json",
            ])
            .arg(&video)
            .output()?;
        let probe: serde_json::Value = serde_json::from_slice(&result.stdout)?;
        let stream = &probe["streams"][0];
        ensure!(
            stream["width"] == 4276 && stream["height"] == 1120,
            "Unexpected video geometry {stream}"
        );
        let length: f64 = stream["duration"].as_str().unwrap_or("0").parse()?;
        ensure!(
            (length - trigger as f64 / 1000.).abs() < 0.1,
            "Timeline mismatch {stream} / {trigger}"
        );
        if count == 1 {
            click(hwnd, STOP);
            // Use only the owned game and dashboard for occlusion and resize checks.
            unsafe {
                SetWindowPos(
                    game,
                    std::ptr::null_mut(),
                    80,
                    80,
                    800,
                    450,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                SetWindowPos(hwnd, HWND_TOP, 100, 100, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE);
            }
            thread::sleep(Duration::from_secs(3));
            unsafe {
                SetWindowPos(
                    game,
                    std::ptr::null_mut(),
                    80,
                    80,
                    960,
                    540,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
            thread::sleep(Duration::from_secs(28));
            ensure!(
                bundles(&folder).len() == 1,
                "Manual Stop created another replay"
            );
            click(hwnd, START);
        }
    }
    click(hwnd, SETTINGS_TAB);
    click(hwnd, INSTANT_REPLAY);
    ensure!(
        !Config::load(&path)?.instant_replay,
        "Could not turn replay off while paused"
    );
    unsafe {
        PostMessageW(hwnd, WM_CLOSE, 0, 0);
    }
    Ok(())
}
