<h1 align="center">
  <img src="docs/brand/pulse-icon.png" width="96" height="96" alt="Pulse app icon"><br>
  Pulse
</h1>

<p align="center">Floating usage rings for Claude, Codex, Grok and Antigravity, plus a Codex pet, battery status and break reminders.</p>

<p align="center">Provider subscription sign-ins; no Pulse account, AI API keys or backend.</p>

<p align="center">
  <a href="https://github.com/tommyent/pulse/releases/latest"><strong>Download</strong></a> ·
  <a href="https://tommyent.github.io/pulse/"><strong>Website</strong></a> ·
  <a href="docs/features.md"><strong>All features</strong></a> ·
  <a href="docs/"><strong>Docs</strong></a>
</p>

<p align="center"><a href="docs/screenshots/usage-card.png"><img src="docs/screenshots/usage-card.png" width="100%" alt="Claude usage card with live percentages and forecast lines beside the rail"></a></p>

## Features

Click a picture to see it full size.

<table>
  <tr>
    <td width="33%" valign="top"><a href="docs/screenshots/usage-card.png"><img src="docs/screenshots/thumbs/usage-card.jpg" width="100%" alt="Claude usage card with forecast lines beside the rail"></a><br><b>Usage rings</b> show limits and reset times</td>
    <td width="33%" valign="top"><a href="docs/screenshots/pet-card.png"><img src="docs/screenshots/thumbs/pet-card.jpg" width="100%" alt="Codex pet card with a short chat and voice button"></a><br><b>Codex pet</b> for text and live voice</td>
    <td width="33%" valign="top"><a href="docs/screenshots/battery-card.png"><img src="docs/screenshots/thumbs/battery-card.jpg" width="100%" alt="Battery card with charge, power draw and health"></a><br><b>Battery card</b> and low-charge alerts</td>
  </tr>
  <tr>
    <td valign="top"><a href="docs/screenshots/break-countdown.png"><img src="docs/screenshots/thumbs/break-countdown.jpg" width="100%" alt="A break countdown beside the rail"></a><br><b>Break countdown</b> before each reminder</td>
    <td valign="top"><a href="docs/screenshots/break-agents.png"><img src="docs/screenshots/thumbs/break-agents.jpg" width="100%" alt="Break screen with stand-in Claude Code, Codex, Antigravity and Grok agents"></a><br><b>Break screen</b> with ideas and the Codex pet. Claude Code, Codex, Antigravity and Grok agents need <a href="https://www.superlogical.com/rex">Rex</a> (Superlogical's terminal, in beta for Mac); without Rex, only the pet walks out.</td>
    <td valign="top"><a href="docs/screenshots/break-history.png"><img src="docs/screenshots/thumbs/break-history.jpg" width="100%" alt="Break history with daily and weekly totals"></a><br><b>Break history</b> tracks time away and rests</td>
  </tr>
</table>

[All features →](docs/features.md)

### For coding agents

Coding agents can run `/Applications/Pulse.app/Contents/Helpers/pulse usage [--json]` straight from inside the app to read live limits, per-model caps, Antigravity pools, forecasts and sign-in health from Pulse with no network calls. Add this to their instructions (`CLAUDE.md`, `AGENTS.md`), or copy it with your app's exact path from **Settings → Agents**:

```markdown
- Pulse reports plan usage for Claude, Codex, Grok and Antigravity: percent used, reset times, forecasts and sign-in health.
  Run '/Applications/Pulse.app/Contents/Helpers/pulse' usage (add --json for data).
  Ask the user how they want it used before acting on what it reports.
```

[Usage command & JSON format →](docs/features.md#usage-command)

## Install

1. [Download Pulse](https://github.com/tommyent/pulse/releases/latest) and open the DMG.
2. Drag Pulse to Applications and open it.
3. Sign in to the provider CLIs you use, or choose **Connect** for Claude and Grok. [Setup details](docs/getting-started.md).

Built for Apple silicon. Tested on macOS 14.6.1, 26.7.3 and 27.2.1. Releases are signed, notarized and update in the app.

## Docs

[Features](docs/features.md) · [Codex pet](docs/codex-pet.md) · [Install and setup](docs/getting-started.md) · [Privacy](docs/privacy.md) · [Build and test](docs/development.md) · [Release notes](docs/releases/)

## Credits and licence

Updates use [Sparkle](https://sparkle-project.org). Pulse is [MIT licensed](LICENSE).
