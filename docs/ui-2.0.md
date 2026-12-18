# Harvester 2.0.0 dashboard guide

[Full demo (MP4)](media/harvester-2.0.mp4) · [Automatic skip and match (MP4)](media/harvester-2.0-match.mp4) · [Install or upgrade](../README.md#install-or-upgrade-to-200)

The full demo follows a search from setting the minimums to stopping the session. The short clip shows why Harvester skips a base with over a million elixir. With **Both resources** selected, it also needs 1,250,000 gold.

In both videos and the screenshots, the Windows app reads sample loot panels from a simulated game window named **Recorded sample**. **Auto Attack** and **Auto Wall Upgrades** stay off.

## Choose the game window

1. Open Clash of Clans in Google Play Games for PC. Harvester opens **Settings** on first launch. Select **Choose window** and pick the game. If you opened the game late, open the list again to refresh it.
2. Choosing the window opens **Home**. With both automation switches off, the window name appears under **Ready to search**. Dashes mean Harvester has yet to read the loot. The numbers beside the sliders are your minimums.
3. Leave **Search mode** on **Visible** to keep the game in place. **Hidden** moves the game to Desktop 2 during a search and brings it back on pause, match or stop. Start Hidden mode from another desktop.

<p>
  <a href="images/ui-2.0/settings.png"><img src="images/ui-2.0/settings.png" width="384" alt="First launch in Settings, with Choose window above Instant Replay, OCR backend and Automation and limits."></a>
  <a href="../media/dashboard.png"><img src="../media/dashboard.png" width="384" alt="Home before the demo search, with Recorded sample selected, no loot readings and both automation switches off."></a>
</p>

## Follow the search in the demo

The demo starts at 1,000,000 gold and 800,000 elixir. A fresh Windows package starts at 2,000,000 for each.

1. Drag **Minimum elixir** to **1,000,000**. Both sliders move in steps of 10,000 from 0 to 2,000,000.
2. Select the number beside **Minimum gold**, enter **1,250,000** and choose **Save**. The editor accepts zero and positive whole numbers, even above the slider range. If an entry is invalid, the editor explains why and disables **Save**. **Cancel** keeps the previous amount.
3. Change **Match rule** from **Either resource** to **Both resources**. With an opponent’s base open, choose **Start search**. **Preparing search** appears while Harvester sets up loot detection. **Searching** shows active time and confirmed skips.

<p>
  <a href="images/ui-2.0/editor.png"><img src="images/ui-2.0/editor.png" width="384" alt="The Minimum gold editor with 1,250,000 entered and Save enabled."></a>
  <a href="../media/scouting-session.png"><img src="../media/scouting-session.png" width="384" alt="Match found after one skip. Both amounts have green check marks, the session is paused and Resume search and Stop are available."></a>
</p>

| Available loot | Gold | Elixir | Decision |
| --- | ---: | ---: | --- |
| First base | 987,911 | 1,034,500 | Only elixir qualifies. Harvester confirms one skip. |
| Second base | 2,530,513 | 1,537,584 | Both qualify. Harvester pauses on **Match found**. |

With **Either resource**, the first base would have qualified on elixir alone. On **Match found**, a green check marks each amount at or above its minimum.

**Pause search** keeps the session open and freezes the clock. **Resume search** checks the current base with the same settings, so the same base can match again. To change your minimums, select **Stop**. **Session stopped** keeps the last readings visible. **Start again** resets the readings, timer and skip count.

## Review a match and your totals

Select **View activity** on Home. **Activity** lists up to 150 events, newest first. Each timestamp measures time since the dashboard opened. At **01:44**, **Match found** appears directly above the readings that triggered it. **Clear log** removes the events and leaves lifetime totals intact.

The clock on **Home** counts only active session time. In the screenshots, **00:05** on Home accounts for the **5s** of lifetime **Active runtime** in **Statistics**. **Total attacks** and the amounts of gold, elixir and dark elixir collected all remain zero.

<p>
  <a href="images/ui-2.0/activity.png"><img src="images/ui-2.0/activity.png" width="384" alt="Activity shows Skipped base 1 at 01:42 and Match found at 01:44, each above its loot readings."></a>
  <a href="../media/statistics.png"><img src="../media/statistics.png" width="384" alt="Lifetime statistics show five seconds of active runtime, zero attacks and no gold, elixir or dark elixir collected."></a>
</p>

## Adjust capture and automation

After you select a window, **Settings** groups the controls into **Game and capture** and **Automation and limits**.

| Control | When to use it |
| --- | --- |
| **OCR backend** and **Test OCR** | Choose Automatic, CPU or DirectML GPU. Test OCR checks three bundled samples with that backend. |
| **Instant Replay** | Keep the last 30 seconds available for gameplay errors. Once the folder exists, select **Activity → Open replays folder**. See [replay setup](reference.md#gameplay-error-replays). |
| **Maximum skips** | Limit the number of bases Harvester can skip before pausing. The default is 200. |
| **Read stability timeout** | Set how long Harvester waits for three matching loot readings before retrying. The default is 2 seconds. |
| **Loot detection timeout** | Set the overall time available to find and read the loot panel and confirm Next. The default is 20 seconds. |

For a Home Village session, turn on either or both switches on **Home**, open your village and choose **Start session**.

- **Auto Attack** reveals **Single Edge** and **Around the Base**. Under **Settings → Automation and limits**, **Attack click delay** sets the minimum interval between troop and Totem placements. **Attack progress bases** is on by default. Turn it off to require your loot rule for every attack.
- **Auto Wall Upgrades** reveals **Wall trigger**. Enter a storage fill percentage from 1 to 100. The default of 90% starts a spending round when either storage reaches that level.

## What changed since 1.9.9

| In 1.9.9 | In 2.0.0 |
| --- | --- |
| **Current session** appeared below the controls. Unread loot showed as zero. | A summary at the top of Home shows dashes before the first reading. The clock excludes pauses. The match badge, checks and **View activity** explain a pause. |
| The sliders used abbreviated amounts such as 1.0M. Clicking an amount allowed exact entry. | Gold and elixir have distinct colors, full amounts and pencil icons. The editor checks entries as you type and confirms a successful save. |
| Attack type and wall trigger stayed visible with both switches off. | Each switch reveals its own options. The start button tells you whether you are starting a search or a Home Village session. |
| Activity showed a text log. Statistics listed five totals together. | Activity pairs readings on a timeline and highlights matches. Statistics groups the three resources separately from attacks and active time. |

## Keyboard and motion

With the dashboard focused, **F6** pauses or resumes a session and **F7** stops it. **Ctrl+1** through **Ctrl+4** open Home, Settings, Statistics and Activity in that order. **Tab** and **Shift+Tab** move focus.

- On a slider, **Left** and **Right** adjust one step. **Home** and **End** jump to the endpoints. **Enter** opens the editor. While typing, **Enter** saves a valid amount and **Escape** cancels.
- In Activity, **Up** and **Down** move through events. **Home** shows the newest event and **End** the oldest.

With animation enabled, the amount editor opens beside its field, the start button changes into session controls and the match checks appear in sequence. Harvester follows **Windows Settings → Accessibility → Visual effects → Animation effects**. For this installation only, save `Harvester.motion.txt` beside `Harvester.exe` with the single word `reduced` or `full` and restart. Reduced motion keeps focus rings, pressed states and match checks visible. Remove the file and restart to follow Windows again.

[Back to the README](../README.md) · [Release notes](../CHANGELOG.md#harvester-200)
