#!/usr/bin/env bash
# Pack the runtime (not the llama.cpp source or Cargo intermediates) into a tar.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
OUT="${1:-$ROOT/../llm-dashboard-runtime.tar}"
STAGE="$(mktemp -d)"
DEST="$STAGE/llm-dashboard"
trap 'rm -rf "$STAGE"' EXIT

need() {
  if [[ ! -e "$1" ]]; then
    echo "缺少文件: $1" >&2
    exit 1
  fi
}

LLAMA_BIN_DIR="$ROOT/llama.cpp/build/bin"
ASM_BIN="$ROOT/../llm.asm/build/asm-llm"
ASM_MODEL="$ROOT/../llm.asm/models/qwen3-0.6b-q8_0.asmbin"
GGUF="$ROOT/models/Qwen3-0.6B-Q8_0.gguf"
DASH="$ROOT/rust-server/target/release/llm-dashboard"
ONNX_SRC="${HOME}/.cache/chroma/onnx_models/all-MiniLM-L6-v2"
need "$LLAMA_BIN_DIR/llama-server"
need "$ASM_BIN"
need "$ASM_MODEL"
need "$GGUF"
need "$DASH"
need "$ROOT/.venv/bin/python"
need "$ONNX_SRC/onnx/model.onnx"

mkdir -p "$DEST/bin" "$DEST/models" "$DEST/frontend" "$DEST/ui" "$DEST/cache/chroma/onnx_models" "$DEST/logs" "$DEST/memory/chroma"

cp -a "$LLAMA_BIN_DIR/." "$DEST/bin/"
cp -a "$DASH" "$DEST/bin/llm-dashboard"
cp -a "$ASM_BIN" "$DEST/bin/asm-llm"
cp -a "$GGUF" "$DEST/models/Qwen3-0.6B-Q8_0.gguf"
cp -a "$ASM_MODEL" "$DEST/models/qwen3-0.6b-q8_0.asmbin"
cp -a "$ROOT/frontend/local-settings.js" "$DEST/frontend/local-settings.js"
cp -a "$ROOT/llama.cpp/build/ui/apps/chat/dist/." "$DEST/ui/"
cp -a "$ROOT/memory_server.py" "$ROOT/requirements.txt" "$ROOT/run.sh" "$ROOT/stop.sh" "$ROOT/README.md" "$DEST/"
cp -a "$ONNX_SRC" "$DEST/cache/chroma/onnx_models/"
mkdir -p "$DEST/.venv"
# Copy the venv without bytecode caches. Python stays a symlink to /usr/bin/python3.
tar -C "$ROOT/.venv" --exclude='__pycache__' --exclude='*.pyc' -cf - . | tar -C "$DEST/.venv" -xf -

cat > "$DEST/config.json" <<'JSON'
{
  "host": "127.0.0.1",
  "port": 1234,
  "asm_bin": "bin/asm-llm",
  "asm_model": "models/qwen3-0.6b-q8_0.asmbin",
  "asm_threads": 8,
  "asm_ctx": 4096,
  "llama_url": "http://127.0.0.1:8080/v1/chat/completions",
  "llama_health_url": "http://127.0.0.1:8080/health",
  "llama_model": "Qwen3-0.6B-Q8_0",
  "llama_ctx": 32768,
  "llama_api_key_file": "secrets/llama.key",
  "memory_url": "http://127.0.0.1:8000",
  "frontend_dir": "frontend",
  "ui_dir": "ui"
}
JSON

chmod 755 "$DEST/run.sh" "$DEST/stop.sh" "$DEST/memory_server.py" "$DEST/bin/llama-server" "$DEST/bin/llm-dashboard" "$DEST/bin/asm-llm"

mkdir -p "$(dirname "$OUT")"
rm -f "$OUT"
tar -C "$STAGE" -cf "$OUT" llm-dashboard
echo "已写出 $OUT"
ls -lh "$OUT"
