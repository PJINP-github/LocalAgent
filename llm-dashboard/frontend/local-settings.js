/* Adds a Local section to the llama.cpp settings dialog. */
(function () {
  const STORE = "llm-dash-local";
  const defaults = {
    lang: "zh",
    backend: "llama",
    n: 256,
    temp: 0.7,
    threads: 8,
    ctx: 4096,
    topp: 0.95,
    seed: 42,
    think: false,
    raw: false,
    pretok: false,
    noBatch: false,
    printTokens: false,
  };

  const UI = {
    zh: {
      nav: "本机",
      lang: "语言",
      backend: "推理后端",
      params: "llm.asm 参数",
      n: "最大生成长度 -n",
      temp: "温度 --temp",
      threads: "线程 -t",
      ctx: "上下文 -c（最大 4096）",
      topp: "Top-p --topp",
      seed: "随机种子 --seed",
      think: "思考模式 --think",
      raw: "不套用对话模板 --raw",
      pretok: "按 Qwen 分词预切分 --pretok",
      noBatch: "逐 token 预填充 --no-batch",
      printTokens: "把 token id 打到日志 --print-tokens",
      external: "外部调用",
      hint: "打开这个页面不用填写 API Key。下面三项给 Cline，默认模型是 Qwen3-0.6B。Qwen4-35B-A3B 在上方模型列表里，切过去才会载入。",
      base: "Base URL",
      key: "API Key",
      model: "Model ID",
      copy: "复制这三项",
      copied: "已复制",
      copyFail: "复制失败，请手动选择",
      llama: "llama.cpp",
      asm: "llm.asm",
    },
    en: {
      nav: "Local",
      lang: "Language",
      backend: "Backend",
      params: "llm.asm parameters",
      n: "Max tokens -n",
      temp: "Temperature --temp",
      threads: "Threads -t",
      ctx: "Context -c (max 4096)",
      topp: "Top-p --topp",
      seed: "Seed --seed",
      think: "Thinking --think",
      raw: "Skip chat template --raw",
      pretok: "Pretokenize like Qwen --pretok",
      noBatch: "Prefill one token at a time --no-batch",
      printTokens: "Print token ids --print-tokens",
      external: "External API",
      hint: "This page does not ask for an API key. The three fields below are for Cline and use Qwen3-0.6B. Qwen4-35B-A3B stays unloaded until you pick it in the model list.",
      base: "Base URL",
      key: "API Key",
      model: "Model ID",
      copy: "Copy the three fields",
      copied: "Copied",
      copyFail: "Copy failed. Select the text.",
      llama: "llama.cpp",
      asm: "llm.asm",
    },
  };

  const ZH = {
    Settings: "设置",
    General: "常规",
    Display: "显示",
    Voice: "语音",
    "Import/Export": "导入/导出",
    "Sampling & Penalties": "采样与惩罚",
    Developer: "开发者",
    Tools: "工具",
    Agentic: "代理",
    Theme: "主题",
    System: "跟随系统",
    Light: "浅色",
    Dark: "深色",
    "API Key": "API 密钥",
    "System Message": "系统提示",
    "Show system message": "显示系统提示",
    "Paste long text to file length": "长文本转成文件的长度",
    "Send message on Enter": "按 Enter 发送",
    "Live markdown preview in the message input": "输入时预览 Markdown",
    "Show microphone on empty input": "输入为空时显示麦克风",
    'Enable "Continue" button': "启用「继续」按钮",
    "Show Models": "显示模型",
    "Enable Discover Models": "启用发现模型",
    "Use the Hugging Face Hub API": "使用 Hugging Face Hub",
    "Conversation title": "对话标题",
    "Reload app": "重新加载",
    "Reset Settings to Default": "恢复默认设置",
    "Settings are saved in browser's localStorage": "设置保存在浏览器本地",
    "New chat": "新对话",
    "Search chats": "搜索对话",
    Send: "发送",
    Cancel: "取消",
    Save: "保存",
    Close: "关闭",
    Language: "语言",
  };

  function load() {
    try {
      return Object.assign({}, defaults, JSON.parse(localStorage.getItem(STORE) || "{}"));
    } catch {
      return Object.assign({}, defaults);
    }
  }

  function save(next) {
    localStorage.setItem(STORE, JSON.stringify(next));
  }

  function t(key) {
    const pack = UI[load().lang] || UI.zh;
    return pack[key] || UI.zh[key] || key;
  }

  const originals = new WeakMap();
  let applying = false;

  function shouldTranslate(node) {
    const parent = node.parentElement;
    if (!parent || parent.closest("[data-local-panel], textarea, input, pre, code, [contenteditable='true']")) {
      return false;
    }
    return Boolean(parent.closest("nav, dialog, [role='dialog']")) || parent.tagName === "BUTTON";
  }

  function applyNode(node) {
    if (node.nodeType !== 3 || !node.parentElement) return;
    let orig = originals.get(node);
    const current = node.textContent;
    if (orig == null) {
      orig = current;
      originals.set(node, orig);
    } else if (current !== orig && !Object.values(ZH).includes(current.trim())) {
      orig = current;
      originals.set(node, orig);
    }
    const trimmed = orig.trim();
    const zh = load().lang === "zh" && shouldTranslate(node) ? ZH[trimmed] : null;
    const next = zh ? orig.replace(trimmed, zh) : orig;
    if (node.textContent !== next) node.textContent = next;
  }

  function applyTree(root) {
    if (applying) return;
    applying = true;
    try {
      const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
      const nodes = [];
      while (walker.nextNode()) nodes.push(walker.currentNode);
      nodes.forEach(applyNode);
    } finally {
      applying = false;
    }
  }

  const origFetch = window.fetch.bind(window);
  window.fetch = function (input, init) {
    const url = typeof input === "string" ? input : (input && input.url) || "";
    if (!url.includes("/v1/chat/completions") || load().backend !== "asm") {
      return origFetch(input, init);
    }
    const state = load();
    const headers = new Headers((init && init.headers) || (input instanceof Request ? input.headers : undefined));
    headers.set("x-llm-backend", "asm");
    headers.set("x-asm-n", String(state.n));
    headers.set("x-asm-temp", String(state.temp));
    headers.set("x-asm-threads", String(state.threads));
    headers.set("x-asm-ctx", String(state.ctx));
    headers.set("x-asm-topp", String(state.topp));
    headers.set("x-asm-seed", String(state.seed));
    headers.set("x-asm-think", state.think ? "1" : "0");
    headers.set("x-asm-raw", state.raw ? "1" : "0");
    headers.set("x-asm-pretok", state.pretok ? "1" : "0");
    headers.set("x-asm-no-batch", state.noBatch ? "1" : "0");
    headers.set("x-asm-print-tokens", state.printTokens ? "1" : "0");
    if (input instanceof Request) {
      return origFetch(new Request(input, { headers }));
    }
    return origFetch(input, Object.assign({}, init, { headers }));
  };

  let panelOpen = false;
  let creds = null;

  function field(label, control) {
    const wrap = document.createElement("label");
    wrap.style.cssText = "display:flex;flex-direction:column;gap:6px;font-size:13px;";
    const span = document.createElement("span");
    span.textContent = label;
    wrap.append(span, control);
    return wrap;
  }

  function numberInput(key, min, max, step) {
    const input = document.createElement("input");
    input.type = "number";
    input.min = String(min);
    input.max = String(max);
    input.step = String(step);
    input.value = String(load()[key]);
    input.style.cssText = "background:transparent;color:inherit;border:1px solid currentColor;border-radius:8px;padding:6px 8px;";
    input.addEventListener("change", () => {
      const next = load();
      next[key] = Number(input.value);
      save(next);
    });
    return input;
  }

  function checkInput(key) {
    const input = document.createElement("input");
    input.type = "checkbox";
    input.checked = Boolean(load()[key]);
    input.addEventListener("change", () => {
      const next = load();
      next[key] = input.checked;
      save(next);
    });
    return input;
  }

  function renderPanel(host) {
    host.replaceChildren();
    const state = load();
    const title = document.createElement("h2");
    title.textContent = t("nav");
    title.style.margin = "0 0 12px";
    host.appendChild(title);

    const lang = document.createElement("select");
    [["zh", "中文"], ["en", "English"]].forEach(([value, label]) => {
      const option = document.createElement("option");
      option.value = value;
      option.textContent = label;
      option.selected = state.lang === value;
      lang.appendChild(option);
    });
    lang.addEventListener("change", () => {
      const next = load();
      next.lang = lang.value;
      save(next);
      document.querySelectorAll("[data-local-nav]").forEach((el) => { el.textContent = t("nav"); });
      renderPanel(host);
      applyTree(document.body);
    });
    host.appendChild(field(t("lang"), lang));

    const backend = document.createElement("select");
    [["llama", t("llama")], ["asm", t("asm")]].forEach(([value, label]) => {
      const option = document.createElement("option");
      option.value = value;
      option.textContent = label;
      option.selected = state.backend === value;
      backend.appendChild(option);
    });
    backend.addEventListener("change", () => {
      const next = load();
      next.backend = backend.value;
      save(next);
      renderPanel(host);
    });
    host.appendChild(field(t("backend"), backend));

    if (state.backend === "asm") {
      const heading = document.createElement("h3");
      heading.textContent = t("params");
      heading.style.margin = "8px 0 0";
      host.appendChild(heading);
      host.appendChild(field(t("n"), numberInput("n", 1, 2048, 1)));
      host.appendChild(field(t("temp"), numberInput("temp", 0, 2, 0.1)));
      host.appendChild(field(t("threads"), numberInput("threads", 1, 32, 1)));
      host.appendChild(field(t("ctx"), numberInput("ctx", 32, 4096, 1)));
      host.appendChild(field(t("topp"), numberInput("topp", 0, 1, 0.01)));
      host.appendChild(field(t("seed"), numberInput("seed", 0, 4294967295, 1)));
      [["think", "think"], ["raw", "raw"], ["pretok", "pretok"], ["noBatch", "noBatch"], ["printTokens", "printTokens"]].forEach(([key, label]) => {
        const row = document.createElement("label");
        row.style.cssText = "display:flex;gap:8px;align-items:center;font-size:13px;";
        row.append(checkInput(key), document.createTextNode(t(label)));
        host.appendChild(row);
      });
    }

    const external = document.createElement("h3");
    external.textContent = t("external");
    external.style.margin = "8px 0 0";
    host.appendChild(external);
    const hint = document.createElement("p");
    hint.textContent = t("hint");
    hint.style.cssText = "margin:0;font-size:12px;opacity:.75;";
    host.appendChild(hint);

    const lines = [
      [t("base"), (creds && creds.base_url) || ""],
      [t("key"), (creds && creds.api_key) || ""],
      [t("model"), (creds && creds.model) || ""],
    ];
    lines.forEach(([label, value]) => {
      const input = document.createElement("input");
      input.readOnly = true;
      input.value = value;
      input.style.cssText = "background:transparent;color:inherit;border:1px solid currentColor;border-radius:8px;padding:6px 8px;font-family:ui-monospace,monospace;font-size:12px;";
      host.appendChild(field(label, input));
    });
    const note = document.createElement("p");
    note.style.cssText = "margin:0;font-size:12px;opacity:.75;";
    const button = document.createElement("button");
    button.type = "button";
    button.textContent = t("copy");
    button.style.cssText = "border:1px solid currentColor;border-radius:999px;padding:6px 12px;background:transparent;color:inherit;cursor:pointer;";
    button.addEventListener("click", async () => {
      const text = lines.map(([label, value]) => label + ": " + value).join("\n");
      try {
        await navigator.clipboard.writeText(text);
        note.textContent = t("copied");
      } catch {
        note.textContent = t("copyFail");
      }
    });
    host.append(button, note);
    host.querySelectorAll("select").forEach((el) => {
      el.style.cssText = "background:transparent;color:inherit;border:1px solid currentColor;border-radius:8px;padding:6px 8px;";
    });
  }

  function ensure(nav) {
    if (!nav || nav.querySelector("[data-local-nav]")) return;
    const sample = [...nav.querySelectorAll("button")].find((button) => {
      const text = (button.innerText || "").trim();
      return text === "General" || text === "常规" || text === "Display" || text === "显示";
    });
    if (!sample) return;
    const button = sample.cloneNode(false);
    button.dataset.localNav = "1";
    button.type = "button";
    button.textContent = t("nav");
    button.className = sample.className;
    button.addEventListener("click", (event) => {
      event.preventDefault();
      event.stopPropagation();
      panelOpen = true;
      showPanel(nav);
    });
    nav.appendChild(button);
    nav.querySelectorAll("button").forEach((other) => {
      if (other === button) return;
      other.addEventListener("click", () => {
        panelOpen = false;
        const existing = document.querySelector("[data-local-panel]");
        if (existing) existing.remove();
      });
    });
    if (panelOpen) showPanel(nav);
  }

  function showPanel(nav) {
    const content = nav.closest(".md\\:flex-row, .flex")?.querySelector(".max-w-2xl")
      || document.querySelector(".max-w-2xl");
    if (!content) return;
    content.style.position = "relative";
    let panel = content.querySelector("[data-local-panel]");
    if (!panel) {
      panel = document.createElement("div");
      panel.dataset.localPanel = "1";
      panel.style.cssText = "position:absolute;inset:0;z-index:20;overflow:auto;display:flex;flex-direction:column;gap:10px;padding:12px 4px 24px;background:var(--background,#111);";
      content.appendChild(panel);
    }
    renderPanel(panel);
    if (!creds) {
      origFetch("/cline").then((res) => res.json()).then((data) => {
        creds = data;
        if (panel.isConnected) renderPanel(panel);
      }).catch(() => {});
    }
  }

  const observer = new MutationObserver(() => {
    document.querySelectorAll("nav").forEach(ensure);
    applyTree(document.body);
  });

  function start() {
    observer.observe(document.body, { childList: true, subtree: true, characterData: true });
    document.querySelectorAll("nav").forEach(ensure);
    applyTree(document.body);
  }

  if (document.body) start();
  else document.addEventListener("DOMContentLoaded", start);
})();
