#!/usr/bin/env python3
"""Seed Pulse Preview's state.json from a real Pulse state.json (read-only on real side).

Preserves the user's appearance (mode, themes, finishes, wallpapers, crops), turns break reminders
and battery alerts off with complete Codable defaults so AppState.Persisted decodes with zero loss,
and mirrors the rail's dock edge onto the opposite screen edge.
"""
import json
import os
import sys

DEFAULT_BREAKS = {
    "enabled": False,
    "microEvery": 1200,
    "microLength": 20,
    "longEnabled": True,
    "longEvery": 3600,
    "longLength": 300,
    "color": "amber",
    "showAgents": True,
    "partyMode": True,
    "holidays": True,
    "ideas": True,
    "ideaLevel": 0,
    "ownIdeas": "",
    "awayMode": "idle",
    "waitForCalls": True,
    "startSound": "Blow",
    "endSound": "Glass",
}

DEFAULT_BATTERY = {
    "showInRail": True,
    "alerts": False,
    "lowPercent": 20,
    "criticalPercent": 10,
    "lowSound": "Glass",
    "lowLoops": False,
    "criticalSound": "Sosumi",
    "criticalLoops": True,
    "pushover": True,
}

OPPOSITE_EDGE = {"right": "left", "left": "right", "top": "bottom", "bottom": "top"}


def seed(real_path: str, preview_path: str) -> None:
    state = {}
    if os.path.isfile(real_path):
        with open(real_path, "r", encoding="utf-8") as fh:
            state = json.load(fh)

    breaks = {**DEFAULT_BREAKS, **(state.get("breakSettings") or {})}
    breaks["enabled"] = False
    state["breakSettings"] = breaks

    battery = {**DEFAULT_BATTERY, **(state.get("batterySettings") or {})}
    battery["alerts"] = False
    state["batterySettings"] = battery

    real_dock = state.get("dock") or "right"
    state["dock"] = OPPOSITE_EDGE.get(real_dock, "left")
    state["tucked"] = False
    state["showOverlay"] = True

    os.makedirs(os.path.dirname(os.path.abspath(preview_path)), exist_ok=True)
    with open(preview_path, "w", encoding="utf-8") as fh:
        json.dump(state, fh, indent=2, sort_keys=True)
        fh.write("\n")


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.stderr.write("Usage: seed-preview-state.py <real-state.json> <preview-state.json>\n")
        sys.exit(2)
    seed(sys.argv[1], sys.argv[2])
