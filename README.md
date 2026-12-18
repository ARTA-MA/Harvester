# Harvester

Harvester searches for **Clash of Clans** opponents in Home Village on Google Play Games for PC. Set your gold and elixir targets, and Harvester skips bases until it finds a match.

## See a search in 11 seconds

This search requires **1,250,000 gold** and **1,000,000 elixir** on the same base. Watch the gold count on the first one.

![Harvester skips the first base, then pauses on Match found with green checks beside gold and elixir.](docs/media/harvester-2.0-match.gif)

| Base | Gold available | Elixir available | Result |
| --- | ---: | ---: | --- |
| First | 987,911 | 1,034,500 | Skipped. Gold fell short. |
| Second | 2,530,513 | 1,537,584 | Paused. Both targets met. |

With **Either resource** selected, the first base would have qualified on elixir alone.

## Follow the full search in 33 seconds

Drag the elixir slider, type an exact gold amount, then choose **Both resources** and **Start search**.

![Full walkthrough showing how to set loot targets, start a search, review a match and stop with the last readings visible.](docs/media/harvester-2.0.gif)

When **Match found** appears, choose **View activity** to review the readings, **Resume search** to check the current base again, or **Stop** to change your targets.

Both demos use a simulated game window. **Auto Attack** and **Auto Wall Upgrades** are optional and stay off throughout.

[Step-by-step guide with screenshots](docs/ui-2.0.md) · [Short MP4](docs/media/harvester-2.0-match.mp4) · [Full MP4](docs/media/harvester-2.0.mp4)

## Download Harvester 2.0.0

**Windows 11 x64** · Requires Google Play Games for PC and the Microsoft Visual C++ x64 runtime.

> [!WARNING]
> Automated game input may affect your account under the game’s terms of service.

**[Download the Windows app (.zip)](https://github.com/ARTA-MA/Harvester/releases/download/v2.0.0/Harvester-2.0.0-windows-x64.zip)** · [Download SHA-256 checksum](https://github.com/ARTA-MA/Harvester/releases/download/v2.0.0/Harvester-2.0.0-windows-x64.zip.sha256)

[All releases](https://github.com/ARTA-MA/Harvester/releases) · [What changed in 2.0.0](CHANGELOG.md#harvester-200) · [Known issues](#known-issues-under-live-verification)

## Install or upgrade to 2.0.0

Save both files in the same folder. Open PowerShell in that folder and run the check below. Continue only if it returns `True`.

```powershell
$zip = 'Harvester-2.0.0-windows-x64.zip'
$expected = (Get-Content -LiteralPath "$zip.sha256" -Raw).Split(' ')[0]
(Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash -eq $expected
```

Close Harvester and extract the entire ZIP into a new writable folder. Keep `Harvester.exe` with the supplied model and runtime DLLs. The package also includes its image templates and fonts.

**Upgrading?** Copy `config.json` for your settings, `statistics.json` for lifetime totals and the `replays` folder for saved clips. If you use a custom config path, keep using it. The statistics and replay files live beside that config.

**Coming from a version before 1.9.9?** Check the pace under **Settings → Automation and limits → Attack click delay**. The delay includes time spent sending and checking each click. A value of 0 removes the fixed wait between troop and Totem placements. Harvester finds **Next** visually and removes the obsolete `regions.next` and `regions.next_client` fields on the next save.

## Get started

1. **Connect the game.** Open Clash of Clans in Google Play Games for PC, then run `Harvester.exe`. In **Settings**, select **Choose window** and pick the game. Open the list again to refresh it.
2. **Set your targets.** On **Home**, drag each slider in steps of 10,000 or click the amount to type an exact value. The sliders go up to 2,000,000. You can type a higher number.
3. **Choose a match rule.** Select **Either resource** if gold or elixir alone is enough. Select **Both resources** if you need both minimums met.
4. **Start a search.** For your first search, leave both automation switches off. Open an opponent’s base and select **Start search**. Harvester finds the **Next** button automatically.
5. **Control the session.** Use **Pause search** to take a break or **Stop** to edit your targets. With Harvester focused, **F6** pauses or resumes and **F7** stops. **Start again** resets the timer and skip count.

A fresh install starts in **Visible** mode with 2,000,000 gold, 2,000,000 elixir and a limit of 200 skips. Lower the targets to follow the walkthrough above.

**Optional automation.** Enable **Auto Attack** or **Auto Wall Upgrades** on Home to reveal its settings. Return to Home Village and select **Start session**. For wall upgrades alone, you can start as soon as you choose the game window.

## Dashboard and search behavior

| Tab | What you can do |
| --- | --- |
| **Home** | Choose Visible or Hidden, set loot thresholds, choose the attack type, enable attacks or wall upgrades, set the storage fill that triggers wall upgrades, and control the current session. |
| **Settings** | Choose the game window and OCR backend, test OCR, adjust attack speed, set timeouts and the skip budget, and choose whether Auto Attack accepts progress bases below your loot minimum. |
| **Statistics** | View lifetime gold, elixir, dark elixir, completed attacks and active runtime. |
| **Activity** | Review the session's readings, confirmed skips, matches, errors and pause reasons. |

Ctrl+1 through Ctrl+4 select the tabs. Tab and Shift+Tab move keyboard focus. On a focused threshold bar, Left and Right adjust one step, Home and End select the endpoints, and Enter opens the amount editor. Enter saves a valid amount and Escape cancels the edit. On Activity, Up and Down scroll the log, Home shows the newest entry and End shows the oldest.

Harvester follows **Windows Settings → Accessibility → Visual effects → Animation effects** by default. To choose a setting just for this copy, save `Harvester.motion.txt` beside `Harvester.exe` with the single word `full` or `reduced`, then restart Harvester. Set it to `system` or remove the file to follow Windows again. Reduced motion keeps focus rings, pressed states and match indicators visible.

**Clicking after Alt+Tab.** Harvester checks focus before each matchmaking attempt. It can tap an uncovered Battle, Find a Match, Attack!, or Next button using Windows touch. If the button stays visible, Harvester checks the screen again before trying another click. It restores the pointer after a foreground tap if the game still has focus and you have left the pointer in place. Background clicks go directly to the selected game window. While you hold Alt+Tab, Harvester sends clicks and camera drags directly to that same window and checks the result. When you release Alt into the game, foreground input becomes available again.

**Auto Attack.** Enable **Auto Attack** on Home and choose an attack type. Harvester opens matchmaking, checks your loot rule and verifies deployment on a qualifying opponent. **Settings → Automation and limits → Attack progress bases** is on by default. It allows Auto Attack to deploy on a verified progress layout even when the loot is below your threshold. Turn it off to require your loot rule for every attack. Loot-only search continues to use your configured minimum.

- **Single Edge** places recognized troop stacks along one visible deployment boundary. After the battle, Harvester returns to the village and pauses. **Resume search** starts another search.
- **Around the Base** divides troops between the two halves of the perimeter. With 23 troops, 12 go to the upper-right half and 11 to the lower-left. Harvester verifies each half separately. After the battle it returns home and resumes matchmaking.

**Squads.** Both attack types recognize all 12 squad portraits. These include Archers with Barbarians, Wall Breakers, Balloons, Hog Riders, Healers, Dragon with Dragon Rider, Giant with Wizard, Minions, Golem with Witch, Miners, P.E.K.K.A with Electro Titan, and Baby Dragons. Each squad needs a readable positive stack count on the battle bar.

**Scouting and deployment.** Around the Base sets the zoom before deployment. After a scouting pan, Harvester checks the opponent name and the settled map on the same frame. If the name changes or stays unreadable before the first drop, it can discard the survey and recheck the opponent and loot once without spending a skip. During deployment it pans only when needed, filters out shoreline water and redistributes placements over the remaining land.

**Support.** Around the Base casts Totems 36% of the way from the troop line toward the base center. If a Totem is selected during a pan, Harvester tries to start the drag on the gold icon. Activity reports a single spell spent during a pan only after a second reading confirms the change. Harvester recognizes standard and Hero Potion badges. It places heroes, sends the first ability taps and deploys the siege machine. In both attack types, Harvester keeps checking each deployed hero until the battle ends. When a grey portrait returns to sustained color and the health bar is visible, Harvester taps the ability again. The same rule applies to every hero, with no fixed limit on recharges. The siege card receives at most one selection and one ground placement per battle, including after a pause.

**Hidden deployment border.** During Around the Base scouting, Harvester looks for the upper-right gold icon when it cannot see a red deployment line. It taps the icon, rechecks the troop count, and looks for the border on fresh frames. If the camera reaches its survey limit with missing sides or unusable routes, Harvester checks the opponent, visible Next button and troop count again. A verified, unstarted opponent can be skipped even when only part of the border appeared. This uses the normal skip budget.

**Attack speed.** In **Settings → Automation and limits → Attack click delay**, enter **0** for immediate troop and Totem placements or **1–5,000 ms** for a minimum interval between click starts. Both attack types use this setting. With 250 ms selected, 85 ms of delivery and verification leaves 165 ms to wait. Slower checks can extend the interval.

Uncovered foreground targets can receive simultaneous Windows touch contacts. Harvester reads the stack after each burst or paced drop, retries the outstanding count and can switch to individual taps or held presses. Activity shows the number of taps submitted and the change in the stack. Hero abilities use a held click. A card that stays ready can receive up to two retries. Each confirmed recharge starts a fresh set of attempts.

**Auto Wall Upgrades.** Set **Wall trigger** on Home. The default is 90% full. Use the Gold filter and sort the Build list by lowest cost.

1. Harvester waits for the village storage display or the Build list. When either storage reaches the threshold, it starts a spending round in **Buildings & Heroes**. With both automations enabled, it checks walls before the first attack from Home Village and after each return.
2. Harvester can use both currencies even after their fill drops below the trigger. If both upgrade buttons are affordable, it uses the larger balance. It filters reflections from the storage bars and rechecks a changed balance after selecting a wall. It verifies the confirmation currency, price and final debit before counting an upgrade.
3. When neither balance covers the first visible wall, Harvester checks that wall for the shortage prompt, dismisses it and closes any underlying confirmation. It also dismisses busy-builder gem offers and tries other eligible walls. At the end of the round it returns to the village and zooms out before matchmaking.

## Gameplay error replays

Turn on **Settings → Instant Replay** to buffer the last 30 seconds. The dashboard starts buffering when a game window is selected, including before a search and while paused. A gameplay failure that pauses or stops automation saves a ZIP under `replays` beside your active configuration. A normal match, skip limit, manual stop, or recovered retry keeps the buffer rolling. Turn the switch off to release it.

Once the replays folder exists, use **Activity → Open replays folder** to find the ZIP. Share `replay.mp4` and `events.jsonl` together. The video shows a clean game view, a second view with Harvester’s inputs, and the Activity tab. Green markers indicate delivered inputs and amber markers indicate failed attempts. The log gives clip-relative milliseconds, coordinates in the original window, the playable rectangle, settings and the error. A failure during the first 30 seconds saves the footage available.

The Rust recorder uses a local FFmpeg executable for capture and codecs. Use a full Windows build with `gfxcapture` and libass, such as the tested 8.1.2 build, on PATH or beside Harvester.exe. On Windows, `winget install --id Gyan.FFmpeg -e` installs the full build. Activity identifies the active capture method and encoder. Windows Graphics Capture feeds GPU textures to a hardware encoder when supported. Hidden windows use PrintWindow and can still use hardware encoding. Software encoding is available as a fallback. Encoding the wide, labeled video runs only after a failure.

## Lifetime statistics

Before returning home, Auto Attack reads the resources under “You got” and any visible league bonus. Two matching readings are required. If the amounts remain unreadable, the attack count still increases and Activity records the missing loot. Totals are stored in `statistics.json` beside your configuration. Active runtime excludes pauses. A retry on the same result counts the battle once. Clearing Activity preserves lifetime totals.

For example, 465,656 gold under **You got** plus a 288,000 gold league bonus adds **753,656 gold**. The **Gold available** and **Elixir available** readings on Home show what you could win.

## Scouting and window behavior

**Reading loot.** Harvester captures the game window, normalizes the frame to 1080 pixels high, and locates the coin and elixir-drop icons. Harvester starts accepting readings after the loot panel and Next button have been visible together for 250 ms. A disappearing control restarts that check. The bundled PP-OCRv3 model reads raw, thresholded, color-filtered and narrow digit crops. Three agreeing gold/elixir pairs trigger the decision. While the clouds cover the icons, capture polling is bounded to about 60 Hz. The loot detection timeout still applies during the reveal.

**Confirming Next.** Harvester locates the label and checks both the button and loot on a fresh capture before pressing. In the foreground it can restore focus to the game surface and click the orange body if visible, or use the label. If the same opponent remains, it checks again before trying touch or a window-directed click. It waits for you to release a manual click in the game.

A skip requires a cloud transition or three agreeing readings from a different verified opponent. Losing sight of Next while loot remains visible restarts the check. Activity reports whether the panel was missing, Next was unconfirmed or the loot readings were unstable.

**Other stops.** In Settings, **Loot detection timeout** controls how long Harvester waits for readable gold and elixir. It defaults to 20 seconds. A match or the skip limit pauses the search. If the game window closes, reopen the game and select its window again in Settings. With **Auto Attack** and **Attack progress bases** enabled, Harvester checks repeating collector layouts and densely packed wall grids across three captures of the same opponent before overriding the loot rule.

**Virtual desktops.** Visible mode leaves the game where it is. In Hidden mode, start from a desktop other than Desktop 2. Harvester moves only the selected game to Desktop 2 while searching. The dashboard stays on its original desktop, where you can pause or stop the session. When the search pauses, finds a match or stops, Harvester returns the game to its starting desktop. Explorer's desktop interfaces and permission levels vary by Windows build.

## Known issues under live verification

| Report | What to capture if it happens in 2.0.0 |
| --- | --- |
| [Wall upgrades end with affordable walls remaining (#2)](https://github.com/ARTA-MA/Harvester/issues/2) | One successful upgrade with a free builder, the next wall price, both balances and the final Activity entry. |
| [Next stays on the same opponent (#1)](https://github.com/ARTA-MA/Harvester/issues/1) | The first successful skip, the next opponent, window focus and the Activity entry after the retry. Include the moment the game gains focus. |
| [An ordinary layout triggers the progress-base override (#3)](https://github.com/ARTA-MA/Harvester/issues/3) | The scouting screen, configured loot rule and the Activity entry recording the override. |

## Settings, runtime and CLI

The installed app reads and saves `config.json` next to the executable. For development, copy the repository’s `config.example.json` to a local `config.json` to start with the release settings. Git ignores that local file. `--config FILE` or `COC_CONFIG_PATH` selects a different settings file. Normal edits preserve other custom fields. The legacy settle, stability-span and minimum-skip timing fields are still readable and no longer impose extra waits.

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
.\scripts\verify-package.ps1 -Package .\dist\Harvester-2.0.0-windows-x64.zip -Gpu
```

Omit `-Gpu` on a CPU-only machine. Pass the core run's `result.json` to the packager via `-CoreReport` to bind the package to that tested executable and source. The packager writes an extracted folder, deterministic ZIP and SHA-256 sidecar under `dist`. Verification checks the extracted files, embedded fonts, command-line entry points and dashboard. It compares the packaged OCR readings directly with the reference labels and records GPU provider events when requested. Machine-local evidence goes in the ignored `verification` directory.

For a visual check, set `HARVESTER_UI_CAPTURE_DIR` to an empty folder and run `cargo test --locked --bin harvester render_refined_screens`. The test renders 18 dashboard states at 1× and 2× using sample data and temporary settings.

The full Rust suite needs the private captures described below. For the added 1.9.9 cases, place `classic-shore.png`, `emoji-scout.png`, `scout-name-before-pan.png`, `scout-name-after-pan.png` and `support/potion-roster.png` under `tests/fixtures/home/attack/`, and `wall-gold-debits.png` under `tests/fixtures/walls/`. See the [1.9.9 verification results](CHANGELOG.md#package-comparison-and-verification) for that version’s coverage and exclusions.

The 2.0.0 squad test uses `tests/fixtures/home/attack/squads.png`. The hero tests use five images in `tests/fixtures/home/attack/support/` — `ability-scout.png`, `ability-ready.png`, `ability-faded.png`, `ability-flash.png` and `false-hero.png`. Test fixtures are separate from the application download.

The Rust suite covers settings compatibility, four-way OCR voting, 14 bit-exact preprocessing tensors, detection timeouts and window-relative input coordinates. Windows fixtures exercise targeted mouse delivery, first-run window selection and dashboard controls. Acceptance of targeted input by a particular live game build requires testing with that game.

## Source and acknowledgments

The Rust source is distributed under the [MIT license](LICENSE). The app uses native Windows capture, input, virtual desktop and graphics APIs. It requires no Python or OpenCV installation. Full game screenshots are private developer fixtures. Normal gameplay and the CPU self-test work without them. To run screenshot-based developer checks, supply the original labeled captures privately in `tests/fixtures/screenshots`. For a packaged executable or `verify-package.ps1`, set `HARVESTER_TEST_FIXTURES` to the private fixture directory containing `ground_truth.csv` and `screenshots`. The verifier defaults to `tests/fixtures` and checks the results against the labels in the checkout.

- **OCR model.** The supplied PaddleOCR PP-OCRv3 recognition model retains its embedded character dictionary. Its SHA-256 is `897a3ededb38fee0dae2c1ccee38241f37df202c9509e3abca02e9217c5ee615`. Its original conversion history was not recorded. The upstream license text is in `notices/paddleocr/LICENSE`.
- **Inference runtime.** The two x64 Microsoft ONNX Runtime DirectML 1.24.4 DLLs use C API 24. Their original license and full third-party notices accompany them in `assets/runtime`. CPU inference works without loading DirectML on the tested host.
- **Image arithmetic.** The Rust resize and preprocessing implementation was compared with OpenCV reference outputs. The retained upstream notice is in `notices/opencv/LICENSE`.
- The dashboard embeds four weights of **Inter** (Medium, SemiBold, Bold and ExtraBold) under the [SIL Open Font License](notices/fonts/inter/OFL.txt). It uses **Phosphor Icons** under the [MIT license](notices/phosphor/LICENSE.txt). The application icon was supplied from the Windows Harvest Bot executable. The icon, model and game imagery retain their respective ownership.
- **Rust dependencies.** `Cargo.lock` pins the dependency graph. The binary package includes a dependency inventory and upstream license texts in `notices`.

Harvester is an independent project and is unaffiliated with Supercell, Google, Microsoft and the upstream asset authors.
