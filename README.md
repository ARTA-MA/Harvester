# Harvester

Harvester is a Windows desktop app for Clash of Clans Home Village in Google Play Games on PC. It reads opponent gold and elixir, skips low-loot bases, and pauses on a match. Two dashboard opt-ins also automate attacks and wall upgrades. The release includes its image templates, fonts, OCR model and inference runtime.

**Windows 11 x64 · Version 1.9.9** · [Published releases](https://github.com/ARTA-MA/Harvester/releases)

[Download for Windows x64](https://github.com/ARTA-MA/Harvester/releases/download/v1.9.9/Harvester-1.9.9-windows-x64.zip) · [Changes since 1.9.5](CHANGELOG.md#harvester-199) · [Known issues](#known-issues-under-live-verification)

![Harvester Home dashboard with loot thresholds and attack controls](media/dashboard.png)

## Upgrade to 1.9.9

**Your existing configuration still works.** In 1.9.9, the attack delay includes the time spent sending and checking a click. If you use a positive delay, check the pace after upgrading. Setting it to 0 removes the fixed wait between troop and Totem placements.

Download [Harvester-1.9.9-windows-x64.zip](https://github.com/ARTA-MA/Harvester/releases/download/v1.9.9/Harvester-1.9.9-windows-x64.zip) and [its SHA-256 file](https://github.com/ARTA-MA/Harvester/releases/download/v1.9.9/Harvester-1.9.9-windows-x64.zip.sha256) from the [GitHub release](https://github.com/ARTA-MA/Harvester/releases/tag/v1.9.9). To check the download, run this in PowerShell from the folder containing both files. Continue if the result is `True`.

```powershell
$zip = 'Harvester-1.9.9-windows-x64.zip'
$expected = (Get-Content -LiteralPath "$zip.sha256" -Raw).Split(' ')[0]
(Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash -eq $expected
```

Close Harvester, extract the full ZIP into a writable folder, and copy your previous `config.json` into it. Copy `statistics.json` to preserve lifetime totals and the `replays` folder to keep saved clips. With a custom config location, the statistics file lives beside that config. The separate EXE needs the model and runtime DLLs from the extracted package.

You can start as soon as the game window is selected. Harvester finds Next visually. It ignores old `regions.next` and `regions.next_client` settings and removes them the next time it saves. The attack click delay is in **Settings**.

## Get started

1. Extract the entire Windows x64 release ZIP to a writable folder and open **Harvester.exe**.
2. Open Clash of Clans in Google Play Games. Harvester opens **Settings** on first launch. Choose your running game from **Game window**. The list refreshes each time you open it.
3. Choosing the window opens **Home**. The search finds the visible Next button automatically.
4. On **Home**, choose your minimum gold and elixir. Both sliders run from **0 to 2,000,000** in steps of 10,000. Click a displayed value to type an exact amount, including a higher one. **Either resource** pauses if at least one threshold is met. **Both resources** requires both.
5. For loot-only search, click **Start** on an opponent. For **Auto Attack** or **Auto Wall Upgrades**, enable the feature on Home and start from Home Village. A walls-only session can start as soon as you choose the game window. Use **Pause**, **Resume**, and **Stop** to control the worker. With the dashboard focused, F6 pauses or resumes a session and F7 stops it.

The release starts with visible mode enabled, two 2,000,000 thresholds and a 200-skip budget.

## Dashboard and search behavior

| Tab | What you can do |
| --- | --- |
| **Home** | Choose Visible or Hidden, set loot thresholds, choose the attack type, enable attacks or wall upgrades, set the storage fill that triggers wall upgrades, and control the current session. |
| **Settings** | Choose the game window and OCR backend, test OCR, adjust attack speed, set timeouts and the skip budget, and choose whether Auto Attack accepts progress bases below your loot minimum. |
| **Statistics** | View lifetime gold, elixir, dark elixir, completed attacks and active runtime. |
| **Activity** | Review the session's readings, confirmed skips, matches, errors and pause reasons. |

Ctrl+1 through Ctrl+4 select the tabs. Tab and Shift+Tab move keyboard focus. On a focused threshold bar, the arrow keys adjust one step and Home/End select the endpoints. Enter confirms edits and Escape cancels them.

**Clicking after Alt+Tab.** Harvester checks focus before each matchmaking attempt. It can tap an uncovered Battle, Find a Match, Attack!, or Next button using Windows touch. If the button stays visible, Harvester checks the screen again before trying another click. It restores the pointer after a foreground tap if the game still has focus and you have left the pointer in place. Background clicks go directly to the selected game window. While you hold Alt+Tab, Harvester sends clicks and camera drags directly to that same window and checks the result. When you release Alt into the game, foreground input becomes available again.

**Auto Attack.** Enable **Auto Attack** on Home and choose an **Attack type**. Harvester opens matchmaking, checks your loot rule, and verifies deployment on a qualifying opponent. Enable **Attack progress bases (ignore loot minimums)** in Settings to deploy on a verified progress layout even when the loot is below your threshold. Loot-only search continues to use your configured minimum.

- **Single Edge** places recognized troop stacks along one visible deployment boundary. After the battle, Harvester returns to the village and pauses. **Resume** starts another search.
- **Around the Base** divides troops between the two halves of the perimeter. With 23 troops, 12 go to the upper-right half and 11 to the lower-left. Harvester verifies each half separately. After the battle it returns home and resumes matchmaking.

**Scouting and deployment.** Around the Base sets the zoom before deployment. After a scouting pan, Harvester checks the opponent name and the settled map on the same frame. If the name changes or stays unreadable before the first drop, it can discard the survey and recheck the opponent and loot once without spending a skip. During deployment it pans only when needed, filters out shoreline water and redistributes placements over the remaining land.

**Support.** Around the Base casts Totems 36% of the way from the troop line toward the base center. If a Totem is selected during a pan, Harvester tries to start the drag on the gold icon. Activity reports a single spell spent during a pan only after a second reading confirms the change. Harvester recognizes standard and Hero Potion badges. It places heroes, sends the first ability taps and deploys the siege machine while checking for remaining abilities. The siege card receives at most one selection and one ground placement per battle, including after a pause.

**Hidden deployment border.** During Around the Base scouting, Harvester looks for the upper-right gold icon when it cannot see a red deployment line. It taps the icon, rechecks the troop count, and looks for the border on fresh frames. If the camera reaches its survey limit with missing sides or unusable routes, Harvester checks the opponent, visible Next button and troop count again. A verified, unstarted opponent can be skipped even when only part of the border appeared. This uses the normal skip budget.

**Attack speed.** In **Settings → Attack speed (click delay)**, enter **0** for immediate troop and Totem placements or **1–5,000 ms** for a minimum interval between click starts. Both attack types use this setting. With 250 ms selected, 85 ms of delivery and verification leaves 165 ms to wait. Slower checks can extend the interval.

Uncovered foreground targets can receive simultaneous Windows touch contacts. Harvester reads the stack after each burst or paced drop, retries the outstanding count and can switch to individual taps or held presses. Activity shows the number of taps submitted and the change in the stack. Hero abilities use a held click and retry a still-ready ability up to twice.

**Auto Wall Upgrades.** Set **Wall trigger (% full)** on Home. The default is 90%. Use the Gold filter and sort the Build list by lowest cost.

1. Harvester waits for the village storage display or the Build list. When either storage reaches the threshold, it starts a spending round in **Buildings & Heroes**. With both automations enabled, it checks walls before the first attack from Home Village and after each return.
2. Harvester can use both currencies even after their fill drops below the trigger. If both upgrade buttons are affordable, it uses the larger balance. It filters reflections from the storage bars and rechecks a changed balance after selecting a wall. It verifies the confirmation currency, price and final debit before counting an upgrade.
3. When neither balance covers the first visible wall, Harvester checks that wall for the shortage prompt, dismisses it and closes any underlying confirmation. It also dismisses busy-builder gem offers and tries other eligible walls. At the end of the round it returns to the village and zooms out before matchmaking.

## Gameplay error replays

Turn on **Settings → Instant Replay · last 30 seconds**. The dashboard starts buffering when a game window is selected, including before Start and while paused. A gameplay failure that pauses or stops automation saves a ZIP under `replays` beside your active configuration. A normal match, skip limit, manual stop, or recovered retry keeps the buffer rolling. Turn the switch off to release it.

Use **Activity → Open replays folder** to find the ZIP. Share `replay.mp4` and `events.jsonl` together. The video shows a clean game view, a second view with Harvester’s inputs, and the Activity tab. Green markers indicate delivered inputs and amber markers indicate failed attempts. The log gives clip-relative milliseconds, coordinates in the original window, the playable rectangle, settings and the error. A failure during the first 30 seconds saves the footage available.

The Rust recorder uses a local FFmpeg executable for capture and codecs. Use a full Windows build with `gfxcapture` and libass, such as the tested 8.1.2 build, on PATH or beside Harvester.exe. On Windows, `winget install --id Gyan.FFmpeg -e` installs the full build. Activity identifies the active capture method and encoder. Windows Graphics Capture feeds GPU textures to a hardware encoder when supported. Hidden windows use PrintWindow and can still use hardware encoding. Software encoding is available as a fallback. Encoding the wide, labeled video runs only after a failure.

## Lifetime statistics

Before returning home, Auto Attack reads the resources under “You got” and any visible league bonus. Two matching readings are required. If the amounts remain unreadable, the attack count still increases and Activity records the missing loot. Totals are stored in `statistics.json` beside your configuration. Active runtime excludes pauses. A retry on the same result counts the battle once. Clearing Activity preserves lifetime totals.

For example, 465,656 gold under **You got** plus a 288,000 gold league bonus adds **753,656 gold**. Scouting an opponent only updates the current reading on Home.

![Lifetime statistics for gold, elixir, dark elixir, attacks, and active runtime](media/statistics.png)

## Scouting and window behavior

**Reading loot.** Harvester captures the game window, normalizes the frame to 1080 pixels high, and locates the coin and elixir-drop icons. Harvester starts accepting readings after the loot panel and Next button have been visible together for 250 ms. A disappearing control restarts that check. The bundled PP-OCRv3 model reads raw, thresholded, color-filtered and narrow digit crops. Three agreeing gold/elixir pairs trigger the decision. While the clouds cover the icons, capture polling is bounded to about 60 Hz. The loot detection timeout still applies during the reveal.

**Confirming Next.** Harvester locates the label and checks both the button and loot on a fresh capture before pressing. In the foreground it can restore focus to the game surface and click the orange body if visible, or use the label. If the same opponent remains, it checks again before trying touch or a window-directed click. It waits for you to release a manual click in the game.

A skip requires a cloud transition or three agreeing readings from a different verified opponent. Losing sight of Next while loot remains visible restarts the check. Activity reports whether the panel was missing, Next was unconfirmed or the loot readings were unstable.

**Other stops.** In Settings, the loot detection timeout controls how long Harvester waits for readable gold and elixir. It defaults to 20 seconds. A match, a closed window or the configured skip budget can also pause the search. The progress-base detector recognizes repeating collector layouts and densely packed wall grids and verifies the same opponent across three captures before overriding the loot rule.

**Virtual desktops.** Visible mode leaves the game where it is. In Hidden mode, start from a desktop other than Desktop 2. Harvester moves only the selected game to Desktop 2 while searching. The dashboard stays on its original desktop, where you can pause or stop the session. When the search pauses, finds a match or stops, Harvester returns the game to its starting desktop. Explorer's desktop interfaces and permission levels vary by Windows build. Automated game input may affect an account under the game's terms of service.

## Known issues under live verification

| Report | What to capture if it happens in 1.9.9 |
| --- | --- |
| [Wall upgrades end with affordable walls remaining (#2)](https://github.com/ARTA-MA/Harvester/issues/2) | One successful upgrade with a free builder, the next wall price, both balances and the final Activity entry. |
| [Next stays on the same opponent (#1)](https://github.com/ARTA-MA/Harvester/issues/1) | The first successful skip, the next opponent, window focus and the Activity entry after the retry. Include the moment the game gains focus. |
| [An ordinary layout triggers the progress-base override (#3)](https://github.com/ARTA-MA/Harvester/issues/3) | The scouting screen, configured loot rule and the Activity entry recording the override. |

## Settings, runtime and CLI

The installed app reads and saves `config.json` next to the executable. For development, copy [config.example.json](config.example.json) to a local `config.json` to start with the release settings. Git ignores that local file. `--config FILE` or `COC_CONFIG_PATH` selects a different settings file. Normal edits preserve other custom fields. The legacy settle, stability-span and minimum-skip timing fields are still readable and no longer impose extra waits.

**Automatic** benchmarks CPU and DirectML sessions and chooses the faster working backend. **CPU** uses the packaged ONNX Runtime. **DirectML GPU** requires a compatible Windows inbox DirectML runtime and driver. The target is Windows 11 x64 with the Microsoft Visual C++ x64 runtime installed. The release ships the model, both core ORT DLLs and their notices. It uses the system DirectML DLL for acceleration.

Run console commands from the release folder. To keep an interactive PowerShell prompt waiting while the text menu runs, use `Start-Process .\Harvester.exe -ArgumentList '--menu' -NoNewWindow -Wait`.

| Command | Purpose |
| --- | --- |
| `.\Harvester.exe --menu` | Open the interactive text menu. Option 2 displays lifetime statistics. |
| `.\Harvester.exe --run` | Open the console runner, initially paused for F6. |
| `.\Harvester.exe --selftest --backend cpu` | Read three synthetic loot samples and benchmark initialized backends. |
| `.\Harvester.exe --regression --backend auto` | Compare all 48 labeled loot values from the 24 privately supplied screenshots. |
| `.\Harvester.exe --inspect-image "capture.png" --backend cpu` | Print scouting readings and progress scores as JSON. On a recognized result, `battle_rewards.base` and optional `bonus` list gold, elixir and dark elixir in that order. |
| `.\Harvester.exe --platform-selftest` | Exercise Windows capture, click routing, hotkeys and desktop enumeration using owned windows. |
| `.\Harvester.exe --fixture-window` | Open a synthetic search window for testing. |
| `.\Harvester.exe --version` | Print the installed version. |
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
.\scripts\verify-package.ps1 -Package .\dist\Harvester-1.9.9-windows-x64.zip -Gpu
```

Omit `-Gpu` on a CPU-only machine. Pass the core run's `result.json` to the packager via `-CoreReport` to bind the package to that tested executable and source. The packager writes an extracted folder, deterministic ZIP and SHA-256 sidecar under `dist`. Verification checks the extracted files, embedded fonts, command-line entry points and dashboard. It compares the packaged OCR readings directly with the reference labels and records GPU provider events when requested. Machine-local evidence goes in the ignored `verification` directory.

The full Rust suite needs the private captures described below. For the added 1.9.9 cases, place `classic-shore.png`, `emoji-scout.png`, `scout-name-before-pan.png`, `scout-name-after-pan.png` and `support/potion-roster.png` under `tests/fixtures/home/attack/`, and `wall-gold-debits.png` under `tests/fixtures/walls/`. These test files are separate from the application download. See the [release verification results](CHANGELOG.md#package-comparison-and-verification) for coverage and exclusions.

The Rust suite covers settings compatibility, four-way OCR voting, 14 bit-exact preprocessing tensors, detection timeouts and window-relative input coordinates. Windows fixtures exercise targeted mouse delivery, first-run window selection and dashboard controls. Acceptance of targeted input by a particular live game build requires testing with that game.

## Source and acknowledgments

The Rust source is distributed under the [MIT license](LICENSE). The app uses native Windows capture, input, virtual desktop and graphics APIs. It requires no Python or OpenCV installation. Full game screenshots are private developer fixtures. Normal gameplay and the CPU self-test work without them. To run screenshot-based developer checks, supply the original labeled captures privately in `tests/fixtures/screenshots`. For a packaged executable, set `HARVESTER_TEST_FIXTURES` to the private fixture directory containing `ground_truth.csv` and `screenshots`.

- **OCR model.** The supplied PaddleOCR PP-OCRv3 recognition model retains its embedded character dictionary. Its SHA-256 is `897a3ededb38fee0dae2c1ccee38241f37df202c9509e3abca02e9217c5ee615`. Its original conversion history was not recorded. The upstream license text is in `notices/paddleocr/LICENSE`.
- **Inference runtime.** The two x64 Microsoft ONNX Runtime DirectML 1.24.4 DLLs use C API 24. Their original license and full third-party notices accompany them in `assets/runtime`. CPU inference works without loading DirectML on the tested host.
- **Image arithmetic.** The Rust resize and preprocessing implementation was compared with OpenCV reference outputs. The retained upstream notice is in `notices/opencv/LICENSE`.
- **Fonts and icon.** The dashboard embeds Russo One and Outfit SemiBold. Their full SIL Open Font License texts are in `notices/fonts`. The application icon was supplied from the Windows Harvest Bot executable. The icon, model and game imagery retain their respective ownership.
- **Rust dependencies.** `Cargo.lock` pins the dependency graph. The binary package includes a dependency inventory and upstream license texts in `notices`.

Harvester is an independent project and is unaffiliated with Supercell, Google, Microsoft and the upstream asset authors.
