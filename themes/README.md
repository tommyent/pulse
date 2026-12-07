# Pulse themes

Colour themes for Pulse's rail, usage cards and menu. Each theme is one JSON file, and the picture beside it is that theme drawn by Pulse itself.

## Install a theme

1. Download the theme's `.json` file.
2. In Pulse, open **Settings › Appearance** and drop the file onto the pane — or click the current theme button (**Browse and Import…**) and click **Import…** (or drop the file onto the theme list). Pulse copies the file into its Themes folder, selects it under **Imported**, and shows a preview.
3. Click **Use for Dark Look** or **Use for Light Look** to switch to it, or **Done** to keep it in your list for later. You can also put files straight into Pulse's Themes folder (**More › Open Themes Folder** in the theme list opens it): Pulse picks them up by itself.

A light theme fits Light look, a dark theme fits Dark look, and one marked `"any"` fits both. If you import a theme that only fits the other look, Pulse keeps it selected under **Imported** while the list is open and lets you click **Use for Light Look** (or **Use for Dark Look**) to save it for that look without changing your Mode.

## Built into Pulse

These ten come with Pulse (the releases after 0.5.0), so there's nothing to install: they're already in the theme menus.

<table>
<tr>
<td align="center"><img src="glacier.png" width="150" alt="Glacier"><br><a href="glacier.json"><b>Glacier</b></a><br>Light · Grok</td>
<td align="center"><img src="orchard.png" width="150" alt="Orchard"><br><a href="orchard.json"><b>Orchard</b></a><br>Light · Grok</td>
<td align="center"><img src="matcha-washi.png" width="150" alt="Matcha Washi"><br><a href="matcha-washi.json"><b>Matcha Washi</b></a><br>Light · Gemini 4 Hydrogen</td>
<td align="center"><img src="linen.png" width="150" alt="Linen"><br><a href="linen.json"><b>Linen</b></a><br>Light · Grok</td>
<td align="center"><img src="abyss.png" width="150" alt="Abyss"><br><a href="abyss.json"><b>Abyss</b></a><br>Dark · Grok</td>
</tr>
<tr>
<td align="center"><img src="forest-canopy.png" width="150" alt="Forest Canopy"><br><a href="forest-canopy.json"><b>Forest Canopy</b></a><br>Dark · Gemini 4 Hydrogen</td>
<td align="center"><img src="velvet.png" width="150" alt="Velvet"><br><a href="velvet.json"><b>Velvet</b></a><br>Dark · Grok</td>
<td align="center"><img src="synthwave-chrome.png" width="150" alt="Synthwave Chrome"><br><a href="synthwave-chrome.json"><b>Synthwave Chrome</b></a><br>Dark · Gemini 4 Hydrogen</td>
<td align="center"><img src="espresso-brass.png" width="150" alt="Espresso Brass"><br><a href="espresso-brass.json"><b>Espresso Brass</b></a><br>Dark · Gemini 4 Hydrogen</td>
<td align="center"><img src="newsprint.png" width="150" alt="Newsprint"><br><a href="newsprint.json"><b>Newsprint</b></a><br>Dark · Grok</td>
</tr>
</table>

## More themes

<table>
<tr>
<td align="center"><img src="blueprint-vellum.png" width="150" alt="Blueprint Vellum"><br><a href="blueprint-vellum.json"><b>Blueprint Vellum</b></a><br>Light · Gemini 4 Hydrogen</td>
<td align="center"><img src="sunlit-terracotta.png" width="150" alt="Sunlit Terracotta"><br><a href="sunlit-terracotta.json"><b>Sunlit Terracotta</b></a><br>Light · Gemini 4 Hydrogen</td>
<td align="center"><img src="abyssal-trench.png" width="150" alt="Abyssal Trench"><br><a href="abyssal-trench.json"><b>Abyssal Trench</b></a><br>Dark · Gemini 4 Hydrogen</td>
<td align="center"><img src="atlas.png" width="150" alt="Atlas"><br><a href="atlas.json"><b>Atlas</b></a><br>Dark · Grok</td>
<td align="center"><img src="kiln.png" width="150" alt="Kiln"><br><a href="kiln.json"><b>Kiln</b></a><br>Dark · Grok</td>
</tr>
<tr>
<td align="center"><img src="mangrove.png" width="150" alt="Mangrove"><br><a href="mangrove.json"><b>Mangrove</b></a><br>Dark · Grok</td>
<td align="center"><img src="marquee.png" width="150" alt="Marquee"><br><a href="marquee.json"><b>Marquee</b></a><br>Dark · Grok</td>
<td align="center"><img src="nordic-frost.png" width="150" alt="Nordic Frost"><br><a href="nordic-frost.json"><b>Nordic Frost</b></a><br>Dark · Gemini 4 Hydrogen</td>
<td align="center"><img src="tokyo-neon.png" width="150" alt="Tokyo Neon"><br><a href="tokyo-neon.json"><b>Tokyo Neon</b></a><br>Dark · Gemini 4 Hydrogen</td>
<td align="center"><img src="amber-terminal-glass.png" width="150" alt="Amber Terminal Glass"><br><a href="amber-terminal-glass.json"><b>Amber Terminal Glass</b></a><br>Any · Gemini 4 Hydrogen</td>
</tr>
</table>

## About the pictures

- Each picture is drawn with Pulse's own views on a grey background. It shows the usage card, the rail opened (the agents ring; rings that are empty, full and at the limit, and one from an older refresh; the battery and the break cup) and the rail at rest.
- In these pictures a flat theme's usage bars come out grey. In Pulse they take the ring's colour.
- Amber Terminal Glass sits on Liquid Glass, which can't be drawn this way, so its picture is a screenshot of Pulse running over a dark desktop.

## Make your own

Pulse's Themes folder holds a guide, `AGENTS.md`, that describes every key in a theme file. To have a coding agent make a theme for you, open the theme list in **Settings › Appearance**, choose **More › Create a Theme…**, and click **Copy Agent Prompt**: it copies one line telling the agent where the folder and its guide are.
