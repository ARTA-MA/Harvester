# Harvester

Harvester is a Windows desktop app for filtering Clash of Clans multiplayer search results in Google Play Games on PC. It reads the gold and elixir on the screen, clicks **Next** on low-loot bases, and pauses on a match so you can take over. The Rust executable includes its dashboard and fonts. The release includes the OCR model and runtime for offline inference.

![Harvester Home and Settings](media/dashboard.png)

## Get started

1. Extract the entire Windows x64 release ZIP to a writable folder and open **Harvester.exe**.
2. Open Clash of Clans in Google Play Games. Harvester opens **Settings** on first launch. Choose your running game from **Game window**. The list refreshes each time you open it.
3. Choosing the window opens **Attack**. Enter multiplayer search in the game, select **Calibrate Next** in Harvester, then click the center of the game's Next button. This click skips the current base. Press **Esc** to cancel. The saved point follows the game window through moves, resizing and display scaling. Recalibrate if the game changes its layout.
4. On **Home**, choose your minimum gold and elixir. Both sliders run from **0 to 2,000,000** in steps of 10,000. Click a displayed value to type an exact amount, including a higher one. **Either resource** pauses if at least one threshold is met. **Both resources** requires both.
5. Click **Start**. Use **Pause** to hold, **Resume** to continue, or **Stop** to end the session. With the dashboard focused, F6 pauses or resumes a session and F7 stops it. Other apps keep their keyboard shortcuts. The dashboard shows the last stable readings, confirmed skips, status and elapsed time.

The release starts with visible mode enabled, two 2,000,000 thresholds, a 200-skip budget and an uncalibrated Next button. To carry over a previous installation, copy its `config.json` into the extracted folder before launching. One fresh calibration upgrades an old screen coordinate to a window-relative point. Changing the selected game window clears its calibration.

## Dashboard and search behavior

| Tab | What you can do |
| --- | --- |
| **Home** | Choose Visible or Hidden search, set the matching rule and loot thresholds, and control the current session. |
| **Settings** | Choose the game window and OCR backend, test OCR, set timeouts and the skip budget, and enable the optional progress-base stop. |
| **Attack** | Follow the calibration guide, record the Next button, and inspect its saved position. |
| **Activity** | Review the session's readings, confirmed skips, matches, errors and pause reasons. |

Ctrl+1 through Ctrl+4 select the tabs. Tab and Shift+Tab move keyboard focus. On a focused threshold bar, the arrow keys adjust one step and Home/End select the endpoints. Enter confirms edits and Escape cancels them.

**Reading loot.** Harvester captures the game window, normalizes the frame to 1080 pixels high, and locates the coin and elixir-drop icons. OCR begins on the first frame with both icons. The bundled PP-OCRv3 model reads raw, thresholded, color-filtered and narrow digit crops. Three agreeing gold/elixir pairs trigger the decision. While the clouds cover the icons, capture polling is bounded to about 60 Hz. There is no fixed cloud-settle delay or four-second minimum between skips.

**Click delivery and Alt+Tab.** Harvester captures the selected game window and sends Next directly to its input surface at the calibrated position. You can type, move the mouse and switch applications while it searches. A skip counts after the loot panel disappears or three reads confirm changed values. If the game ignores the click, Harvester pauses and records the reason in Activity.

**Other stops.** In Settings, the loot detection timeout controls how long Harvester waits for readable gold and elixir. It defaults to 20 seconds. A match, a closed window or the configured skip budget can also pause the search. The optional progress-base detector pauses when at least five detected collector domes are grouped and meet the 70% share criterion.

**Virtual desktops.** Visible mode leaves the game where it is. In Hidden mode, start from a desktop other than Desktop 2. Harvester moves only the selected game to Desktop 2 while searching. The dashboard stays on its original desktop, where you can pause or stop the session. When the search pauses, finds a match or stops, Harvester returns the game to its starting desktop. Explorer's desktop interfaces and permission levels vary by Windows build. Automated game input may affect an account under the game's terms of service.

## Settings, runtime and CLI

The installed app reads and saves `config.json` next to the executable. For development, copy [config.example.json](config.example.json) to a local `config.json` to start with the release settings. Git ignores that local file. `--config FILE` or `COC_CONFIG_PATH` selects a different settings file. Existing configuration keys and unknown JSON fields are preserved during normal edits. The legacy settle, stability-span and minimum-skip timing fields are still readable and no longer impose extra waits.

**Automatic** benchmarks CPU and DirectML sessions and chooses the faster working backend. **CPU** uses the packaged ONNX Runtime. **DirectML GPU** requires a compatible Windows inbox DirectML runtime and driver. The target is Windows 11 x64 with the Microsoft Visual C++ x64 runtime installed. The release ships the model, both core ORT DLLs and their notices. It uses the system DirectML DLL for acceleration.

Run console commands from the release folder. To keep an interactive PowerShell prompt waiting while the text menu runs, use `Start-Process .\Harvester.exe -ArgumentList '--menu' -NoNewWindow -Wait`.

| Command | Purpose |
| --- | --- |
| `.\Harvester.exe --menu` | Open the interactive text menu. |
| `.\Harvester.exe --run` | Open the console runner, initially paused for F6. |
| `.\Harvester.exe --calibrate` | Record the Next button for the configured game window. |
| `.\Harvester.exe --selftest --backend cpu` | Read three synthetic loot samples and benchmark initialized backends. |
| `.\Harvester.exe --regression --backend auto` | Compare all 48 labeled loot values from the 24 supplied screenshots. |
| `.\Harvester.exe --inspect-image "capture.png" --backend cpu` | Print the detected boxes, readings and progress scores as JSON. |
| `.\Harvester.exe --platform-selftest` | Exercise Windows capture, click routing, hotkeys and desktop enumeration using owned windows. |
| `.\Harvester.exe --fixture-window` | Open a synthetic search window for testing. |
| `.\Harvester.exe --help` | List available options. |

For development, `COC_MODEL_PATH` overrides the model, `ORT_DYLIB_PATH` overrides the ORT DLL and `COC_ORT_PROFILE_DIR` enables local provider profiling.

## Build, test and package

Use a **Developer PowerShell for Visual Studio** with the x64 MSVC C++ build tools, a Windows SDK containing `rc.exe`, and the stable x86_64-pc-windows-msvc Rust toolchain. Run these commands from the repository root.

```powershell
cargo build --locked --release
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked -- --test-threads=1
```

The default Cargo build writes `target/release/harvester.exe`. For a standalone distribution with its assets, run the release scripts from the same shell.

```powershell
.\scripts\verify-core.ps1 -Gpu
.\scripts\package-release.ps1
.\scripts\verify-package.ps1 -Package .\dist\Harvester-1.0.0-windows-x64.zip -Gpu
```

Omit `-Gpu` on a CPU-only machine. Pass the core run's `result.json` to the packager via `-CoreReport` to bind the package to that tested executable and source. The packager writes an extracted folder, deterministic ZIP and SHA-256 sidecar under `dist`. Verification checks the extracted files, embedded fonts, command-line entry points and dashboard. It compares the packaged OCR readings directly with the reference labels and records GPU provider events when requested. Machine-local evidence goes in the ignored `verification` directory.

The Rust suite covers settings compatibility, four-way OCR voting, 14 bit-exact preprocessing tensors, detection timeouts and window-relative calibration. Windows fixtures exercise targeted mouse delivery, first-run window selection and dashboard controls. Acceptance of targeted input by a particular live game build requires testing with that game.

## Source and acknowledgments

The Rust source is distributed under the [MIT license](LICENSE). The app uses native Windows capture, input, virtual desktop and graphics APIs. It requires no Python or OpenCV installation. The 24 screenshots and the synthetic input fixtures accompany the original application's regression suite.

- **OCR model.** The supplied PaddleOCR PP-OCRv3 recognition model retains its embedded character dictionary. Its SHA-256 is `897a3ededb38fee0dae2c1ccee38241f37df202c9509e3abca02e9217c5ee615`. Its original conversion history was not recorded. The upstream license text is in `notices/paddleocr/LICENSE`.
- **Inference runtime.** The two x64 Microsoft ONNX Runtime DirectML 1.24.4 DLLs use C API 24. Their original license and full third-party notices accompany them in `assets/runtime`. CPU inference works without loading DirectML on the tested host.
- **Image arithmetic.** The Rust resize and preprocessing implementation was compared with OpenCV reference outputs. The retained upstream notice is in `notices/opencv/LICENSE`.
- **Fonts and icon.** The dashboard embeds Russo One and Outfit SemiBold. Their full SIL Open Font License texts are in `notices/fonts`. The application icon was supplied from the Windows Harvest Bot executable. The icon, model and game imagery retain their respective ownership.
- **Rust dependencies.** `Cargo.lock` pins the dependency graph. The binary package includes a dependency inventory and upstream license texts in `notices`.

Harvester is an independent project and is unaffiliated with Supercell, Google, Microsoft and the upstream asset authors.
