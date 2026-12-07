# 本地双后端仪表盘

在本机同时使用 llm.asm 和 llama.cpp。打开的页面是 llama.cpp 自带的聊天界面，设置里的「本机」用来切换语言、llm.asm 参数，以及复制 Cline 的调用信息。

服务只监听 `127.0.0.1`。打开的地址只有 http://127.0.0.1:1234 。页面请求由本机转发，不用在界面里填写 API Key。

asm 的上下文是 4096。默认的 Qwen3-0.6B 上下文是 32768，线程都是 8。`Qwen4-35B-A3B` 是放在 `models/` 里的 41GB qwen4exp MoE，启动时不加载；在页面模型列表里选中它才会载入，上下文固定 4096，同一时间只留一个 llama.cpp 模型。子进程带 `--no-webui`，`/props` 会返回 `ui: false`，聊天页会因此把模型从列表里拿掉；1234 的代理把这个字段改回 `true`。llm.asm 只能跑 Qwen3 稠密模型和 Qwen3.5，不能导入这个 GGUF。

本目录提交的是仪表盘源码。权重、`llama.cpp/`、上一级的 `llm.asm/`、`secrets/`、`logs/`、`memory/` 和编译产物不入库。

## 启动

```bash
cd llm-dashboard
./run.sh
```

`run.sh` 会先关掉本目录里已经在跑的服务，再重新拉起。终端里打印的地址是 `http://127.0.0.1:1234`。

```bash
./stop.sh
```

`stop.sh` 结束仪表盘、llama.cpp 和记忆服务，模型占用的内存会释放。

模型文件：

- asm：`../llm.asm/models/qwen3-0.6b-q8_0.asmbin`
- llama.cpp 默认模型：`models/Qwen3-0.6B-Q8_0.gguf`
- 可选大模型：`models/Qwen4-35B-A3B-Uncensored-AD-Q5_K_M.gguf`（有这个文件时，`run.sh` 才会把它写进路由）

路径集中在 `config.json`。llama.cpp 需要已编译的 `llama.cpp/build/bin/llama-server`，以及聊天页 `llama.cpp/build/ui/apps/chat/dist`。本机使用的上游版本是 [llama.cpp](https://github.com/ggerganov/llama.cpp) `72a780e` 和 [llm.asm](https://github.com/alesha-pro/llm.asm) `2e5203d`。

## 仪表盘

打开 http://127.0.0.1:1234 。这是 llama.cpp 的聊天页。进入设置，侧栏最后一项是「本机」：

- 语言可以在中文和 English 之间切换
- 推理后端可以换成 llm.asm，并设置 `-n`、`--temp`、`-t`、`-c`、`--topp`、`--seed`、`--think`、`--raw`、`--pretok`、`--no-batch`、`--print-tokens`
- 可以复制外部调用用的 Base URL、API Key 和 Model ID

`8080` 仍是给外部程序的接口，浏览器打开它没有页面。

## Cline

`./run.sh` 第一次运行会在 `secrets/llama.key` 写入一把 `sk-` 密钥，并用 `--api-key-file` 启动 llama.cpp。仪表盘和直接调用都带这把密钥。`/health` 仍然公开，`/v1/chat/completions` 没有密钥会返回 401。

在 Cline 里选择 OpenAI Compatible，填设置里「本机」一栏的三项，或自己打开密钥文件：

| 字段 | 值 |
| --- | --- |
| Base URL | http://127.0.0.1:8080/v1 |
| API Key | `secrets/llama.key` 里的 `sk-...` |
| Model ID | `Qwen3-0.6B-Q8_0` |

`GET http://127.0.0.1:1234/cline` 返回同样的三项。服务只听 `127.0.0.1`。

如果所用客户端会自己再加一层 `/v1`，Base URL 改成 `http://127.0.0.1:8080`。

## 外部调用

统一聊天接口（可带记忆）：

```bash
curl -s http://127.0.0.1:1234/chat \
  -H 'Content-Type: application/json' \
  -d '{"backend":"llama","message":"我的宠物叫什么？","temperature":0,"max_tokens":64,"use_memory":true,"memory_k":4,"user_id":"default"}'
```

`backend` 取 `asm` 或 `llama`。`history` 是此前的 `{role, content}` 数组。返回里的 `memories_used` 是本次注入的记忆。

写入和检索记忆：

```bash
curl -s http://127.0.0.1:1234/memory/add \
  -H 'Content-Type: application/json' \
  -d '{"user_id":"default","text":"用户的宠物叫柚子，是一只橘猫。"}'

curl -s http://127.0.0.1:1234/memory/search \
  -H 'Content-Type: application/json' \
  -d '{"user_id":"default","query":"宠物","k":4}'
```

还有 `POST /memory/clear` 和 `GET /memory?user_id=default`。`GET /backends` 返回两个推理后端和记忆服务是否可用。

llama.cpp 启动时使用 `--reasoning off`。设置里的「思考模式」只作用于 llm.asm 后端。

不经过 Rust、直接调用 llama.cpp（带密钥）：

```bash
KEY=$(cat secrets/llama.key)
curl -s http://127.0.0.1:8080/v1/chat/completions \
  -H "Authorization: Bearer $KEY" \
  -H 'Content-Type: application/json' \
  -d '{"model":"Qwen3-0.6B-Q8_0","messages":[{"role":"user","content":"用一句话介绍向量数据库"}],"temperature":0,"max_tokens":64}'
```

这个原生接口不带仪表盘的记忆。

## 打包移植

在源码目录执行：

```bash
./pack.sh
```

得到上一级目录的 `llm-dashboard-runtime.tar`。包里有 llama-server 和它的 `.so`、Rust 仪表盘、asm 程序和 asmbin、Qwen3-0.6B 的 GGUF、Python 虚拟环境、Chroma 的 ONNX 向量模型。不含 41GB 的 Qwen4 文件、llama.cpp 源码、Cargo 中间文件、聊天记忆和 API key。

在另一台 x86-64、glibc 的机器上（需要已有 `/usr/bin/python3` 3.12，以及系统的 libstdc++、libgomp）：

```bash
tar -xf llm-dashboard-runtime.tar
cd llm-dashboard
./run.sh
```

第一次启动会生成新的 `secrets/llama.key`。上下文仍是 llama.cpp 32768、asm 4096。
