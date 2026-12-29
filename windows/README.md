# Pulse for Windows

The Windows version of [Pulse](../README.md): usage rings for Claude, Codex, Grok and Antigravity, alerts before a limit runs out, and rings for your Rex agents and the Plannotator Inbox. It uses your own provider sign-ins. No Pulse account, AI API keys or backend.

Pulse for Windows is not signed.

Windows 10 or later. x64 or ARM64.

<table>
  <tr>
    <td width="33%" valign="top"><a href="screenshots/usage-card.png"><img src="screenshots/usage-card.png" width="100%" alt="A usage card open beside the Windows rail"></a><br><b>Usage rings</b> with limits, reset times and a forecast</td>
    <td width="33%" valign="top"><a href="screenshots/agents-card.png"><img src="screenshots/agents-card.png" width="100%" alt="The agents card beside the Windows rail"></a><br><b>Agents ring</b> for your <a href="https://www.superlogical.com/rex">Rex</a> agents. Turn it on in <b>Settings → Agents</b>, then click the ring or press Ctrl+Alt+K.</td>
    <td width="33%" valign="top"><a href="screenshots/inbox-card.png"><img src="screenshots/inbox-card.png" width="100%" alt="The Plannotator Inbox card beside the Windows rail"></a><br><b>Inbox ring</b> for threads waiting on you. Turn it on in <b>Settings → Agents</b> once the Inbox is running.</td>
  </tr>
  <tr>
    <td valign="top"><a href="screenshots/windows-look.png"><img src="screenshots/windows-look.png" width="100%" alt="The rings at the right edge of the desktop with Claude's usage card open beside them, in the Windows look"></a><br><b>The rings</b> with a usage card open, in the Windows look</td>
    <td valign="top"><a href="screenshots/settings.png"><img src="screenshots/settings.png" width="100%" alt="Settings open at Appearance: the mode, a preview of the dark look, the theme and the break backgrounds"></a><br><b>Settings</b>, with a pane for each part of Pulse</td>
    <td valign="top"><a href="screenshots/break-screen.png"><img src="screenshots/break-screen.png" width="100%" alt="The break screen: the time left, an idea for the break, Back to Work, Pause and Snooze"></a><br><b>Breaks</b> cover every display. The cup on the rail pauses them.</td>
  </tr>
</table>

## What it does

- **Usage rings and cards.** A rail with a ring for each plan, docked to a screen edge. Click a ring for that plan's limits, when each one resets, and a forecast that starts "At this rate…". Usage refreshes every two minutes.
- **How much of the rail shows.** Right-click the rail, or go to **Settings → Rings → Rail view**. **Grow on hover** keeps the rings small until you point at them. **Always expanded** keeps them large, with their numbers. **Only what needs me** keeps the agents ring and adds another ring only while it needs you: an Inbox thread that waits, a plan near its limit, a low battery, a call with the pet, a break about to start. Point at the rail for all of them. The same right-click pauses or resumes breaks and quits Pulse.
- **Limit alert.** A window of Pulse's own at 98%, again at 99% and at 100%, until you dismiss it.
- **Agents.** A ring for your [Rex](https://www.superlogical.com/rex) agents, with a card, and a pop-up when one waits or fails. Each row has the agent's name, and the folder it works in when Rex gives one. The name is the one you gave its pane in Rex or, without one, its session's own, such as `/rename` sets in Claude Code. Click a row to see that pane in Rex. It's off by default: turn it on in **Settings → Agents → Show agents on the rail**, then click the ring or press Ctrl+Alt+K.
- **Plannotator Inbox.** A ring for threads waiting on you, on this PC and the PCs its Inbox links to. Turn it on in **Settings → Agents → Show the Plannotator Inbox on the rail** once the Inbox is running. The ring pulses when something new needs you; **Pulse the ring** turns that off.
- **`pulse.exe usage`.** Prints the saved usage, forecasts and sign-in health for scripts and coding agents, as text or with `--json`. It makes no network calls. **Settings → Agents → Usage command** has the lines to paste into your agents' instructions.
- **Themes.** The Windows look, Glass, Gloss, Flat, Groove and more, for light and for dark. See [How it looks](#how-it-looks).
- **Breaks.** Short and long breaks with a countdown beside the rail, a break screen on every display, and a history. Turn them on in **Settings → Breaks**. The cup, or a right-click on the rail, pauses them for 30 minutes, an hour, two hours, or **Indefinitely**. In a copy that Setup installed, **Holiday surprises** plays a silent film behind the break on New Year's Eve and New Year's Day.
- **Battery.** The charge as a ring, a card with the time left and the battery's health, and an alert at each of two levels you set. A PC without a battery has no such ring.
- **Codex pet.** Text and live voice with Codex, from the pet on the rail. Click it for the chat, Ctrl-click it for voice, or press Ctrl+Alt+Space. It needs Codex installed and signed in.
- **Notification-area icon.** Click it for the Usage window. Right-click it to show or minimize the rings, open **Settings…**, see **About Pulse**, check for updates in a copy that Setup installed, or quit.

## Run it

1. On the [Windows 0.9.0 release](https://github.com/tommyent/pulse/releases/tag/windows-v0.9.0), download the Setup file. Its name ends in `-Setup.exe`, and it is the same file for x64 and ARM64.
2. Open it and choose **Install**. When it is done, open Pulse from the Start menu.
3. The rings appear at the right edge of the screen. Pulse's icon sits with the hidden icons: click the **^** beside the clock.

To quit, right-click that icon and choose **Quit Pulse**.

Setup installs Pulse for your Windows user, in `%LOCALAPPDATA%\Programs\Pulse`, and doesn't ask for an administrator. It adds Pulse to the Start menu and to Windows' list of installed apps, and it adds no desktop icon and no `PATH` entry. Installing over an older copy closes a running Pulse first. To run `pulse.exe usage`, use its full path, `%LOCALAPPDATA%\Programs\Pulse\pulse.exe`: **Settings → Agents → Usage command** shows the line with it.

**Without Setup.** The same release has a zip for x64 and one for ARM64. Unzip one, keep `pulse-app.exe` and `pulse.exe` in the same folder, and open `pulse-app.exe`. This copy doesn't update itself: a new version is a new zip.

### Updates

**If you installed 0.9.0 with Setup**, download and run the next Setup file manually. Version 0.9.0 can't check for updates.

In later versions installed with Setup, Pulse asks the second time you open it whether to check for updates once a day. **Check for Updates…** in the menu of Pulse's notification-area icon checks at any time. Pulse installs an update only when its signature matches the key built into Pulse.

### If Windows stops it

If Windows shows "Windows protected your PC", choose **Run anyway**: that is what [Microsoft's page on SmartScreen](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/smartscreen-reputation) gives for a download that isn't signed. On Windows 11, Smart App Control can block an app that isn't signed, and **Settings > Windows Security > App and Browser Control** shows whether it is on ([Microsoft's page on Smart App Control](https://learn.microsoft.com/en-us/windows/apps/develop/smart-app-control/overview)).

### Remove it

Uninstall Pulse from Windows' list of installed apps. That closes Pulse if it is running, and removes the programs, the Start menu entry and the **Launch at login** setting.

If you used a zip: turn off **Launch at login** in Settings if you turned it on, quit Pulse, and delete the folder you unzipped.

Either way, Pulse's data stays in `%LOCALAPPDATA%\Pulse`, and in the folder `PULSE_DATA_DIR` names if you set one: those are yours to delete.

## How it looks

In **Settings → Appearance**, **Mode** follows Windows or stays light or dark, and the light look and the dark one each have a theme. **Browse** shows them all; import, export and remove your own there. To have a coding agent make one, use **Create a Theme…**, then **Copy Agent Prompt**, and paste the line into it.

**Finish** draws the theme over a wallpaper, as Liquid, Glass or Frosted. **Automatic** uses the desktop picture when it is one that came with Windows, and Pulse's own picture otherwise; you can choose a picture of your own. With Windows' **Transparency effects** off, Pulse draws solid panels.

## Where it looks for sign-ins

Pulse uses what each provider's own tool has saved for your Windows user.

| Provider | Where Pulse looks | What it does |
| --- | --- | --- |
| Claude | `%USERPROFILE%\.claude\.credentials.json` (Claude Code's file), or the folder `CLAUDE_CONFIG_DIR` names | Reads the token and asks `api.anthropic.com` for usage and plan. |
| Codex | `%USERPROFILE%\.codex\auth.json`, or the folder `CODEX_HOME` names | Reads the token and asks `chatgpt.com` for usage. |
| Grok | `%USERPROFILE%\.grok\auth.json`, or the folder `GROK_HOME` names | Reads the token and asks `cli-chat-proxy.grok.com` for usage. Shortly before the token expires, or when the service rejects it, Pulse renews it at `auth.x.ai` and writes the new one back to that file. |
| Antigravity | The `agy` program, on `PATH` or in `%LOCALAPPDATA%\agy\bin`, `%APPDATA%\npm`, `%USERPROFILE%\.local\bin` or `%USERPROFILE%\.codex\bin` | Runs `agy -p /usage` and reads its report. Pulse never reads the Google token. Before a run it checks that `oauth2.googleapis.com` answers. |

It refreshes every two minutes and when you press **Refresh**.

**Connect.** Without Claude Code or the Grok CLI, choose **Connect** in **Settings → Accounts** and sign in to `claude.ai` or `grok.com` in the window that opens. Pulse then reads your usage with that sign-in, until you choose **Disconnect**. Connect needs Microsoft's Edge WebView2 Runtime.

Pulse also talks to `api.pushover.net` if you set up push messages for a low battery, to Rex and the Plannotator Inbox on your PC if you show them, and Codex talks to OpenAI when you use the pet.

If Codex keeps its sign-in in Windows' credential store, Pulse cannot read it and says so. Set `cli_auth_credentials_store = "file"` in Codex's `config.toml`, then run `codex login`.

## What it keeps on your PC

Pulse's own files are in `%LOCALAPPDATA%\Pulse`: the last usage readings (`snapshots.json`), your account settings (`state.json`), where the rings sit (`rail.settings`), the other settings (`settings.json`), the last 90 days of breaks (`break-history.jsonl`), what the pet remembers between starts (`pet.json`), your `Themes`, `Wallpapers` and `Sounds`, the browser data of a Connect sign-in (`WebView`), and the marker that tells `pulse.exe` and a second copy that Pulse is running (`running.lock`, `running.json`). If one of the two settings files holds something this version can't read, Pulse keeps a copy beside it, `state-unreadable-….json` or `settings-unreadable-….json`, before going on. After a crash, Pulse can leave `last-crash.txt` there: the time, Pulse's version, how many times it had started itself again, and the error with the place in the program where it happened. Each one replaces the one before.

Outside that folder:

- **Launch at login** adds a value named `Pulse` under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, and turning it off removes it.
- When Pulse renews Grok's token, it writes Grok's `auth.json` and uses a lock file beside it, `auth.json.lock`, which stays there.
- While it runs `agy`, Pulse works in a folder of its own in the temporary folder and removes it afterwards.
- The pet works in `codex-pet` in your Documents folder.
- Push messages for a low battery read their keys from `%USERPROFILE%\.config\pushover.env`.

With `PULSE_DATA_DIR` set, Pulse keeps its readings, settings, running marker and `last-crash.txt` in the folder you name; give it a folder of its own. What is already in `%LOCALAPPDATA%\Pulse` stays there, and `rail.settings`, `settings.json`, `Themes` and `Wallpapers` are always there.

## Build and test from source

The code is a Rust workspace in this folder: `core` (the readers, the saved data and the report), `cli` (`pulse.exe`) and `app` (`pulse-app.exe`, built on egui).

On Windows you need Rust 1.95 or later with its MSVC toolchain, and Visual Studio Build Tools with the C++ tools and a Windows SDK.

```
cd windows
cargo build --release --locked
cargo test --locked --workspace
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo fmt --check
```

The programs land in `target\release`. Run Cargo from inside `windows` and leave `RUSTFLAGS` unset. `.cargo/config.toml` here links the C runtime into the programs, so they need no Visual C++ runtime installed, and Cargo drops that setting without a word when it is started from another folder or when `RUSTFLAGS` is set, even to nothing.

The workspace also builds on macOS for development: the tests, Clippy, and a type check of the Windows code.

```
rustup target add x86_64-pc-windows-msvc
cargo check --locked --target x86_64-pc-windows-msvc --workspace --all-targets
```

### Made-up data

Set `PULSE_STUB` to run the app on made-up numbers and leave every sign-in alone: `typical`, `trouble`, `near-limit`, `near-limit-delayed` or `first-launch`. Off Windows the app always runs this way and never reads a real sign-in.

A fixture preview holds one view open for pictures: start the app with `PULSE_STUB` and `PULSE_PREVIEW` set (`settings`, `rail-collapsed`, `rail-expanded`, `card`, `alert`, `about` and more in `app/src/preview.rs`). On Windows the view is the one `PULSE_PREVIEW` names at start. Started from a macOS terminal, the preview also takes a word and Enter in that terminal: `windows` or `gloss` to switch looks, `light` or `dark`, another view's name, or `done`.

### The update feed

The updater reads `windows-update.json` from the project's site. `python3 tools/update-feed.py` writes it for a finished Setup file, on a Mac, and signs both with the update key in the login Keychain (Sparkle's `generate_keys --account io.github.tommyent.pulse.windows`). Its public half is in `core/src/updates.rs`.

### Third-party notices

[THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt) holds the licence notices of the crates built into the two programs, of the fonts egui embeds and of Plannotator's mascot. A download of the programs carries it, beside Rust's own `COPYRIGHT-library.html` from the toolchain that built them. After a change to `Cargo.lock`, write the notices again with Python 3:

```
python3 tools/third-party-notices.py
```

`--check` leaves the notices file untouched and fails when it is out of date. `--offline` keeps Cargo to the crates already in its cache.

## Known issues

- When Windows resets its graphics, Pulse can close. It then starts again by itself with only the rings on screen; if it stays closed, open it from the Start menu.

## Licence

Pulse is [MIT licensed](../LICENSE). The notices for what it is built from are in [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt).
