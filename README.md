# LocalAgent

本机双后端：llm.asm 跑 Qwen3-0.6B，llama.cpp 同时提供 Qwen3-0.6B 和按需加载的 Qwen4-35B-A3B。聊天页是 llama.cpp 自带界面，地址只有 http://127.0.0.1:1234 。

操作说明在 [llm-dashboard/README.md](llm-dashboard/README.md)。

## 目录

```
llm-dashboard/          仪表盘源码：Rust、启动脚本、记忆服务、「本机」设置
llm.asm/                本地克隆，不在本仓库里
llm-dashboard/llama.cpp 本地克隆和编译结果，不在本仓库里
llm-dashboard/models/   GGUF，不在本仓库里
```

本机钉住的上游提交：

| 组件 | 仓库 | 提交 |
| --- | --- | --- |
| llama.cpp | https://github.com/ggerganov/llama.cpp | `72a780e` |
| llm.asm | https://github.com/alesha-pro/llm.asm | `2e5203d` |

## 启动

依赖装好、两个上游目录编译完成、并且 `llm-dashboard/models/Qwen3-0.6B-Q8_0.gguf` 和 `llm.asm/models/qwen3-0.6b-q8_0.asmbin` 就位之后：

```bash
cd llm-dashboard
python3 -m venv .venv
.venv/bin/pip install -r requirements.txt
cargo build --release --manifest-path rust-server/Cargo.toml
./run.sh
```

`./run.sh` 会先停掉本目录里已有的实例。`./stop.sh` 释放模型占用的内存。Cline 使用 `http://127.0.0.1:8080/v1`，模型 ID 用 `Qwen3-0.6B-Q8_0`。密钥在第一次启动时写入 `secrets/llama.key`。

Qwen4 的文件名是 `models/Qwen4-35B-A3B-Uncensored-AD-Q5_K_M.gguf`。文件不在时路由里只有 Qwen3。有这个文件时，页面模型列表里才会出现 `Qwen4-35B-A3B`，选中之后才加载。
