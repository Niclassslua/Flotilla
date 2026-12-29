#!/usr/bin/python3 -I
"""Stand-in for Pi 1.12.0: its session flags, session file and Flotilla records."""
import json, os, sys, tty, uuid

args = sys.argv[1:]
flag = lambda name: args[args.index(name) + 1] if name in args else None
home = os.path.dirname(os.path.dirname(os.path.abspath(sys.argv[0])))
with open(os.path.join(home, "argv.log"), "a") as log:
    log.write(json.dumps(args) + "\n")

path, sid = flag("--session"), flag("--session-id")
if path and os.path.exists(path):
    sid = json.loads(open(path).readline())["id"]
else:
    sid = sid or str(uuid.uuid4())
    path = os.path.join(home, "sessions", f"now_{sid}.jsonl")

def record(event, **fields):
    line = {"flotilla_pi": 1, "launch": os.environ["FLOTILLA_PI_LAUNCH_ID"], "event": event, "session": sid, **fields}
    with open(os.environ["FLOTILLA_HOOK_EVENT_FILE"], "a") as f:
        f.write(json.dumps(line) + "\n")

def prompt(text):
    if not os.path.exists(path):
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "w") as f:
            f.write(json.dumps({"type": "session", "version": 3, "id": sid, "cwd": os.getcwd()}) + "\n")
    with open(path, "a") as f:
        f.write(json.dumps({"type": "message", "message": {"role": "user", "content": [{"type": "text", "text": text}]}}) + "\n")
    record("agent_start", **state())
    record("agent_settled", outcome="completed", **state())

def state():
    return dict(file=path, cwd=os.getcwd(), model="fake/plain", thinking="off", idle=True)

assert os.path.exists(flag("--extension"))
tty.setraw(0)
os.write(1, b"\x1b[?2004hfake pi\r\n")
record("session_start", reason="startup", **state())
record("ready", idle=True)
buffer = b""
while chunk := os.read(0, 4096):
    buffer += chunk
    # A bracketed paste keeps its newlines; only an Enter outside one submits.
    end = buffer.rfind(b"\x1b[201~")
    if buffer.endswith(b"\r") and (b"\x1b[200~" not in buffer or end != -1):
        text = buffer.replace(b"\x1b[200~", b"").replace(b"\x1b[201~", b"")[:-1].replace(b"\r", b"\n")
        prompt(text.decode())
        buffer = b""
