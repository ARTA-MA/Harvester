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
