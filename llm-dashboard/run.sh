#!/usr/bin/env bash
# Start llama.cpp, the Chroma memory service, and the dashboard.
# Works in the source tree and in the unpacked runtime tar.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$ROOT"
mkdir -p logs memory/chroma secrets

if [[ -x "$ROOT/.venv/bin/python" ]]; then
  PYTHON="$ROOT/.venv/bin/python"
else
  echo "缺少 Python 虚拟环境: $ROOT/.venv" >&2
  exit 1
fi

if ! "$PYTHON" -c 'import sys' >/dev/null 2>&1; then
  echo "虚拟环境里的 Python 无法运行。需要 /usr/bin/python3（3.12）。" >&2
  exit 1
fi

"$PYTHON" - "$ROOT" <<'PY'
import os, sys
root = sys.argv[1]
bindir = os.path.join(root, ".venv", "bin")
py = os.path.join(bindir, "python3")
if not os.path.isdir(bindir):
    raise SystemExit(0)
for name in os.listdir(bindir):
    path = os.path.join(bindir, name)
    if not os.path.isfile(path) or os.path.islink(path):
        continue
    with open(path, "rb") as fh:
        first = fh.readline()
        rest = fh.read()
    if not first.startswith(b"#!") or b"python" not in first:
        continue
    wanted = b"#!" + py.encode() + b"\n"
    if first == wanted:
        continue
    with open(path, "wb") as fh:
        fh.write(wanted)
        fh.write(rest)
PY

cfg() {
  "$PYTHON" - "$ROOT/config.json" "$1" <<'PY'
import json, sys
data = json.load(open(sys.argv[1], encoding="utf-8"))
key = sys.argv[2]
defaults = {
    "asm_bin": "../llm.asm/build/asm-llm",
    "asm_model": "../llm.asm/models/qwen3-0.6b-q8_0.asmbin",
    "llama_api_key_file": "secrets/llama.key",
    "llama_model": "Qwen3-0.6B-Q8_0",
    "port": "1234",
}
print(data.get(key, defaults.get(key, "")))
PY
}

resolve() {
  local p="$1"
  if [[ "$p" = /* ]]; then
    printf '%s\n' "$p"
  else
    printf '%s\n' "$ROOT/$p"
  fi
}

if [[ -x "$ROOT/bin/llama-server" ]]; then
  LLAMA_BIN="$ROOT/bin/llama-server"
  export LD_LIBRARY_PATH="$ROOT/bin${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
else
  LLAMA_BIN="$ROOT/llama.cpp/build/bin/llama-server"
fi
if [[ -x "$ROOT/bin/llm-dashboard" ]]; then
  DASHBOARD="$ROOT/bin/llm-dashboard"
else
  DASHBOARD="$ROOT/rust-server/target/release/llm-dashboard"
fi

GGUF="$ROOT/models/Qwen3-0.6B-Q8_0.gguf"
ASM_BIN="$(resolve "$(cfg asm_bin)")"
ASM_MODEL="$(resolve "$(cfg asm_model)")"
KEY_FILE="$(resolve "$(cfg llama_api_key_file)")"
LLAMA_ALIAS="$(cfg llama_model)"

for f in "$LLAMA_BIN" "$GGUF" "$ASM_BIN" "$ASM_MODEL" "$DASHBOARD" "$PYTHON" "$ROOT/memory_server.py"; do
  if [[ ! -e "$f" ]]; then
    echo "缺少文件: $f" >&2
    exit 1
  fi
done

mkdir -p "$(dirname "$KEY_FILE")"
if [[ ! -s "$KEY_FILE" ]]; then
  (umask 077; "$PYTHON" -c 'import secrets; print("sk-" + secrets.token_hex(24))' > "$KEY_FILE")
  chmod 600 "$KEY_FILE"
  echo "已生成 llama.cpp API key：$KEY_FILE"
fi

"$ROOT/stop.sh"

port_busy() {
  python3 -c 'import socket,sys; s=socket.socket(); r=s.connect_ex(("127.0.0.1", int(sys.argv[1]))); s.close(); sys.exit(0 if r==0 else 1)' "$1"
}
for port in 1234 8080 8000; do
  free=0
  for _ in 1 2 3 4 5 6 7 8 9 10; do
    if ! port_busy "$port"; then
      free=1
      break
    fi
    sleep 0.3
  done
  if [[ "$free" -ne 1 ]]; then
    echo "端口 $port 仍被占用，无法启动。" >&2
    exit 1
  fi
done

PIDS=()
LLAMA_PID=""
MEMORY_PID=""
cleanup() {
  local pid
  for pid in "${PIDS[@]:-}"; do
    if [[ -n "$pid" ]] && kill -0 "$pid" 2>/dev/null; then
      kill "$pid" 2>/dev/null || true
      wait "$pid" 2>/dev/null || true
    fi
  done
}
trap cleanup EXIT INT TERM

QWEN4="$ROOT/models/Qwen4-35B-A3B-Uncensored-AD-Q5_K_M.gguf"
mkdir -p "$ROOT/models"
{
  echo "version = 1"
  echo
  echo "[${LLAMA_ALIAS}]"
  echo "model = ${GGUF}"
  echo "c = 32768"
  echo "t = 8"
  echo "ngl = 0"
  echo "jinja = true"
  echo "reasoning = off"
  echo "load-on-startup = true"
  if [[ -f "$QWEN4" ]]; then
    echo
    echo "[Qwen4-35B-A3B]"
    echo "model = ${QWEN4}"
    # 41GB Q5 on a 15GB machine: keep the file mmap'd, pin a small context,
    # and do not load until a request asks for this model.
    echo "c = 4096"
    echo "t = 8"
    echo "ngl = 0"
    echo "batch-size = 256"
    echo "ubatch-size = 128"
    echo "cache-type-k = q8_0"
    echo "cache-type-v = q8_0"
    echo "jinja = true"
    echo "reasoning = off"
    echo "fit = off"
    echo "load-on-startup = false"
  fi
} > "$ROOT/models/models.ini"

"$LLAMA_BIN" \
  --models-preset "$ROOT/models/models.ini" \
  --models-max 1 \
  --host 127.0.0.1 \
  --port 8080 \
  -t 8 \
  -ngl 0 \
  --jinja \
  --reasoning off \
  --no-webui \
  --api-key-file "$KEY_FILE" \
  >"$ROOT/logs/llama.log" 2>&1 &
LLAMA_PID="$!"
PIDS+=("$LLAMA_PID")

"$PYTHON" "$ROOT/memory_server.py" \
  --host 127.0.0.1 \
  --port 8000 \
  --path "$ROOT/memory/chroma" \
  >"$ROOT/logs/memory.log" 2>&1 &
MEMORY_PID="$!"
PIDS+=("$MEMORY_PID")

wait_url() {
  local url="$1"
  local name="$2"
  local pid="$3"
  local i
  for i in $(seq 1 180); do
    if curl -sf --max-time 2 "$url" >/dev/null; then
      return 0
    fi
    if [[ -n "$pid" ]] && ! kill -0 "$pid" 2>/dev/null; then
      echo "$name 进程已退出。最近日志：" >&2
      tail -n 40 "$ROOT/logs/llama.log" "$ROOT/logs/memory.log" >&2 || true
      exit 1
    fi
    sleep 1
  done
  echo "$name 在 180 秒内没有就绪。最近日志：" >&2
  tail -n 40 "$ROOT/logs/llama.log" "$ROOT/logs/memory.log" >&2 || true
  exit 1
}

wait_url http://127.0.0.1:8080/health "llama.cpp" "$LLAMA_PID"
wait_url http://127.0.0.1:8000/health "记忆服务" "$MEMORY_PID"

"$DASHBOARD" --config "$ROOT/config.json"
