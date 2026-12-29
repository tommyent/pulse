<h1 align="center">
  <img src="docs/brand/pulse-icon.png" width="96" height="96" alt="Pulse app icon"><br>
  Pulse
</h1>

<p align="center">Usage rings for Claude, Codex, Grok and Antigravity, alerts before a limit runs out, and rings for your Rex agents and the Plannotator Inbox.</p>

<p align="center">Uses your own provider sign-ins. No Pulse account, AI API keys or backend.</p>

<p align="center">
  <a href="https://github.com/tommyent/pulse/releases/latest"><strong>Download</strong></a> ·
  <a href="https://tommyent.github.io/pulse/"><strong>Website</strong></a> ·
  <a href="docs/features.md"><strong>All features</strong></a> ·
  <a href="docs/"><strong>Docs</strong></a>
</p>

<p align="center"><a href="docs/screenshots/usage-card.png"><img src="docs/screenshots/usage-card.png" width="100%" alt="Claude usage card with percentages and forecast lines beside the rail"></a></p>

## Features

Click a picture to see it full size.

<table>
  <tr>
    <td width="33%" valign="top"><a href="docs/screenshots/usage-card.png"><img src="docs/screenshots/thumbs/usage-card.jpg" width="100%" alt="Claude usage card with forecast lines beside the rail"></a><br><b>Usage rings</b> show limits, reset times and a forecast that starts "At this rate…"</td>
    <td width="33%" valign="top"><a href="docs/screenshots/agents-card.png"><img src="docs/screenshots/thumbs/agents-card.jpg" width="100%" alt="Agents card beside the rail with sample agents grouped by Mac"></a><br><b>Agents ring</b> tracks <a href="https://www.superlogical.com/rex">Rex</a> agents, each by its name and folder. Off by default. Turn it on in <b>Settings → Agents</b>, then click the ring or press ⌥⌘K.</td>
    <td width="33%" valign="top"><a href="docs/screenshots/inbox-card.png"><img src="docs/screenshots/thumbs/inbox-card.jpg" width="100%" alt="Plannotator Inbox card beside the rail"></a><br><b>Inbox ring</b> counts threads waiting on you. Turn it on in <b>Settings → Agents</b> once the Inbox is running. The ring pulses when something new needs you.</td>
  </tr>
  <tr>
    <td valign="top"><a href="docs/screenshots/agents-popup.png"><img src="docs/screenshots/thumbs/agents-popup.jpg" width="100%" alt="Pop-up beside the agents ring with sample approvals and a question"></a><br><b>Agent pop-up</b> opens when an agent waits or fails. Click a row to see that pane in Rex.</td>
    <td valign="top"><a href="docs/screenshots/theme-glacier.webp"><img src="docs/screenshots/thumbs/theme-glacier.jpg" width="100%" alt="Glacier theme with an ice-blue usage card and rail"></a><br><b>Sixteen themes</b>, with Glass, Gloss, Flat and Groove among them. Browse them in <b>Settings → Appearance</b>.</td>
    <td valign="top"><a href="docs/screenshots/break-screen.png"><img src="docs/screenshots/break-screen.png" width="100%" alt="The break screen in violet"></a><br><b>Breaks</b> cover every display. The cup pauses them, including <b>Indefinitely</b> until you resume. A film plays behind them on New Year's Eve and New Year's Day.</td>
  </tr>
</table>

At 98%, 99% and 100% the ring gets a red badge and an alert stays until you dismiss it.

The rings stay small until you point at them. Right-click the rail to keep it expanded, or to show **Only what needs me**.

[All features →](docs/features.md)

### For coding agents

The bundled `pulse usage` command prints Pulse's saved usage, forecasts and sign-in health without making network calls, with or without Rex. Copy the lines from **Settings → Agents → Usage command**.

```markdown
- Pulse reports plan usage for Claude, Codex, Grok and Antigravity: percent used, reset times, forecasts and sign-in health.
  Run '/Applications/Pulse.app/Contents/Helpers/pulse' usage (add --json for data).
  Ask the user how they want it used before acting on what it reports.
```

[Usage command & JSON format →](docs/features.md#usage-command)

## Install

**Mac**

1. [Download Pulse](https://github.com/tommyent/pulse/releases/latest) and open the DMG.
2. Drag Pulse to Applications and open it.
3. Sign in to the provider CLIs you use, or choose **Connect** for Claude and Grok. [Setup details](docs/getting-started.md).

macOS 14.0 or later. Apple silicon. Releases are signed, notarized and update in the app.

**Windows**

1. Open the [Windows 0.10.0 release](https://github.com/tommyent/pulse/releases/tag/windows-v0.10.0) and download `Pulse-Windows-0.10.0-Setup.exe`.
2. Choose **Install**, then open Pulse from the Start menu.

Windows 10 or later. x64 or ARM64. The Windows app is not signed. From 0.10.0, a copy installed with Setup updates in the app.

If you installed 0.9.0 with Setup, run the new Setup file. If you used a zip, quit Pulse and unpack the new zip into the same folder. [Windows README](windows/README.md).

## Docs

[Features](docs/features.md) · [Codex pet](docs/codex-pet.md) · [Install and setup](docs/getting-started.md) · [Privacy](docs/privacy.md) · [Build and test](docs/development.md) · [Release notes](docs/releases/)

## Credits and licence

Updates use [Sparkle](https://sparkle-project.org). The Inbox ring's icon is the mascot of [Plannotator](https://github.com/backnotprop/plannotator), [used under its MIT licence](Sources/Pulse/Resources/inbox-LICENSE.txt). Pulse is [MIT licensed](LICENSE).
