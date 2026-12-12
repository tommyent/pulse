<h1 align="center">
  <img src="docs/brand/pulse-icon.png" width="96" height="96" alt="Pulse app icon"><br>
  Pulse
</h1>

<p align="center">Floating usage rings for Claude, Codex, Grok and Antigravity, plus a ring for your Rex agents, a Codex pet, battery status and break reminders.</p>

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
    <td width="33%" valign="top"><a href="docs/screenshots/usage-card.png"><img src="docs/screenshots/thumbs/usage-card.jpg" width="100%" alt="Claude usage card with forecast lines beside the rail"></a><br><b>Usage rings</b> show limits and reset times</td>
    <td width="33%" valign="top"><a href="docs/screenshots/pet-card.png"><img src="docs/screenshots/thumbs/pet-card.jpg" width="100%" alt="Codex pet card with a short chat and voice button"></a><br><b>Codex pet</b> for text and live voice</td>
    <td width="33%" valign="top"><a href="docs/screenshots/battery-card.png"><img src="docs/screenshots/thumbs/battery-card.jpg" width="100%" alt="Battery card with charge, power draw and health"></a><br><b>Battery card</b> and low-charge alerts</td>
  </tr>
  <tr>
    <td valign="top"><a href="docs/screenshots/agents-card.png"><img src="docs/screenshots/thumbs/agents-card.jpg" width="100%" alt="Agents card beside the rail with sample agents grouped by Mac"></a><br><b>Agents ring</b> tracks <a href="https://www.superlogical.com/rex">Rex</a> agents across Macs. It's off by default. Turn it on in Settings → Agents, then click the ring or press ⌥⌘K for the card.</td>
    <td valign="top"><a href="docs/screenshots/agents-popup.png"><img src="docs/screenshots/thumbs/agents-popup.jpg" width="100%" alt="Pop-up beside the agents ring with sample approvals and a question"></a><br><b>Agent pop-up</b> opens when an agent waits or fails. Click a row to see that pane in Rex.</td>
    <td valign="top"><a href="docs/screenshots/theme-glacier.webp"><img src="docs/screenshots/thumbs/theme-glacier.jpg" width="100%" alt="Glacier theme with an ice-blue usage card and rail"></a><br><b>Themes</b> include Glass, Gloss, Flat, Groove and ten more, such as Glacier. Browse, import and remove them in Settings → Appearance. Use Copy Agent Prompt, then paste the line into your coding agent to have it make a JSON theme.</td>
  </tr>
  <tr>
    <td valign="top"><a href="docs/screenshots/break-countdown.png"><img src="docs/screenshots/thumbs/break-countdown.jpg" width="100%" alt="A break countdown beside the rail"></a><br><b>Break countdown</b> before each reminder</td>
    <td valign="top"><a href="docs/screenshots/break-agents.png"><img src="docs/screenshots/thumbs/break-agents.jpg" width="100%" alt="Break screen with stand-in Claude Code, Codex, Antigravity and Grok agents"></a><br><b>Break screen</b> with two sets of seven backgrounds, ideas, the Codex pet and your Rex agents</td>
    <td valign="top"><a href="docs/screenshots/break-history.png"><img src="docs/screenshots/thumbs/break-history.jpg" width="100%" alt="Break history with daily and weekly totals"></a><br><b>Break history</b> tracks breaks and time away</td>
  </tr>
</table>

In **Settings → Appearance**, choose the original seven break backgrounds or [preview the seven new scenes in V2](docs/screenshots/break-backgrounds.png). With **Holiday surprises** on, a silent Christmas film plays on December 24 and 25. Escape leaves the break on screen. Click **Back to Work** to end it early.

[All features →](docs/features.md)

### For coding agents

The bundled `pulse usage` command prints Pulse's saved usage, forecasts and sign-in health without making network calls, with or without Rex. Add these lines to your agent's `CLAUDE.md` or `AGENTS.md`. Copy them from **Settings → Agents → Usage command** to get your app's exact path.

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

macOS 14.0 or later. Apple silicon. Releases are signed, notarized and update in the app.

Windows: an alpha with the usage rings, the cards and the `pulse usage` command is in [windows/](windows/README.md). It is unsigned and doesn't update itself yet.

## Docs

[Features](docs/features.md) · [Codex pet](docs/codex-pet.md) · [Install and setup](docs/getting-started.md) · [Privacy](docs/privacy.md) · [Build and test](docs/development.md) · [Release notes](docs/releases/)

## Credits and licence

Updates use [Sparkle](https://sparkle-project.org). Pulse is [MIT licensed](LICENSE).
