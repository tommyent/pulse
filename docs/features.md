# Features

## Usage rings

Usage refreshes every 2 minutes.

<p align="center">
  <a href="screenshots/usage-card.png"><img src="screenshots/usage-card.png" width="600" alt="Claude usage card beside the rail, showing live limits, reset times and two forecast lines"></a>
</p>

<p align="center">
  <a href="screenshots/rail-collapsed.png"><img src="screenshots/rail-collapsed.png" width="84" alt="Collapsed vertical rail with the provider and battery rings"></a>
  &nbsp;
  <a href="screenshots/rail-expanded.png"><img src="screenshots/rail-expanded.png" width="116" alt="Expanded vertical rail showing percentages left below each ring"></a>
</p>

Click the menu bar icon for usage. The toolbar has Refresh and Settings. Right-click the icon, or Control-click it, to show or minimize the rings, open Settings, see About Pulse, check for updates, or quit. Settings has a pane for each part of Pulse in its sidebar: Appearance, Accounts, Rings, Battery, Codex pet, Agents and Breaks. You can resize the Settings window. Switching panes keeps its size and position. Longer panes scroll beside the sidebar. **Launch at login**, under the sidebar's list, starts Pulse when you log in. Below **Launch at login**, the sidebar shows Pulse's version and, for a test build, its commit. Click the copy button beside the version to copy the version and build, the commit on a test build, and the macOS version for a bug report. **Check for Updates…** is at the foot of Settings as well as in the icon's right-click menu. If macOS refuses **Launch at login**, Settings shows its reason under the checkbox. In Rings, Battery and Breaks, controls that depend on a switch are dimmed while it's off, and in Accounts an account you've switched off reads **Off** and doesn't offer **Retry**. **About Pulse** in that menu shows the version and build, and adds the commit for test builds. **Settings → Appearance** has a **Mode**, **Auto** (following the Mac's appearance as it changes), **Light** or **Dark**, and a **Light Look** and a **Dark Look**: Pulse draws the saved theme for each mode (in **Auto**, **Edit Light Look** / **Edit Dark Look** switches which look you are editing). Click **Browse** beside **Theme** to open the theme list. Clicking a theme or using the arrow keys updates the sample rail and card. **Use for Dark Look** (or **Use for Light Look**) saves the selection for that look; **Done** or **Escape** closes the list. Under the wallpaper thumbnail, **Adjust crop…** shows the part that fills the rail. Zoom in and drag the outline to frame a detail. **Rotate crop 90°** lets a vertical strip run along a horizontal rail, from top to left. The rail, its cards and the menu bar popover share the focus, zoom and rotation saved for each look. Each fits the picture to its own shape. The **Liquid**, **Glass** and **Frosted** finishes all show the picture sharply: Liquid uses clear glass, Glass uses regular glass with a light tint, and Frosted uses a stronger tint. A fine outline helps letters read where the picture crosses their brightness. Six of the built-in themes are **Glass** and **Gloss**, Pulse's own look on untinted dark Liquid Glass or an opaque dark surface, and **Flat**, a flat dark gray surface with no gloss and a thin even edge, all always dark and available for both looks; **Groove**, a sculpted dark look in which each ring's colour lies on the floor of a channel pressed into a raised slab, in muted colours, with the text embossed and the logos raised; **Groove White**, the same in white, with the colours deepened to read on white; and **Groove Black**, a white slab with each ring a black puck pressed into it, in Groove's dark colours. The other ten built-in themes are **Glacier**, **Orchard**, **Matcha Washi**, **Linen**, **Abyss**, **Forest Canopy**, **Velvet**, **Synthwave Chrome**, **Espresso Brass** and **Newsprint**. Glass and Gloss have a glossy highlight at the top left, except on the break screen and in Settings; Flat has no gloss and an even edge. The chosen look applies to the rail, cards, countdown, alerts, menu and Settings; other windows keep Pulse's dark. With the Mac's **Increase Contrast** accessibility setting on, Groove uses black or white text, no shade over the rings' colour, and the full account colours where the ring's floor is dark.

Themes are files: one self-contained JSON file per theme in `~/Library/Application Support/Pulse/Themes` (open the folder from the theme list's **More › Open Themes Folder**, or reveal a selected import with **More › Show … in Finder**), so a theme can be sent to someone or moved to another Mac. **Import…** in the theme list, or a `.json` file dropped on Appearance or the theme list, copies a theme in after the same checks as every file in the folder, selects it under **Imported**, and shows its preview (importing a file you already have selects that copy instead of adding another); **More › Export …** saves the selected theme as one file; **More › Move to Trash…** removes an imported theme. Pulse writes all 16 built-in themes there as examples, along with a guide, `AGENTS.md`, that describes every key, so a person or their AI can write a theme by copying one under a new name. The built-in themes keep their file names: a file of your own under one of them (such as `flat.json`, which the built-in Flat took in 0.7.0), or an edit to an example, is moved aside unchanged as `<name>.json.replaced-<time>`. Rename it to a name of its own ending in `.json` (choose **Use .json** when Finder asks) and it shows under **Imported**. **More › Create a Theme…** → **Copy Agent Prompt** puts one line on the clipboard for a coding agent: `Read "…/Pulse/Themes/AGENTS.md" and make a Pulse theme called <name>; save it as JSON in that folder.`, with the name typed beside it, if any. The button turns green and reads **✓ Copied** for two seconds, and VoiceOver says "Copied". Each file says which look it belongs in (light, dark, or any for both) and which format it's written in; a file made for a newer Pulse says so. Pulse reads the folder again when a file changes, and the theme in use redraws without a relaunch. A file that can't be used (a bad value, a key Pulse doesn't know, rings that don't fit, or a file that's too big) never draws: Pulse keeps that theme's last good version, or Glass or Gloss, writes the reasons to `<name>.error` beside it, and lists refused files behind a disclosure in the theme list until they're fixed. Click a ring for that account's windows and reset times; the card slides along the rail so its tail points at the ring.

The rings sit in a rail at a screen edge, small and without numbers until the pointer is over them; then they grow and show their percentages. Drag the rail to any edge and let go, or flick it toward one: it glides there. At the top and bottom the rings line up in a row, each with its percentage beside it, so the open rail only grows in length; at the sides each percentage sits under its ring. When the rail is in the way, push it into its own edge until the pointer stops at the edge of the screen, or goes into the menu bar or the Dock, and let go (a fast flick into that edge works too). It tucks away, leaving a thin sliver with a coloured tick for each ring, longer the fuller the ring. A limit near its end adds a red dot to the tick, and the tick turns red when that limit is the account's longest, usually its week. Click the sliver to bring the rail back to the same spot, or drag it out to any edge. **Minimize rings to edge** in the menu bar icon's right-click menu does the same, and a tucked rail stays tucked after a restart. **Settings → Rings → Peek when the pointer rests on the minimized rings**, off by default, slides the rail out while the pointer rests on the sliver. With Reduce Motion on, the rail moves without gliding.

Right-click the rail, or Control-click it, to choose how much of it shows, to pause or resume breaks while they're on, or to quit Pulse. **Settings → Rings → Rail view** has the same three choices:

- **Grow on hover**, the default, is the rail described above.
- **Always expanded** keeps the rings at their full size, with their numbers.
- **Only what needs me** keeps the agents ring on the rail and adds each other ring only while it needs you: the Plannotator Inbox while a thread waits on you, an account once one of its limits reaches 98%, the battery while it's low and not charging, the pet during a call, and the cup while a break counts down. Each one leaves once it's dealt with. The numbers show all the time, and pointing at the rail makes the rings that are there bigger without bringing in the rest. With the agents ring off, the first ring on the rail is the one that stays. Rings join and leave only while the pointer is off the rail and no card is open, so nothing moves just as you click it. The menu bar popover still lists every account.

Each ring's outer arc is the account's shortest limit, usually the 5-hour session, and the inner arc the next, usually the weekly limit. A per-model cap, such as Claude's weekly limit for one model or an Antigravity model's own limit, fills the gray disc behind the logo, rising as it's used. With only one general limit, the cap takes the inner arc instead and the disc is left for a second cap. When there are more caps than places, the ring shows the fullest. Models that share limits of their own get a ring of their own: Antigravity’s Gemini ring shows the Antigravity logo. The shared Claude and GPT ring shows both marks, and its usage card names both models. You can hide that ring in **Settings → Accounts**. Grok has one limit, its credits, so its ring has one arc and the card lists what each product used. When a window reaches 98%, the ring gets a red badge and Pulse shows an alert in the middle of the screen with the account, the window and when it resets. It comes again at 99% and at 100%, each once per reset period, and stays until you click **Dismiss**, so it can't slip by unseen; while it's open, a newer step just updates its numbers. **Show what's left** in Settings turns the rings, bars and percentages around: they show what's left and empty as you use them, and the disc falls instead of rising. Grok’s card and menu show a bar for each product, ordered by its share of the credits consumed this period, largest first. If Build accounts for 30 points of a 39%-used weekly allowance, it reads **77% of this week’s usage** with either display setting.

<p align="center"><a href="screenshots/antigravity-rings.png"><img src="screenshots/antigravity-rings.png" width="116" alt="Antigravity's Gemini and Claude/GPT pool rings, each showing 100% left"></a></p>

When the recent pace would use up a limit before it resets, its row on the card and in the menu bar popover adds a line such as "At this rate you hit the limit Sat 3 PM", and VoiceOver reads it. That's what the current rate works out to, not a prediction, so it goes away when use slows, and its time is rounded down. The pace is the rise in the used percent over the last 24 hours, or since Pulse first saw this limit period if that's more recent. The line waits for 10% used and 20 minutes of readings, and shows only from a live reading under 10 minutes old. Pulse starts the pace over when the reset time moves by 15 minutes or more, when the used percent falls by more than 5 points, and after a day without a reading. Rings, badges and alerts don't use it.

When a refresh fails, the ring dims and keeps its last numbers, and its card says when they're from and why. Once a window's reset time has passed, its old number is cleared so it never reads as current: the ring shows a dash (and drops any near-limit badge) and the card says "Reset since the last update", until the next refresh brings a new number. A reading older than 10 minutes without a newer refresh is also shown as stale. A window with no reset time keeps its last number. A provider that doesn't answer within 2 minutes counts as a failed refresh, so it can't hold up the others.

<p align="center"><a href="screenshots/all-accounts.png"><img src="screenshots/all-accounts.png" width="300" alt="Menu bar usage panel with Claude, Codex, Grok and Antigravity limits and forecast lines"></a></p>

## Battery

On a Mac with a battery, the last ring on the rail is the battery: at the bottom of a vertical rail, at the right end of a horizontal one. It's green, turns yellow at the low level and red at the critical level, and shows a bolt while the Mac is plugged in.

Click it for its card: the charge and whether it's charging, with the time until full or the time left; what the whole Mac is drawing, how much of it goes into the battery and the adapter's wattage; the battery's Maximum Capacity and condition as System Settings shows them; its cycle count; and whether Low Power Mode is on. It reads the numbers when it opens and the power every few seconds while it stays open.

<p align="center">
  <img src="screenshots/battery-card.png" width="448" alt="Battery card beside the rail showing 70% charge, time left, power draw, maximum capacity and cycles">
</p>

When the charge reaches either level, Pulse shows its own alert in the middle of the screen with the percentage and, when macOS has an estimate, the time left. It never uses Notification Center. The alert doesn't take the keyboard, ignores clicks for its first second, and stays until you click **Dismiss** or plug in; plugging in also stops its sound. Each level alerts once per discharge.

**Settings → Battery** sets both levels (20% and 10% by default), a sound for each, and whether it loops until you act. The sounds are macOS's alert sounds, anything in `~/Library/Sounds`, and audio files you add with **Import Sounds…**, which copies them into `~/Library/Application Support/Pulse/Sounds` and names the sounds it added or replaced. If `~/.config/pushover.env` holds `PUSHOVER_USER` and `PUSHOVER_TOKEN` (and optionally `PUSHOVER_DEVICE`) for [Pushover](https://pushover.net), a critical alert is also pushed to your phone; **Send Test Push** checks the setup.

To try the alerts without draining the battery, simulate a charge: `defaults write io.github.tommyent.pulse simulatedBattery "8 25"` is 8% with 25 minutes left, `"8 ac"` is plugged in, and `defaults delete io.github.tommyent.pulse simulatedBattery` returns to the real battery.

## Agents

### Usage command

Pulse bundles a command-line tool inside the app (`/Applications/Pulse.app/Contents/Helpers/pulse usage [--json]`) so coding agents can read plan usage, forecasts and sign-in health directly from Pulse without making network calls. It runs straight from inside the app, with or without Rex. Add this to your agents' instructions (`CLAUDE.md`, `AGENTS.md`), or open **Settings → Agents → Usage command** to copy it with your app's exact path and view example output:

```markdown
- Pulse reports plan usage for Claude, Codex, Grok and Antigravity: percent used, reset times, forecasts and sign-in health.
  Run '/Applications/Pulse.app/Contents/Helpers/pulse' usage (add --json for data).
  Ask the user how they want it used before acting on what it reports.
```

```sh
/Applications/Pulse.app/Contents/Helpers/pulse usage               # short human-readable summary of enabled providers
/Applications/Pulse.app/Contents/Helpers/pulse usage --json        # stable JSON for scripts and agents
/Applications/Pulse.app/Contents/Helpers/pulse usage claude codex  # filter to specific providers (even if disabled)
/Applications/Pulse.app/Contents/Helpers/pulse usage --all         # include providers disabled in Settings → Accounts
```

The command reads Pulse's saved snapshots (`~/Library/Application Support/Pulse/snapshots.json`, saved as each provider finishes during a refresh) and account order (`state.json`) through the same model, freshness, elapsed-reset and forecast code that the cards and rings use. Percentages, reset times, per-model caps, Antigravity pools, Grok product shares (including 0% products, `No usage this period` and `Unavailable`), forecasts (`At this rate you hit the limit …`) and sign-in messages match what the cards show for the same moment.

- **Stale readings, relaunch and Pulse not running:** if Pulse is not running, the command says so plainly at the top (and sets `pulse_running: false` and `stale: true` in JSON). As when Pulse relaunches, any previously `ok` reading from before Pulse's launch time, from a stopped Pulse, or older than 10 minutes is shown as `stale`, forecasts are omitted, and any window whose reset time has passed shows no percentage (`Reset since the last update`, `near_limit: false`).
- **Exit codes:**
  - `0` — at least one requested provider has a reading (including stale, non-`ok` health, or Pulse-not-running cached readings; check `pulse_running`, `stale`, `age_seconds` and `health`).
  - `1` — none of the requested providers has a reading (no `snapshots.json` yet, no saved reading for the requested or enabled providers, or `snapshots.json` couldn't be read). With `--json`, valid JSON is still written to stdout.
  - `2` — invalid arguments (unknown command, option or provider name).

#### `--json` format

`/Applications/Pulse.app/Contents/Helpers/pulse usage --json` prints a UTF-8 JSON object with stable keys (`version: 1`):

```json
{
  "generated_at": "2026-11-29T15:00:00Z",
  "pulse_running": true,
  "stale": false,
  "version": 1,
  "providers": [
    {
      "id": "claude",
      "name": "Claude",
      "plan": "Ultra",
      "enabled": true,
      "health": "ok",
      "stale": false,
      "fetched_at": "2026-11-29T14:59:00Z",
      "age_seconds": 60,
      "age_label": "1 min ago",
      "windows": [
        {
          "id": "session_5h_five_hour",
          "label": "Current session",
          "kind": "limit",
          "percent_used": 14,
          "resets_at": "2026-11-29T18:42:00Z",
          "reset_label": "Resets in 3h 42m",
          "near_limit": false
        },
        {
          "id": "weekly_all_seven_day",
          "label": "All models",
          "kind": "limit",
          "percent_used": 57,
          "resets_at": "2026-12-05T11:00:00Z",
          "reset_label": "Resets Sat 6:00 AM",
          "forecast_at": "2026-12-04T19:00:00Z",
          "forecast_label": "At this rate you hit the limit Fri 2 PM",
          "near_limit": false
        },
        {
          "id": "weekly_model_seven_day_opus",
          "label": "Opus",
          "kind": "cap",
          "percent_used": 11,
          "resets_at": "2026-12-05T11:00:00Z",
          "reset_label": "Resets Sat 6:00 AM",
          "near_limit": false
        }
      ]
    }
  ]
}
```

- **Top-level:** `version` (`1`), `pulse_running` (bool), `stale` (bool — true when Pulse isn't running, no snapshots exist, or any listed provider is stale), `generated_at` (ISO-8601 UTC), optional `notice` (present when Pulse isn't running or has no saved data), `providers` (array).
- **Provider:** `id` (`claude`, `codex`, `grok`, `antigravity`), `name`, optional `plan`, `enabled` (bool), `health` (`ok`, `stale`, `needs_auth`, `missing_client`, `provider_error`, `no_data`), `stale` (bool), optional `health_message`, optional `fetched_at` (ISO-8601 UTC), optional `age_seconds`, optional `age_label`, `windows` (array).
- **Window:** `id`, `label`, `kind` (`limit`, `cap` for per-model caps, `share` for Grok product shares), optional `pool` (Antigravity pool name, e.g. `Gemini`, `Claude and GPT`), `percent_used` (number or `null` when unknown or reset since the last update), optional `resets_at` (ISO-8601 UTC), optional `reset_label`, optional `forecast_at` (ISO-8601 UTC), optional `forecast_label`, `near_limit` (bool), and on Grok product shares optional `share_percent` and `share_label`. On a Grok product share (`kind: "share"`), `percent_used` is that product's part of the total period allowance (e.g. `30` of a `39%`-used allowance), whereas `share_percent` (`76.9`) and `share_label` (`77% of this week’s usage`) are its share of the credits spent so far this period.

### Agents on the rail

**Settings → Agents → Show agents on the rail** adds a ring under the Codex pet for the coding agents open in [Rex](https://www.superlogical.com/rex), Superlogical's terminal in beta for Mac: Claude Code, Codex, Antigravity and Grok, on this Mac and the other Macs Rex connects to. It's off by default and needs Rex: when Pulse doesn't find the `rex` command on this Mac, the switch stays off and Settings links to Rex's page. With the usage rings hidden, the agents ring is hidden too, and Pulse doesn't read Rex for it.

- **The ring** holds the agents' icons, each on a small disc: one disc for one agent, and from two a cluster of overlapping discs. Active agents are in colour and come first, with those that need you in front; idle agents are grey, behind them. With more than four agents it shows three and "+N" for the rest, which are the idle ones unless more than three are active. The ring turns orange while an agent waits for you and red when one has failed, and gets a small tick for 15 minutes after one finishes, or until you look at its pane in Rex. With no agent open in Rex it shows a dimmed glyph. When the rail grows, the number under the ring is how many agents are working. Once one needs you, the ring is orange or red and the number is how many need you: the ones waiting and the ones that failed. Each time an agent starts waiting or fails, the ring pulses for 15 seconds and then stays solid; opening the agents card stops it, and with Reduce Motion on, or **Settings → Agents → Pulse the ring** off, it doesn't pulse. Finished and idle agents are never counted, so with nobody working or waiting it reads 0. On the minimized rail the ring has a tick only while someone needs you: longer for each agent, and red once one has failed.
- **The card** lists them: waiting for you first with the longest wait on top, then failed, just finished and working. Each row has the agent's name and the folder it works in, its Mac when that's another one, what the agent waits for (permission, a question or a sign-in) and for how long, and the agent's own status line. The name is the one you gave the pane in Rex or, for a pane without one, the session's own: what `/rename` sets in Claude Code, or the title the agent gives a session itself. With agents on more than one Mac, the card groups them under a header for each Mac that has agents in it, with that Mac's own counts: **This Mac** first when it has any, then the other Macs by their labels in Rex. Each group keeps the same order, and its rows don't show their Mac's name again (VoiceOver still reads it for another Mac). With agents on one Mac only, the card has no Mac headers. Click a row and Pulse brings Rex to the front and asks it to show that pane; nothing is answered from Pulse. An agent stops counting as waiting when Rex reports it working again. A failed agent stays until it runs again or you click its ×, which clears Pulse's mark and changes nothing in Rex.
- **From the keyboard:** **⌥⌘K** (Option-Command-K) opens the card from any app, and closes it again. While the agents ring is on the rail the combination is Pulse's in every app, so an app that uses ⌥⌘K itself no longer receives it: choose another under Settings if one of yours does. It opens with the agent that needs you most selected, whichever Mac it's on (the one that has waited longest, when any agent waits), and scrolls to it, even when it's under another Mac's rows. ↑ and ↓ move through the rows and stop at the ends, Return shows the selected pane in Rex exactly as a click does, and Esc closes the card and gives the keyboard back to the app you were in. A rail tucked into its edge comes out while the card is open. Change or clear the shortcut under **Settings → Agents → Shortcut for the agents card**; Pulse holds it only while the agents ring is on the rail, and Settings says so if the combination is the voice shortcut's or couldn't be registered.
- **Idle agents** come last in the card, under their own heading, the longest idle first: the ones at rest, and the ones that finished more than 15 minutes ago without their pane being looked at. Each shows how long it has been idle, by the time Rex gives for that state; past a day that reads in days. In the ring they are grey icons behind the active ones, and never in its number, colour or tick. For an idle agent on this Mac the row also shows how full its context is, where Pulse can tie the pane to the agent's own session data with certainty: Codex and Grok as a percentage, Claude Code as a number of tokens, because its session data doesn't say how large the model's context is. Otherwise the row shows no context: for an agent on another Mac, for Antigravity, when the agent's program has exited or its process number now belongs to a later program, when it has more than one conversation open, or when its session data can't be told apart from another copy.
- **The pop-up:** as soon as an agent starts waiting or fails, a small bubble opens beside the agents ring, in the usage cards' shape. It lists up to three of them, in the card's order, and says how many more need you. Each row has the agent's name and folder, as in the card (and its Mac when that's another one), what it waits for and for how long in orange ("just now" in its first minute), or how long ago it failed in red. A wait or failure that was already there when Pulse started reading Rex, and for which Rex gives no start time, shows no age, in the card too. Under that, on one line, is what it waits on. For Claude Code and Grok it is the line the agent sends Rex: the command it asks to run, or its question. Codex sends Rex nothing, so a Codex row always says what it waits for, with its age as above ("Question · 1 min", "Approval · just now"). For a question, and only for a Codex agent on this Mac, the line is the question's own text, read from the agent's session file (tied to the pane as an idle agent's context is, above), and only when Pulse can tell for certain which question the wait is for; when it can't, there is no line. Pulse never shows a Codex approval's reason or its command: an approval row has no line. A Codex agent on another Mac and Antigravity show no line. The line is what the agent sent, as it sent it: Pulse only cuts it to its first line, drops invisible formatting and extra spaces, leaves out Claude Code's "approve" and "answer:" lead-ins, and shortens a long line to 200 characters ending in "…", however long it is. Pulse doesn't mask anything in it. Claude Code blanks common secrets itself before they reach Rex, and its `[REDACTED]` shows as Claude wrote it; what any agent sends Rex shows here as it shows in Rex. The pop-up never takes the keyboard and makes no sound of its own. It stays until nobody it lists needs you, or until you click a row (which shows that pane in Rex, as the card does) or the × in its corner; a click in another app doesn't close it. Once closed, it opens again only for a new wait or failure. Opening any card hides it, and it comes back when the card closes if someone still needs you. On a tucked rail it opens beside the sliver, and the rail slides out only for a rest on the sliver itself, not as the pointer passes over it to the pop-up. While the pointer rests on the pop-up, the rail doesn't grow, so its rows stay where they are. VoiceOver announces each new wait once.
- **Sounds and alerts:** Rex has its own tab marks, Dock badge, sounds and notifications, so Pulse plays no sound unless you choose one in **Sound when an agent needs you**. **Alert after an agent has waited**, 5 minutes unless you change it, shows Pulse's own alert in the middle of the screen, once for each wait, listing everyone who needs you. Clicking an agent brings it forward in Rex and removes it from the alert, leaving any others open. It stays until you click **Dismiss**, nobody is left on it, or nobody needs you any more, and it never goes to Notification Center.
- **Quiet rules:** the pop-up, the sound and the alert wait while the screen is locked, and always during a break on screen. Once an app has used the microphone for 10 seconds straight, or as soon as a Pulse voice call starts, Pulse stays silent. The pop-up and alert still appear, and the sound you chose waits until the call ends. The call and the lock have switches under **Hold the pop-up, sounds and alerts**: **Delay sounds during calls** and **While the screen is locked**. Pausing breaks from the cup doesn't hold them. With Rex in front, everything shows as with any other app. The ring keeps counting; during a call while a sound is chosen, it carries a crossed-out bell and the card says why. When a lock or break ends, the pop-up lists everyone still waiting. If the alert is on and a wait has passed its minutes, one alert covers them all; otherwise the sound you chose plays once.

To try it without Rex, run `defaults write io.github.tommyent.pulse simulatedAgents "claude-code blocked permission 12, codex error 3, grok working"`, then open **Settings → Agents** and turn the switch on. Each stand-in is an app and a state (`working`, `blocked`, `error`, `done` or `idle`), then if you like what a blocked one waits for (`permission`, `question` or `auth`) and how many minutes ago its state began. Pulse follows later changes to the list as you make them; `defaults delete io.github.tommyent.pulse simulatedAgents` returns to Rex's agents.

**Settings → Agents → Show the Plannotator Inbox on the rail** adds a ring under the agents ring for the [Plannotator](https://github.com/backnotprop/plannotator) Inbox; the switch shows once you have started the Inbox on this Mac. The number under it counts the threads waiting on you, on this Mac and the Macs its Inbox links to. While a thread waits on you the ring is filled: red while one is stopped on you, else teal while one holds up work, else orange. On the tucked rail a tick in that colour grows with the number. When another thread starts waiting on you, the ring pulses for 15 seconds and then stays still, as the agents ring does; **Settings → Agents → Pulse the ring** turns both pulses off. Click the ring for a card that lists those threads, each with what it asks, its project, how long it has waited and the linked Mac it's on, and click a thread on this Mac to open it in the Inbox. Pulse follows the Inbox's changes on this Mac as they happen and keeps only what the card shows of the waiting threads, and the ids that open them, in memory.

## Breaks

Turn on **Settings → Breaks → Remind me to take breaks** for regular breaks from the screen: by default a 20-second micro break every 20 minutes and a 5-minute long break every hour, which takes the place of a micro break due within two minutes of it. Both are set there, and the long break can be turned off. Breaks keep to their times: each is due one interval after the previous one was due, however long that one took, so every 20 minutes means every 20 minutes. The menu bar menu shows when the next ones come.

**Settings → Breaks → Show agents** puts the large Codex pet on the break screen even when the rail pet is hidden. Claude Code, Codex, Antigravity and Grok agents need [Rex](https://www.superlogical.com/rex), Superlogical's terminal in beta for Mac. Without Rex running, only the Codex pet walks out; when Pulse doesn't find Rex on this Mac, the switch says so and links to Rex's page.

<p align="center">
  <img src="screenshots/break-screen.png" width="600" alt="The break screen in violet: Time to take a break, 0:15 left with a violet bar, the idea Mix two teas in a cup and name the blend aloud with Reroll and Surprise me, then Back to Work, Pause and Snooze 5 min; the Codex pet, a small Codex agent and two Claude crabs along the bottom, and Grok and Antigravity floating at the top">
</p>
<p align="center">
  <img src="screenshots/break-countdown.png" width="242" alt="The countdown beside the rail: 28 seconds in an emptying ring and 20-sec break">
  &nbsp;
  <img src="screenshots/break-pause.png" width="214" alt="The grown rail with a cup at its end, and the cup's menu open beside it: Pause breaks for 30 minutes, 1 hour or 2 hours, and Break settings">
</p>

Thirty seconds before a break, a small countdown grows out of the rail, level with the cup when that's on the rail and otherwise at the middle: the seconds left in a ring that empties, and the break's length. Click it to start the break now; otherwise the break starts when the ring is empty. With the rings hidden, the countdown appears at the middle of the screen's right edge.

The break covers every display and shows the time left. In **Settings → Appearance → Break backgrounds**, choose **V1** for the original seven scenes or **V2** for seven new ones. The same set applies to light and dark looks. Pulse picks a scene at random for each break and avoids repeating the last one. V1 uses your break colour throughout. V2 keeps each scene’s palette and uses your colour for accents and the progress bar. Escape leaves the break on screen. Click **Back to Work** to end it early or **Pause** to stop the timer. **Snooze 5 min** brings the same break back in 5 minutes without moving the ones after it. The colour is violet by default, one of six presets, or your own: the colour well opens the Mac's colour picker, whose sliders also take a hex code. A sound plays as a break starts and another when it has run its full length (Blow and Glass by default, at the system volume), so you can rest your eyes and still know when it's over; choose others, your own imported sounds or None in Settings → Breaks. Snooze and Back to Work end a break without a sound.

<p align="center">
  <img src="screenshots/break-backgrounds.png" width="520" alt="Appearance with V2 selected and all seven break backgrounds in the preview row">
</p>

- **Waiting:** a due break waits during a Pulse voice call or while the screen is locked. With **Wait during calls** on (the default), it also waits once another app has used the microphone for 10 seconds straight. Longer dictation can hold a break this way. When the recording ends, a still-due break starts its countdown again. If the countdown runs out while an app is recording, Pulse defers the break even if the recording just began. A countdown already showing stops for any of these, a break on screen only for the lock. Time on a call doesn't count as time away.
- **Pause:** for a meeting that isn't a call on this Mac, hover over the rail and click the cup at its end (the bottom of a side rail, the right end of a top or bottom one), then choose 30 minutes, 1 hour, 2 hours or **Indefinitely**, which lasts until you resume. While breaks are paused the cup has a pause badge, and its menu says when they come back and offers **Resume breaks**. **Break settings…** in the same menu opens Settings at Breaks. A pause outlasts a restart, and a break that came due during it comes as it ends. You can also right-click the rail to pause or resume breaks, which works in every **Rail view**; on **Only what needs me** the cup is there only while a break counts down.
- **Time away counts as a break**, and the clocks start over when you come back. By default that's the screen locked or the Mac asleep for as long as a break, or 5 minutes with no keyboard or pointer input. Choose **Only when locked or asleep (fixed schedule)** if you watch the screen without touching anything: then no input never counts.
- **Restarts:** the times are saved, so after quitting, an update or a restart Pulse carries on where it was, with at most one overdue break at launch. Time it wasn't running counts as time away by the same rules; with the fixed schedule only the time the Mac was off counts.
- **History:** **Settings → Breaks → History** counts today's and this week's breaks by how they ended (taken, ended early, snoozed, skipped, or time away) and lists the latest. It's kept on this Mac for 90 days.
- **Ideas:** under the timer, Pulse suggests something quick to do, picked from its list of over 300 ideas at the level you set in Settings: Easy, Middle or Wild. Add your own in **Your own ideas**, one per line; they come up about one break in three. **Reroll** picks another at your level, and **Surprise me** picks from any level. Ideas you've seen lately wait until the rest have come up.
- **Agents:** with **Show agents** on, the Codex pet walks out along the bottom of the break screen. Other agents need [Rex](https://www.superlogical.com/rex), Superlogical's terminal in beta for Mac; without Rex running, only the pet walks out. Rex reports agents from this Mac and the other Macs it connects to: Claude Code agents as crabs and Codex agents as small Codex pets, in mixed sizes along the bottom, while Antigravity and Grok agents float around the edges. Working ones stroll and do tricks: they jump, flip, bounce, climb ladders onto the buttons, fly up to the top of the screen, and come back down on a rope or spinning under a propeller cap. An agent waiting for you stands still with a "!", and one that failed with a red "!". Idle ones sit dimmed and snore, and get up as the break ends. Hover over one for its pane and status. With Reduce Motion on, they stand still.
- **Party mode** dresses them up: a nightcap to sleep in, a hard hat to work in, a party hat for an agent that finished in the last 15 minutes, and now and then a costume or a prop, more often in a crowd.
- **Holiday surprises** plays a silent film behind the countdown on the main display on US Thanksgiving, Christmas Eve and Christmas Day. With Reduce Motion on, Pulse shows a still from the film. If Party mode is also on, agents can wear witch hats or ghost costumes during Halloween week, pilgrim hats during Thanksgiving week and Santa hats in December.

<p align="center">
  <img src="screenshots/break-agents.png" width="600" alt="The break screen in a custom teal colour with stand-in agents: the Codex pet sliding down a rope, a small Codex agent standing on Back to Work, a Claude crab pacing and one waiting with an exclamation mark, Antigravity floating, and Grok waiting with an exclamation mark">
</p>
<p align="center">
  <img src="screenshots/settings-breaks.png" width="400" alt="Settings, Breaks tab: the reminder switch, micro break every 20 min for 20 s, long break every 60 min for 5 min, time away counting when locked, asleep or idle for 5 minutes, Wait during calls, the colour presets with violet chosen, Blow as the sound at start, Glass at the end, and the Show agents switch">
  &nbsp;
  <img src="screenshots/break-history.png" width="460" alt="Settings, Breaks, History with today's and this week's totals and the latest breaks">
</p>

To try it without waiting, turn breaks on and run `defaults write io.github.tommyent.pulse simulatedBreak micro` (or `long`): each run is one countdown, and a simulated break leaves the schedule alone. Run `defaults write io.github.tommyent.pulse simulatedBreak backdrops` for a simulated long break that cycles through the seven backgrounds in the selected set, about five seconds each. `defaults write io.github.tommyent.pulse simulatedAgents "claude-code working, codex blocked"` shows stand-in agents instead of Rex's, and `defaults write io.github.tommyent.pulse simulatedIdea "…"` shows that text as every break's idea; `defaults delete io.github.tommyent.pulse simulatedAgents` (or `simulatedIdea`) undoes either. Pulse logs what breaks do, from each countdown to how it ended and what counted as time away: `log stream --predicate 'subsystem == "io.github.tommyent.pulse" AND category == "breaks"'`.

## Codex pet

Chat by text or live voice, with conversations and permission controls. [See the Codex pet guide](codex-pet.md).
