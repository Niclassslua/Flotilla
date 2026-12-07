#!/usr/bin/env python3
"""Capture or compare Flotilla's shared 1280×820 fleet fixtures."""
import argparse
from contextlib import contextmanager
from html import escape
import json
import os
from pathlib import Path
import re
import shutil
import struct
import subprocess
import tempfile
import time

FIXTURES = ("empty", "mixed-statuses", "crash-scenario", "long-titles", "many-projects")
FLEET = Path(__file__).resolve().parents[1] / "fixtures" / "fleet"
SIZE = (1280, 820)
PLATFORMS = (("mac", "macOS"), ("rune", "Rune"))


def run(args, **kwargs):
    return subprocess.run(args, check=True, timeout=40, **kwargs)


def capture_mac(app, output, fixture, stem, geometry=(), appearance="dark"):
    # The Ephemeral executable has a separate bundle identifier, preferences, and socket.
    if not (app / "Contents/MacOS/Flotilla Ephemeral").is_file():
        raise ValueError(f"{app} is not a Flotilla Ephemeral app bundle")
    env = dict(os.environ, FLOTILLA_FIXTURE_APPEARANCE=appearance)
    with tempfile.TemporaryDirectory(prefix="flotilla-mac-gallery-") as support:
        run([
            "swift", Path(__file__).with_name("rune-gallery-mac.swift"), app, fixture, support,
            output / f"{stem}.mac.png", output / f"{stem}.mac.json", *geometry,
        ], env=env)


@contextmanager
def rune_profile():
    with tempfile.TemporaryDirectory(prefix="flotilla-rune-gallery-") as root:
        env = dict(os.environ, FLOTILLA_RUNE_DATA_DIR=f"{root}/data",
                   TMUX_TMPDIR=root, FLOTILLA_RUNE_TMUX_SOCKET="gallery")
        try:
            yield env
        finally:
            if tmux := shutil.which("tmux"):
                subprocess.run([tmux, "-L", "gallery", "kill-server"], env=env,
                               capture_output=True, timeout=5)


def capture_rune(binary, output, fixture, display, stem, appearance="dark"):
    with rune_profile() as env:
        run([
            binary, "--fixture", fixture, "--appearance", appearance, "--size", "1280x820", "--scale", "1",
            "--at", "1", "--realtime", "--settle", "--snap", output / f"{stem}.rune.png",
            "--tree", output / f"{stem}.rune.json",
        ], env=env)
        if display is not None:
            capture_native_rune(binary, output, fixture, display, stem, env)


def capture_native_rune(binary, output, fixture, display, stem, env):
    native_env = env.copy()
    if display == "x11":
        native_env.pop("WAYLAND_DISPLAY", None)
        native_env.pop("WAYLAND_SOCKET", None)
    else:
        native_env.pop("DISPLAY", None)
    with subprocess.Popen([binary, "--fixture", fixture], env=native_env) as process:
        try:
            if display == "x11":
                window = run(["xdotool", "search", "--sync", "--onlyvisible", "--pid", str(process.pid)],
                             capture_output=True, text=True).stdout.splitlines()[0]
                run(["xdotool", "windowsize", "--sync", window, "1280", "820"])
                time.sleep(0.5)
                shot = output / f"{stem}.x11.png"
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
                shot = output / f"{stem}.wayland.png"
                run(["grim", "-g", geometry, shot])
            if png_size(shot) != SIZE:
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
    first = first_session(fixture)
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

    # Rune shell invariants against the shared tokens in design/tokens.json.
    failures += check_rect(fixture, "sidebar", rune_sidebar, [0.0, 0.0, 280.0, 820.0])
    if first is not None:
        failures += check_rect(fixture, "session-header", rune["session-header"], [280.0, 0.0, 1000.0, 44.0])
        failures += check_rect(fixture, "terminal-surface", rune["terminal-surface"], [280.0, 44.0, 1000.0, 776.0])
        row = rune[f"session-row-{first['id']}"]
        failures += check_rect(fixture, f"session-row-{first['id']} (x, w)", [row[0], row[2]], [8.0, 264.0])
    return failures


def fleet_sessions(fixture):
    return json.loads((FLEET / f"{fixture}.json").read_text())["sessions"]


def first_session(fixture):
    return min(fleet_sessions(fixture), key=lambda session: session["id"], default=None)


def png_size(path):
    with path.open("rb") as png:
        header = png.read(24)
    if len(header) != 24 or header[:16] != b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR":
        raise ValueError(f"{path.name} has an invalid PNG header")
    return struct.unpack(">II", header[16:24])


def baseline_cases(appearance="dark"):
    for fixture in FIXTURES:
        selected = first_session(fixture)
        yield {
            "fixture": fixture,
            "surface": "focus" if selected else "overview",
            "appearance": appearance,
            "size": list(SIZE),
            "scale": 1,
            "project": selected["project_id"] if selected else None,
            "session": selected["id"] if selected else None,
        }


def wave1_cases():
    first = first_session("mixed-statuses")
    return [
        {
            "fixture": "mixed-statuses",
            "surface": "grid",
            "appearance": "dark",
            "size": list(SIZE),
            "scale": 1,
            "project": None,
            "session": None,
            "controls": {
                "Session group bar": ("Sessions.GroupBar", "sessions-group-bar"),
                "All group chip": ("Sessions.Group-All", "sessions-group-all"),
                "Grid view": ("GridView", "grid-view"),
                "Grid dim button": ("Grid.DimButton", "grid-dim-button"),
                "Grid add-all button": ("Grid.AddAllButton", "grid-add-all-button"),
                "Grid empty button": ("Grid.EmptyButton", "grid-empty-button"),
            },
        },
        {
            "fixture": "mixed-statuses",
            "surface": "grid-scoped",
            "appearance": "dark",
            "size": list(SIZE),
            "scale": 1,
            "project": first["project_id"],
            "session": None,
            "controls": {
                "Session group bar": ("Sessions.GroupBar", "sessions-group-bar"),
                "Flotilla group chip": ("Sessions.Group-Flotilla", "sessions-group-flotilla"),
                "Grid view": ("GridView", "grid-view"),
            },
        },
        {
            "fixture": "mixed-statuses",
            "surface": "board",
            "appearance": "dark",
            "size": list(SIZE),
            "scale": 1,
            "project": None,
            "session": None,
            "controls": {
                "Session group bar": ("Sessions.GroupBar", "sessions-group-bar"),
                "Kanban board": ("KanbanBoard", "kanban-board"),
                "Working column": ("KanbanColumn-Working-Header", "kanban-column-working"),
                "Waiting column": ("KanbanColumn-Waiting-Header", "kanban-column-waiting"),
                "Ready column": ("KanbanColumn-Ready for Review-Header", "kanban-column-ready"),
                "Crashed column": ("KanbanColumn-Crashed-Header", "kanban-column-crashed"),
            },
        },
        {
            "fixture": "mixed-statuses",
            "surface": "home",
            "appearance": "dark",
            "size": list(SIZE),
            "scale": 1,
            "project": None,
            "session": None,
            "controls": {
                "Home dashboard": ("HomeDashboard", "home-dashboard"),
                "Recent projects": ("Home.RecentProjects", "home-recent-projects"),
                "Widgets grid": ("Home.Widgets.Grid", "home-widgets-grid"),
            },
        },
    ]


def wave2_cases():
    return [
        {
            "fixture": "parity-git",
            "surface": "project-overview",
            "appearance": "dark",
            "size": [1726, 820],
            "scale": 1,
            "project": "11111111-0000-4000-8000-000000000001",
            "session": None,
            "controls": {
                "Project overview": ("ProjectOverview", "project-overview"),
                "Worktrees section": ("ProjectWorktreesSection", "project-worktrees"),
            },
        },
        {
            "fixture": "parity-git",
            "surface": "project-git-commits",
            "appearance": "dark",
            "size": [1726, 820],
            "scale": 1,
            "project": "11111111-0000-4000-8000-000000000001",
            "session": None,
            "controls": {
                "Scope picker": ("ProjectGit.ScopePicker", "project-git-scope"),
                "Commits subtab": ("ProjectGit.SubTab-Commits", "project-git-commits"),
                "Changes subtab": ("ProjectGit.SubTab-Changes", "project-git-changes"),
            },
        },
        {
            "fixture": "parity-git",
            "surface": "files",
            "appearance": "dark",
            "size": [1726, 820],
            "scale": 1,
            "project": "11111111-0000-4000-8000-000000000001",
            "session": None,
            "controls": {
                "File list": ("FileBrowser.List", "project-files-list"),
                "Save button": ("FileBrowser.SaveButton", "project-files-save"),
            },
        },
        {
            "fixture": "parity-git",
            "surface": "issues",
            "appearance": "dark",
            "size": [1726, 820],
            "scale": 1,
            "project": "11111111-0000-4000-8000-000000000001",
            "session": None,
            "controls": {
                "Issues search": ("ProjectIssues.Search", "project-issues-search"),
                "Issues filter": ("ProjectIssues.Filter", "project-issues-filter"),
            },
        },
        {
            "fixture": "parity-git",
            "surface": "rules",
            "appearance": "dark",
            "size": [1726, 820],
            "scale": 1,
            "project": "11111111-0000-4000-8000-000000000001",
            "session": None,
            "controls": {
                "Knowledge search": ("Knowledge.SearchField", "project-knowledge-search"),
                "Knowledge table": ("Knowledge.Ledger.Table", "project-knowledge-table"),
            },
        },
        {
            "fixture": "mixed-statuses",
            "surface": "settings",
            "appearance": "dark",
            "size": [800, 628],
            "scale": 1,
            "project": None,
            "session": None,
            "controls": {
                "Settings general tab": ("settings.sidebar.general", "settings.sidebar.general"),
                "Settings appearance tab": ("settings.sidebar.appearance", "settings.sidebar.appearance"),
            },
        },
    ]


def case_stem(case):
    names = [case[key] for key in ("fixture", "surface", "appearance")]
    if any(not isinstance(name, str) or not re.fullmatch(r"[a-z0-9][a-z0-9-]*", name) for name in names):
        raise ValueError(f"Invalid capture case names: {names}")
    width, height = case["size"]
    scale = case["scale"]
    if any(type(n) is not int or n <= 0 for n in (width, height, scale)):
        raise ValueError(f"Invalid logical size or scale for {names}")
    return f'{".".join(names)}.{width}x{height}@{scale}x'


def controls_for(case):
    controls = {
        "Project tool rail": ("ProjectToolRail", "project-tool-rail"),
        "Global bar": ("Gallery.NativeToolbar", "global-bar"),
        "Global bar wordmark": ("TopBar.Logo", "global-bar-logo"),
        "Back": ("Toolbar.Back", "global-back"),
        "Forward": ("Toolbar.Forward", "global-forward"),
        "Command palette": ("Toolbar.CommandPalette", "global-command-palette"),
        "Navigator list": ("SidebarList", "sidebar-list"),
        "Navigator search": ("Sidebar.Search", "search"),
        "New Session": ("NewSessionButton", "new-session"),
    }
    session_id = case["session"]
    if session_id:
        title = case.get("session_title")
        if title is None:
            title = next((item["title"] for item in fleet_sessions(case["fixture"]) if item["id"] == session_id), None)
            if title is None:
                raise ValueError(f"{session_id} is not in {case['fixture']}; supply session_title for manual captures")
        controls.update({
            "Selected session row": (f"SessionRow-{title}", f"session-row-{session_id}"),
            "Session bar": (f"SessionBar-{title}", "session-header"),
            "Terminal surface": (f"TerminalView-{title}", "terminal-surface"),
        })
    elif case["surface"] == "overview":
        controls["Overview"] = ("HomeDashboard", "home-dashboard")
    controls.update(case.get("controls", {}))
    return controls


def whole_window_case(output, case, stem):
    width, height = case["size"]
    scale = case["scale"]
    controls = controls_for(case)
    issues, captures, rows = [], [], []
    bounds = {}
    for index, (platform, label) in enumerate(PLATFORMS):
        shot = output / f"{stem}.{platform}.png"
        tree = output / f"{stem}.{platform}.json"
        for path in (shot, tree):
            if not path.is_file():
                issues.append(f"Missing capture {path.name}")
        if tree.is_file():
            try:
                data = json.loads(tree.read_text())
                bounds[platform] = data if platform == "mac" else dict(rune_bounds(data))
                if not isinstance(bounds[platform], dict) or not bounds[platform]:
                    raise ValueError("no control bounds")
                frame = None
                if platform == "mac":
                    frame = data.get("Gallery.Window")
                elif isinstance(data, dict) and isinstance(data.get("accessibility"), dict):
                    frame = data["accessibility"].get("bounds")
                if frame is not None and frame != [0, 0, width, height]:
                    raise ValueError(f"content frame {frame}, expected [0, 0, {width}, {height}]")
            except (ValueError, TypeError) as error:
                bounds.pop(platform, None)
                issues.append(f"Invalid capture {tree.name} ({error})")
        if shot.is_file():
            try:
                pixels = png_size(shot)
                if pixels != (width * scale, height * scale):
                    raise ValueError(f"{pixels[0]} × {pixels[1]} pixels, expected {width * scale} × {height * scale}")
            except ValueError as error:
                issues.append(f"Invalid capture {shot.name} ({error})")
            else:
                anchors = bounds.get(platform, {})
                rects = [(name, anchors.get(keys[index])) for name, keys in controls.items()]
                outlines = "".join(
                    f'<rect x="{r[0]}" y="{r[1]}" width="{r[2]}" height="{r[3]}"><title>{escape(name)}</title></rect>'
                    for name, r in rects if valid_rect(r)
                )
                captures.append(
                    f'<figure><figcaption>{label}'
                    + (f' · <a href="{tree.name}">Bounds JSON</a>' if tree.is_file() else "")
                    + f'</figcaption><a class="capture" href="{shot.name}">'
                    f'<img src="{shot.name}" alt="{stem} on {label}" loading="lazy">'
                    f'<svg viewBox="0 0 {width} {height}" aria-hidden="true">{outlines}</svg></a></figure>'
                )
    native_links = []
    for display in ("x11", "wayland"):
        native = output / f"{stem}.{display}.png"
        if native.is_file():
            native_links.append(f'<a href="{native.name}">Rune {display} capture</a>')
    native_captures = f'<p>{" · ".join(native_links)}</p>' if native_links else ""

    for name, (mac_key, rune_key) in controls.items():
        cells, rectangles = [], []
        for (platform, label), key in zip(PLATFORMS, (mac_key, rune_key), strict=True):
            rect = bounds.get(platform, {}).get(key)
            rectangles.append(rect)
            if bounds.get(platform) is None:
                value = "Capture unavailable"
            elif not valid_rect(rect):
                value = "Missing" if rect is None else "Invalid bounds"
                issues.append(f"{label} {name} ({key}) {value.lower()}")
            else:
                value = format_rect(rect)
            cells.append(f"<td><code>{escape(key)}</code><br>{value}</td>")
        delta = "—"
        if all(map(valid_rect, rectangles)):
            delta_rect = [rune - mac for mac, rune in zip(*rectangles, strict=True)]
            delta = format_rect(delta_rect)
            if max(map(abs, delta_rect)) > 2:
                delta += " · review"
        rows.append(f'<tr><th scope="row">{escape(name)}</th>{"".join(cells)}<td>{delta}</td></tr>')

    notices = "".join(f"<li>{escape(issue)}</li>" for issue in issues)
    project = escape(case["project"] or "none")
    session = escape(case["session"] or "none")
    chrome = bounds.get("mac", {})
    native_buttons = ", ".join(
        f"{button} {format_rect(rect)}"
        for button in ("Close", "Minimize", "Zoom")
        if valid_rect(rect := chrome.get(f"Gallery.Native.{button}"))
    )
    section = (
        f'<section><h2>{stem}</h2><p>Project {project} · Session {session}</p>'
        f'<ul>{notices}</ul><div class="captures">{"".join(captures)}</div>'
        f'{native_captures}'
        f'<p>macOS native window buttons · {native_buttons or "Bounds unavailable"}</p>'
        '<table><thead><tr><th>Control</th><th>macOS AXID and bounds</th><th>Rune key and bounds</th>'
        f'<th>Rune − macOS</th></tr></thead><tbody>{"".join(rows)}</tbody></table></section>'
    )
    return section, issues


def valid_rect(rect):
    return (isinstance(rect, list) and len(rect) == 4
            and all(type(value) in (int, float) and abs(value) < float("inf") for value in rect)
            and min(rect[2:]) > 0)


def format_rect(rect):
    return "[" + ", ".join(f"{value:g}" for value in rect) + "]"


def write_whole_window_gallery(output, cases):
    sections = []
    missing = 0
    stems = set()
    for case in cases:
        stem = case_stem(case)
        if stem in stems:
            raise ValueError(f"Duplicate capture case {stem}; give distinct selections distinct surface names")
        stems.add(stem)
        section, issues = whole_window_case(output, case, stem)
        sections.append(section)
        for issue in issues:
            print(f"{stem} · {issue}")
        missing += len(issues)
    intro = (
        "<p>Bounds are [x, y, width, height] in logical points from the top-left of each app's full content. "
        "Hover or focus a capture to see mapped bounds. Deltas over 2 pt flag geometry for visual review.</p>"
        "<h2>Native window chrome</h2><p>The app-owned global controls in the macOS toolbar stay in the "
        "comparison. macOS traffic lights are recorded separately. Window shadows and external window manager "
        "decorations are outside the paired content. Native chrome approval is recorded by the reviewer.</p>"
    )
    write_index(output, "Flotilla whole-window gallery", intro + "".join(sections))
    return missing


def write_gallery(output):
    panels = []
    for fixture in FIXTURES:
        images = []
        for suffix, label in PLATFORMS:
            name = f"{fixture}.{suffix}.png"
            if (output / name).is_file():
                images.append(
                    f'<figure><figcaption>{label}</figcaption><a class="capture" href="{name}">'
                    f'<img src="{name}" alt="{fixture} on {label}" loading="lazy"></a></figure>'
                )
        panels.append(f'<section><h2>{fixture}</h2><div class="captures">{"".join(images)}</div></section>')
    write_index(output, "Flotilla fleet gallery", "".join(panels))


def write_index(output, title, content):
    (output / "index.html").write_text(
        """<!doctype html><html lang="en"><meta charset="utf-8">
        <meta name="viewport" content="width=device-width, initial-scale=1">
        <title>""" + title + """</title>
        <style>
        body { font: 15px system-ui, sans-serif; background: #0a0a0c; color: #e5e5e5; margin: 24px; }
        .captures { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 300px), 1fr)); gap: 12px; }
        figure { margin: 0; min-width: 0; } figcaption { margin-bottom: 6px; }
        a { color: #a4d5ff; } .capture { display: block; position: relative; }
        img { display: block; width: 100%; }
        svg { position: absolute; inset: 0; width: 100%; height: 100%; visibility: hidden; }
        .capture:is(:hover, :focus) svg { visibility: visible; }
        svg rect { fill: none; stroke: cyan; stroke-width: 1.5; pointer-events: all; }
        table { border-collapse: collapse; } th, td { padding: 6px 12px; text-align: left; border: 1px solid #444; }
        </style><main><h1>""" + title + "</h1>" + content + "</main></html>\n"
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    source = parser.add_mutually_exclusive_group(required=True)
    source.add_argument("--mac-app", type=Path)
    source.add_argument("--rune-bin", type=Path)
    source.add_argument("--compare", action="store_true")
    parser.add_argument("--whole-window", action="store_true", help="use the whole-window capture names and report")
    parser.add_argument("--suite", choices=("baseline", "baseline-light", "wave1", "wave2"), default="baseline",
                        help="built-in whole-window case suite when --cases is omitted")
    parser.add_argument("--cases", type=Path, help="JSON case list for a whole-window comparison")
    parser.add_argument("--display", choices=("x11", "wayland"), help="also save a native Linux capture for diagnostics")
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    if args.cases and not (args.whole_window and args.compare):
        parser.error("--cases requires --whole-window --compare")
    args.output.mkdir(parents=True, exist_ok=True)
    if args.whole_window:
        if args.cases:
            cases = json.loads(args.cases.read_text())
        elif args.suite == "baseline-light":
            cases = list(baseline_cases("light"))
        elif args.suite == "wave1":
            cases = wave1_cases()
        elif args.suite == "wave2":
            cases = wave2_cases()
        else:
            cases = list(baseline_cases("dark"))
        if not isinstance(cases, list) or not cases:
            parser.error("--cases must contain a nonempty JSON list")
        if args.compare:
            return int(write_whole_window_gallery(args.output, cases) > 0)
        for case in cases:
            fixture = case["fixture"]
            appearance = case.get("appearance", "dark")
            stem = case_stem(case)
            if args.mac_app:
                capture_mac(args.mac_app.resolve(), args.output, fixture, stem, (*map(str, SIZE), "1"), appearance=appearance)
            else:
                capture_rune(args.rune_bin.resolve(), args.output, fixture, args.display, stem, appearance=appearance)
        write_whole_window_gallery(args.output, cases)
        return 0
    failures = 0
    for fixture in FIXTURES:
        if args.compare:
            failures += compare(args.output, fixture)
        elif args.mac_app:
            capture_mac(args.mac_app.resolve(), args.output, fixture, fixture)
        else:
            capture_rune(args.rune_bin.resolve(), args.output, fixture, args.display, fixture)
    write_gallery(args.output)
    return int(failures > 0)


if __name__ == "__main__":
    raise SystemExit(main())
