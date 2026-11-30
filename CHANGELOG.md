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
