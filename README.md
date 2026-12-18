# Harvester

Find a **Clash of Clans** base with enough gold and elixir. Harvester checks each opponent in Home Village, skips bases below your targets and pauses on a match.

## One skip, then a match · 11 seconds

![Harvester skips a base with 987,911 gold and pauses when the next base meets both targets.](https://github.com/ARTA-MA/Harvester/releases/download/v2.0.0/harvester-2.0-match-50fps.gif)

The first base has enough elixir but falls short of **1,250,000 gold**. With **Both resources** selected, Harvester waits for the second base.

## Set your targets and start searching · 33 seconds

![Use the slider for elixir, type an exact gold target, select Both resources and start a search.](https://github.com/ARTA-MA/Harvester/releases/download/v2.0.0/harvester-2.0-50fps.gif)

Both demos use a simulated game window. Watch at 60 FPS in MP4 format · [Quick demo](docs/media/harvester-2.0-match.mp4) · [Full walkthrough](docs/media/harvester-2.0.mp4)

## Install or upgrade to 2.0.0

**[Download for Windows 11 x64](https://github.com/ARTA-MA/Harvester/releases/download/v2.0.0/Harvester-2.0.0-windows-x64.zip)** · [SHA-256 checksum](https://github.com/ARTA-MA/Harvester/releases/download/v2.0.0/Harvester-2.0.0-windows-x64.zip.sha256) · [Release notes](CHANGELOG.md#harvester-200)

Requires Google Play Games for PC and the Microsoft Visual C++ x64 runtime.

> [!WARNING]
> Automated game input may put your account at risk under the game’s terms of service.

1. [Verify the ZIP](docs/reference.md#verify-the-download), then extract the entire archive into a new writable folder.
2. Open Clash of Clans and run `Harvester.exe`. In **Settings → Choose window**, select the game.
3. On **Home**, set your minimums. Choose **Either resource** if one target is enough or **Both resources** to require both.
4. Open an opponent’s base and select **Start search**. With Harvester focused, **F6** pauses or resumes and **F7** stops.

**Upgrading?** Close Harvester first. Copy `config.json`, `statistics.json` and `replays` from your previous installation to keep your settings, totals and clips.

[Dashboard guide](docs/ui-2.0.md) · [Automation and troubleshooting](docs/reference.md) · [Known issues](docs/reference.md#known-issues-under-live-verification) · [Build from source](docs/reference.md#build-test-and-package) · [MIT license](LICENSE)
