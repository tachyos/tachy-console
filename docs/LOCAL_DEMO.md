# Tachy Console 本机真实小模型演示

## 演示范围

本演示在 M6 Mac Mini 上真实运行一个小模型 `qwen2.5:0.5b`。运行链路是：

```text
浏览器
  → Tachy Console 本机演示网关
    → PlanDraft 校验
    → 核心原则注入和模型白名单
    → 本机 Ollama
      → qwen2.5:0.5b
    → 输出摘要和审计摘要
```

这是本地演示服务，不是生产 Console API。它不会连接 Spark、Warp Provider、Docker、Podman、节点 Shell 或生产数据层。模型调用是真实的，Loom、TachyInfer 和 Warp 的生产 RPC 仍然由本机契约与参考切片表示。

## 前置条件

- macOS Apple Silicon
- Homebrew
- Python 3
- 本仓库已经安装 Ollama。若未安装，执行 `brew install ollama`
- 首次下载模型需要网络和约 400 MB 磁盘空间

## 启动

如果要启动完整的本机控制台，在终端执行：

```sh
cd /Users/kongl/Documents/Axon/KVBox/tachy-console
./tools/start_local_stack.sh
```

它会编译并启动 Loom、Warp Provider、TachyInfer、Console 控制面和 Web demo。
保持该终端运行，按 `Ctrl-C` 会停止这五个 Tachy 进程，已经运行的 Ollama 不会被停止。

如果只需要模型演示网关，也可以执行：

```sh
cd /Users/kongl/Documents/Axon/KVBox/tachy-console
./tools/start_demo.sh
```

脚本会确保以下条件成立：

- Ollama 监听 `127.0.0.1:11434`
- `qwen2.5:0.5b` 已下载
- Console 控制 API 监听 `127.0.0.1:7311`
- Console Web 演示网关只监听 `127.0.0.1:7316`

保持该终端运行。另开一个终端执行健康检查：

```sh
curl http://127.0.0.1:7316/api/health
```

预期可以看到 `"ok": true`、模型名和 `"scope":"localhost"`。

浏览器打开：

```text
http://127.0.0.1:7316/
```

本机 Web 管理界面包含集群概览、监控中心、计算节点、加速器资源、模型仓库、部署与 Warp Profile、Token/Agent 工厂、Loom Runs、Data Layer、审计与回放，以及受控 AI Assistant。页面的数据来自本机只读投影和四个控制面参考服务。

可以使用以下脚本检查页面和读模型

```sh
bash /Users/kongl/Documents/Axon/KVBox/tachy-console/tools/e2e_console_ui.sh
```

## 完整演示步骤

### 1. 检查任务编排

页面打开后，左侧已经填入一个 `PlanDraft`。检查以下字段：

- `tenant_id`
- `instruction_refs`
- `data_spec_refs`
- `model_artifact_ref`
- `target_nodes`
- `policy_revision`
- `idempotency_key`
- `expires_at_ms`

点击“验证计划”。页面应显示“校验通过，等待人工审批”。这一步只生成确定性计划视图，不启动模型。

### 2. 查看派生流程

右侧流程图展示：

```text
Console → Loom → TachyInfer → Warp
```

它是从文本配置派生的展示，不是隐藏的拖拽动作，也不会直接改变运行状态。

### 3. 运行真实小模型

在“本地模型问题”中输入：

```text
请用两句话说明 Console、Loom、TachyInfer 和 Warp 在本次本机演示中的职责。
```

点击“运行本地小模型”。页面会：

1. 再次校验 PlanDraft
2. 把核心原则注入系统提示词
3. 固定模型为 `qwen2.5:0.5b`
4. 只访问本机 Ollama
5. 显示模型响应
6. 显示模型摘要、输出摘要、耗时、租户、Draft 和执行范围

审计摘要中的 `execution_scope` 应为 `local_ollama_only`，`principle_injected` 应为 `true`。

### 4. 用命令行复核真实请求

```sh
curl -s http://127.0.0.1:7316/api/generate \
  -H 'Content-Type: application/json' \
  --data-binary @<(python3 - <<'PY'
import json
draft = json.load(open('examples/plan-draft.json'))
print(json.dumps({
    'draft': draft,
    'prompt': '请用两句话说明 Console、Loom、TachyInfer 和 Warp 在本次本机演示中的职责。',
}, ensure_ascii=False))
PY
)
```

### 5. 演示安全拒绝

复制 PlanDraft JSON，增加一个未知字段：

```json
"shell_command": "echo 'hello world' > /tmp/example.txt"
```

再点击“验证计划”或调用 `/api/plan/validate`。请求应被拒绝。演示服务不接受 Shell、Docker CLI、Podman CLI、任意下载 URL、私钥或未列入契约的字段。

### 6. 停止

在启动演示的终端按 `Ctrl-C`。Ollama 可以继续运行，也可以另开终端执行：

```sh
./tools/stop_demo.sh
```

停止脚本只停止本机 Ollama 服务，不删除已下载模型。

## 常见问题

### 健康检查显示模型不存在

```sh
/opt/homebrew/opt/ollama/bin/ollama pull qwen2.5:0.5b
```

### 7316 端口已被占用

```sh
TACHY_DEMO_PORT=7316 ./tools/start_demo.sh
```

然后访问 `http://127.0.0.1:7316/`。

### 模型响应不准确

这是 0.5B 小模型的能力边界。演示重点是安全约束、计划校验、真实调用和审计闭环，不能把小模型回答当成系统事实。生产使用需要更强模型、事实检索、输出校验和人工审批。

## 当前边界

- 本机模型是真实 Ollama 推理
- Console 网关是真实本机 HTTP 服务
- PlanDraft 校验和审计摘要是真实执行
- Loom、TachyInfer、Warp 的契约门是真实 Rust 参考实现
- 生产级 Console API、持久化审计、真实 Provider RPC、Spark 协同和 GPU 性能基线尚未完成

所有演示和后续开发都必须坚持：

**数据安全和性能两手都要抓，两手都要硬，数据安全和性能在我们的生态系统中永远都是第一位重要的。**
