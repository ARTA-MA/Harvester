# Harvester 2.0.1

Released December 22, 2026 for Windows 11 x64. [Download the ZIP](https://github.com/ARTA-MA/Harvester/releases/download/v2.0.1/Harvester-2.0.1-windows-x64.zip) · [Verify the download](docs/reference.md#verify-the-download) · [Compare the source](https://github.com/ARTA-MA/Harvester/compare/v2.0.0...v2.0.1)

**Dashboard animations stay on by default.** Tab changes, button feedback, the amount editor, session controls and match checks keep their usual timing even when Windows animations are off. Harvester leaves your Windows settings unchanged. The dashboard header now shows **v2.0.1**. The command line and Windows file properties report the same version.

**Upgrading from 2.0.0?** Close Harvester, extract the full ZIP into a new writable folder and copy `config.json`, `statistics.json` and `replays` from your previous installation. Run `Harvester.exe` from the new folder. For full motion, leave out `Harvester.motion.txt`. To follow Windows as in 2.0.0, save `system` in that file beside the executable. Use `reduced` for immediate transitions. [See all motion settings](docs/reference.md#dashboard-motion).

## Other changes in 2.0.1

- **Local preferences.** Git ignores `Harvester.motion.txt` in the checkout root. The packager leaves personal motion preferences out of the ZIP.
- **Assets and packaging.** Removed the unused Outfit SemiBold and Russo One Regular fonts, their two license files and the retired JPEG demo poster. The package keeps the Inter license for all four embedded weights.
- **Documentation.** The [search preview](README.md#harvester), [full walkthrough](docs/ui-2.0.md#follow-the-search-in-the-demo) and [six dashboard screenshots](README.md#dashboard-guide) show how to find a match. The [reference](docs/reference.md) covers setup, automation, verification and packaging.
- **Source cleanup.** Normalized line endings in `build-inputs.ps1`, `package-release.ps1`, `verify-gui.ps1`, `verify-package.ps1`, `src/home/attack/camera.rs` and the Windows resource and manifest files.
- **Tests.** Added checks that only `system` reads the Windows animation preference and that a Windows settings change leaves the default editor transition in progress.

**Verification.** The Windows release build, formatting and Clippy passed. All 45 dashboard tests passed, and the packaged dashboard passed interaction checks with no preference file and with each of the three modes. The full Rust run had 163 passes, 11 failures due to missing private images and two ignored tests. The packaged CPU self-test read all three samples correctly. The [private screenshot regression](docs/reference.md#build-test-and-package) could not finish without the complete set of 24 captures.

# Harvester 2.0.0

**Windows 11 x64** · [Search preview](README.md#harvester) · [Full walkthrough](docs/ui-2.0.md#follow-the-search-in-the-demo) · [Dashboard screenshots](README.md#dashboard-guide)

The redesigned dashboard shows why a search paused. **Home** keeps available gold and elixir, active time and confirmed skips together. When a base qualifies, **Match found** marks each minimum it met. Select **View activity** to review the readings or **Resume search** to check the current base again. Both demos show the Windows app reading loot from a simulated game window.

## Dashboard changes since 1.9.9

- **Set up a search.** On first launch, select **Choose window** in Settings. On Home, drag the gold and elixir sliders or select an amount to enter an exact value. The editor explains invalid entries and enables **Save** once the value is valid.
- **Control a session.** Enabling Auto Attack reveals the attack type. Enabling Auto Wall Upgrades reveals the wall trigger. Use **Start search** for loot alone or **Start session** from Home Village with automation enabled. **Stop** leaves the last readings visible and offers **Start again**.
- **Find settings and results.** Settings groups controls under **Game and capture** and **Automation and limits**. Activity pairs gold and elixir readings on a timeline and highlights matches. Statistics separates lifetime resource totals from attack count and active runtime.
- **Adjust motion.** The editor, session controls and match checks follow the Windows animation setting. To override it, save `full` or `reduced` in `Harvester.motion.txt` beside the executable and restart. Keyboard focus, pressed buttons and match confirmations remain visible with reduced motion.

## Auto Attack

- Single Edge and Around the Base monitor deployed heroes until the battle ends. After a portrait fades, sustained color and a visible health bar signal a recharge. Brief flashes are ignored. Each confirmed recharge allows a new ability attempt and up to two retries.
- Harvester filters out troop counts beneath the Boost Heroes banner that could look like hero slots. Resuming Single Edge after deployment returns directly to battle monitoring.
- Eleven new portraits bring recognition to 12 squad cards, including the existing Archer and Barbarian trio. Both attack types check the artwork and require a readable, positive stack count.

## Upgrading from 1.9.9

Close Harvester, extract the full ZIP into a new writable folder and copy `config.json`, `statistics.json` and `replays` to keep your settings, totals and clips. If you use a custom config path, keep using it. See the [installation and checksum instructions](README.md#install-or-upgrade-to-201) and [known issues under live verification](docs/reference.md#known-issues-under-live-verification).

# Harvester 1.9.9

Released December 13, 2026 for Windows 11 x64. [Download the release](https://github.com/ARTA-MA/Harvester/releases/tag/v1.9.9) · [Compare the source](https://github.com/ARTA-MA/Harvester/compare/v1.9.5...v1.9.9)

This cumulative update covers the changes since [1.9.5](https://github.com/ARTA-MA/Harvester/releases/tag/v1.9.5). There were no published tags for 1.9.6, 1.9.7 or 1.9.8. Your existing settings still work. **Check your attack delay after upgrading** because the same value can produce faster placements.

## Attack speed and missed placements

Both Single Edge and Around the Base use **Settings → Attack speed (click delay)**. The setting still accepts 0–5,000 ms and defaults to 0.

| Setting | 1.9.5 | 1.9.9 |
| --- | --- | --- |
| 0 ms | Enforced a 14 ms minimum gap around separate placement contacts. | Removes that fixed wait for troops and Totems. Uncovered foreground targets can receive simultaneous touch contacts. Other targets can receive quick individual taps. |
| 1–5,000 ms | Started measuring the delay after the previous press finished. | Measures from the start of one click to the start of the next. Delivery and verification count toward the interval, including across batches. |

With a 250 ms interval, if delivery and verification take 85 ms, the remaining wait is 165 ms. If they take 400 ms, there is no extra wait. Checking the screen, selecting a card and moving the camera still take time.

- Harvester reads the remaining stack after each burst or individual paced drop. If a burst of ten spends six, it retries the four outstanding placements. A partial burst switches subsequent drops to individual taps. A burst that spends nothing, or individual taps that still miss, can trigger held presses.
- When a troop count stays unchanged, Harvester advances to other verified sites. It stops with the stack count and site count if the route continues to fail. Around the Base keeps the full route available when resuming partway through a wave and preserves the allocation for each half.
- Activity shows how many taps Harvester submitted, how long submission took and how the stack changed. Use the before and after counts to tell how many placements the game accepted.

## Matchmaking, Next and Alt+Tab

- **Battle**, **Find a Match** and **Attack!** can use Windows touch when the game is in front and the button is uncovered. If the same button remains in place after 2.5 seconds, Harvester can retry it once. A touch attempt can be followed by a mouse click.
- **Next** now has two target points. A foreground mouse click uses a verified orange patch on the button, falling back to the label. Touch and window-directed clicks use the label. Harvester checks focus immediately before each attempt and can switch to touch or window input if the game ignores a click.
- With Alt held, clicks and camera drags go to the selected game window. After Alt+Tab, Harvester can restore focus to the game surface when the Play Games host has focus. It checks for manual pointer input and restores the cursor only if the game still has focus and the pointer remains at the target. Background taps refresh the hover position and ordinary taps briefly hold the button down.
- If **Next** disappears while the loot panel stays visible, Harvester resets its reading and waits for confirmation. That disappearance alone does not count as a skip. Activity distinguishes an unconfirmed Next button from a missing panel or unstable loot values. All three use the configured scouting timeout.

## Loot and opponent recognition

- Harvester ranks candidate gold and elixir icons by their position in the Available Loot panel and their vertical alignment. This helps when larger yellow and purple scenery appears below the panel. It clips number crops to the captured frame and discards empty crops.
- Name matching uses a narrower strip to exclude clan text. It handles small shifts, dim overlays, short or faint lettering over changing scenery and names made of colored symbols or emoji.
- During an Around the Base scouting pan, the map and the qualifying name must agree on the same settled frame. If the name changes or remains unreadable while scouting controls are still visible, Harvester can discard the survey and check the opponent and loot again once. It restores the previous skip count. This recovery is disabled once deployment starts or a placement is pending. A confirmed skip makes another recheck available.

## Camera, Totems and heroes

- Camera checks now allow up to 18 samples for slow movement to settle, twice the previous limit. Around the Base checks the direction of a pan against the saved terrain and uses the measured movement to adjust the next drag. It sets zoom during scouting and uses drags to return to saved views during deployment.
- Shoreline detection excludes water from boundary candidates and projected troop and support positions. At least half the planned sites must be visible clear of the game controls. Harvester redistributes placements across the remaining land and stops if every visible site is in the water.
- If a partially spent Totem is selected, Harvester tries to start the drag on the gold icon to reduce accidental casts. It can account for one cast during the pan only when the same card and count are confirmed again and no cast was pending. Activity reports the remaining count. Unexpected changes still stop deployment.
- Hero recognition now accepts the magenta level badge shown by a Hero Potion as well as the standard dark badge. A missed hero placement uses a regular tap and a fresh check of the card.

## Wall upgrades

- On return to Home Village, Harvester waits for the storage display or the open Build list before checking the trigger. The image used to recognize a selected wall has been updated.
- Balance recognition follows the dark outlines around white digits to separate leading digits from reflections and scenery behind translucent storage bars. It tries a cleaned image and checks for agreement between two digit masks before falling back to the original readings.
- If the balance changes while selecting a wall, Harvester waits 150 ms and checks again if the wall is still selected. A persistent mismatch stops the round and reports both readings. The confirmation price, currency and debit checks from 1.9.5 remain in place.
- At the end of a spending round, Harvester returns to the village and zooms out before matchmaking. This also applies when builders are busy, the eligible button is unreadable or no affordable wall remains.

## Replays and compatibility

- Instant Replay uses the dashboard’s loaded fonts when drawing Activity panels. Repeated exports now share the same drawing resources, with a regression test comparing six exports against the dashboard image.
- The default configuration, command-line options, OCR model, ONNX Runtime 1.24.4 DLLs and Rust dependency versions are unchanged. The Cargo package and Windows file, product and manifest versions now identify 1.9.9.
- Close Harvester and extract the entire ZIP into a new writable folder. Copy `config.json`, `statistics.json` and `replays` from your previous installation to keep settings, totals and clips. If you use a custom config path, keep using it.

## Package comparison and verification

Both Windows archives have 155 entries and record 144 source inputs. Of those inputs, 36 changed. Six files differ inside the ZIPs.

| Files | What changed |
| --- | --- |
| `Harvester.exe` | The Windows executable includes the updated behavior and wall selection image. |
| `README.md`, `CHANGELOG.md` | The ZIP contains the original build-time notes. This page expands them. |
| `RELEASE_MANIFEST.json`, `SOURCE_IDENTITY.json` | The manifests record the new version, payload hashes and build inputs. |
| `notices/rust-dependencies.json` | File formatting changed. The parsed inventory contains the same 67 entries. |

| Archive | Bytes | SHA-256 |
| --- | ---: | --- |
| [1.9.5](https://github.com/ARTA-MA/Harvester/releases/download/v1.9.5/Harvester-1.9.5-windows-x64.zip) | 19,168,464 | `d78b7e879706f25d28ad005b38f07a94f71f96f88a28ede6e53e7b08f9de4402` |
| [1.9.9](https://github.com/ARTA-MA/Harvester/releases/download/v1.9.9/Harvester-1.9.9-windows-x64.zip) | 19,358,209 | `dffe9752a4d776ae095184195a80404e6da83abe309fc14c4cde392006d58c47` |

- Both archives passed their SHA-256 and payload manifest checks. All 144 inputs in the 1.9.9 source manifest matched the build snapshot. Git can normalize line endings in a checkout.
- The extracted 1.9.9 executable passed three CPU self-tests. CPU, DirectML and Automatic each read all 48 expected values across 24 labeled images. The package verification report for this ZIP also passed its dashboard, platform and command-line checks.
- Rust formatting and Clippy passed. The test run with available developer fixtures reported **125 passed and 0 failed**. Two interactive tests were ignored by default. Two tests for a settled pan and a short name in a restored window were excluded because the before and after images were unavailable. Some cases depend on private screenshots.

**Live verification remains open** for [Next staying on the same opponent (#1)](https://github.com/ARTA-MA/Harvester/issues/1) and [a wall round stopping while another wall is affordable (#2)](https://github.com/ARTA-MA/Harvester/issues/2). See [what to capture](https://github.com/ARTA-MA/Harvester/blob/v1.9.9/docs/reference.md#known-issues-under-live-verification) if either occurs.

# Harvester 1.9.5

- Scouting waits for the loot and Next button to settle, then verifies them again before skipping. A corrected loot reading on the same opponent preserves the skip count.
- Focus changes during scouting trigger a fresh input check. After a battle, Harvester retries a visible Return Home button and records the rewards once.
- Around the Base can tap the gold icon to reveal a hidden deployment border. If the route is still incomplete, Harvester checks the opponent and troop count before using the normal skip budget.
- Wall upgrades use the minimum-cost list entry and both wallets once the configured storage threshold is reached. The small hammer opens the dialog. Harvester verifies the full price and currency there, checks the exact debit after confirming, and closes gem offers.

Download the [Windows x64 release](https://github.com/ARTA-MA/Harvester/releases/tag/v1.9.5). Extract the ZIP to a writable folder and copy your previous `config.json` and `statistics.json` to keep your settings and totals.

# Harvester 1.9.0

Released December 2, 2026. [Compare with 1.1.7](https://github.com/ARTA-MA/Harvester/compare/v1.1.7...v1.9.0).

## Gameplay error replays

- The optional Instant Replay setting continuously buffers gameplay after a game window is selected. When automation pauses or stops on a gameplay failure, Harvester saves a ZIP containing a video replay and events log beside the active configuration.
- The video pairs a clean game view with an input and Activity overlay. The event log records timestamps, input coordinates, the playable window area, settings and the failure reason. Encoding starts only when a failure needs a saved replay.
- A full Windows FFmpeg build with gfxcapture, libass and H.264 support is required. Windows Graphics Capture can use a hardware encoder when supported; hidden windows use PrintWindow, and software encoding is the fallback.

## Around the Base camera recovery

- Camera movement is registered against stable battlefield landmarks. The deployment map is saved separately for both perimeter views, and Harvester checks that a pan settled in the requested direction before placing troops and support.
- Added recorded-view coverage for both pan directions and return-to-scout movement.

## Live verification

Issues [#1](https://github.com/ARTA-MA/Harvester/issues/1), [#2](https://github.com/ARTA-MA/Harvester/issues/2), and [#3](https://github.com/ARTA-MA/Harvester/issues/3) remain open: their reported Next retry, wall-upgrade early exit, and progress-base false-positive cases still need live confirmation.

## Build verification

- The release verification passed formatting, compilation checks, Clippy with warnings denied, 98 automated tests, dashboard and platform smoke checks, CPU OCR checks, and DirectML GPU regression with DirectML node execution confirmed.
- CPU and DirectML each matched all 48 labeled gold and elixir readings across 24 screenshots. The release build reported a stable source tree.
- The interactive replay integration test passed twice through a synthetic stuck-Next failure and verified saved video dimensions, timeline and input events using the GPU H.264 encoder. The Explorer virtual-desktop integration test remains skipped. A live multiplayer battle remains unverified.

---

# Harvester 1.1.7

Released November 30, 2026. [Compare with 1.1.5](https://github.com/ARTA-MA/Harvester/compare/v1.1.5...v1.1.7).

## Scouting and game input

- Choose the game window and start from Home. Harvester locates **Next** from its button image on each opponent. It pauses if it cannot locate the button on a readable opponent. The calibration tab, saved-coordinate fallback, and `--calibrate` command have been removed.
- Fixed clicks that Google Play Games silently ignored when its main `CROSVM_1` window owned input and the child `subWin` only rendered the game. Harvester uses the render bounds to locate the click and sends it to the input window. This applies to Battle, Next, and window-targeted deployments.

## Lifetime statistics

- **Statistics** replaces the Attack setup tab. It shows collected gold, elixir, and dark elixir, completed attacks, and active runtime. Pausing stops the lifetime runtime counter. The console menu also displays the saved totals.
- Before returning home, Auto Attack reads the **You got** rewards and any visible league bonus. Two matching reads are required. Retrying Return Home counts the battle once. If the rewards stay unreadable, Harvester records the completed attack and flags the missing loot.
- Totals are saved locally in `statistics.json` beside the active configuration. Starting a new session or clearing Activity preserves the totals. The image inspector now returns the base and bonus reward rows in `battle_rewards`.

## Troops, heroes, and siege

- **Around the Base** checks that each end of the perimeter is in view and confirms the troop count after each half. This fixes layouts where the camera stayed low and the entire stack could be spent in that view. With 23 troops, the planned split is 12 upper-right and 11 lower-left.
- The camera now prefers supported outer boundary segments over long rows inside a progress base and adjusts its drag to bring a clipped corner into view.
- Hero ability clicks are held long enough for the emulator to register them. A card that stays ready can receive up to two retries. A brief grey flash no longer marks the Warden’s ability as spent. The dashboard reports an unconfirmed ability in Activity and continues the battle.
- Siege selection and ground placement are tracked separately across pauses. Harvester selects the siege card at most once per battle, preventing an accidental second tap from releasing Clan Castle troops. It starts siege deployment after the first hero ability taps, before waiting for ability retries.
- The Statistics tab uses a three-bar icon. Attack click delay remains in Settings.

## Upgrading and verification

Close the previous dashboard, extract the full **Harvester-1.1.7-windows-x64.zip** into a writable folder, and copy over your `config.json`. If you already have a `statistics.json` from a test build, copy it over too. Old Next coordinates are ignored and removed on the next settings save. Lifetime totals begin with tracked sessions.

The release build passed 94 automated tests. The interactive virtual-desktop integration test was skipped. CPU and DirectML each matched all 48 labeled loot readings across 24 screenshots.

Recorded-frame tests cover upper-side placement, a Warden ability that stays ready, siege deployment during the retry, reward OCR with and without a bonus, and protection against counting a result twice. Windows fixtures exercise click routing and dashboard navigation. The Warden and perimeter fixes were verified by replay. A full live multiplayer battle on the release build remains unverified.

# Harvester 1.1.5

Existing configuration files retain their window calibration and settings.

- **Wall upgrades.** The storage threshold starts a spending round. Harvester continues with eligible walls while either balance can pay, verifies each debit, and dismisses recognized gem offers before trying the other currency. A third OCR pass isolates white digits when gold or elixir readings disagree.
- **Attack speed.** Set **Settings → Attack speed (click delay)** to 0–5,000 ms. Both attack types share the value. At 250 ms, individual deployment clicks are spaced at least a quarter of a second apart.
- **Heroes and perimeter deployment.** Each hero ability gets its own bounded retry. An unresolved ability is recorded in Activity and deployment continues. Around the Base can redistribute drops across verified positions on the same side when part of that side is obscured.
- **Window focus and Next.** Capture refreshes on foreground changes and yields to manual clicks. An ignored foreground Next touch now triggers another check of the opponent before a held, window-directed click.
- **Progress bases.** With Auto Attack enabled, **Attack progress bases (ignore loot minimums)** deploys on verified repeating collector layouts or dense wall grids. Harvester verifies the same opponent across three captures before overriding the loot rule.
- **Verification.** The portable replay suite passed 78 checks. The recorded wall case produced 23,803,841 gold, 1,878,956 elixir and a 4,000,000 price. All three reported progress layouts were recognized, all 24 ordinary layouts were rejected, and the OCR readings matched all 48 labeled loot values. The three open issues in the README describe the remaining live checks.

# Harvester 1.1.0

Changes since the [1.0.0 release](https://github.com/ARTA-MA/Harvester/releases/tag/v1.0.0).

## Wall scanning

- Harvester checks the visible Wall rows first, then scrolls down the Buildings & Heroes list. It recognizes the Suggested upgrades and Filtered headings. If the panel opened partway through the list, it checks earlier entries after exhausting the lower pages.
- Wall detection checks the start of each building name. This fixes a match inside “Grand Warden” that could open the hero upgrade dialog.

## Home Village automation

- **Auto Wall Upgrades** starts when either gold or elixir storage reaches the configured percentage (90% by default). It reads wall prices marked with a gold coin or a purple elixir drop, including the 2,000,000 and 3,000,000 elixir rows. If both currencies can pay, it spends from the larger balance. Each upgrade requires a matching confirmation price and an exact debit. A gem request pauses the session.
- **Auto Attack** adds two attack types. Single Edge deploys along one boundary and pauses after returning home. Around the Base splits troops across the perimeter, then deploys Totem spells, heroes, hero abilities and siege in order. It returns home and resumes matchmaking. Enable either automation independently in the Home tab.

## Search and input

- Loot detection pairs the gold and elixir icons by their alignment on the opponent HUD to handle bases with similarly colored scenery.
- Harvester locates the visible Next button when its position shifts and uses the saved calibration as a fallback. Around the Base can use touch on an uncovered game window or send taps directly to a background window. It checks the army counts before retrying missed drops.

## Upgrading from 1.0

Extract the Windows x64 ZIP into a fresh folder. To keep your loot thresholds, game-window selection and calibration, copy your previous installation’s `config.json` into that folder before opening **Harvester.exe**. Both Home Village automations default to off.
