#!/usr/bin/env python3
"""Exercise Rune's scripted launch, lifecycle, terminal, and failure flows on Linux.

Build the debug Rune binary first, then pass its absolute path with --binary.
Rune's developer tooling is enabled in debug builds. No VNC desktop or real
provider is needed; all state and the tmux socket live in temporary profiles.
"""

import argparse
import json
import os
from pathlib import Path
import shutil
import signal
import sqlite3
import subprocess
import sys
import tempfile
import time
import uuid


def run(argv, *, env, cwd=None, timeout=30):
    return subprocess.run(
        argv,
        env=env,
        cwd=cwd,
        text=True,
        capture_output=True,
        timeout=timeout,
        check=True,
    )


def labels(node):
    if isinstance(node, dict):
        if isinstance(node.get("name"), str):
            yield node["name"]
        for value in node.values():
            yield from labels(value)
    elif isinstance(node, list):
        for value in node:
            yield from labels(value)


def find_nodes(node, *, key=None, name=None):
    if isinstance(node, dict):
        if (key is None or node.get("key") == key) and (name is None or node.get("name") == name):
            yield node
        for value in node.values():
            yield from find_nodes(value, key=key, name=name)
    elif isinstance(node, list):
        for value in node:
            yield from find_nodes(value, key=key, name=name)


def create_events(
    repo: Path,
    goal: str,
    *,
    start_t: float = 0.3,
    stay: bool = False,
    edit_directory: bool = True,
) -> list[dict]:
    events = [{"t": start_t, "type": "key", "name": "n", "cmd": True}]
    t = start_t + 0.3
    if edit_directory:
        events.extend([
            {"t": t, "key": "directory", "type": "tap", "wait_s": 5},
            {"t": t + 0.2, "type": "key", "name": "a", "cmd": True},
            {"t": t + 0.3, "type": "type", "text": str(repo), "every": 0.001},
        ])
        t += 0.7
    if goal:
        events.extend([
            {"t": t, "key": "goal", "type": "tap", "wait_s": 5},
            {"t": t + 0.2, "type": "type", "text": goal, "every": 0.001},
        ])
        t += 0.6
    submit_key = "create-session-stay" if stay else "create-session"
    events.append({"t": t, "key": submit_key, "type": "tap", "wait_s": 5})
    return events


def make_env(root: Path, socket: str, *, include_tmux: bool = True) -> dict[str, str]:
    for name in ("home", "bin", "data", "repo", "tmux", "runtime"):
        (root / name).mkdir(mode=0o700, parents=True, exist_ok=True)
    path_dirs = [str(root / "bin")]
    if include_tmux:
        tmux_path = shutil.which("tmux")
        if tmux_path:
            tmux_dir = str(Path(tmux_path).parent)
            if tmux_dir not in path_dirs and tmux_dir not in ("/usr/bin", "/bin"):
                path_dirs.append(tmux_dir)
        path_dirs.extend(["/usr/bin", "/bin"])
    else:
        # Expose git/sh without exposing tmux when testing unavailable tmux.
        for tool in ("git", "sh"):
            found = shutil.which(tool)
            if found:
                (root / "bin" / tool).symlink_to(found)
    return {
        "HOME": str(root / "home"),
        "PATH": ":".join(path_dirs),
        "LANG": "C.UTF-8",
        "TERM": "xterm-256color",
        "XDG_RUNTIME_DIR": str(root / "runtime"),
        "TMUX_TMPDIR": str(root / "tmux"),
        "FLOTILLA_RUNE_DATA_DIR": str(root / "data"),
        "FLOTILLA_RUNE_TMUX_SOCKET": socket,
        # Pin the startup tool check: the VM may lack gh, and the banner would shrink the terminal.
        "FLOTILLA_RUNE_SIMULATE_MISSING_TOOLS": "none",
    }


def init_git_repo(repo: Path, env: dict[str, str]) -> None:
    run(["git", "init", "-q"], env=env, cwd=repo)
    (repo / "tracked.txt").write_text("original\n")
    run(["git", "add", "tracked.txt"], env=env, cwd=repo)
    run(
        [
            "git",
            "-c",
            "user.name=Rune test",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "-qm",
            "fixture",
        ],
        env=env,
        cwd=repo,
    )
    (repo / "tracked.txt").write_text("staged\n")
    run(["git", "add", "tracked.txt"], env=env, cwd=repo)
    (repo / "tracked.txt").write_text("unstaged\n")
    (repo / "new.txt").write_text("untracked\n")


def run_scene_tree(
    binary: Path,
    root: Path,
    env: dict[str, str],
    name: str,
    events: list[dict],
    *,
    at: float = 3,
    size: str = "1280x820",
) -> dict:
    script, tree, log = (root / f"{name}.{suffix}" for suffix in ("json", "tree.json", "log"))
    script.write_text(json.dumps(events))
    command = [
        str(binary),
        "--script",
        str(script),
        "--tree",
        str(tree),
        "--at",
        str(at),
        "--realtime",
        "--size",
        size,
        # The default scale of 2 draws four times the pixels. With CI's software
        # renderer that pushed the longest scenes past the timeout below.
        "--scale",
        "1",
    ]
    try:
        result = run(command, env=env, timeout=at + 35)
    except subprocess.CalledProcessError as error:
        output = (error.stdout or "") + (error.stderr or "")
        log.write_text(output)
        detail = output.strip().splitlines()
        tail = "\n".join(detail[-10:]) if detail else "(no output)"
        raise AssertionError(f"{name}: Rune exited {error.returncode}; see {log}\n{tail}") from error
    except subprocess.TimeoutExpired as error:
        log.write_text(str(error))
        raise AssertionError(f"{name}: Rune timed out; see {log}") from error
    log.write_text(result.stdout + result.stderr)
    return json.loads(tree.read_text())


def run_scene(
    binary: Path,
    root: Path,
    env: dict[str, str],
    name: str,
    events: list[dict],
    *,
    at: float = 3,
    size: str = "1280x820",
) -> list[str]:
    return list(labels(run_scene_tree(binary, root, env, name, events, at=at, size=size)["accessibility"]))


def write_scripted_agent(path: Path) -> None:
    path.write_text(
        """#!/bin/sh
# The launcher's model catalog runs `codex debug models`; that is not a launch.
[ "$1" = debug ] && exit 1
count=0
if [ -f "$HOME/launch_count" ]; then
  count=$(cat "$HOME/launch_count")
fi
count=$((count + 1))
printf '%s\\n' "$count" > "$HOME/launch_count"
printf 'launched\\n' > "$HOME/launched"
printf 'scripted-agent-ready\\n'
while IFS= read -r line; do
  printf '%s\\n' "$line" >> "$HOME/agent_input.log"
  case "$line" in
    perm)
      printf 'Permission required (y/n)\\n'
      ;;
    size)
      stty size 2>/dev/null | awk '{printf "SIZE:%s %s\\n", $1, $2}'
      ;;
    commit)
      printf 'agent change\\n' >> agent-commit.txt
      git add agent-commit.txt
      git -c user.name=Agent -c user.email=agent@example.com commit -qm "Agent commit" && printf 'committed\\n'
      ;;
    *)
      printf 'echo:%s\\n' "$line"
      ;;
  esac
done
"""
    )
    path.chmod(0o755)


def test_primary_lifecycle_and_terminal(binary: Path, root: Path) -> None:
    socket = "flotilla-test-" + uuid.uuid4().hex[:12]
    env = make_env(root, socket)
    repo = root / "repo"
    write_scripted_agent(root / "bin" / "codex")
    try:
        init_git_repo(repo, env)

        create = [
            {"t": 0.3, "type": "key", "name": "n", "cmd": True},
            {"t": 0.6, "key": "directory", "type": "tap", "wait_s": 5},
            {"t": 0.8, "type": "key", "name": "a", "cmd": True},
            {"t": 0.9, "type": "type", "text": str(repo), "every": 0.001},
            {"t": 1.3, "key": "goal", "type": "tap", "wait_s": 5},
            {"t": 1.5, "type": "type", "text": "Harness session", "every": 0.001},
            {"t": 1.9, "key": "create-session", "type": "tap", "wait_s": 5},
        ]
        run_scene(binary, root, env, "create", create, at=5)
        assert (root / "home" / "launched").read_text().strip() == "launched", "agent did not execute"
        assert (root / "home" / "launch_count").read_text().strip() == "1"
        with sqlite3.connect(root / "data" / "sessions.sqlite") as db:
            rows = db.execute("SELECT id, title, workingDirectory FROM session").fetchall()
        assert len(rows) == 1 and rows[0][1:] == ("Harness session", str(repo)), rows
        session_id = rows[0][0]
        listing = run(["tmux", "-L", socket, "list-sessions", "-F", "#{session_name}"], env=env).stdout
        assert f"flotilla-{session_id}" in listing, listing

        # Persisted reload, selection, and staged/unstaged/untracked diff.
        selected = run_scene(
            binary,
            root,
            env,
            "reopen",
            [
                {"t": 0.4, "key": f"session-row-{session_id}", "type": "tap", "wait_s": 5},
                {"t": 0.8, "key": "toggle-diff", "type": "tap", "wait_s": 5},
            ],
            at=4,
        )
        assert "Terminal output" in selected, "persisted session was not selected"
        for value in ("tracked.txt", "Staged", "Unstaged", "new.txt", "Untracked"):
            assert any(value in label for label in selected), f"missing diff content {value!r}"
        assert (root / "home" / "launch_count").read_text().strip() == "1", (
            "reopen must reattach without launching a duplicate process"
        )

        # Terminal focus, input/output, resize, and status/waiting update via screen marker.
        term_events = [
            {"t": 0.4, "key": f"session-row-{session_id}", "type": "tap", "wait_s": 5},
            {"t": 1.0, "key": "session-terminal", "type": "tap", "wait_s": 5},
            {"t": 1.3, "type": "type", "text": "hello-ui", "every": 0.001},
            {"t": 1.5, "type": "key", "name": "Enter"},
            {"t": 1.7, "type": "ime", "preedit": "にほん", "cursor": [0, 9]},
            {"t": 1.9, "type": "ime", "commit": "日本"},
            {"t": 2.1, "type": "key", "name": "Enter"},
            {"t": 2.3, "type": "type", "text": "perm", "every": 0.001},
            {"t": 2.5, "type": "key", "name": "Enter"},
        ]
        terminal_tree = run_scene_tree(binary, root, env, "terminal-io", term_events, at=4.5, size="1200x800")
        after_term = list(labels(terminal_tree["accessibility"]))
        agent_input = (root / "home" / "agent_input.log").read_text()
        assert "hello-ui" in agent_input, f"terminal input did not reach agent: {agent_input!r}"
        assert "日本" in agent_input.splitlines() and "にほん" not in agent_input, agent_input
        assert any(label in ("Waiting for Input", "Needs Permission") for label in after_term), (
            f"status did not update to Waiting for input: {after_term}"
        )
        def pane_size():
            dims = run(
                ["tmux", "-L", socket, "display-message", "-p", "-t", f"flotilla-{session_id}", "#{pane_width}x#{pane_height}"],
                env=env,
            ).stdout.strip()
            return tuple(int(x) for x in dims.split("x"))

        def terminal_size(tree):
            nodes = list(find_nodes(tree["accessibility"], key="session-terminal"))
            assert len(nodes) == 1, "expected one session terminal"
            width, height = nodes[0]["bounds"][2:4]
            assert width > 0 and height > 0, f"invalid terminal bounds: {width}x{height}"
            return width, height

        w, h = pane_size()
        width, height = terminal_size(terminal_tree)
        assert (w, h) != (120, 40) and w >= 80 and h >= 35, (
            f"expected a usable resized tmux pane at 1200x800, got {w}x{h}"
        )

        # A bigger viewport must resize the same pane proportionally to its actual
        # terminal bounds. Don't freeze a column count to a particular font advance
        # or navigator width; rounding to whole cells may differ by up to two cells.
        larger = run_scene_tree(
            binary, root, env, "terminal-larger",
            [{"t": 0.4, "key": f"session-row-{session_id}", "type": "tap", "wait_s": 5}],
            at=3.0, size="1600x1000",
        )
        larger_w, larger_h = pane_size()
        larger_width, larger_height = terminal_size(larger)
        assert larger_width > width and larger_height > height, (
            f"larger viewport did not grow terminal bounds: {width}x{height} -> {larger_width}x{larger_height}"
        )
        assert larger_w > w and larger_h > h, (
            f"larger terminal did not grow tmux pane: {w}x{h} -> {larger_w}x{larger_h}"
        )
        assert abs(larger_w - w * larger_width / width) <= 2 and abs(larger_h - h * larger_height / height) <= 2, (
            f"tmux pane did not follow terminal bounds: {w}x{h} -> {larger_w}x{larger_h}, "
            f"bounds {width}x{height} -> {larger_width}x{larger_height}"
        )
        print(f"PASS: tmux pane resized from {w}x{h} to {larger_w}x{larger_h} with terminal bounds")

        # The agent's own git runs Flotilla's attribution hooks (default mode: this computer),
        # so its commit is spooled for ingestion, or already ingested by a Home load.
        run_scene(
            binary,
            root,
            env,
            "agent-commit",
            [
                {"t": 0.4, "key": f"session-row-{session_id}", "type": "tap", "wait_s": 5},
                {"t": 0.9, "key": "session-terminal", "type": "tap", "wait_s": 5},
                {"t": 1.2, "type": "type", "text": "commit", "every": 0.001},
                {"t": 1.4, "type": "key", "name": "Enter"},
            ],
            at=3.0,
        )
        spooled = list((root / "data" / "attribution").glob("*/event-*.ready"))
        with sqlite3.connect(root / "data" / "sessions.sqlite") as db:
            stored = db.execute("SELECT count(*) FROM attributed_commit").fetchone()[0]
        assert spooled or stored, "the agent's commit was not recorded for attribution"

        # Off macOS a focused terminal keeps plain Ctrl chords (Ctrl+W deletes a word in the
        # shell); the app's global shortcuts still answer with Shift added.
        terminal_keeps = run_scene(
            binary,
            root,
            env,
            "terminal-keeps-ctrl",
            [
                {"t": 0.4, "key": f"session-row-{session_id}", "type": "tap", "wait_s": 5},
                {"t": 0.9, "key": "session-terminal", "type": "tap", "wait_s": 5},
                {"t": 1.3, "type": "key", "name": "w", "cmd": True},
            ],
            at=2.5,
        )
        assert "Terminal output" in terminal_keeps, (
            "Ctrl+W left the focused terminal instead of reaching the shell"
        )
        focused_shortcuts = run_scene(
            binary,
            root,
            env,
            "terminal-shortcuts",
            [
                {"t": 0.4, "key": f"session-row-{session_id}", "type": "tap", "wait_s": 5},
                {"t": 0.9, "key": "session-terminal", "type": "tap", "wait_s": 5},
                {"t": 1.3, "type": "key", "name": "w", "cmd": True, "shift": True},
            ],
            at=2.5,
        )
        assert "Home" in focused_shortcuts and "Terminal output" not in focused_shortcuts, (
            "Ctrl+Shift+W did not deselect while terminal was focused"
        )

        # Search and Escape.
        search = [
            {"t": 0.3, "type": "key", "name": "/", "cmd": True},
            {"t": 0.6, "type": "type", "text": "no-such-session", "every": 0.001},
        ]
        filtered = run_scene(binary, root, env, "search", search, at=2)
        assert not any("Harness session" in label for label in filtered), "search did not filter the session"
        cleared = run_scene(binary, root, env, "clear-search", search + [{"t": 1.1, "type": "key", "name": "Escape"}], at=2)
        assert any("Harness session" in label for label in cleared), "Escape did not clear search"

        # Restart, restart-fresh (cancel + confirm), and delete (cancel + confirm) via Session actions.
        restarted = run_scene(
            binary,
            root,
            env,
            "restart",
            [
                {"t": 0.4, "key": f"session-row-{session_id}", "type": "tap", "wait_s": 5},
                {"t": 0.9, "key": "session-actions-button", "type": "tap", "wait_s": 5},
                {"t": 1.2, "key": "restart-session", "type": "tap", "wait_s": 5},
            ],
            at=3.5,
        )
        assert any("Session restarted." in label for label in restarted), restarted
        assert (root / "home" / "launch_count").read_text().strip() == "2"

        restarted_fresh = run_scene(
            binary,
            root,
            env,
            "restart-fresh",
            [
                {"t": 0.4, "key": f"session-row-{session_id}", "type": "tap", "wait_s": 5},
                {"t": 0.9, "key": "session-actions-button", "type": "tap", "wait_s": 5},
                {"t": 1.2, "key": "restart-fresh-session", "type": "tap", "wait_s": 5},
                {"t": 1.5, "key": "cancel-restart-fresh-session", "type": "tap", "wait_s": 5},
                {"t": 1.8, "key": "session-actions-button", "type": "tap", "wait_s": 5},
                {"t": 2.1, "key": "restart-fresh-session", "type": "tap", "wait_s": 5},
                {"t": 2.4, "key": "confirm-restart-fresh-session", "type": "tap", "wait_s": 5},
            ],
            at=4.5,
        )
        assert any("Session restarted." in label for label in restarted_fresh), restarted_fresh
        assert (root / "home" / "launch_count").read_text().strip() == "3"

        deleted = run_scene(
            binary,
            root,
            env,
            "delete",
            [
                {"t": 0.4, "key": f"session-row-{session_id}", "type": "tap", "wait_s": 5},
                {"t": 0.9, "key": "session-actions-button", "type": "tap", "wait_s": 5},
                {"t": 1.2, "key": "delete-session", "type": "tap", "wait_s": 5},
                {"t": 1.5, "key": "cancel-delete-session", "type": "tap", "wait_s": 5},
                {"t": 1.8, "key": "session-actions-button", "type": "tap", "wait_s": 5},
                {"t": 2.1, "key": "delete-session", "type": "tap", "wait_s": 5},
                {"t": 2.4, "key": "confirm-delete-session", "type": "tap", "wait_s": 5},
            ],
            at=4.5,
        )
        assert any("Session deleted." in label for label in deleted), deleted
        with sqlite3.connect(root / "data" / "sessions.sqlite") as db:
            remaining = db.execute("SELECT id FROM session").fetchall()
        assert remaining == [], f"session remained in SQLite after delete: {remaining}"
        listing_after = subprocess.run(
            ["tmux", "-L", socket, "list-sessions", "-F", "#{session_name}"],
            env=env,
            text=True,
            capture_output=True,
            timeout=5,
        ).stdout
        assert f"flotilla-{session_id}" not in listing_after, listing_after
    finally:
        subprocess.run(["tmux", "-L", socket, "kill-server"], env=env, capture_output=True, timeout=5, check=False)


def test_failure_modes(binary: Path, root: Path) -> None:
    # 1. Missing executable
    s1_root = root / "missing-exe"
    s1_sock = "flotilla-fail-exe-" + uuid.uuid4().hex[:8]
    s1_env = make_env(s1_root, s1_sock)
    (s1_root / "data").mkdir(parents=True, exist_ok=True)
    (s1_root / "data" / "settings.json").write_text(
        json.dumps({"agentOverrides": {"paths": {"codexCLI": str(s1_root / "missing-codex")}}})
    )
    try:
        out = run_scene(
            binary,
            s1_root,
            s1_env,
            "missing-exe",
            create_events(s1_root / "repo", "No codex"),
            at=3.5,
        )
        assert any("executable not found" in label for label in out), out
    finally:
        subprocess.run(["tmux", "-L", s1_sock, "kill-server"], env=s1_env, capture_output=True, timeout=5, check=False)

    # 2. Early exit
    s2_root = root / "early-exit"
    s2_sock = "flotilla-fail-exit-" + uuid.uuid4().hex[:8]
    s2_env = make_env(s2_root, s2_sock)
    agent2 = s2_root / "bin" / "codex"
    agent2.write_text("#!/bin/sh\nexit 7\n")
    agent2.chmod(0o755)
    try:
        out = run_scene(
            binary,
            s2_root,
            s2_env,
            "early-exit",
            create_events(s2_root / "repo", "Early exit"),
            at=4.5,
        )
        assert any("Agent exited with status 7" in label or "Crashed" in label for label in out), out
    finally:
        subprocess.run(["tmux", "-L", s2_sock, "kill-server"], env=s2_env, capture_output=True, timeout=5, check=False)

    # 3. Inaccessible storage
    s3_root = root / "bad-storage"
    s3_sock = "flotilla-fail-store-" + uuid.uuid4().hex[:8]
    s3_env = make_env(s3_root, s3_sock)
    bad_parent = s3_root / "ro"
    bad_parent.mkdir(mode=0o500)
    s3_env["FLOTILLA_RUNE_DATA_DIR"] = str(bad_parent / "data")
    try:
        out = run_scene(binary, s3_root, s3_env, "bad-storage", [], at=2)
        assert any("Cannot create" in label or "Cannot open session storage" in label for label in out), out
    finally:
        bad_parent.chmod(0o700)
        subprocess.run(["tmux", "-L", s3_sock, "kill-server"], env=s3_env, capture_output=True, timeout=5, check=False)

    # 4. Unavailable tmux
    s4_root = root / "no-tmux"
    s4_sock = "flotilla-fail-tmux-" + uuid.uuid4().hex[:8]
    s4_env = make_env(s4_root, s4_sock, include_tmux=False)
    write_scripted_agent(s4_root / "bin" / "codex")
    out = run_scene(
        binary,
        s4_root,
        s4_env,
        "no-tmux",
        create_events(s4_root / "repo", "No tmux"),
        at=3.5,
    )
    assert any("agent launch failed" in label or "tmux" in label.lower() for label in out), out

    # 5. Git failure (non-git directory)
    s5_root = root / "git-fail"
    s5_sock = "flotilla-fail-git-" + uuid.uuid4().hex[:8]
    s5_env = make_env(s5_root, s5_sock)
    write_scripted_agent(s5_root / "bin" / "codex")
    try:
        out = run_scene(
            binary,
            s5_root,
            s5_env,
            "git-fail",
            create_events(s5_root / "repo", "Non-git dir") + [
                {"t": 2.4, "key": "toggle-diff", "type": "tap", "wait_s": 5},
            ],
            at=4.0,
        )
        assert any("Git error:" in label for label in out), out
    finally:
        subprocess.run(["tmux", "-L", s5_sock, "kill-server"], env=s5_env, capture_output=True, timeout=5, check=False)


def test_startup_tool_banner(binary: Path, root: Path) -> None:
    socket = "flotilla-tools-" + uuid.uuid4().hex[:8]
    env = make_env(root, socket)
    env["FLOTILLA_RUNE_SIMULATE_MISSING_TOOLS"] = "gh"
    try:
        shown = run_scene(binary, root, env, "tools-banner", [], at=1.5)
        assert "Missing command-line tools: gh" in shown, shown
        dismissed = run_scene(
            binary,
            root,
            env,
            "tools-banner-dismiss",
            [{"t": 0.6, "key": "startup-warning-dismiss", "type": "tap", "wait_s": 5}],
            at=1.5,
        )
        assert not any("Missing command-line tools" in label for label in dismissed), dismissed
    finally:
        subprocess.run(["tmux", "-L", socket, "kill-server"], env=env, capture_output=True, timeout=5, check=False)


def test_shared_sessions(binary: Path, root: Path) -> None:
    """Open Shared Session by URL: lists a share on a bare origin, views it, and searches it."""
    socket = "flotilla-share-" + uuid.uuid4().hex[:8]
    env = make_env(root, socket)
    fixtures = Path(__file__).resolve().parents[1] / "fixtures" / "share"
    package = root / "package"
    (package / ".flotilla-share").mkdir(parents=True)
    manifest = (fixtures / "manifest.json").read_text().replace('"title" : "T"', '"title" : "Fix flaky login test"')
    (package / ".flotilla-share" / "manifest.json").write_text(manifest)
    shutil.copy(fixtures / "transcript.jsonl", package / ".flotilla-share" / "transcript.jsonl")
    origin = root / "origin.git"
    run(["git", "init", "-q", "--bare", str(origin)], env=env)
    run(["git", "init", "-q"], env=env, cwd=package)
    run(["git", "add", "-A"], env=env, cwd=package)
    run(["git", "-c", "user.name=Alice", "-c", "user.email=alice@example.invalid", "commit", "-qm", "share"], env=env, cwd=package)
    run(["git", "push", "-q", str(origin), "HEAD:refs/flotilla/shares/alice/fix-ab12cd34"], env=env, cwd=package)
    (root / "data" / "settings.json").write_text('{"onboardingVersion":1}')
    events = [
        {"t": 0.4, "type": "key", "name": "k", "cmd": True, "shift": True},
        {"t": 0.7, "type": "type", "text": "shared", "every": 0.001},
        {"t": 1.0, "key": "palette-command-shared-sessions", "type": "tap", "wait_s": 5},
        {"t": 1.4, "key": "shared-sessions-remote", "type": "tap", "wait_s": 5},
        {"t": 1.6, "type": "type", "text": str(origin), "every": 0.001},
        {"t": 2.0, "key": "shared-sessions-load", "type": "tap", "wait_s": 5},
        {"t": 3.4, "key": "shared-session-view-0", "type": "tap", "wait_s": 10},
        {"t": 4.0, "key": "shared-viewer-search", "type": "tap", "wait_s": 5},
        {"t": 4.2, "type": "type", "text": "token", "every": 0.001},
    ]
    try:
        tree = run_scene_tree(binary, root, env, "shared-sessions", events, at=6)
        shown = list(labels(tree["accessibility"]))
        assert list(find_nodes(tree["accessibility"], key="shared-viewer")), "the viewer did not open"
        assert "Fix flaky login test" in shown, shown
        assert "2 matches" in shown, shown
    finally:
        subprocess.run(["tmux", "-L", socket, "kill-server"], env=env, capture_output=True, timeout=5, check=False)


def test_onboarding(binary: Path, root: Path) -> None:
    """First run: the sheet shows, Skip remembers it, and Launch applies the choices."""
    socket = "flotilla-onboarding-" + uuid.uuid4().hex[:8]
    env = make_env(root, socket)
    env["FLOTILLA_RUNE_SHOW_ONBOARDING"] = "1"
    settings = root / "data" / "settings.json"
    try:
        shown = run_scene_tree(binary, root, env, "onboarding-shown", [], at=1.5)
        assert list(find_nodes(shown["accessibility"], key="onboarding-sheet")), "first run should show onboarding"
        skipped = run_scene_tree(
            binary, root, env, "onboarding-skip",
            [{"t": 0.6, "key": "onboarding-skip", "type": "tap", "wait_s": 5}], at=2.0,
        )
        assert not list(find_nodes(skipped["accessibility"], key="onboarding-sheet")), "Skip should close it"
        assert json.loads(settings.read_text()).get("onboardingVersion") == 1, settings.read_text()
        again = run_scene_tree(binary, root, env, "onboarding-relaunch", [], at=1.5)
        assert not list(find_nodes(again["accessibility"], key="onboarding-sheet")), "Skip should be remembered"

        # A fresh profile walks every page and launches into a repository picked in the folder dialog.
        fresh = root / "fresh"
        env = make_env(fresh, socket + "b")
        env["FLOTILLA_RUNE_SHOW_ONBOARDING"] = "1"
        repo = fresh / "repo"
        init_git_repo(repo, env)
        tap = lambda t, key: {"t": t, "key": key, "type": "tap", "wait_s": 5}
        launched = run_scene_tree(
            binary, fresh, env, "onboarding-launch",
            [
                tap(0.6, "onboarding-primary"),
                tap(1.0, "onboarding-agent-codexCLI"),
                tap(1.4, "onboarding-primary"),
                tap(1.8, "onboarding-primary"),
                tap(2.2, "onboarding-choose-project"),
                {"t": 2.6, "type": "file-dialog", "path": str(repo)},
                tap(3.0, "onboarding-primary"),
            ],
            at=7.0,
        )
        assert not list(find_nodes(launched["accessibility"], key="onboarding-sheet")), "Launch should close it"
        assert list(find_nodes(launched["accessibility"], key="create-session-modal")), "Launch should open the launcher"
        saved = json.loads((fresh / "data" / "settings.json").read_text())
        assert saved.get("onboardingVersion") == 1, saved
        assert "codexCLI" in saved["sessionDefaults"]["enabledAgentRawValues"], saved
        with sqlite3.connect(fresh / "data" / "sessions.sqlite") as db:
            roots = [row[0] for row in db.execute("SELECT rootPath FROM project")]
        assert any(Path(r).resolve() == repo.resolve() for r in roots), roots
    finally:
        for sock in (socket, socket + "b"):
            subprocess.run(["tmux", "-L", sock, "kill-server"], env=env, capture_output=True, timeout=5, check=False)


def test_desktop_parity_flows(binary: Path, root: Path) -> None:
    socket = "flotilla-l3-l7-" + uuid.uuid4().hex[:12]
    env = make_env(root, socket)
    repo = root / "repo"
    write_scripted_agent(root / "bin" / "codex")
    try:
        init_git_repo(repo, env)

        # Seed a project record in SQLite so project-tool-rail, collapse, and project-scoped creation work.
        run_scene_tree(binary, root, env, "init-db", [], at=1.5)
        project_id = str(uuid.uuid4())
        with sqlite3.connect(root / "data" / "sessions.sqlite") as db:
            db.execute(
                "INSERT INTO project (id, name, rootPath) VALUES (?, ?, ?)",
                (project_id, "Parity Repo", str(repo)),
            )
            db.commit()

        # L5: Launch & Stay keeps create-session-modal open; then empty-goal interactive launch closes it.
        stay_tree = run_scene_tree(
            binary,
            root,
            env,
            "launch-and-stay",
            [
                {"t": 0.3, "key": f"project-{project_id}", "type": "tap", "wait_s": 5},
            ] + create_events(repo, "First parity session", start_t=0.8, stay=True, edit_directory=False),
            at=5.0,
        )
        assert list(find_nodes(stay_tree["accessibility"], key="create-session-modal")), (
            "Launch & Stay should keep create-session-modal open"
        )
        with sqlite3.connect(root / "data" / "sessions.sqlite") as db:
            rows = db.execute("SELECT id, title FROM session ORDER BY createdAt ASC").fetchall()
        assert len(rows) == 1 and rows[0][1] == "First parity session", rows
        s1_id = rows[0][0]

        # Empty-goal interactive launch from modal.
        empty_goal_tree = run_scene_tree(
            binary,
            root,
            env,
            "empty-goal-launch",
            [
                {"t": 0.3, "key": f"project-{project_id}", "type": "tap", "wait_s": 5},
            ] + create_events(repo, "", start_t=0.8, edit_directory=False),
            at=4.5,
        )
        assert not list(find_nodes(empty_goal_tree["accessibility"], key="create-session-modal")), (
            "Launch should close create-session-modal"
        )
        with sqlite3.connect(root / "data" / "sessions.sqlite") as db:
            rows = db.execute("SELECT id, goal FROM session ORDER BY createdAt ASC").fetchall()
        assert len(rows) == 2 and rows[1][1] == "", rows

        # L3: Global bar, project tool rail enablement, navigation history (Alt+Left / Alt+Right), and Navigator toggle.
        home_tree = run_scene_tree(
            binary,
            root,
            env,
            "home-rail-disabled",
            [{"t": 0.4, "key": "global-bar-logo", "type": "tap", "wait_s": 5}],
            at=2.0,
        )
        assert list(find_nodes(home_tree["accessibility"], key="global-bar")), "missing global-bar"
        assert list(find_nodes(home_tree["accessibility"], key="project-tool-rail")), "missing project-tool-rail"
        tool_git_home = list(find_nodes(home_tree["accessibility"], key="tool-git"))
        assert tool_git_home and "disabled" in tool_git_home[0].get("states", []), tool_git_home

        nav_tree = run_scene_tree(
            binary,
            root,
            env,
            "nav-history-and-rail",
            [
                {"t": 0.4, "key": f"session-row-{s1_id}", "type": "tap", "wait_s": 5},
                {"t": 0.9, "key": "tool-git", "type": "tap", "wait_s": 5},
                {"t": 1.3, "key": "global-bar-logo", "type": "tap", "wait_s": 5},
                {"t": 1.7, "type": "key", "name": "Left", "alt": True},
                {"t": 2.1, "type": "key", "name": "Right", "alt": True},
                {"t": 2.5, "type": "key", "name": "Left", "alt": True},
            ],
            at=3.5,
        )
        nav_labels = list(labels(nav_tree["accessibility"]))
        assert any("Git" in label for label in nav_labels), nav_labels

        hidden_nav = run_scene_tree(
            binary,
            root,
            env,
            "hide-navigator",
            [{"t": 0.4, "key": "toggle-navigator", "type": "tap", "wait_s": 5}],
            at=2.0,
        )
        assert not list(find_nodes(hidden_nav["accessibility"], key="sidebar")), "toggle-navigator did not hide sidebar"

        # L4: Navigator project collapse and expand.
        collapsed = run_scene_tree(
            binary,
            root,
            env,
            "collapse-project",
            [{"t": 0.4, "key": f"project-disclosure-{project_id}", "type": "tap", "wait_s": 5}],
            at=2.0,
        )
        assert not list(find_nodes(collapsed["accessibility"], key=f"session-row-{s1_id}")), (
            "project disclosure did not collapse session rows"
        )
        expanded = run_scene_tree(
            binary,
            root,
            env,
            "expand-project",
            [{"t": 0.4, "key": f"project-disclosure-{project_id}", "type": "tap", "wait_s": 5}],
            at=2.0,
        )
        assert list(find_nodes(expanded["accessibility"], key=f"session-row-{s1_id}")), (
            "project disclosure did not re-expand session rows"
        )

        # L6: Command palette filtering, keyboard execution, Escape dismissal, and outside-click dismissal.
        palette_empty = run_scene_tree(
            binary,
            root,
            env,
            "palette-empty",
            [
                {"t": 0.4, "key": f"session-row-{s1_id}", "type": "tap", "wait_s": 5},
                {"t": 0.8, "type": "key", "name": "k", "cmd": True, "shift": True},
                {"t": 1.1, "type": "type", "text": "no-such-command", "every": 0.001},
            ],
            at=2.5,
        )
        assert list(find_nodes(palette_empty["accessibility"], key="command-palette-modal")), "palette did not open"
        assert list(find_nodes(palette_empty["accessibility"], key="palette-empty")), "palette did not show empty state"

        palette_exec = run_scene_tree(
            binary,
            root,
            env,
            "palette-exec-and-dismiss",
            [
                {"t": 0.4, "key": f"session-row-{s1_id}", "type": "tap", "wait_s": 5},
                {"t": 0.8, "key": "session-terminal", "type": "tap", "wait_s": 5},
                {"t": 1.1, "type": "key", "name": "k", "cmd": True, "shift": True},
                {"t": 1.4, "type": "type", "text": "Go to Home", "every": 0.001},
                {"t": 1.8, "type": "key", "name": "Enter"},
                {"t": 2.2, "type": "key", "name": "k", "cmd": True, "shift": True},
                {"t": 2.5, "type": "key", "name": "Escape"},
            ],
            at=3.5,
        )
        assert not list(find_nodes(palette_exec["accessibility"], key="command-palette-modal")), (
            "Escape did not close command-palette-modal"
        )
        assert list(find_nodes(palette_exec["accessibility"], key="home-dashboard")), (
            "Command palette 'Go to Home' did not open home-dashboard"
        )

        palette_outside = run_scene_tree(
            binary,
            root,
            env,
            "palette-outside-click",
            [
                {"t": 0.4, "type": "key", "name": "k", "cmd": True, "shift": True},
                {"t": 0.8, "type": "tap", "x": 20, "y": 20},
            ],
            at=2.0,
        )
        assert not list(find_nodes(palette_outside["accessibility"], key="command-palette-modal")), (
            "Outside click did not close command-palette-modal"
        )

        # L7: Changes inspector stage, unstage, and inline diff disclosure.
        with sqlite3.connect(root / "data" / "sessions.sqlite") as db:
            s1_workdir = Path(
                db.execute("SELECT workingDirectory FROM session WHERE id = ?", (s1_id,)).fetchone()[0]
            )
        (s1_workdir / "tracked.txt").write_text("worktree-modified\n")
        (s1_workdir / "new.txt").write_text("worktree-untracked\n")

        staged = run_scene_tree(
            binary,
            root,
            env,
            "changes-stage",
            [
                {"t": 0.4, "key": f"session-row-{s1_id}", "type": "tap", "wait_s": 5},
                {"t": 0.9, "key": "toggle-diff", "type": "tap", "wait_s": 5},
                {"t": 1.5, "key": "changes-stage-new.txt", "type": "tap", "wait_s": 5},
                {"t": 2.1, "key": "changes-inspect-tracked.txt", "type": "tap", "wait_s": 5},
            ],
            at=3.5,
        )
        stage_btn = list(find_nodes(staged["accessibility"], key="changes-stage-new.txt"))
        assert stage_btn and "Unstage new.txt" in stage_btn[0].get("name", ""), stage_btn
        inspect_btn = list(find_nodes(staged["accessibility"], key="changes-inspect-tracked.txt"))
        assert inspect_btn and "checked" in inspect_btn[0].get("states", []), inspect_btn

        unstaged = run_scene_tree(
            binary,
            root,
            env,
            "changes-unstage",
            [
                {"t": 0.4, "key": f"session-row-{s1_id}", "type": "tap", "wait_s": 5},
                {"t": 0.9, "key": "toggle-diff", "type": "tap", "wait_s": 5},
                {"t": 1.5, "key": "changes-stage-new.txt", "type": "tap", "wait_s": 5},
            ],
            at=3.0,
        )
        unstage_btn = list(find_nodes(unstaged["accessibility"], key="changes-stage-new.txt"))
        assert unstage_btn and "Stage new.txt" in unstage_btn[0].get("name", ""), unstage_btn
    finally:
        subprocess.run(["tmux", "-L", socket, "kill-server"], env=env, capture_output=True, timeout=5, check=False)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True, help="built Rune debug binary")
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    if sys.platform != "linux":
        parser.error("this checkpoint targets Linux")
    for tool in ("git", "tmux"):
        if not shutil.which(tool):
            parser.error(f"{tool} is required")

    root = Path(tempfile.mkdtemp(prefix="flotilla-rune-test-"))
    failed = True

    def interrupt(_signum, _frame):
        raise KeyboardInterrupt("test interrupted")

    signal.signal(signal.SIGTERM, interrupt)
    try:
        test_primary_lifecycle_and_terminal(binary, root / "primary")
        test_desktop_parity_flows(binary, root / "parity")
        test_failure_modes(binary, root / "failures")
        test_startup_tool_banner(binary, root / "tools")
        test_onboarding(binary, root / "onboarding")
        test_shared_sessions(binary, root / "sharing")
        failed = False
        print(
            "PASS: isolated create, real agent launch, persisted selection, terminal I/O + resize, "
            "status update, reattach/restart/delete, Git diff, keyboard shortcuts, startup tool banner, onboarding, shared sessions, and failure modes"
        )
    finally:
        if failed:
            print(f"FAIL: diagnostics retained in {root}", file=sys.stderr)
        else:
            shutil.rmtree(root)


if __name__ == "__main__":
    main()
