#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod gui;

use anyhow::{Context, Result};
use clap::Parser;
use harvester::{
    config::Config,
    imaging::{self, Frame},
    logic::format_number,
    ocr::{Backend, OcrEngine},
    package_root,
    paths::asset_candidates,
    runtime,
};
use serde::Serialize;
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

#[derive(Parser, Debug)]
#[command(
    name = "Harvester",
    version,
    about = "Home Village loot search, Auto Attack and Auto Wall Upgrades on Windows"
)]
struct Args {
    /// Open the graphical dashboard (default).
    #[arg(long)]
    gui: bool,
    /// Start the command-line runner, initially paused for F6.
    #[arg(long)]
    run: bool,
    #[arg(long)]
    menu: bool,
    #[arg(long)]
    calibrate: bool,
    #[arg(long)]
    selftest: bool,
    #[arg(long)]
    regression: bool,
    #[arg(long = "inspect-image", value_name = "FILE")]
    inspect_image: Option<PathBuf>,
    #[arg(long)]
    fixture_window: bool,
    #[arg(long)]
    platform_selftest: bool,
    #[arg(long,value_parser=["auto","gpu","cpu"])]
    backend: Option<String>,
    #[arg(long, value_name = "FILE")]
    config: Option<PathBuf>,
}
#[derive(Serialize)]
struct CaseLine<'a> {
    kind: &'static str,
    file: &'a str,
    expected: [i64; 2],
    actual: [Option<i64>; 2],
    progress_hit: bool,
    pass: bool,
}
#[derive(Serialize)]
struct Summary {
    kind: &'static str,
    files: usize,
    reads: usize,
    correct: usize,
    progress_negatives: usize,
    progress_expected: usize,
    pass: bool,
}
fn asset(relative: &str) -> Result<PathBuf> {
    asset_candidates(relative)
        .into_iter()
        .find(|p| p.is_file())
        .ok_or_else(|| anyhow::anyhow!("Asset not found: {relative}"))
}
fn config_path(override_path: Option<PathBuf>) -> PathBuf {
    if let Some(p) = override_path {
        return p;
    }
    if let Some(p) = std::env::var_os("COC_CONFIG_PATH") {
        return p.into();
    }
    if let Some(root) = package_root() {
        return root.join("config.json");
    }
    let c = asset_candidates("config.json");
    if let Some(p) = c.into_iter().find(|p| p.is_file()) {
        return p;
    }
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("config.json")))
        .unwrap_or_else(|| PathBuf::from("config.json"))
}
fn regression(backend: Backend) -> Result<bool> {
    let truth = asset("tests/fixtures/ground_truth.csv")?;
    let root = truth.parent().context("Ground truth has no parent")?;
    let mut ocr = OcrEngine::new(backend)?;
    let mut files = 0;
    let mut reads = 0;
    let mut correct = 0;
    let mut negative = 0;
    for line in fs::read_to_string(&truth)?.lines().skip(1) {
        let Some((name, expected)) = line.split_once(',') else {
            continue;
        };
        let (gold_text, elixir_text) = expected
            .split_once(',')
            .context("ground-truth row missing values")?;
        let gold: i64 = gold_text.parse()?;
        let elixir: i64 = elixir_text.parse()?;
        let image = Frame::load(&root.join("screenshots").join(name))?;
        let norm = image.normalize();
        let crops = imaging::loot_crops(&norm)?.context("Loot icons not detected")?;
        let actual = ocr.read_pair(&crops.0, &crops.1)?;
        let values = actual
            .map(|x| [Some(x[0]), Some(x[1])])
            .unwrap_or([None, None]);
        let progress = imaging::progress_scores(&norm).hit();
        let pass = values == [Some(gold), Some(elixir)] && !progress;
        files += 1;
        reads += 2;
        correct += usize::from(values[0] == Some(gold)) + usize::from(values[1] == Some(elixir));
        negative += usize::from(!progress);
        println!(
            "{}",
            serde_json::to_string(&CaseLine {
                kind: "case",
                file: name,
                expected: [gold, elixir],
                actual: values,
                progress_hit: progress,
                pass
            })?
        );
    }
    let pass = files == 24 && correct == 48 && negative == 24;
    println!(
        "{}",
        serde_json::to_string(&Summary {
            kind: "summary",
            files,
            reads,
            correct,
            progress_negatives: negative,
            progress_expected: 24,
            pass
        })?
    );
    Ok(pass)
}
fn selftest(ocr: &mut OcrEngine) -> Result<bool> {
    let cases = [
        ("sample_1650000.png", 1_650_000i64),
        ("sample_850000.png", 850_000),
        ("sample_12500.png", 12_500),
    ];
    let mut correct = 0;
    for (name, expected) in cases {
        let path = asset(&format!("assets/selftest/{name}"))?;
        let frame = Frame::load(&path)?;
        let read = ocr.read_raw(&frame)?;
        let pass = read.value == Some(expected);
        correct += usize::from(pass);
        println!(
            "{}",
            serde_json::json!({"kind":"selftest","file":name,"expected":expected,"actual":read.value,"confidence":read.confidence,"pass":pass})
        );
    }
    for (backend, ms) in ocr.benchmark_backends(20)? {
        println!(
            "{}",
            serde_json::json!({"kind":"benchmark","backend":backend,"ms_per_inference":ms})
        );
    }
    println!(
        "{}",
        serde_json::json!({"kind":"summary","correct":correct,"total":3,"pass":correct==3})
    );
    Ok(correct == 3)
}
fn inspect(path: &Path, backend: Backend) -> Result<serde_json::Value> {
    let frame = Frame::load(path)?;
    let mut ocr = OcrEngine::new(backend)?;
    let mut value = ocr.inspect(&frame)?;
    value["file"] = serde_json::json!(path.file_name().and_then(|x| x.to_str()).unwrap_or("image"));
    value["backend"] = serde_json::json!(ocr.backend());
    Ok(value)
}
fn calibrate(cfg: &mut Config, path: &Path) -> Result<()> {
    anyhow::ensure!(
        !cfg.window_title.trim().is_empty(),
        "Open Harvester and choose the game window in Settings first."
    );
    let Some(point) = harvester::platform::calibrate_next(&cfg.window_title, || false)? else {
        return Ok(());
    };
    cfg.record_calibration(point);
    cfg.save(path)?;
    println!("Saved to {}", path.display());
    Ok(())
}
fn guide() {
    println!(
        "=== Harvester setup ===\n1. Open Clash of Clans in Google Play Games and choose its window in Harvester Settings.\n2. For loot search or Auto Attack, enter multiplayer search and select Calibrate Next in the Attack tab. Click the center of Next in the game to record the position and skip the current base.\n3. Choose loot thresholds and the optional Auto Attack and Auto Wall Upgrades on Home. Set the storage percentage that triggers wall upgrades. Start automation in Home Village, or start a loot-only search on an opponent.\n4. Start, Pause and Stop are available on Home. In the console runner, F6 starts or pauses and F7 stops."
    );
}
fn menu(mut cfg: Config, path: &Path) -> Result<()> {
    let mut ocr = None;
    loop {
        println!(
            "\n=== Harvester ===\nmin gold={}  min elixir={}  require={}  Next={}  mode={}\n1) Setup guide\n2) Calibrate Next button\n3) Set loot thresholds\n4) Self-test + backend benchmark\n5) Start bot\n6) Toggle visible mode\n0) Exit",
            format_number(cfg.min_gold),
            format_number(cfg.min_elixir),
            cfg.require,
            if !cfg.needs_next() {
                "unused for walls"
            } else if !cfg.needs_calibration() {
                "set"
            } else {
                "NOT CALIBRATED"
            },
            if cfg.stay_visible {
                "visible"
            } else {
                "hidden"
            }
        );
        print!("> ");
        io::stdout().flush()?;
        let mut s = String::new();
        if std::io::stdin().read_line(&mut s)? == 0 {
            return Ok(());
        }
        match s.trim() {
            "1" => guide(),
            "2" => {
                if let Err(error) = calibrate(&mut cfg, path) {
                    eprintln!("{error:#}");
                }
            }
            "3" => {
                for (key, val) in [
                    ("min_gold", &mut cfg.min_gold),
                    ("min_elixir", &mut cfg.min_elixir),
                ] {
                    print!("{key} [{}]: ", format_number(*val));
                    io::stdout().flush()?;
                    let mut text = String::new();
                    std::io::stdin().read_line(&mut text)?;
                    let text = text.trim().replace([',', ' '], "");
                    if !text.is_empty() {
                        match text.parse() {
                            Ok(n) => *val = n,
                            Err(_) => println!("not a number, kept previous value"),
                        }
                    }
                }
                cfg.save(path)?;
                println!("saved");
            }
            choice @ ("4" | "5") => {
                if choice == "5" && cfg.window_title.trim().is_empty() {
                    println!("Choose the game window in dashboard Settings first.");
                    continue;
                }
                if choice == "5" && cfg.needs_calibration() {
                    println!("Calibrate first (option 2).");
                    continue;
                }
                if ocr.is_none() {
                    ocr = Some(OcrEngine::new(cfg.ocr_backend.parse()?)?);
                }
                let engine = ocr.as_mut().context("OCR engine unavailable")?;
                if choice == "4" {
                    if !selftest(engine)? {
                        println!("self-test had mismatches");
                    }
                } else if let Err(error) = runtime::run(&cfg, engine) {
                    eprintln!("[bot] stopped: {error:#}");
                }
            }
            "6" => {
                cfg.stay_visible = !cfg.stay_visible;
                cfg.save(path)?;
                println!("visible mode = {}", cfg.stay_visible);
            }
            "0" => return Ok(()),
            _ => {}
        }
    }
}

#[cfg(windows)]
fn dispatch(args: Args) -> Result<()> {
    let backend: Backend = args.backend.as_deref().unwrap_or("auto").parse()?;
    if args.fixture_window {
        return harvester::platform::fixture::show();
    }
    if args.platform_selftest {
        println!("{}", harvester::platform::fixture::selftest()?);
        return Ok(());
    }
    if args.regression {
        return if regression(backend)? {
            Ok(())
        } else {
            std::process::exit(1)
        };
    }
    if let Some(path) = args.inspect_image {
        println!("{}", serde_json::to_string(&inspect(&path, backend)?)?);
        return Ok(());
    }
    let config = config_path(args.config);
    let mut cfg = Config::load(&config)?;
    if let Some(backend) = args.backend {
        cfg.ocr_backend = backend;
    }
    if args.calibrate {
        return calibrate(&mut cfg, &config);
    }
    if args.menu {
        return menu(cfg, &config);
    }
    if args.selftest {
        let mut ocr = OcrEngine::new(cfg.ocr_backend.parse()?)?;
        if !selftest(&mut ocr)? {
            std::process::exit(1);
        }
        return Ok(());
    }
    if args.gui || !args.run {
        return gui::run(cfg, config);
    }
    anyhow::ensure!(
        !cfg.window_title.trim().is_empty(),
        "Open Harvester and choose the game window in Settings first."
    );
    if cfg.needs_calibration() {
        anyhow::bail!("regions.next is not set. Run with --calibrate or --menu");
    }
    cfg.validate_runtime()?;
    let mut ocr = OcrEngine::new(cfg.ocr_backend.parse()?)?;
    runtime::run(&cfg, &mut ocr)
}
#[cfg(windows)]
fn main() -> Result<()> {
    use windows_sys::Win32::{
        Foundation::{ERROR_ACCESS_DENIED, GetLastError, INVALID_HANDLE_VALUE},
        System::Console::*,
    };
    harvester::platform::enable_per_monitor_dpi();
    let switches: Vec<_> = std::env::args_os().skip(1).collect();
    let console = switches.iter().any(|s| {
        matches!(
            s.to_str(),
            Some(
                "--run"
                    | "--menu"
                    | "--calibrate"
                    | "--help"
                    | "-h"
                    | "--selftest"
                    | "--platform-selftest"
                    | "--regression"
                    | "--inspect-image"
                    | "--fixture-window"
            )
        )
    });
    if !switches.is_empty() {
        // Keep inherited pipes intact when attaching the GUI-subsystem executable to its calling terminal.
        unsafe {
            let inherited = [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE]
                .map(|id| (id, GetStdHandle(id)));
            let attached = AttachConsole(ATTACH_PARENT_PROCESS) != 0;
            if !attached
                && GetLastError() != ERROR_ACCESS_DENIED
                && console
                && switches
                    .iter()
                    .any(|s| matches!(s.to_str(), Some("--menu" | "--run" | "--calibrate")))
                && inherited
                    .iter()
                    .all(|(_, h)| h.is_null() || *h == INVALID_HANDLE_VALUE)
            {
                AllocConsole();
            }
            for (id, h) in inherited {
                if !h.is_null() && h != INVALID_HANDLE_VALUE {
                    SetStdHandle(id, h);
                }
            }
        }
    }
    let result = dispatch(Args::parse());
    if !console && let Err(e) = &result {
        gui::error_dialog(&format!("{e:#}"));
    }
    result
}
#[cfg(not(windows))]
fn main() {
    eprintln!("Harvester is supported only on Windows.");
    std::process::exit(2);
}
