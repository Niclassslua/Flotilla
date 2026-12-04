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
    ]
    try:
        result = run(command, env=env, timeout=at + 35)
    except subprocess.CalledProcessError as error:
        log.write_text((error.stdout or "") + (error.stderr or ""))
        raise AssertionError(f"{name}: Rune exited {error.returncode}; see {log}") from error
    except subprocess.TimeoutExpired as error:
        log.write_text(str(error))
        raise AssertionError(f"{name}: Rune timed out; see {log}") from error
    log.write_text(result.stdout + result.stderr)
    return list(labels(json.loads(tree.read_text())["accessibility"]))


def write_scripted_agent(path: Path) -> None:
    path.write_text(
        """#!/bin/sh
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
            {"t": 0.6, "type": "type", "text": str(repo), "every": 0.001},
            {"t": 1.0, "key": "goal", "type": "tap", "wait_s": 5},
            {"t": 1.2, "type": "type", "text": "Harness session", "every": 0.001},
            {"t": 1.6, "key": "create-session", "type": "tap", "wait_s": 5},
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
        after_term = run_scene(binary, root, env, "terminal-io", term_events, at=4.5, size="1200x800")
        agent_input = (root / "home" / "agent_input.log").read_text()
        assert "hello-ui" in agent_input, f"terminal input did not reach agent: {agent_input!r}"
        assert "日本" in agent_input.splitlines() and "にほん" not in agent_input, agent_input
        assert any(label in ("Waiting for Input", "Needs Permission") for label in after_term), (
            f"status did not update to Waiting for input: {after_term}"
        )
        pane_dims = run(
            ["tmux", "-L", socket, "display-message", "-p", "-t", f"flotilla-{session_id}", "#{pane_width}x#{pane_height}"],
            env=env,
        ).stdout.strip()
        w, h = (int(x) for x in pane_dims.split("x"))
        assert (w, h) != (120, 40) and w > 100 and h >= 35, (
            f"expected resized tmux pane (cols > 100, rows >= 35 for the full-height terminal) at 1200x800, got {pane_dims}"
        )

        # Global shortcuts must still work while terminal is focused.
        focused_shortcuts = run_scene(
            binary,
            root,
            env,
            "terminal-shortcuts",
            [
                {"t": 0.4, "key": f"session-row-{session_id}", "type": "tap", "wait_s": 5},
                {"t": 0.9, "key": "session-terminal", "type": "tap", "wait_s": 5},
                {"t": 1.3, "type": "key", "name": "w", "cmd": True},
            ],
            at=2.5,
        )
        assert "Select a session" in focused_shortcuts and "Terminal output" not in focused_shortcuts, (
            "Ctrl+W did not deselect while terminal was focused"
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

        # Explicit reattach, restart, restart-fresh (cancel + confirm), and delete (cancel + confirm).
        reattached = run_scene(
            binary,
            root,
            env,
            "reattach",
            [
                {"t": 0.4, "key": f"session-row-{session_id}", "type": "tap", "wait_s": 5},
                {"t": 0.9, "key": "reattach-session", "type": "tap", "wait_s": 5},
            ],
            at=2.5,
        )
        assert any("Session reattached." in label for label in reattached), reattached
        assert (root / "home" / "launch_count").read_text().strip() == "1"

        restarted = run_scene(
            binary,
            root,
            env,
            "restart",
            [
                {"t": 0.4, "key": f"session-row-{session_id}", "type": "tap", "wait_s": 5},
                {"t": 0.9, "key": "restart-session", "type": "tap", "wait_s": 5},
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
                {"t": 0.9, "key": "restart-fresh-session", "type": "tap", "wait_s": 5},
                {"t": 1.2, "key": "cancel-restart-fresh-session", "type": "tap", "wait_s": 5},
                {"t": 1.5, "key": "restart-fresh-session", "type": "tap", "wait_s": 5},
                {"t": 1.8, "key": "confirm-restart-fresh-session", "type": "tap", "wait_s": 5},
            ],
            at=4.0,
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
                {"t": 0.9, "key": "delete-session", "type": "tap", "wait_s": 5},
                {"t": 1.2, "key": "cancel-delete-session", "type": "tap", "wait_s": 5},
                {"t": 1.5, "key": "delete-session", "type": "tap", "wait_s": 5},
                {"t": 1.8, "key": "confirm-delete-session", "type": "tap", "wait_s": 5},
            ],
            at=3.5,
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
    try:
        out = run_scene(
            binary,
            s1_root,
            s1_env,
            "missing-exe",
            [
                {"t": 0.3, "type": "key", "name": "n", "cmd": True},
                {"t": 0.6, "type": "type", "text": str(s1_root / "repo"), "every": 0.001},
                {"t": 1.0, "key": "goal", "type": "tap", "wait_s": 5},
                {"t": 1.2, "type": "type", "text": "No codex", "every": 0.001},
                {"t": 1.6, "key": "create-session", "type": "tap", "wait_s": 5},
            ],
            at=3.5,
        )
        assert any("Codex executable not found" in label for label in out), out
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
            [
                {"t": 0.3, "type": "key", "name": "n", "cmd": True},
                {"t": 0.6, "type": "type", "text": str(s2_root / "repo"), "every": 0.001},
                {"t": 1.0, "key": "goal", "type": "tap", "wait_s": 5},
                {"t": 1.2, "type": "type", "text": "Early exit", "every": 0.001},
                {"t": 1.6, "key": "create-session", "type": "tap", "wait_s": 5},
            ],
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
        [
            {"t": 0.3, "type": "key", "name": "n", "cmd": True},
            {"t": 0.6, "type": "type", "text": str(s4_root / "repo"), "every": 0.001},
            {"t": 1.0, "key": "goal", "type": "tap", "wait_s": 5},
            {"t": 1.2, "type": "type", "text": "No tmux", "every": 0.001},
            {"t": 1.6, "key": "create-session", "type": "tap", "wait_s": 5},
        ],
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
            [
                {"t": 0.3, "type": "key", "name": "n", "cmd": True},
                {"t": 0.6, "type": "type", "text": str(s5_root / "repo"), "every": 0.001},
                {"t": 1.0, "key": "goal", "type": "tap", "wait_s": 5},
                {"t": 1.2, "type": "type", "text": "Non-git dir", "every": 0.001},
                {"t": 1.6, "key": "create-session", "type": "tap", "wait_s": 5},
                {"t": 2.4, "key": "toggle-diff", "type": "tap", "wait_s": 5},
            ],
            at=4.0,
        )
        assert any("Git error:" in label for label in out), out
    finally:
        subprocess.run(["tmux", "-L", s5_sock, "kill-server"], env=s5_env, capture_output=True, timeout=5, check=False)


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
        test_failure_modes(binary, root / "failures")
        failed = False
        print(
            "PASS: isolated create, real agent launch, persisted selection, terminal I/O + resize, "
            "status update, reattach/restart/delete, Git diff, keyboard shortcuts, and failure modes"
        )
    finally:
        if failed:
            print(f"FAIL: diagnostics retained in {root}", file=sys.stderr)
        else:
            shutil.rmtree(root)


if __name__ == "__main__":
    main()
