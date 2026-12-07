# Agent Task: 构建本地双后端 LLM 仪表盘（llm.asm + llama.cpp）

当前系统以仓库根目录的 `README.md` 和 `llm-dashboard/README.md` 为准。下面是最初的任务说明，其中的纯 HTML 前端已经换成 llama.cpp 自带聊天页。

## 项目目标
在 WSL Ubuntu 24.04 上，实现一个可一键启动的本地系统，包含：
- 双推理后端：llm.asm 和 llama.cpp（均运行 Qwen3-0.6B）
- 一个纯前端仪表盘（HTML + JS + CSS）+ Rust 轻量后端
- 支持切换后端、控制回答参数、记忆（向量数据库）、以及为其他程序提供调用接口

## 技术栈
- 推理：llm.asm + llama.cpp（Qwen3-0.6B GGUF）
- 前端：纯 HTML + CSS + JavaScript（无框架）
- 后端服务：Rust（axum 或 actix-web，推荐 axum）
- 向量记忆：ChromaDB 或简单本地向量存储（轻量优先）
- 启动：单文件 `run.sh`

## 功能需求

### 1. 后端切换
- 仪表盘可选择当前使用的推理后端：`asm` 或 `llama.cpp`
- Rust 服务根据选择调用对应后端

### 2. 回答控制 + 记忆
- 可调节参数：温度、最大生成长度、是否启用思考模式（如支持）
- 记忆：使用向量数据库记录对话关键信息，检索后注入上下文
- 用户可选择是否启用记忆、记忆条数上限

### 3. 对外调用接口（SK）
- llama.cpp 通过其 server 模式提供 OpenAI 兼容接口
- Rust 服务同时暴露统一 API，供外部程序调用（可带记忆）

### 4. 一键启动
- 提供 `run.sh`，自动启动：
  - llama.cpp server
  - llm.asm（如需常驻）
  - Rust 仪表盘服务
  - 可选向量数据库服务

## 目录结构建议
```
llm-dashboard/
├── run.sh
├── README.md
├── rust-server/          # Rust 后端
│   ├── Cargo.toml
│   └── src/main.rs
├── frontend/             # 纯静态前端
│   ├── index.html
│   ├── style.css
│   └── app.js
├── models/               # 模型文件
├── memory/               # 向量库数据
└── llm.asm/              # 可选子模块或引用
```

## 详细实现步骤

### 阶段 1：环境与模型准备
1. 安装依赖：
   ```bash
   sudo apt update
   sudo apt install -y git make nasm cmake build-essential python3 python3-venv curl
   ```
2. 部署 llama.cpp：
   - 克隆 https://github.com/ggerganov/llama.cpp
   - 编译并下载 Qwen3-0.6B GGUF（推荐 Q8_0 或 Q5_K_M）
   - 以 server 模式运行：`./llama-server -m model.gguf -c 32768 --port 8080`
3. 部署 llm.asm：
   - 按之前方案编译 Linux 推理版本
   - 准备好可调用的 CLI 命令

### 阶段 2：Rust 后端服务
使用 axum 实现以下接口：
- `POST /chat`：统一聊天接口（参数包含 backend、temperature、max_tokens、use_memory、user_id）
- `GET /backends`：返回可用后端状态
- `POST /memory/add` 和 `POST /memory/search`：记忆管理
- 静态文件服务：托管 frontend 目录

内部逻辑：
- 选择 asm 时通过子进程调用 `./build/asm-llm`
- 选择 llama.cpp 时请求其 OpenAI 兼容接口
- 记忆检索结果拼接到 system prompt

### 阶段 3：前端仪表盘
纯 HTML + CSS + JS 实现：
- 后端切换下拉框（asm / llama.cpp）
- 参数滑块：温度、最大长度、记忆开关、记忆条数
- 聊天窗口
- 记忆查看/清空按钮
- 显示当前使用的后端和模型信息

### 阶段 4：向量记忆
优先轻量方案：
- 方案 A：直接用 ChromaDB（Python 服务，端口 8000）
- 方案 B：Rust 内嵌简单向量存储（如使用 candle + 本地 embedding，或先用关键词匹配过渡）
推荐先用 ChromaDB，后续可替换。

### 阶段 5：一键启动脚本 `run.sh`
```bash
#!/bin/bash
# 启动 llama.cpp server（后台）
# 启动 ChromaDB（如使用）
# 启动 Rust 服务
# 打开浏览器（可选）
```

## 验证标准
- 执行 `./run.sh` 后能正常访问仪表盘
- 可在界面切换 asm 与 llama.cpp 后端并成功对话
- 记忆功能能写入并在后续对话中被检索到
- 外部程序可通过 Rust 服务的 API 调用（带记忆）
- llama.cpp 原生 server 接口也可直接被其他工具调用

## 注意事项
- 内存 16GB 足够同时跑两个后端的服务模式
- asm 调用建议控制并发，避免多进程争抢 CPU
- 所有服务默认绑定 127.0.0.1，避免外部暴露
- 模型文件路径在配置中集中管理

## 完成后交付
1. 完整可运行的项目目录
2. `run.sh` 能一键启动
3. 简要说明如何访问仪表盘和外部 API

