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

This release includes the fixes from the 1.1.1 and 1.1.2 test builds. Existing configuration files retain their window calibration and settings.

- **Wall upgrades.** The storage threshold starts a spending round. Harvester continues with eligible walls while either balance can pay, verifies each debit, and dismisses recognized gem offers before trying the other currency. A third OCR pass isolates white digits when gold or elixir readings disagree.
- **Attack speed.** Set **Settings → Attack speed (click delay)** to 0–5,000 ms. Both attack types share the value. At 250 ms, individual deployment clicks are spaced at least a quarter of a second apart.
- **Heroes and perimeter deployment.** Each hero ability gets its own bounded retry. An unresolved ability is recorded in Activity and deployment continues. Around the Base can redistribute drops across verified positions on the same side when part of that side is obscured.
- **Window focus and Next.** Capture refreshes on foreground changes and yields to manual clicks. An ignored foreground Next touch now triggers another check of the opponent before a held, window-directed click.
- **Progress bases.** With Auto Attack enabled, **Attack progress bases (ignore loot minimums)** deploys on verified repeating collector layouts or dense wall grids. Harvester verifies the same opponent across three captures before overriding the loot rule.
- **Verification.** The portable replay suite passed 78 checks. The recorded wall case produced 23,803,841 gold, 1,878,956 elixir and a 4,000,000 price. All three reported progress layouts were recognized, all 24 ordinary layouts were rejected, and the OCR readings matched all 48 labeled loot values. The three open issues in the README describe the remaining live checks.

# Harvester 1.1.2 (test build)

- Wall balance checks can resolve disagreements between the color and monochrome readings by isolating the white digits. Errors identify the affected currency.
- Settings now includes **Attack speed (click delay)** and **Attack progress bases (ignore loot minimums)**. The Attack tab shares the same saved delay.
- Progress detection also recognizes dense isometric wall grids, including mixed wall levels, and confirms them on the same opponent across three captures.
- Next now tries foreground touch once, rechecks the opponent, and can fall back to a held, window-directed click. Background clicks hold the button long enough to span an emulator frame.

# Harvester 1.1.1

- Wall upgrades recognize translucent storage bars, check before first matchmaking, dismiss recognized gem offers, and reconcile an interrupted purchase before selecting the next currency.
- The Attack tab adds a saved delay between deployment clicks for both attack types. Hero ability retries run independently for each card.
- Focus changes refresh the capture. Next, wall actions, and battle gestures can use touch while the game is in the foreground and targeted messages while it is covered or in the background.
- Manual clicks defer game input until release. A recoverable interruption on the same game state gets another attempt.
- With Auto Attack enabled, a verified progress layout overrides the minimum loot. Detection checks for repeated collector spacing across three captures.
- Around the Base redistributes placements across verified sites on the same half when scenery obscures part of a section.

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
