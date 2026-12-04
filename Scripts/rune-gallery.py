#!/usr/bin/env python3
"""Capture or compare Flotilla's shared 1280×820 fleet fixtures."""
import argparse
import json
import os
from pathlib import Path
import struct
import subprocess
import tempfile
import time

FIXTURES = ("empty", "mixed-statuses", "crash-scenario", "long-titles", "many-projects")


def run(args, **kwargs):
    return subprocess.run(args, check=True, timeout=40, **kwargs)


def capture_mac(app, output, fixture):
    # The Ephemeral executable has a separate bundle identifier, preferences, and socket.
    if not (app / "Contents/MacOS/Flotilla Ephemeral").is_file():
        raise ValueError(f"{app} is not a Flotilla Ephemeral app bundle")
    with tempfile.TemporaryDirectory(prefix="flotilla-mac-gallery-") as support:
        run([
            "swift", Path(__file__).with_name("rune-gallery-mac.swift"), app, fixture, support,
            output / f"{fixture}.mac.png", output / f"{fixture}.mac.json",
        ])


def capture_rune(binary, output, fixture, display):
    run([
        binary, "--fixture", fixture, "--size", "1280x820", "--scale", "1",
        "--at", "1", "--realtime", "--settle", "--snap", output / f"{fixture}.rune.png",
        "--tree", output / f"{fixture}.rune.json",
    ])
    if display is None:
        return

    with subprocess.Popen([binary, "--fixture", fixture], env=os.environ.copy()) as process:
        try:
            if display == "x11":
                window = run(["xdotool", "search", "--sync", "--onlyvisible", "--pid", str(process.pid)],
                             capture_output=True, text=True).stdout.splitlines()[0]
                run(["xdotool", "windowsize", "--sync", window, "1280", "820"])
                time.sleep(0.5)
                shot = output / f"{fixture}.x11.png"
                run(["import", "-window", window, shot])
            else:
                rect = None
                for _ in range(40):
                    result = run(["swaymsg", "-t", "get_tree"], capture_output=True, text=True)
                    window = window_for_pid(json.loads(result.stdout), process.pid)
                    if window is not None:
                        rect = window["rect"]
                        if (rect["x"], rect["y"], rect["width"], rect["height"]) == (0, 0, 1280, 820):
                            break
                        run([
                            "swaymsg", f"[con_id={window['id']}]",
                            "fullscreen disable, floating enable, border none, resize set width 1280 px height 820 px, move absolute position 0 0",
                        ], capture_output=True)
                    time.sleep(0.25)
                else:
                    raise RuntimeError(f"Sway window did not settle at 1280×820: {rect}")
                time.sleep(0.5)
                geometry = f"{rect['x']},{rect['y']} {rect['width']}x{rect['height']}"
                shot = output / f"{fixture}.wayland.png"
                run(["grim", "-g", geometry, shot])
            with shot.open("rb") as png:
                png.seek(16)
                if struct.unpack(">II", png.read(8)) != (1280, 820):
                    raise RuntimeError(f"{shot} was clipped or scaled by the display server")
        finally:
            process.terminate()


def window_for_pid(node, pid):
    if node.get("pid") == pid:
        return node
    for child in node.get("nodes", []) + node.get("floating_nodes", []):
        result = window_for_pid(child, pid)
        if result is not None:
            return result
    return None


def rune_bounds(node):
    if isinstance(node, dict):
        if isinstance(node.get("key"), str) and isinstance(node.get("rect"), list):
            yield node["key"], node["rect"]
        for child in node.values():
            yield from rune_bounds(child)
    elif isinstance(node, list):
        for child in node:
            yield from rune_bounds(child)


def check_rect(fixture, label, actual, expected, threshold=2.0):
    deltas = [abs(a - b) for a, b in zip(actual, expected, strict=True)]
    if max(deltas) > threshold:
        print(f"{fixture} {label} differ by {deltas} pt (actual={actual}, expected={expected})")
        return 1
    return 0


def compare(output, fixture):
    mac = json.loads((output / f"{fixture}.mac.json").read_text())
    rune = dict(rune_bounds(json.loads((output / f"{fixture}.rune.json").read_text())))
    failures = 0

    required_mac = ["Sidebar.Search", "SidebarList", "NewSessionButton"]
    required_rune = ["sidebar", "search-bar", "search", "sidebar-list", "new-session"]
    fleet = json.loads((Path(__file__).resolve().parents[1] / "fixtures" / "fleet" / f"{fixture}.json").read_text())
    first = min(fleet["sessions"], key=lambda session: session["id"]) if fleet["sessions"] else None
    if first is not None:
        required_mac.extend([f"SessionBar-{first['title']}", f"SessionRow-{first['title']}"])
        required_rune.extend(["session-header", "terminal-surface", f"session-row-{first['id']}"])

    for axid in required_mac:
        if axid not in mac:
            print(f"{fixture} mac AXID {axid} missing")
            failures += 1
    for key in required_rune:
        if key not in rune:
            print(f"{fixture} rune key {key} missing")
            failures += 1
    if failures:
        return failures

    mac_sidebar = mac["SidebarList"]
    mac_titlebar_h = 52.0
    rune_sidebar = rune["sidebar"]

    # NewSessionButton / new-session: compare in sidebar-local coordinates and size (44x44).
    mac_fab_local = [
        mac["NewSessionButton"][0] - mac_sidebar[0],
        mac["NewSessionButton"][1],
        mac["NewSessionButton"][2],
        mac["NewSessionButton"][3],
    ]
    rune_fab_local = [
        rune["new-session"][0] - rune_sidebar[0],
        rune["new-session"][1],
        rune["new-session"][2],
        rune["new-session"][3],
    ]
    failures += check_rect(fixture, "NewSessionButton / new-session (sidebar-local)", rune_fab_local, mac_fab_local)

    # Sidebar.Search / search: compare vertical offset from column top and text field height.
    mac_search_y_h = [mac["Sidebar.Search"][1] - mac_titlebar_h, mac["Sidebar.Search"][3]]
    rune_search_y_h = [rune["search"][1] - rune_sidebar[1], rune["search"][3]]
    failures += check_rect(fixture, "Sidebar.Search / search (y_rel, height)", rune_search_y_h, mac_search_y_h)

    # Rune shell invariants against design/tokens.json and docs/screens/*.
    failures += check_rect(fixture, "sidebar", rune_sidebar, [0.0, 0.0, 280.0, 820.0])
    if first is not None:
        failures += check_rect(fixture, "session-header", rune["session-header"], [280.0, 0.0, 1000.0, 44.0])
        failures += check_rect(fixture, "terminal-surface", rune["terminal-surface"], [280.0, 44.0, 1000.0, 776.0])
        row = rune[f"session-row-{first['id']}"]
        failures += check_rect(fixture, f"session-row-{first['id']} (x, w)", [row[0], row[2]], [8.0, 264.0])
    return failures


def write_gallery(output):
    panels = []
    for fixture in FIXTURES:
        images = []
        for suffix, label in (("mac", "macOS"), ("rune", "Rune")):
            name = f"{fixture}.{suffix}.png"
            if (output / name).is_file():
                images.append(
                    f'<figure><figcaption>{label}</figcaption><a href="{name}">'
                    f'<img src="{name}" alt="{fixture} on {label}" loading="lazy"></a></figure>'
                )
        panels.append(f'<section><h2>{fixture}</h2><div class="captures">{"".join(images)}</div></section>')
    (output / "index.html").write_text(
        """<!doctype html><html lang="en"><meta charset="utf-8">
        <meta name="viewport" content="width=device-width, initial-scale=1">
        <title>Flotilla fleet gallery</title>
        <style>
        body { font: 15px system-ui, sans-serif; background: #0a0a0c; color: #e5e5e5; margin: 24px; }
        .captures { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 300px), 1fr)); gap: 12px; }
        figure { margin: 0; min-width: 0; } figcaption { margin-bottom: 6px; }
        img { display: block; width: 100%; }
        </style><main><h1>Flotilla fleet gallery</h1>"""
        + "".join(panels) + "</main></html>\n"
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    source = parser.add_mutually_exclusive_group(required=True)
    source.add_argument("--mac-app", type=Path)
    source.add_argument("--rune-bin", type=Path)
    source.add_argument("--compare", action="store_true")
    parser.add_argument("--display", choices=("x11", "wayland"), help="also save a native Linux capture for diagnostics")
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    failures = 0
    for fixture in FIXTURES:
        if args.compare:
            failures += compare(args.output, fixture)
        elif args.mac_app:
            capture_mac(args.mac_app.resolve(), args.output, fixture)
        else:
            capture_rune(args.rune_bin.resolve(), args.output, fixture, args.display)
    write_gallery(args.output)
    return int(failures > 0)


if __name__ == "__main__":
    raise SystemExit(main())
