# Pulse themes

<!-- Written by Pulse at each launch. Edits here are overwritten. -->

This folder holds Pulse's themes, one JSON file per theme. Pulse reads every
`*.json` here and lists the good ones in Settings › Appearance, and it reads
a file again within about a second, after edits to it stop: the theme in use
redraws without a relaunch. A theme is data only: colours, sizes and shadows.
No code, no images, no network, and nothing that points outside the file, so
one file is the whole theme: send it to someone, or move it to another Mac,
and it works there.

When someone asks for a theme ("make Pulse warmer", "a green Groove"), you
write a file here. Start from the closest example and change values.

## Settings › Appearance

```
Mode   ( Auto | Light | Dark )
Theme          [ Browse ]
Gloss
```

**Mode** Auto follows the Mac's appearance as it changes; Light and Dark keep
Pulse in one. Pulse draws the **light look** in light and the **dark look**
in dark (in Auto, **Edit Light Look** / **Edit Dark Look** switches which look
you are editing). Each theme says which look it belongs in (`appearance`, below).
Click **Browse** beside **Theme** to open the theme list: **Import…** copies a
theme file into this folder after the same checks as every file here (a `.json`
file dropped on Appearance or on the theme list does the same), selects it under
**Imported**, and offers **Use for Dark Look** / **Use for Light Look** (an
opposite-look import stays selected under **Imported** while the list is open
and saves for its look when you click Use, without changing Mode); **More ›
Export …** saves the selected theme as one file to share; **More › Move to
Trash…** removes an imported theme.

## The files

| File | What it is |
|---|---|
| `classic-glass.json`, `classic-solid.json`, `flat.json`, `groove.json`, `groove-white.json`, `groove-black.json` | Pulse's own themes (Glass, Gloss, Flat and Groove), as examples to copy. They are built into Pulse and always there; these copies are rewritten at each launch, and edits to them never apply (an edited copy is first moved beside it as `<name>.json.replaced-<time>`; if it can't be moved, it stays as it is and its `.error` says why). Copy one under a new name to make your own. |
| `glacier.json`, `orchard.json`, `matcha-washi.json`, `linen.json`, `abyss.json`, `forest-canopy.json`, `velvet.json`, `synthwave-chrome.json`, `espresso-brass.json`, `newsprint.json` | picks from Pulse's theme collection, built in the same way: always there, rewritten at each launch, never read back. Copy one under a new name to change it. |
| `<name>.json` | a theme. `<name>` is its id: what Pulse saves as the chosen theme. Rename the file and it is a different theme. |
| `<name>.error` | written by Pulse when `<name>.json` can't be used: every problem, with the key it is in. Removed once the file is fixed or gone. **Check for it after every edit.** |
| `AGENTS.md` | this guide |

Limits: a theme is a regular file (a link, a pipe or a folder is refused) of
at most 64 KB. Pulse reads at most 50 theme files, in order of name; one past
that isn't read, draws Glass or Gloss if chosen, and the theme list notes the
limit. Pulse marks each `.error` file it writes (an extended attribute) and
removes or rewrites only those: any other `.error` entry is left alone,
whatever it says. In one pass it writes `.error` files for at most 10 theme
files (the theme list's folder-problems disclosure lists every refused file),
each at most 8 KB.

**A file that fails any check never draws.** Pulse keeps showing the last
good version of that theme from this run (or your fallback theme, Glass or Gloss, if it had
none) and writes the reasons to `<name>.error`. The theme list shows refused
files behind its folder-problems disclosure. A theme chosen for a look it
doesn't belong in, or one Pulse doesn't have, draws your fallback theme (Glass
or Gloss) there.
## The format

One theme is one look, in one JSON object:

```
{
  "format": 1,                       required: the format this file is written in
  "name": "Shown in Settings",       required, 1 to 40 characters
  "author": "Who made it",           optional, 1 to 80 characters
  "description": "What it is",       optional, 1 to 300 characters, line breaks allowed
  "appearance": "light",             required: "light", "dark" or "any"
  ...the look's keys (below)...
}
```

- **`format`** is 1. A file with a higher number was made for a newer Pulse,
  and this Pulse says so instead of guessing at it.
- **`appearance`**: `"light"` lists the theme under Light look, `"dark"`
  under Dark look, and `"any"` under both, drawing the same in either mode.
  Pulse's windows take the theme's appearance (system controls, menus): light
  for a light theme, dark for a dark one, and for "any" the one its surface
  reads as (Glass, Gloss and Flat: dark).
- **A flat theme** (no `groove`) is dark only:
  its appearance is "dark", or "any" with a dark surface.

Every key below is required unless it says optional. Keys Pulse doesn't know
are refused, so a typo can't pass silently.

### Value types

- **colour**: a string. `"#RRGGBB"`, `"#RRGGBBAA"`, or exact components
  from 0 to 1: `"0.07,0.07,0.08"` (optionally `",alpha"`). Either may start
  with `srgb:` (the default) or `p3:` (Display P3): `"p3:1,0.40,0.16"`.
  Nothing else (no names, no `rgb()`, no 3-digit hex).
- **shadow**: a list of exactly five values, `[x, y, blur, colour, opacity]`.
  `x`, `y` is the offset (positive is right and down); `blur` is a CSS blur,
  twice SwiftUI's radius; `colour` is a hex colour, or `"accent"` for the
  ring's own colour; `opacity` 0 to 1. A shadow's unit (points, ring units
  or ems) is given with its key. **Inner** shadows shade inside a shape,
  **drop** shadows fall outside it. Light comes from the top left: lit edges
  have negative offsets on an inner shadow's highlight, shadows positive.
- **shadow list**: a list of shadows, at most 4 (at most 2 for `drop`).
- **ring units**: a ring is 100 units across and draws in a box 120 units
  across, so 60 from the centre is the edge of the space it has.

## The look

Set a wallpaper and choose Liquid, Glass or Frosted under **Settings → Appearance**. Older theme files still load with `liquid`, `halo`, `liquidMaterial`, `wash` or `backdrop` present. Pulse ignores those keys.

| Key | Type | What it is |
|---|---|---|
| `accents.claude`, `.codex`, `.grok`, `.antigravity` | colour | each account's ring, bar and tuck tick |
| `accents.antigravity2` | colour | an account's later pool of models (Antigravity's Claude and GPT) |
| `accents.battery` | colour, optional | the battery ring at a normal charge; left out: the system's green. Low and critical stay the system's yellow and red |
| `accents.breakBar` | colour, optional | the break countdown's ring, for the default break colour |
| `surface` | colour | a flat theme's rail, cards and popover; unused by a Groove theme, whose panels draw `groove.slab` (set it to the slab's colour) |
| `glass` | true, optional | a flat theme's panels on untinted dark Liquid Glass instead of `surface` (the Glass theme); flat themes only |
| `gloss` | false, optional | set to `false` to drop the top-left gloss highlight on a flat theme (Flat); flat themes only |
| `border` | colour, optional | a flat theme's even 1 pt edge in one colour instead of the lit rim (Flat); flat themes only |
| `track` | colour | a flat theme's empty ring track |
| `ink.primary` | colour, optional | numbers and titles; left out: the system's label colour |
| `ink.secondary` | colour | captions |
| `ink.alert` | colour, optional | text near a limit, a critical battery; left out: the system's red |
| `stale` | 0 to 1 | the opacity of a ring and number from an earlier refresh |
| `groove` | object, optional | the sculpted look (next section). Left out: a flat theme with these colours |

`gloss` and `border` need a Pulse newer than 0.6.0; Pulse 0.6.0 refuses a file that has them.

### `groove`: the sculpted look

A slab lit from the top left; each ring a channel pressed into it, the
colour lying on the channel's floor, part of it in the wall's shadow; a raised
hub with the logo standing on it; text embossed and icons raised.

| Key | Type | Unit, range | What it is |
|---|---|---|---|
| `slab`, `slabTop`, `slabBottom` | colour | | the slab: its colour, and its gradient's top-left and bottom-right ends (rail, cards, pill, popover, Settings) |
| `grain` | number | 0 to 1 | the slab's fine grain |
| `raise` | shadow list | points, offsets to ±20, blur to 24 | inner shadows: the slab's soft light and dark, then its lit and shaded edges |
| `drop` | shadow list | points, at most 2; offset + blur at most 12 | the slab's shadow on what's behind it; the panel leaves 12 pt around |
| `outer`, `inner` | `{radius, channel, tube}` | ring units: radius 1 to 60, channel and tube 0.5 to 30 | a ring's outer and inner channels: the circle's radius, the channel's width, and the colour's width in it (at most the channel's) |
| `hubSingle`, `hubDouble` | number | ring units, 3 to 60 | the hub's radius with one channel, and with two |
| `floor` | colour | | a channel's floor, where the colour lies |
| `face`, `faceTop`, `faceBottom` | colour | | the hub (and a porthole): its colour, and its gradient's light and dark ends |
| `pressLip` | shadow | ring units, offset and blur to 3 | the light the slab's edge catches below a channel |
| `pressInner` | shadow list | ring units | inner shadows of a channel |
| `tubeBleed` | shadow | ring units | the colour's own glow up the channel's wall; `"accent"` for the ring's colour |
| `tubeInner` | shadow | ring units | an inner shadow on the colour |
| `wall` | shadow, optional | ring units | the channel wall's shadow across the colour; left out or `null`: none |
| `dome` | shadow list | ring units | inner shadows of the hub |
| `bubbleDrop` | shadow | points, offset and blur to 4 | an agent's disc's shadow |
| `bubbleInner` | shadow list | points | an agent's disc's inner shadows |
| `logoDrop` | shadow list | ring units, offset and blur to 8 | the logo standing on the hub |
| `logoInner` | shadow list | ring units | the logo's lit and shaded edges |
| `onFace` | colour | | marks on a hub (Grok's logo, symbols, a ring's text) |
| `type` | shadow list | ems of the text's size, offset and blur to 0.5 | embossed text: a lit edge, then its shadows |
| `glyph` | shadow list | points, offset and blur to 8 | raised icons and logos on the slab |
| `barSlot`, `barFill`, `barRadius` | number | points: slot 2 to 20, fill 1 to 20 and at most the slot, radius 0 to 10 and at most half the slot | a card's bar: the slot's height, the fill's height in it, the corner radius |
| `barFloor` | colour | | the slot's floor |
| `barPress` | shadow list | points, offset and blur to 4 | the slot's inner shadows |
| `barLip` | shadow | points, offset and blur to 3 | the light caught below the slot |
| `fillInner` | shadow list | points, offset and blur to 4 | the fill's inner shadows |
| `fillDrop` | shadow | points, offset and blur to 3 | the fill's shadow in the slot |
| `secondBarGround` | colour | | a later window's bar is its colour halfway to this |
| `porthole` | object, optional | | a dark puck each ring sits in, pressed into a light slab (Groove Black): `{"radius": 1 to 58 ring units, at least the outer channel's edge; "lip": shadow, offset and blur to 2; "inner": shadow list, offset and blur to 10}` |
| `bubble` | colour, optional | | the agents' discs; left out: the hub's face lifted 9% toward white |
| `bubbleInk` | colour, optional | | "+3" on a disc; left out: light grey |
| `discWell` | colour, optional | | the cap disc's well; left out: the floor lifted 16% toward white |
| `discInk` | colour, optional | | the cap disc's level; left out: white |

The rings' geometry must fit: the outer channel inside the box
(`outer.radius + outer.channel / 2` at most 60), the inner channel inside the
outer one, `hubSingle` inside the outer channel, `hubDouble` inside the inner
one, and a porthole around the outer channel.

## Legibility

Pulse does not check contrast for an imported theme — a hard-to-read theme still
loads and draws. Pulse's own themes are held to the thresholds Fable's Groove
designs were measured against (WCAG contrast ratios) and pass them all. If you
want a theme to stay readable, keep to these:

- **Text, 4.5:1**, anywhere along the slab's gradient: from
  `groove.slabTop` through `groove.slab` to `groove.slabBottom`, every colour
  in between too (a flat theme: on `surface`):
  `ink.primary` (the system's white in dark or black in light when left out),
  `ink.secondary`, `ink.alert`, and `ink.primary` at the `stale` opacity.
- **The agents' counter ("+3"), 4.5:1**: `groove.bubbleInk` on
  `groove.bubble`, or Pulse's defaults for whichever is left out.
- **A ring's or a bar's colour, 2.75:1**: every colour in `accents`, on
  `groove.floor` and on `groove.barFloor` (a flat theme: on `surface`).
- **Marks on a hub, 3:1**: `groove.onFace` anywhere along the hub's
  gradient, from `groove.faceTop` through `groove.face` to
  `groove.faceBottom`.

Translucent colours are avoided in Pulse's own themes too, since how well they
read depends on what's behind them. Not measured in Pulse's own themes: the
providers' logos (brand marks), an empty channel against the slab (carried by
its shadow), and a later window's half-strength bar.

Light colours on a white floor fall short first: deepen a colour (same hue,
darker) until it clears the ratio, as Groove White does (Grok's amber becomes
`#986300`).

Increase Contrast (System Settings › Accessibility › Display) makes Pulse
draw ink black or white, drop the wall's shadow, and use Pulse's full
colours on a dark floor; a theme needs nothing for it.

## Worked examples

Each is complete. Save it here under the name given, pick it in Settings ›
Appearance, and check that no `.error` file appears beside it.

**A dark theme**, flat, as `ember.json` (under Dark look):

```json
{
  "format": 1,
  "name": "Ember",
  "author": "Your name",
  "description": "A glossy dark brown flat theme.",
  "appearance": "dark",
  "accents": {
    "claude": "#FF7A45",
    "codex": "#6E95FF",
    "grok": "#FFC24D",
    "antigravity": "#B08CFF",
    "antigravity2": "#5CC4FF"
  },
  "surface": "#1A1412",
  "track": "#2E2622",
  "ink": { "secondary": "#E8DDD8" },
  "stale": 0.5
}
```

**A theme for either mode**, flat on glass, as `ember-glass.json` (under
both menus, drawing the same in each):

```json
{
  "format": 1,
  "name": "Ember Glass",
  "appearance": "any",
  "glass": true,
  "accents": {
    "claude": "#FF7A45",
    "codex": "#6E95FF",
    "grok": "#FFC24D",
    "antigravity": "#B08CFF",
    "antigravity2": "#5CC4FF"
  },
  "surface": "#1A1412",
  "track": "#2E2622",
  "ink": { "secondary": "#E8DDD8" },
  "stale": 0.5
}
```

**A light theme**, sculpted, as `paper.json` (under Light look): Groove
White with warmer Claude and Codex colours. Every `groove` key is there, as
a sculpted theme needs:

```json
{
  "accents" : {
    "antigravity" : "#8354D6",
    "antigravity2" : "#2373AB",
    "battery" : "#247E29",
    "breakBar" : "#7462B8",
    "claude" : "#A8430F",
    "codex" : "#2F5BC9",
    "grok" : "#986300"
  },
  "appearance" : "light",
  "author" : "Your name",
  "description" : "Groove White with warmer colours.",
  "format" : 1,
  "groove" : {
    "barFill" : 6,
    "barFloor" : "#D0D3DA",
    "barLip" : [1, 1, 0.8, "#FFFFFF", 0.95],
    "barPress" : [
      [2, 2.2, 2.6, "#3E4350", 0.75],
      [-1, -1, 1, "#FFFFFF", 1]
    ],
    "barRadius" : 5,
    "barSlot" : 10,
    "bubble" : "#EEF0F3",
    "bubbleDrop" : [1.4, 1.4, 1.2, "#2A2F3A", 0.5],
    "bubbleInk" : "#3C3F45",
    "bubbleInner" : [
      [0.8, 0.8, 0.6, "#FFFFFF", 1],
      [-0.9, -0.9, 0.8, "#5E6472", 0.35]
    ],
    "discInk" : "#2A2C31",
    "discWell" : "#C6C9D1",
    "dome" : [
      [1.2, 1.2, 1.2, "#FFFFFF", 1],
      [-1.6, -1.6, 2, "#5E6472", 0.4]
    ],
    "drop" : [
      [3, 4, 5, "#20242E", 0.38],
      [2, 3, 3, "#20242E", 0.3]
    ],
    "face" : "#E3E5EA",
    "faceBottom" : "#D2D5DC",
    "faceTop" : "#F4F5F8",
    "fillDrop" : [1.2, 1.2, 1.6, "#2A2F3A", 0.45],
    "fillInner" : [
      [1, 1, 1, "#FFFFFF", 0.3],
      [-1, -1, 1.4, "#000000", 0.3]
    ],
    "floor" : "#D0D3DA",
    "glyph" : [
      [-0.7, -0.7, 0.3, "#FFFFFF", 1],
      [1, 1.5, 1.2, "#2A2F3A", 0.5],
      [2.5, 3.5, 5, "#2A2F3A", 0.25]
    ],
    "grain" : 0.05,
    "hubDouble" : 25,
    "hubSingle" : 38.5,
    "inner" : {
      "channel" : 11,
      "radius" : 30.5,
      "tube" : 8
    },
    "logoDrop" : [
      [1.6, 2, 1.4, "#2A2F3A", 0.5],
      [3.2, 4.2, 5, "#2A2F3A", 0.22]
    ],
    "logoInner" : [
      [0.7, 0.7, 0.5, "#FFFFFF", 0.55],
      [-0.8, -0.8, 0.8, "#000000", 0.3]
    ],
    "onFace" : "#1A1B1E",
    "outer" : {
      "channel" : 16,
      "radius" : 46.5,
      "tube" : 12.5
    },
    "pressInner" : [
      [3.4, 3.4, 2.6, "#3E4350", 0.8],
      [-1.8, -1.8, 1.2, "#FFFFFF", 1]
    ],
    "pressLip" : [1.2, 1.2, 0.8, "#FFFFFF", 1],
    "raise" : [
      [7, 7, 10, "#FFFFFF", 0.5],
      [-9, -9, 13, "#5E6472", 0.22],
      [1.2, 1.2, 0.9, "#FFFFFF", 0.95],
      [-1.6, -1.6, 1.6, "#5E6472", 0.5]
    ],
    "secondBarGround" : "#D0D3DA",
    "slab" : "#E3E5EA",
    "slabBottom" : "#D5D8DE",
    "slabTop" : "#F2F3F6",
    "tubeBleed" : [0, 0, 3.4, "accent", 0.22],
    "tubeInner" : [-0.8, -0.8, 1.4, "#000000", 0.2],
    "type" : [
      [-0.05, -0.05, 0.02, "#FFFFFF", 1],
      [0.06, 0.09, 0.06, "#2A2F3A", 0.5],
      [0.14, 0.2, 0.3, "#2A2F3A", 0.28]
    ],
    "wall" : [4.4, 4.4, 3.2, "#1E222B", 0.62]
  },
  "ink" : {
    "alert" : "#B12116",
    "primary" : "#1A1B1E",
    "secondary" : "#3C3F45"
  },
  "name" : "Paper",
  "stale" : 0.65,
  "surface" : "#E3E5EA",
  "track" : "#D0D3DA"
}
```

For other sculpted themes, copy `groove.json` (dark) or `groove-white.json`
(light) and change the values: the accents and `floor` for other colours, or
`outer`, `inner` and the hubs for thinner rings.

## Not yet

Images (a texture, a logo), a command that checks or previews a theme, and an
MCP server may come later. Today a theme is this JSON alone.