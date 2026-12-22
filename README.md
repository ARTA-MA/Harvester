# Harvester

Find a **Clash of Clans** base with enough gold and elixir. Harvester checks each opponent in Home Village, skips bases below your targets and pauses on a match.

## One skip, then a match · 11 seconds

![Harvester skips a base with 987,911 gold and pauses when the next base meets both targets.](https://raw.githubusercontent.com/ARTA-MA/Harvester/main/docs/media/harvester-2.0-match-50fps.gif)

The first base has enough elixir but falls short of **1,250,000 gold**. With **Both resources** selected, Harvester skips it and pauses on the next base.

## Set your targets and start searching · 33 seconds

![Use the slider for elixir, type an exact gold target, select Both resources and start a search.](https://raw.githubusercontent.com/ARTA-MA/Harvester/main/docs/media/harvester-2.0-50fps.gif)

Both demos and the [dashboard screenshots](#dashboard-guide) show 2.0.0 with a simulated game window. The new download shows **v2.0.1** in the title bar.

## Install or upgrade to 2.0.1

**[Download Harvester 2.0.1 for Windows 11 x64](https://github.com/ARTA-MA/Harvester/releases/download/v2.0.1/Harvester-2.0.1-windows-x64.zip)** · [SHA-256 checksum](https://github.com/ARTA-MA/Harvester/releases/download/v2.0.1/Harvester-2.0.1-windows-x64.zip.sha256) · [Release notes](CHANGELOG.md#harvester-201)

Requires Google Play Games for PC and the Microsoft Visual C++ x64 runtime.

> [!WARNING]
> Automated game input may put your account at risk under the game’s terms of service.

[Verify the ZIP](docs/reference.md#verify-the-download), then extract the entire archive into a new writable folder.

**Upgrading?** Close Harvester first. Copy `config.json`, `statistics.json` and `replays` from your previous installation to keep your settings, totals and clips.

**New in 2.0.1.** Dashboard animations stay on at their usual speed even when Windows animations are off. You can [reduce motion or follow Windows](docs/reference.md#dashboard-motion) for this installation.

## Dashboard guide

### 1. Connect the game

Open Clash of Clans in Google Play Games, then run `Harvester.exe`. In **Settings**, select **Choose window** and pick the game. **Home** shows **Ready to search** once connected.

<p>
  <a href="docs/images/ui-2.0/settings.png"><img src="docs/images/ui-2.0/settings.png" width="49%" alt="Settings with Choose window above the capture and automation controls."></a>
  <a href="media/dashboard.png"><img src="media/dashboard.png" width="49%" alt="Home shows Ready to search, two loot sliders and the Start search button."></a>
</p>

### 2. Set your targets and search

Drag a slider or click its number to enter an exact amount. To follow the demo, set **1,250,000 gold** and **1,000,000 elixir**. Select **Both resources** to require both targets, or **Either resource** if one is enough.

Open an opponent’s base and select **Start search**. A green check shows which targets the base met.

<p>
  <a href="docs/images/ui-2.0/editor.png"><img src="docs/images/ui-2.0/editor.png" width="49%" alt="Minimum gold editor with 1,250,000 entered and Save enabled."></a>
  <a href="media/scouting-session.png"><img src="media/scouting-session.png" width="49%" alt="Match found after one skip. Both resource amounts have green checks and the search is paused."></a>
</p>

### 3. Review the match

Select **View activity** to see why Harvester skipped a base or paused. **Statistics** tracks loot collected in attacks. A search alone adds active time without increasing those totals.

<p>
  <a href="docs/images/ui-2.0/activity.png"><img src="docs/images/ui-2.0/activity.png" width="49%" alt="Activity shows the loot readings for the skipped base and the match."></a>
  <a href="media/statistics.png"><img src="media/statistics.png" width="49%" alt="Statistics shows five seconds of active search time, zero attacks and no loot collected."></a>
</p>

## Quick reference

With Harvester focused, press **F6** to pause or resume and **F7** to stop. Use **Ctrl+1** through **Ctrl+4** to switch tabs.

[Dashboard settings](docs/ui-2.0.md#adjust-capture-and-automation) · [Automation](docs/reference.md#dashboard-and-search-behavior) · [Error replays](docs/reference.md#gameplay-error-replays) · [Known issues](docs/reference.md#known-issues-under-live-verification)

[Full reference](docs/reference.md) · [Build from source](docs/reference.md#build-test-and-package) · [MIT license](LICENSE)
