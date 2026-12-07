use axum::{
    body::Body,
    extract::{Query, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use axum::extract::Request;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    process::Stdio,
    sync::Arc,
    time::Duration,
};
use tokio::{process::Command, sync::Mutex};

const GEN_TIMEOUT: Duration = Duration::from_secs(180);

#[derive(Clone)]
struct AppState {
    cfg: Arc<Config>,
    http: reqwest::Client,
    asm_lock: Arc<Mutex<()>>,
}

struct Config {
    host: String,
    port: u16,
    asm_bin: PathBuf,
    asm_model: PathBuf,
    asm_threads: u32,
    asm_ctx: u32,
    llama_url: String,
    llama_health_url: String,
    llama_model: String,
    llama_ctx: u32,
    llama_api_key: String,
    memory_url: String,
    frontend_dir: PathBuf,
    ui_dir: PathBuf,
    index_html: String,
}

#[derive(Deserialize)]
struct ChatReq {
    backend: String,
    message: String,
    #[serde(default = "default_temp")]
    temperature: f32,
    #[serde(default = "default_max_tokens")]
    max_tokens: u32,
    #[serde(default)]
    use_memory: bool,
    #[serde(default = "default_k")]
    memory_k: usize,
    #[serde(default)]
    think: bool,
    #[serde(default = "default_user")]
    user_id: String,
    #[serde(default)]
    history: Vec<Turn>,
}

#[derive(Clone, Deserialize, Serialize)]
struct Turn {
    role: String,
    content: String,
}

#[derive(Serialize)]
struct ChatResp {
    backend: String,
    model: String,
    reply: String,
    stats: String,
    memories_used: Vec<String>,
    memory_warning: Option<String>,
}

#[derive(Deserialize)]
struct MemoryTextReq {
    #[serde(default = "default_user")]
    user_id: String,
    text: String,
}

#[derive(Deserialize)]
struct MemorySearchReq {
    #[serde(default = "default_user")]
    user_id: String,
    query: String,
    #[serde(default = "default_k")]
    k: usize,
}

#[derive(Deserialize)]
struct MemoryUserReq {
    #[serde(default = "default_user")]
    user_id: String,
}

#[derive(Deserialize)]
struct UserQuery {
    #[serde(default = "default_user")]
    user_id: String,
}

struct ApiError {
    status: StatusCode,
    message: String,
}

impl IntoResponse for ApiError {
    fn into_response(self) -> axum::response::Response {
        (self.status, Json(json!({ "error": self.message }))).into_response()
    }
}

fn default_temp() -> f32 {
    0.7
}
fn default_max_tokens() -> u32 {
    256
}
fn default_k() -> usize {
    4
}
fn default_user() -> String {
    "default".into()
}

fn fail(status: StatusCode, message: impl Into<String>) -> ApiError {
    ApiError {
        status,
        message: message.into(),
    }
}

fn resolve(base: &Path, value: &str) -> PathBuf {
    let path = PathBuf::from(value);
    if path.is_absolute() {
        path
    } else {
        base.join(path)
    }
}

fn load_config(path: &Path) -> Result<Config, String> {
    let raw = std::fs::read_to_string(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    let v: Value = serde_json::from_str(&raw).map_err(|e| format!("parse config: {e}"))?;
    let base = path.parent().unwrap_or(Path::new("."));
    let strf = |key: &str, fallback: &str| -> String {
        v.get(key).and_then(|x| x.as_str()).unwrap_or(fallback).to_string()
    };
    let num = |key: &str, fallback: u64| -> u64 {
        v.get(key).and_then(|x| x.as_u64()).unwrap_or(fallback)
    };
    Ok(Config {
        host: strf("host", "127.0.0.1"),
        port: num("port", 1234) as u16,
        asm_bin: resolve(base, &strf("asm_bin", "../llm.asm/build/asm-llm")),
        asm_model: resolve(base, &strf("asm_model", "../llm.asm/models/qwen3-0.6b-q8_0.asmbin")),
        asm_threads: num("asm_threads", 8) as u32,
        asm_ctx: num("asm_ctx", 4096) as u32,
        llama_url: strf("llama_url", "http://127.0.0.1:8080/v1/chat/completions"),
        llama_health_url: strf("llama_health_url", "http://127.0.0.1:8080/health"),
        llama_model: strf("llama_model", "Qwen3-0.6B-Q8_0"),
        llama_ctx: num("llama_ctx", 32768) as u32,
        llama_api_key: read_api_key(&resolve(base, &strf("llama_api_key_file", "secrets/llama.key"))),
        memory_url: strf("memory_url", "http://127.0.0.1:8000").trim_end_matches('/').to_string(),
        frontend_dir: resolve(base, &strf("frontend_dir", "frontend")),
        ui_dir: resolve(base, &strf("ui_dir", "llama.cpp/build/ui/apps/chat/dist")),
        index_html: load_index_html(&resolve(base, &strf("ui_dir", "llama.cpp/build/ui/apps/chat/dist")))?,
    })
}

fn load_index_html(ui_dir: &Path) -> Result<String, String> {
    let path = ui_dir.join("index.html");
    let raw = std::fs::read_to_string(&path).map_err(|e| format!("read {}: {e}", path.display()))?;
    Ok(raw.replace(
        "</body>",
        "<script src=\"/local-settings.js\"></script></body>",
    ))
}

fn read_api_key(path: &Path) -> String {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return String::new();
    };
    raw.lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with('#'))
        .unwrap_or("")
        .to_string()
}

fn clip(text: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for (i, ch) in text.chars().enumerate() {
        if i >= max_chars {
            out.push('…');
            break;
        }
        out.push(ch);
    }
    out
}

fn recent_history(history: &[Turn]) -> Vec<Turn> {
    let skip = history.len().saturating_sub(8);
    history[skip..]
        .iter()
        .filter(|t| t.role == "user" || t.role == "assistant")
        .map(|t| Turn {
            role: t.role.clone(),
            content: clip(t.content.trim(), 800),
        })
        .filter(|t| !t.content.is_empty())
        .collect()
}

fn system_prompt(memories: &[String]) -> String {
    let mut text = String::from("你是运行在本地的助手。用用户使用的语言直接回答。");
    if memories.is_empty() {
        return text;
    }
    text.push_str("\n下面是检索到的历史记忆，回答相关问题时优先使用这些事实：\n");
    for (i, item) in memories.iter().enumerate() {
        text.push_str(&format!("{}. {}\n", i + 1, item));
    }
    text
}

fn asm_prompt(message: &str, history: &[Turn], memories: &[String]) -> String {
    let mut text = system_prompt(memories);
    if !history.is_empty() {
        text.push_str("\n已有对话：\n");
        for turn in history {
            let who = if turn.role == "assistant" { "助手" } else { "用户" };
            text.push_str(who);
            text.push_str("：");
            text.push_str(&turn.content);
            text.push('\n');
        }
    }
    text.push_str("\n用户：");
    text.push_str(message.trim());
    text.push_str("\n助手：");
    text
}

async fn memory_search(state: &AppState, user_id: &str, query: &str, k: usize) -> Result<Vec<String>, String> {
    let url = format!("{}/search", state.cfg.memory_url);
    let resp = state
        .http
        .post(url)
        .json(&json!({ "user_id": user_id, "query": query, "k": k }))
        .send()
        .await
        .map_err(|e| format!("memory search: {e}"))?;
    if !resp.status().is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("memory search failed: {body}"));
    }
    let v: Value = resp.json().await.map_err(|e| format!("memory search json: {e}"))?;
    let items = v
        .get("results")
        .and_then(|x| x.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|item| item.get("text").and_then(|t| t.as_str()).map(|s| s.to_string()))
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();
    Ok(items)
}

async fn memory_add(state: &AppState, user_id: &str, text: &str) -> Result<(), String> {
    let url = format!("{}/add", state.cfg.memory_url);
    let resp = state
        .http
        .post(url)
        .json(&json!({ "user_id": user_id, "text": text, "kind": "chat" }))
        .send()
        .await
        .map_err(|e| format!("memory add: {e}"))?;
    if !resp.status().is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("memory add failed: {body}"));
    }
    Ok(())
}

struct AsmOpts {
    temperature: f32,
    max_tokens: u32,
    threads: u32,
    ctx: u32,
    topp: f32,
    seed: u64,
    think: bool,
    raw: bool,
    pretok: bool,
    no_batch: bool,
    print_tokens: bool,
}

async fn run_asm(state: &AppState, prompt: &str, opts: &AsmOpts) -> Result<(String, String), ApiError> {
    if !state.cfg.asm_bin.is_file() {
        return Err(fail(StatusCode::SERVICE_UNAVAILABLE, format!("asm binary missing: {}", state.cfg.asm_bin.display())));
    }
    if !state.cfg.asm_model.is_file() {
        return Err(fail(StatusCode::SERVICE_UNAVAILABLE, format!("asm model missing: {}", state.cfg.asm_model.display())));
    }
    let _guard = state.asm_lock.lock().await;
    let mut cmd = Command::new(&state.cfg.asm_bin);
    cmd.arg("-m")
        .arg(&state.cfg.asm_model)
        .arg("-p")
        .arg(prompt)
        .arg("-n")
        .arg(opts.max_tokens.to_string())
        .arg("-t")
        .arg(opts.threads.to_string())
        .arg("-c")
        .arg(opts.ctx.to_string())
        .arg("--temp")
        .arg(format!("{:.3}", opts.temperature))
        .arg("--topp")
        .arg(format!("{:.3}", opts.topp))
        .arg("--seed")
        .arg(opts.seed.to_string());
    if opts.think {
        cmd.arg("--think");
    }
    if opts.raw {
        cmd.arg("--raw");
    }
    if opts.pretok {
        cmd.arg("--pretok");
    }
    if opts.no_batch {
        cmd.arg("--no-batch");
    }
    if opts.print_tokens {
        cmd.arg("--print-tokens");
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let output = tokio::time::timeout(GEN_TIMEOUT, cmd.output())
        .await
        .map_err(|_| fail(StatusCode::GATEWAY_TIMEOUT, "asm generation timed out"))?
        .map_err(|e| fail(StatusCode::BAD_GATEWAY, format!("spawn asm: {e}")))?;
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    if !output.status.success() {
        return Err(fail(StatusCode::BAD_GATEWAY, format!("asm exited {}: {stderr}", output.status)));
    }
    if stdout.is_empty() {
        return Err(fail(StatusCode::BAD_GATEWAY, format!("asm returned empty output: {stderr}")));
    }
    Ok((stdout, stderr))
}

async fn run_llama(state: &AppState, message: &str, history: &[Turn], memories: &[String], temperature: f32, max_tokens: u32, think: bool) -> Result<(String, String), ApiError> {
    let mut messages = vec![json!({ "role": "system", "content": system_prompt(memories) })];
    for turn in history {
        messages.push(json!({ "role": turn.role, "content": turn.content }));
    }
    messages.push(json!({ "role": "user", "content": message }));
    let body = json!({
        "model": state.cfg.llama_model,
        "messages": messages,
        "temperature": temperature,
        "max_tokens": max_tokens,
        "stream": false,
        "chat_template_kwargs": { "enable_thinking": think }
    });
    let mut req = state.http.post(&state.cfg.llama_url).json(&body);
    if !state.cfg.llama_api_key.is_empty() {
        req = req.bearer_auth(&state.cfg.llama_api_key);
    }
    let resp = tokio::time::timeout(
        GEN_TIMEOUT,
        req.send(),
    )
    .await
    .map_err(|_| fail(StatusCode::GATEWAY_TIMEOUT, "llama.cpp timed out"))?
    .map_err(|e| fail(StatusCode::BAD_GATEWAY, format!("llama.cpp request: {e}")))?;
    let status = resp.status();
    let raw = resp.text().await.map_err(|e| fail(StatusCode::BAD_GATEWAY, format!("llama.cpp body: {e}")))?;
    if !status.is_success() {
        return Err(fail(StatusCode::BAD_GATEWAY, format!("llama.cpp {status}: {raw}")));
    }
    let v: Value = serde_json::from_str(&raw).map_err(|e| fail(StatusCode::BAD_GATEWAY, format!("llama.cpp json: {e}: {raw}")))?;
    let message_v = v.pointer("/choices/0/message").cloned().unwrap_or(Value::Null);
    let content = message_v.get("content").and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
    let reasoning = message_v
        .get("reasoning_content")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let reply = if think && !reasoning.is_empty() && !content.contains("<think>") {
        format!("<think>\n{reasoning}\n</think>\n\n{content}")
    } else if !content.is_empty() {
        content
    } else {
        reasoning
    };
    if reply.is_empty() {
        return Err(fail(StatusCode::BAD_GATEWAY, format!("llama.cpp empty reply: {raw}")));
    }
    let stats = format!("finish={}", v.pointer("/choices/0/finish_reason").and_then(|x| x.as_str()).unwrap_or(""));
    Ok((reply, stats))
}

async fn chat(State(state): State<AppState>, Json(req): Json<ChatReq>) -> Result<Json<ChatResp>, ApiError> {
    let message = req.message.trim().to_string();
    if message.is_empty() {
        return Err(fail(StatusCode::BAD_REQUEST, "message is empty"));
    }
    let backend = match req.backend.as_str() {
        "asm" => "asm",
        "llama" | "llama.cpp" => "llama",
        other => return Err(fail(StatusCode::BAD_REQUEST, format!("unknown backend: {other}"))),
    };
    let temperature = req.temperature.clamp(0.0, 2.0);
    let max_tokens = req.max_tokens.clamp(1, 2048);
    let memory_k = req.memory_k.clamp(1, 16);
    let user_id = if req.user_id.trim().is_empty() { default_user() } else { req.user_id.trim().to_string() };
    let history = recent_history(&req.history);

    let mut memory_warning = None;
    let memories = if req.use_memory {
        match memory_search(&state, &user_id, &message, memory_k).await {
            Ok(items) => items,
            Err(e) => {
                memory_warning = Some(e);
                Vec::new()
            }
        }
    } else {
        Vec::new()
    };

    let (reply, stats) = if backend == "asm" {
        let prompt = asm_prompt(&message, &history, &memories);
        let opts = AsmOpts {
            temperature,
            max_tokens,
            threads: state.cfg.asm_threads,
            ctx: state.cfg.asm_ctx.min(4096),
            topp: 0.95,
            seed: 42,
            think: req.think,
            raw: false,
            pretok: false,
            no_batch: false,
            print_tokens: false,
        };
        run_asm(&state, &prompt, &opts).await?
    } else {
        run_llama(&state, &message, &history, &memories, temperature, max_tokens, req.think).await?
    };

    if req.use_memory {
        let record = format!("用户：{}\n助手：{}", clip(&message, 400), clip(&reply, 800));
        if let Err(e) = memory_add(&state, &user_id, &record).await {
            memory_warning = Some(match memory_warning {
                Some(prev) => format!("{prev}; {e}"),
                None => e,
            });
        }
    }

    let model = if backend == "asm" {
        format!("Qwen3-0.6B Q8_0 asmbin ctx={}", state.cfg.asm_ctx)
    } else {
        format!("{} ctx={}", state.cfg.llama_model, state.cfg.llama_ctx)
    };
    Ok(Json(ChatResp {
        backend: backend.to_string(),
        model,
        reply,
        stats,
        memories_used: memories,
        memory_warning,
    }))
}

fn openai_base(llama_url: &str) -> String {
    let trimmed = llama_url.trim_end_matches('/');
    trimmed
        .strip_suffix("/chat/completions")
        .unwrap_or(trimmed)
        .trim_end_matches('/')
        .to_string()
}

async fn cline_info(State(state): State<AppState>) -> Json<Value> {
    Json(json!({
        "provider": "openai-compatible",
        "base_url": openai_base(&state.cfg.llama_url),
        "api_key": state.cfg.llama_api_key,
        "model": state.cfg.llama_model,
    }))
}

async fn probe(http: &reqwest::Client, url: &str) -> bool {
    matches!(http.get(url).send().await, Ok(resp) if resp.status().is_success())
}

async fn backends(State(state): State<AppState>) -> Json<Value> {
    let asm_ok = state.cfg.asm_bin.is_file() && state.cfg.asm_model.is_file();
    let memory_health = format!("{}/health", state.cfg.memory_url);
    let (llama_ok, memory_ok) = tokio::join!(
        probe(&state.http, &state.cfg.llama_health_url),
        probe(&state.http, &memory_health),
    );
    Json(json!({
        "asm": {
            "ok": asm_ok,
            "model": "Qwen3-0.6B Q8_0 .asmbin",
            "context": state.cfg.asm_ctx,
            "threads": state.cfg.asm_threads,
            "path": state.cfg.asm_model.display().to_string(),
        },
        "llama": {
            "ok": llama_ok,
            "model": state.cfg.llama_model,
            "context": state.cfg.llama_ctx,
            "url": state.cfg.llama_url,
        },
        "memory": {
            "ok": memory_ok,
            "url": state.cfg.memory_url,
        }
    }))
}

async fn memory_add_route(State(state): State<AppState>, Json(req): Json<MemoryTextReq>) -> Result<Json<Value>, ApiError> {
    let text = req.text.trim().to_string();
    if text.is_empty() {
        return Err(fail(StatusCode::BAD_REQUEST, "text is empty"));
    }
    let url = format!("{}/add", state.cfg.memory_url);
    let resp = state
        .http
        .post(url)
        .json(&json!({ "user_id": req.user_id, "text": text, "kind": "note" }))
        .send()
        .await
        .map_err(|e| fail(StatusCode::BAD_GATEWAY, format!("memory: {e}")))?;
    let status = resp.status();
    let body: Value = resp.json().await.map_err(|e| fail(StatusCode::BAD_GATEWAY, format!("memory json: {e}")))?;
    if !status.is_success() {
        return Err(fail(StatusCode::BAD_GATEWAY, body.to_string()));
    }
    Ok(Json(body))
}

async fn memory_search_route(State(state): State<AppState>, Json(req): Json<MemorySearchReq>) -> Result<Json<Value>, ApiError> {
    let query = req.query.trim().to_string();
    if query.is_empty() {
        return Err(fail(StatusCode::BAD_REQUEST, "query is empty"));
    }
    let url = format!("{}/search", state.cfg.memory_url);
    let resp = state
        .http
        .post(url)
        .json(&json!({ "user_id": req.user_id, "query": query, "k": req.k.clamp(1, 16) }))
        .send()
        .await
        .map_err(|e| fail(StatusCode::BAD_GATEWAY, format!("memory: {e}")))?;
    let status = resp.status();
    let body: Value = resp.json().await.map_err(|e| fail(StatusCode::BAD_GATEWAY, format!("memory json: {e}")))?;
    if !status.is_success() {
        return Err(fail(StatusCode::BAD_GATEWAY, body.to_string()));
    }
    Ok(Json(body))
}

async fn memory_clear_route(State(state): State<AppState>, Json(req): Json<MemoryUserReq>) -> Result<Json<Value>, ApiError> {
    let url = format!("{}/clear", state.cfg.memory_url);
    let resp = state
        .http
        .post(url)
        .json(&json!({ "user_id": req.user_id }))
        .send()
        .await
        .map_err(|e| fail(StatusCode::BAD_GATEWAY, format!("memory: {e}")))?;
    let status = resp.status();
    let body: Value = resp.json().await.map_err(|e| fail(StatusCode::BAD_GATEWAY, format!("memory json: {e}")))?;
    if !status.is_success() {
        return Err(fail(StatusCode::BAD_GATEWAY, body.to_string()));
    }
    Ok(Json(body))
}

async fn memory_list_route(State(state): State<AppState>, Query(q): Query<UserQuery>) -> Result<Json<Value>, ApiError> {
    let url = format!("{}/list?user_id={}", state.cfg.memory_url, urlencoding_min(&q.user_id));
    let resp = state
        .http
        .get(url)
        .send()
        .await
        .map_err(|e| fail(StatusCode::BAD_GATEWAY, format!("memory: {e}")))?;
    let status = resp.status();
    let body: Value = resp.json().await.map_err(|e| fail(StatusCode::BAD_GATEWAY, format!("memory json: {e}")))?;
    if !status.is_success() {
        return Err(fail(StatusCode::BAD_GATEWAY, body.to_string()));
    }
    Ok(Json(body))
}

fn llama_origin(llama_url: &str) -> String {
    match llama_url.find("/v1/") {
        Some(idx) => llama_url[..idx].trim_end_matches('/').to_string(),
        None => llama_url.trim_end_matches('/').to_string(),
    }
}

fn is_llama_api(path: &str) -> bool {
    const EXACT: &[&str] = &[
        "/props",
        "/health",
        "/slots",
        "/models",
        "/metrics",
        "/completion",
        "/completions",
        "/tokenize",
        "/detokenize",
        "/embedding",
        "/embeddings",
        "/infill",
        "/apply-template",
        "/rerank",
        "/reranking",
        "/lora-adapters",
    ];
    if EXACT.iter().any(|item| path == *item) {
        return true;
    }
    path.starts_with("/v1/")
        || path.starts_with("/props/")
        || path.starts_with("/models/")
        || path.starts_with("/slots/")
        || path.starts_with("/lora-adapters/")
}

fn content_type_for(path: &Path) -> &'static str {
    match path.extension().and_then(|ext| ext.to_str()) {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("json") => "application/json",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("ico") => "image/x-icon",
        Some("webmanifest") => "application/manifest+json",
        Some("woff2") => "font/woff2",
        Some("txt") => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

fn safe_ui_file(ui_dir: &Path, path: &str) -> Option<PathBuf> {
    let rel = path.trim_start_matches('/');
    if rel.is_empty() || rel.contains("..") {
        return None;
    }
    let file = ui_dir.join(rel);
    if file.is_file() {
        Some(file)
    } else {
        None
    }
}

fn html_response(body: String) -> Response {
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
        .header(header::CACHE_CONTROL, "no-store")
        .body(Body::from(body))
        .unwrap()
}

fn header_raw<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name).and_then(|value| value.to_str().ok())
}

fn header_flag(headers: &HeaderMap, name: &str) -> bool {
    matches!(header_raw(headers, name), Some("1") | Some("true") | Some("on"))
}

fn content_text(message: &Value) -> String {
    match message.get("content") {
        Some(Value::String(text)) => text.trim().to_string(),
        Some(Value::Array(parts)) => parts
            .iter()
            .filter_map(|part| part.get("text").and_then(|text| text.as_str()))
            .collect::<Vec<_>>()
            .join("\n")
            .trim()
            .to_string(),
        _ => String::new(),
    }
}

fn openai_prompt(body: &Value, raw: bool) -> Result<String, ApiError> {
    let messages = body.get("messages").and_then(|value| value.as_array()).cloned().unwrap_or_default();
    if raw {
        let text = messages.iter().rev().find_map(|message| {
            if message.get("role").and_then(|role| role.as_str()) == Some("user") {
                let text = content_text(message);
                if text.is_empty() { None } else { Some(text) }
            } else {
                None
            }
        });
        return text.ok_or_else(|| fail(StatusCode::BAD_REQUEST, "message is empty"));
    }
    let mut history = Vec::new();
    let mut last = String::new();
    let mut system_extra = String::new();
    for message in &messages {
        let role = message.get("role").and_then(|role| role.as_str()).unwrap_or("");
        let text = content_text(message);
        if text.is_empty() {
            continue;
        }
        match role {
            "system" => {
                system_extra.push_str(&text);
                system_extra.push('\n');
            }
            "user" => {
                if !last.is_empty() {
                    history.push(Turn { role: "user".into(), content: std::mem::take(&mut last) });
                }
                last = text;
            }
            "assistant" => {
                if !last.is_empty() {
                    history.push(Turn { role: "user".into(), content: std::mem::take(&mut last) });
                }
                history.push(Turn { role: "assistant".into(), content: text });
            }
            _ => {}
        }
    }
    if last.is_empty() {
        return Err(fail(StatusCode::BAD_REQUEST, "message is empty"));
    }
    let mut prompt = asm_prompt(&last, &history, &[]);
    if !system_extra.is_empty() {
        prompt = format!("{system_extra}\n{prompt}");
    }
    Ok(prompt)
}

fn asm_opts_from(state: &AppState, headers: &HeaderMap, body: &Value) -> AsmOpts {
    let max_tokens = header_raw(headers, "x-asm-n")
        .and_then(|value| value.parse().ok())
        .or_else(|| body.get("max_tokens").and_then(|value| value.as_u64()))
        .unwrap_or(256)
        .clamp(1, 2048) as u32;
    let temperature = header_raw(headers, "x-asm-temp")
        .and_then(|value| value.parse().ok())
        .or_else(|| body.get("temperature").and_then(|value| value.as_f64()))
        .unwrap_or(0.7)
        .clamp(0.0, 2.0) as f32;
    let threads = header_raw(headers, "x-asm-threads")
        .and_then(|value| value.parse().ok())
        .unwrap_or(state.cfg.asm_threads as u64)
        .clamp(1, 32) as u32;
    let ctx = header_raw(headers, "x-asm-ctx")
        .and_then(|value| value.parse().ok())
        .unwrap_or(state.cfg.asm_ctx as u64)
        .clamp(32, 4096) as u32;
    let topp = header_raw(headers, "x-asm-topp")
        .and_then(|value| value.parse::<f64>().ok())
        .unwrap_or(0.95)
        .clamp(0.0, 1.0) as f32;
    let seed = header_raw(headers, "x-asm-seed").and_then(|value| value.parse().ok()).unwrap_or(42);
    AsmOpts {
        temperature,
        max_tokens,
        threads,
        ctx,
        topp,
        seed,
        think: header_flag(headers, "x-asm-think"),
        raw: header_flag(headers, "x-asm-raw"),
        pretok: header_flag(headers, "x-asm-pretok"),
        no_batch: header_flag(headers, "x-asm-no-batch"),
        print_tokens: header_flag(headers, "x-asm-print-tokens"),
    }
}

fn sse_piece(content: &str, finish: Option<&str>) -> String {
    let payload = json!({
        "id": "asm",
        "object": "chat.completion.chunk",
        "choices": [{
            "index": 0,
            "delta": if finish.is_none() { json!({"role": "assistant", "content": content}) } else { json!({}) },
            "finish_reason": finish,
        }]
    });
    format!("data: {payload}\n\n")
}

async fn asm_openai(state: &AppState, req: Request) -> Response {
    let headers = req.headers().clone();
    let bytes = match axum::body::to_bytes(req.into_body(), 8 * 1024 * 1024).await {
        Ok(bytes) => bytes,
        Err(err) => return (StatusCode::BAD_REQUEST, format!("body: {err}")).into_response(),
    };
    let body: Value = match serde_json::from_slice(&bytes) {
        Ok(body) => body,
        Err(err) => return (StatusCode::BAD_REQUEST, format!("json: {err}")).into_response(),
    };
    let opts = asm_opts_from(state, &headers, &body);
    let prompt = match openai_prompt(&body, opts.raw) {
        Ok(prompt) => prompt,
        Err(err) => return err.into_response(),
    };
    let (reply, stats) = match run_asm(state, &prompt, &opts).await {
        Ok(pair) => pair,
        Err(err) => return err.into_response(),
    };
    let stream = body.get("stream").and_then(|value| value.as_bool()).unwrap_or(true);
    if !stream {
        let payload = json!({
            "id": "asm",
            "object": "chat.completion",
            "model": "llm.asm",
            "choices": [{
                "index": 0,
                "message": {"role": "assistant", "content": reply},
                "finish_reason": "stop"
            }],
            "stats": stats,
        });
        return Json(payload).into_response();
    }
    let mut text = sse_piece(&reply, None);
    text.push_str(&sse_piece("", Some("stop")));
    text.push_str("data: [DONE]\n\n");
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "text/event-stream; charset=utf-8")
        .header(header::CACHE_CONTROL, "no-cache")
        .body(Body::from(text))
        .unwrap()
}

async fn proxy_llama(state: &AppState, req: Request) -> Response {
    let path_and_query = req.uri().path_and_query().map(|value| value.as_str()).unwrap_or("/").to_string();
    let method = req.method().clone();
    let headers = req.headers().clone();
    let bytes = match axum::body::to_bytes(req.into_body(), 32 * 1024 * 1024).await {
        Ok(bytes) => bytes,
        Err(err) => return (StatusCode::BAD_REQUEST, format!("body: {err}")).into_response(),
    };
    let url = format!("{}{path_and_query}", llama_origin(&state.cfg.llama_url));
    let mut builder = state.http.request(method, &url).body(bytes);
    for (name, value) in headers.iter() {
        let key = name.as_str();
        if key.eq_ignore_ascii_case("host")
            || key.eq_ignore_ascii_case("content-length")
            || key.eq_ignore_ascii_case("authorization")
            || key.eq_ignore_ascii_case("accept-encoding")
            || key.eq_ignore_ascii_case("connection")
        {
            continue;
        }
        builder = builder.header(key, value);
    }
    if !state.cfg.llama_api_key.is_empty() {
        builder = builder.bearer_auth(&state.cfg.llama_api_key);
    }
    let upstream = match builder.send().await {
        Ok(response) => response,
        Err(err) => return (StatusCode::BAD_GATEWAY, format!("llama.cpp: {err}")).into_response(),
    };
    let status = upstream.status();
    let content_type = upstream
        .headers()
        .get(header::CONTENT_TYPE)
        .cloned()
        .unwrap_or_else(|| header::HeaderValue::from_static("application/octet-stream"));
    // Children started with --no-webui report `"ui": false`. The chat page treats
    // that as "hide this model", so the selector becomes a dead icon after a switch.
    if path_and_query == "/props" || path_and_query.starts_with("/props?") {
        let body = match upstream.bytes().await {
            Ok(body) => body,
            Err(err) => return (StatusCode::BAD_GATEWAY, format!("llama.cpp: {err}")).into_response(),
        };
        let body = show_model_in_chat_ui(&body);
        return Response::builder()
            .status(status)
            .header(header::CONTENT_TYPE, content_type)
            .body(Body::from(body))
            .unwrap();
    }
    let stream = upstream.bytes_stream();
    let mut response = Response::new(Body::from_stream(stream));
    *response.status_mut() = status;
    response.headers_mut().insert(header::CONTENT_TYPE, content_type);
    response
}

fn show_model_in_chat_ui(body: &[u8]) -> Vec<u8> {
    let Ok(mut value) = serde_json::from_slice::<Value>(body) else {
        return body.to_vec();
    };
    let Some(obj) = value.as_object_mut() else {
        return body.to_vec();
    };
    if obj.get("ui") == Some(&Value::Bool(false)) {
        obj.insert("ui".to_string(), Value::Bool(true));
        return serde_json::to_vec(&value).unwrap_or_else(|_| body.to_vec());
    }
    body.to_vec()
}

async fn spa(State(state): State<AppState>, req: Request) -> Response {
    let path = req.uri().path().to_string();
    if path == "/local-settings.js" {
        let file = state.cfg.frontend_dir.join("local-settings.js");
        let Ok(body) = std::fs::read(&file) else {
            return (StatusCode::NOT_FOUND, "local-settings.js missing").into_response();
        };
        return Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "text/javascript; charset=utf-8")
            .header(header::CACHE_CONTROL, "no-store")
            .body(Body::from(body))
            .unwrap();
    }
    if path == "/config.json" {
        return (StatusCode::NOT_FOUND, "no ui config").into_response();
    }
    if req.method() == axum::http::Method::POST && path == "/v1/chat/completions" && header_raw(req.headers(), "x-llm-backend") == Some("asm") {
        return asm_openai(&state, req).await;
    }
    if is_llama_api(&path) {
        return proxy_llama(&state, req).await;
    }
    if path == "/" {
        return html_response(state.cfg.index_html.clone());
    }
    if let Some(file) = safe_ui_file(&state.cfg.ui_dir, &path) {
        let Ok(body) = std::fs::read(&file) else {
            return (StatusCode::NOT_FOUND, "missing file").into_response();
        };
        return Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, content_type_for(&file))
            .body(Body::from(body))
            .unwrap();
    }
    html_response(state.cfg.index_html.clone())
}

fn urlencoding_min(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

#[tokio::main]
async fn main() {
    let mut config_path = PathBuf::from("config.json");
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--config" {
            config_path = PathBuf::from(args.next().unwrap_or_else(|| "config.json".into()));
        } else if arg == "-h" || arg == "--help" {
            eprintln!("usage: llm-dashboard --config config.json");
            return;
        }
    }
    let cfg = match load_config(&config_path) {
        Ok(cfg) => Arc::new(cfg),
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    };
    let http = reqwest::Client::builder()
        .timeout(GEN_TIMEOUT)
        .build()
        .expect("http client");
    let state = AppState {
        cfg: cfg.clone(),
        http,
        asm_lock: Arc::new(Mutex::new(())),
    };
    let app = Router::new()
        .route("/chat", post(chat))
        .route("/backends", get(backends))
        .route("/cline", get(cline_info))
        .route("/memory/add", post(memory_add_route))
        .route("/memory/search", post(memory_search_route))
        .route("/memory/clear", post(memory_clear_route))
        .route("/memory", get(memory_list_route))
        .fallback(spa)
        .with_state(state);
    let addr = format!("{}:{}", cfg.host, cfg.port);
    let listener = tokio::net::TcpListener::bind(&addr).await.unwrap_or_else(|e| {
        eprintln!("bind {addr}: {e}");
        std::process::exit(1);
    });
    println!("http://{addr}");
    axum::serve(listener, app).await.unwrap();
}
