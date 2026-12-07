#!/usr/bin/env python3
"""Local Chroma memory service. Binds to 127.0.0.1 and embeds with Chroma's default ONNX model."""

import argparse
import json
import threading
import time
import uuid
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import parse_qs, urlparse

import chromadb

LOCK = threading.Lock()
COLLECTION = None


def collection():
    return COLLECTION


def add_text(user_id, text, kind):
    item_id = uuid.uuid4().hex
    meta = {"user_id": user_id, "kind": kind or "note", "ts": time.time()}
    with LOCK:
        collection().add(ids=[item_id], documents=[text], metadatas=[meta])
    return item_id


def search_text(user_id, query, k):
    with LOCK:
        count = collection().count()
        if count == 0:
            return []
        result = collection().query(
            query_texts=[query],
            n_results=min(k, count),
            where={"user_id": user_id},
            include=["documents", "metadatas", "distances"],
        )
    docs = (result.get("documents") or [[]])[0]
    metas = (result.get("metadatas") or [[]])[0]
    dists = (result.get("distances") or [[]])[0]
    items = []
    for doc, meta, dist in zip(docs, metas, dists):
        if not doc:
            continue
        items.append({
            "text": doc,
            "distance": dist,
            "kind": (meta or {}).get("kind", ""),
            "ts": (meta or {}).get("ts", 0),
        })
    return items


def list_text(user_id):
    with LOCK:
        got = collection().get(where={"user_id": user_id}, include=["documents", "metadatas"])
    items = []
    docs = got.get("documents") or []
    metas = got.get("metadatas") or []
    for doc, meta in zip(docs, metas):
        if not doc:
            continue
        items.append({
            "text": doc,
            "kind": (meta or {}).get("kind", ""),
            "ts": (meta or {}).get("ts", 0),
        })
    items.sort(key=lambda item: item["ts"], reverse=True)
    return items


def clear_text(user_id):
    with LOCK:
        got = collection().get(where={"user_id": user_id})
        ids = got.get("ids") or []
        if ids:
            collection().delete(ids=ids)
    return len(ids)


class Handler(BaseHTTPRequestHandler):
    def _json(self, status, payload):
        body = json.dumps(payload, ensure_ascii=False).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json; charset=utf-8")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def _read_json(self):
        length = int(self.headers.get("Content-Length", "0") or 0)
        raw = self.rfile.read(length) if length else b"{}"
        return json.loads(raw.decode())

    def do_GET(self):
        parsed = urlparse(self.path)
        try:
            if parsed.path == "/health":
                self._json(200, {"ok": True})
                return
            if parsed.path == "/list":
                user_id = parse_qs(parsed.query).get("user_id", ["default"])[0]
                self._json(200, {"items": list_text(user_id)})
                return
            self._json(404, {"error": "not found"})
        except Exception as exc:
            self._json(500, {"error": str(exc)})

    def do_POST(self):
        parsed = urlparse(self.path)
        try:
            data = self._read_json()
        except json.JSONDecodeError:
            self._json(400, {"error": "invalid json"})
            return
        user_id = (data.get("user_id") or "default").strip() or "default"
        try:
            if parsed.path == "/add":
                text = (data.get("text") or "").strip()
                if not text:
                    self._json(400, {"error": "text is empty"})
                    return
                item_id = add_text(user_id, text, data.get("kind") or "note")
                self._json(200, {"ok": True, "id": item_id})
                return
            if parsed.path == "/search":
                query = (data.get("query") or "").strip()
                if not query:
                    self._json(400, {"error": "query is empty"})
                    return
                k = int(data.get("k") or 4)
                k = max(1, min(k, 16))
                self._json(200, {"results": search_text(user_id, query, k)})
                return
            if parsed.path == "/clear":
                deleted = clear_text(user_id)
                self._json(200, {"ok": True, "deleted": deleted})
                return
            self._json(404, {"error": "not found"})
        except Exception as exc:
            self._json(500, {"error": str(exc)})

    def log_message(self, fmt, *args):
        print("%s - %s" % (self.address_string(), fmt % args), flush=True)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--host", default="127.0.0.1")
    parser.add_argument("--port", type=int, default=8000)
    parser.add_argument("--path", default="memory/chroma")
    args = parser.parse_args()

    global COLLECTION
    from chromadb.utils.embedding_functions.onnx_mini_lm_l6_v2 import ONNXMiniLM_L6_V2

    bundled = Path(__file__).resolve().parent / "cache" / "chroma" / "onnx_models" / ONNXMiniLM_L6_V2.MODEL_NAME
    if (bundled / "onnx" / "model.onnx").is_file():
        ONNXMiniLM_L6_V2.DOWNLOAD_PATH = bundled
    client = chromadb.PersistentClient(path=args.path)
    ef = chromadb.utils.embedding_functions.DefaultEmbeddingFunction()
    COLLECTION = client.get_or_create_collection(
        name="chat_memory",
        embedding_function=ef,
        metadata={"hnsw:space": "cosine"},
    )
    ef(["warmup"])
    print("MEMORY_READY", flush=True)

    server = ThreadingHTTPServer((args.host, args.port), Handler)
    print(f"memory http://{args.host}:{args.port}", flush=True)
    server.serve_forever()


if __name__ == "__main__":
    main()
