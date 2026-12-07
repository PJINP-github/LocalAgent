#!/usr/bin/env bash
# Stop this project's llama.cpp, memory service, dashboard, and any asm chat.
# A run.sh that calls this script is left running.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
KEEP="${STOP_KEEP_PIDS:-},$$,${PPID:-}"

python3 - "$ROOT" "$KEEP" <<'PY'
import os, signal, sys, time

root = os.path.realpath(sys.argv[1])
keep = set()
for part in sys.argv[2].split(","):
    part = part.strip()
    if part.isdigit():
        keep.add(int(part))
keep.add(os.getpid())

def read_link(pid, name):
    try:
        path = os.readlink(f"/proc/{pid}/{name}")
    except OSError:
        return ""
    if path.endswith(" (deleted)"):
        path = path[: -len(" (deleted)")]
    return os.path.realpath(path)

def cmdline(pid):
    try:
        with open(f"/proc/{pid}/cmdline", "rb") as fh:
            return fh.read().replace(b"\0", b" ").decode("utf-8", "replace")
    except OSError:
        return ""

def owned(pid):
    cmd = cmdline(pid)
    if not cmd:
        return False
    exe = read_link(pid, "exe")
    cwd = read_link(pid, "cwd")
    base = os.path.basename(exe)
    if exe.startswith(root + os.sep) and base in {"llama-server", "llm-dashboard", "asm-llm"}:
        return True
    if base == "asm-llm" and "qwen3-0.6b-q8_0.asmbin" in cmd:
        return True
    if "memory_server.py" in cmd and root in cmd:
        return True
    if "run.sh" in cmd and "stop.sh" not in cmd and (cwd == root or root in cmd):
        return True
    return False

def live():
    found = []
    for name in os.listdir("/proc"):
        if not name.isdigit():
            continue
        pid = int(name)
        if pid in keep:
            continue
        if owned(pid):
            found.append(pid)
    return found

def signal_all(pids, sig):
    for pid in pids:
        try:
            os.kill(pid, sig)
        except OSError:
            pass

pids = live()
if not pids:
    raise SystemExit(0)

signal_all(pids, signal.SIGTERM)
deadline = time.time() + 8
while time.time() < deadline and live():
    time.sleep(0.2)
left = live()
if left:
    signal_all(left, signal.SIGKILL)
    time.sleep(0.4)
left = live()
if left:
    print("仍有进程没退出: " + " ".join(str(pid) for pid in left), file=sys.stderr)
    raise SystemExit(1)
print("已关闭，内存已释放")
PY
