# Pulse for Windows

The Windows version of [Pulse](../README.md): floating usage rings for Claude, Codex, Grok and Antigravity. It reads the sign-ins those tools already keep on your PC, asks each service how much of your plan you have used, and shows the answer as rings on the desktop. No Pulse account, AI API keys or backend.

Pulse for Windows is an alpha. It is not signed and doesn't update itself yet.

Windows 10 or later. x64 or ARM64.

<table>
  <tr>
    <td width="50%" valign="top"><a href="screenshots/windows-look.png"><img src="screenshots/windows-look.png" width="100%" alt="The rings at the right edge of the desktop with Claude's usage card open beside them, in the Windows look"></a><br><b>The rings</b> with a usage card open, in the Windows look</td>
    <td width="50%" valign="top"><a href="screenshots/settings.png"><img src="screenshots/settings.png" width="100%" alt="The Settings window: accounts, desktop rings, appearance, startup and the usage command"></a><br><b>Settings</b></td>
  </tr>
</table>

## What it does

- **Rings on the desktop.** A rail with a ring for each plan, docked to a screen edge. It widens under the pointer to show percentages, can be dragged to another edge, and can stay on top of other windows.
- **Usage cards.** Click a ring for that plan's limits, when each one resets, and a forecast.
- **Notification-area icon.** Click it for the Usage window. Right-click it for **Show usage**, **Settings…** and **Quit Pulse**.
- **Limit alert.** A window of Pulse's own when a limit reaches 98%.
- **Settings.** Which accounts show and in what order, the desktop rings, the look, **Launch at login**, and the usage command.
- **`pulse.exe usage`.** Prints the saved usage, forecasts and sign-in health for scripts and coding agents, as text or with `--json`. It makes no network calls. **Settings → Usage command** has the lines to paste into your agents' instructions.

Not in this version, though the Mac app has them: the Agents ring, the Codex pet, the battery card, breaks, themes and wallpapers, signing in through a web page, and updates.

## Run it

1. On the [Releases page](https://github.com/tommyent/pulse/releases), where Windows builds are marked **Pre-release**, download the Setup file. Its name ends in `-Setup.exe`, and it is the same file for x64 and ARM64.
2. Open it and choose **Install**. When it is done, open Pulse from the Start menu.
3. The rings appear at the right edge of the screen. Pulse's icon sits with the hidden icons: click the **^** beside the clock.

To quit, right-click that icon and choose **Quit Pulse**.

Setup installs Pulse for your Windows user, in `%LOCALAPPDATA%\Programs\Pulse`, and doesn't ask for an administrator. It adds Pulse to the Start menu and to Windows' list of installed apps, and it adds no desktop icon and no `PATH` entry. Installing over an older copy closes a running Pulse first. To run `pulse.exe usage`, use its full path, `%LOCALAPPDATA%\Programs\Pulse\pulse.exe`: **Settings → Usage command** shows the line with it.

**Without Setup.** The same release has a zip for x64 and one for ARM64. Unzip one, keep `pulse-app.exe` and `pulse.exe` in the same folder, and open `pulse-app.exe`.

### If Windows stops it

If Windows shows "Windows protected your PC", choose **Run anyway**: that is what [Microsoft's page on SmartScreen](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/smartscreen-reputation) gives for a download that isn't signed. On Windows 11, Smart App Control can block an app that isn't signed, and **Settings > Windows Security > App and Browser Control** shows whether it is on ([Microsoft's page on Smart App Control](https://learn.microsoft.com/en-us/windows/apps/develop/smart-app-control/overview)).

### Remove it

Uninstall Pulse from Windows' list of installed apps. That closes Pulse if it is running, and removes the programs, the Start menu entry and the **Launch at login** setting.

If you used a zip: turn off **Launch at login** in Settings if you turned it on, quit Pulse, and delete the folder you unzipped.

Either way, Pulse's data stays in `%LOCALAPPDATA%\Pulse`, and in the folder `PULSE_DATA_DIR` names if you set one: those are yours to delete.

## The two looks

In **Settings → Appearance → Look**, choose **Windows** for the flat look or **Gloss** for the glossy dark look. With **Windows** selected, **App theme** lets you choose Auto, Light, or Dark.

## Where it looks for sign-ins

Pulse has no sign-in of its own. It uses what each provider's own tool has saved for your Windows user.

| Provider | Where Pulse looks | What it does |
| --- | --- | --- |
| Claude | `%USERPROFILE%\.claude\.credentials.json` (Claude Code's file), or the folder `CLAUDE_CONFIG_DIR` names | Reads the token and asks `api.anthropic.com` for usage and plan. |
| Codex | `%USERPROFILE%\.codex\auth.json`, or the folder `CODEX_HOME` names | Reads the token and asks `chatgpt.com` for usage. |
| Grok | `%USERPROFILE%\.grok\auth.json`, or the folder `GROK_HOME` names | Reads the token and asks `cli-chat-proxy.grok.com` for usage. Shortly before the token expires, or when the service rejects it, Pulse renews it at `auth.x.ai` and writes the new one back to that file. |
| Antigravity | The `agy` program, on `PATH` or in `%LOCALAPPDATA%\agy\bin`, `%APPDATA%\npm`, `%USERPROFILE%\.local\bin` or `%USERPROFILE%\.codex\bin` | Runs `agy -p /usage` and reads its report. Pulse never reads the Google token. Before a run it checks that `oauth2.googleapis.com` answers. |

Those are the hosts Pulse talks to. It refreshes every two minutes and when you press **Refresh**.

If Codex keeps its sign-in in Windows' credential store, Pulse cannot read it and says so. Set `cli_auth_credentials_store = "file"` in Codex's `config.toml`, then run `codex login`.

## What it keeps on your PC

Pulse's own files are in `%LOCALAPPDATA%\Pulse`: the last usage readings (`snapshots.json`), your account settings (`state.json`), where the rings sit and how they look (`rail.settings`), and the marker that tells `pulse.exe` and a second copy that Pulse is running (`running.lock`, `running.json`). If the settings file holds something this version can't read, Pulse keeps a copy beside it as `state-unreadable-….json` before going on. After a crash, Pulse can leave `last-crash.txt` there: the time, Pulse's version, how many times it had started itself again, and the error with the place in the program where it happened. Each one replaces the one before.

Outside that folder:

- **Launch at login** adds a value named `Pulse` under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, and turning it off removes it.
- When Pulse renews Grok's token, it writes Grok's `auth.json` and uses a lock file beside it, `auth.json.lock`, which stays there.
- While it runs `agy`, Pulse works in a folder of its own in the temporary folder and removes it afterwards.

With `PULSE_DATA_DIR` set, Pulse keeps its readings, settings, running marker and `last-crash.txt` in the folder you name; give it a folder of its own. What is already in `%LOCALAPPDATA%\Pulse` stays there, and `rail.settings` is always there.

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

### Third-party notices

[THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt) holds the licence notices of the crates built into the two programs and of the fonts egui embeds. A download of the programs carries it, beside Rust's own `COPYRIGHT-library.html` from the toolchain that built them. After a change to `Cargo.lock`, write the notices again with Python 3:

```
python3 tools/third-party-notices.py
```

`--check` leaves the notices file untouched and fails when it is out of date. `--offline` keeps Cargo to the crates already in its cache.

## Known issues

- When Windows resets its graphics, Pulse can close. It then starts again by itself with only the rings on screen; if it stays closed, open it from the Start menu.
- After Windows' display scaling changes while Pulse runs, the rings keep their old size until the pointer next moves onto them.
- When the pointer has not moved since a window covered it and was closed from the keyboard, Pulse ignores clicks, hover and the wheel until the pointer moves.
- In the Gloss look, the limit alert can show white square corners.

## Licence

Pulse is [MIT licensed](../LICENSE). The notices for what it is built from are in [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt).
