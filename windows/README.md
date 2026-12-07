# Pulse for Windows

The Windows version of [Pulse](../README.md): floating usage rings for Claude, Codex, Grok and Antigravity. It reads the sign-ins those tools already keep on your PC, asks each service how much of your plan you have used, and shows the answer as rings on the desktop. No Pulse account, AI API keys or backend.

> **Alpha, version 0.1.0.** The programs are not signed. There is no installer and no updater. No real sign-in has been read on Windows yet: every run so far showed made-up numbers. See [What has been tried, and what has not](#what-has-been-tried-and-what-has-not).

Windows 10 or later. x64 or ARM64.

## What it does

- **Rings on the desktop.** A rail with a ring for each plan, docked to a screen edge. It widens under the pointer to show percentages, can be dragged to another edge, and can stay on top of other windows.
- **Usage cards.** Click a ring for that plan's limits, when each one resets, and a forecast.
- **Notification-area icon.** Click it for the Usage window. Right-click it for **Show usage**, **Settings…** and **Quit Pulse**.
- **Limit alert.** A window of Pulse's own when a limit reaches 98%.
- **Settings.** Which accounts show and in what order, the desktop rings, the look, **Launch at login**, and the usage command.
- **`pulse.exe usage`.** Prints the saved usage, forecasts and sign-in health for scripts and coding agents, as text or with `--json`. It makes no network calls. **Settings → Usage command** has the lines to paste into your agents' instructions.

Not in this version, though the Mac app has them: the Agents ring, the Codex pet, the battery card, breaks, themes and wallpapers, signing in through a web page, and updates.

## Run it

1. Download the Windows zip from the [Releases page](https://github.com/tommyent/pulse/releases), where Windows builds are marked **Pre-release**, and unzip it.
2. Keep `pulse-app.exe` and `pulse.exe` in the same folder and open `pulse-app.exe`. Nothing is installed.
3. The rings appear at the right edge of the screen. Pulse's icon sits with the hidden icons: click the **^** beside the clock.

To quit, right-click that icon and choose **Quit Pulse**. To remove Pulse, turn off **Launch at login** in Settings if you turned it on, quit, then delete the folder and `%LOCALAPPDATA%\Pulse`.

### What Windows says about an unsigned program

This comes from Microsoft's documentation, read on 2026-12-07. Nobody has seen it on a screen with Pulse.

- **SmartScreen.** For a download with no signature, [Microsoft's page](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/smartscreen-reputation) gives: 'Warning — "Windows protected your PC"; User must choose "Run anyway" before the app can run.' It adds that unsigned files 'must build reputation anew with every update'.
- **Smart App Control** (Windows 11). [Microsoft's page](https://learn.microsoft.com/en-us/windows/apps/develop/smart-app-control/overview) says 'unknown, unsigned code are blocked by default', and names no way to run a blocked program. To see whether it is on, the page says: 'Go to Settings > Windows Security > App and Browser Control', where it shows as On, Evaluation or Off.

## The two looks

In **Settings → Appearance → Look**, choose **Windows** for the flat look or **Gloss** for the glossy dark look. With **Windows** selected, **App theme** lets you choose Auto, Light, or Dark.

## Where it looks for sign-ins

Pulse has no sign-in of its own. It uses what each provider's own tool has saved for your Windows user.

| Provider | Where Pulse looks | What it does |
| --- | --- | --- |
| Claude | `%USERPROFILE%\.claude\.credentials.json` (Claude Code's file), or the folder `CLAUDE_CONFIG_DIR` names | Reads the token and asks `api.anthropic.com` for usage and plan. |
| Codex | `%USERPROFILE%\.codex\auth.json`, or the folder `CODEX_HOME` names | Reads the token and asks `chatgpt.com` for usage. |
| Grok | `%USERPROFILE%\.grok\auth.json`, or the folder `GROK_HOME` names | Reads the token and asks `cli-chat-proxy.grok.com` for usage. When the 6-hour token has run out, Pulse renews it at `auth.x.ai` the way the Grok CLI does and writes the new one back to that file. |
| Antigravity | The `agy` program, on `PATH` or in `%LOCALAPPDATA%\agy\bin`, `%APPDATA%\npm`, `%USERPROFILE%\.local\bin` or `%USERPROFILE%\.codex\bin` | Runs `agy -p /usage` and reads its report. Pulse never reads the Google token. Before a run it checks that `oauth2.googleapis.com` answers. |

Those are the only hosts in the code. Pulse refreshes every two minutes and when you press **Refresh**.

If Codex keeps its sign-in in Windows' credential store, Pulse cannot read it and says so. Set `cli_auth_credentials_store = "file"` in Codex's `config.toml`, then run `codex login`.

## What it keeps on your PC

Its own files are in `%LOCALAPPDATA%\Pulse`:

- `snapshots.json`: the last usage readings.
- `state.json`: your account settings.
- `rail.settings`: where the rings sit and how they look.
- `running.lock` and `running.json`: how `pulse.exe` and a second copy can tell that Pulse is running.

**Launch at login** adds a value named `Pulse` under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, and turning it off removes it. While it runs `agy`, Pulse uses a folder of its own in the temporary folder and removes it afterwards. The only other file it writes is Grok's, above.

## Build and test from source

The code is a Rust workspace in this folder: `core` (the readers, the saved data and the report), `cli` (`pulse.exe`) and `app` (`pulse-app.exe`, built on egui).

On Windows you need Rust 1.95 or later with its MSVC toolchain, and Visual Studio Build Tools with the C++ tools and a Windows SDK. The builds so far used Rust 1.100.1, MSVC 14.52 and SDK 10.0.26100.

```
cd windows
cargo build --release --locked
cargo test --locked --workspace
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo fmt --check
```

The programs land in `target\release`. Run Cargo from inside `windows` and leave `RUSTFLAGS` unset. `.cargo/config.toml` here links the C runtime into the programs, so they need no Visual C++ runtime installed, and Cargo drops that setting without a word when it is started from another folder or when `RUSTFLAGS` is set, even to nothing.

The workspace also builds on macOS for development: the tests, Clippy, and a type check of the Windows code. Linux is untried.

```
rustup target add x86_64-pc-windows-msvc
cargo check --locked --target x86_64-pc-windows-msvc --workspace --all-targets
```

### Made-up data

Set `PULSE_STUB` to run the app on made-up numbers and leave every sign-in alone: `typical`, `trouble`, `near-limit`, `near-limit-delayed` or `first-launch`. Off Windows the app always runs this way and never reads a real sign-in.

A fixture preview holds one view open for pictures. Start it from a terminal with `PULSE_STUB` and `PULSE_PREVIEW` set (`settings`, `rail-collapsed`, `rail-expanded`, `card`, `alert`, `about` and more in `app/src/preview.rs`), then type a word and Enter in that terminal: `windows` or `gloss` to switch looks, `light` or `dark`, another view's name, or `done`.

### Third-party notices

[THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt) holds the licence notices of the crates built into the two programs and of the fonts egui embeds. A download of the programs carries it. After a change to `Cargo.lock`, write it again with Python 3:

```
python3 tools/third-party-notices.py
```

`--check` writes nothing and fails when the file is out of date.

## What has been tried, and what has not

Tried, all in one Windows 11 ARM64 virtual machine, on made-up data:

- The ARM64 build, and the x64 build under Windows' own x64 emulation: the rings, the Usage window, Settings, a usage card and About.
- Dragging the rings to each of the four screen edges, the notification-area icon and its menu, and Quit.
- The test suite: 114 app tests and 91 core tests pass there, and 114 and 92 on macOS.
- Neither program lists a Visual C++ runtime DLL among its imports.
- Narrator reads the rings, the cards and Settings.

Not tried:

- A real sign-in. No real Claude, Codex, Grok or Antigravity usage has been read on Windows.
- A real Intel or AMD PC.
- Windows 10.
- **Launch at login.** The switch was seen, and left off.
- A PC without the Visual C++ runtime, a second display, and a PC with Smart App Control on.
- Opening the download by double-click. In the virtual machine the x64 build, unpacked with its download mark, started twice from a script without any warning. Why is not known, so expect the warning above.

Known faults:

- After Windows' display scaling changes while Pulse runs, the rings keep their old size until the pointer next moves onto them.
- When the pointer has not moved since a window covered it and was closed from the keyboard, Pulse ignores clicks, hover and the wheel until the pointer moves.
- One of three screen captures of the limit alert in the Gloss look showed white square corners around the rounded panel. It has not been seen again.
- Narrator does not announce the limit alert while another app's window is in front.

## Licence

Pulse is [MIT licensed](../LICENSE). The notices for what it is built from are in [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt).
