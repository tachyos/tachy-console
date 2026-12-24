# Tachy Console 本机真实小模型演示

> 文内版本 **v0.2**（2026-12-23）。

## 如何选择模式

[管理模式](CLUSTER_MANAGEMENT.md)是默认入口。真实规划、观测、模板与运营核对都在那里。这里的演示模式保留独立样例、预览、演练和可选的本机推理，必须显式传入 `--demo-db PATH`。没有 URL、环境变量、浏览器偏好或自动回退可以从管理侧打开演示。

## 启动

从 Console 源码仓根目录执行，需 Python 3.11+、相邻各仓与已准备好的 Rust 依赖。数据库请放在个人管理的持久目录。首次运行创建专用 SQLite，后续指定同一路径复用已保存的演练历史。首次升级前在演示进程退出后备份，旧格式合规时迁移。未知库、损坏的库和混合模式参数均拒绝。

```sh
umask 077
mkdir -p "$HOME/.local/share/tachy-console"
DB="$HOME/.local/share/tachy-console/demo.sqlite3"
./tools/start_local_stack.sh --demo-db "$DB"
```

保持前台进程。该命令启动 Loom、Warp Provider、TachyInfer、Console API 和 Web，7311 与 7316 同为演示模式。演示端不向 Loom、Warp、Infer 查询生产状态。只需要更新 Web 或单独使用工厂演练时，在另一个终端设置相同的 `DB`，执行 `./tools/start_factory_lab.sh --demo-db "$DB"`。兼容脚本 `./tools/start_demo.sh` 也要求同样参数。网页单独启动时不改变控制 API 的模式。

单独启动 `tachy-console-service` 时，先用 `python3 -IB tools/demo_database.py --demo-db "$DB"` 初始化文件，再传 `--demo-db "$DB"` 启动，绑定 127.0.0.1。管理模式不加载合成会话。Web 与 API 分别检查，不能只凭 7316 推断 7311 的能力。

```sh
curl --noproxy '*' -fsS http://127.0.0.1:7316/api/mode
curl --noproxy '*' -fsS http://127.0.0.1:7311/healthz
bash tools/e2e_console_ui.sh
```

## 演练步骤

1. 打开 [本机 Console](http://127.0.0.1:7316/)，核对“演示模式”和 `mode=demo`。切换范围后再看模型、任务、Token 运营、工厂、审批与回放。合成事实只用于理解产品。操作和回执见[演练操作说明](../tools/FACTORY_LAB.txt)。
2. 切到平台视角，在“计划工作台”选择“本机模板”，核对草稿，点击“验证计划”和“预览放置”。需要已启动的 7311 演示 API。切到 Spark 模板，未知占用应阻断。预览不会授权执行。
3. 可选的小模型演示要求本机已有 Ollama、`qwen2.5:0.5b` 和 `127.0.0.1:11434`。启动脚本不会拉模型或启动 Ollama。点击“验证并运行”才发送该次问题。网关检查计划、模型白名单和系统原则，返回结果与审计摘要。仅输入已批准的非敏感测试文本。耗时为本机调用总时长，不能作为 32 卡集群的 TTFT 或 TPS。

### 4. 可选的小模型命令行复核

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

### 6. 停止与更新

在完整启动的终端按 Ctrl-C，或另开终端执行 `./tools/stop_local_stack.sh`，仅请求本次脚本拥有的进程退出。单独更新 Web 前启动新版命令，旧版完成在途请求后释放 7316。遇到未知监听者会报错。`./tools/stop_demo.sh --web` 或 `python3 -IB tools/console.py --stop` 只关闭同一用户托管的 Web。Ollama 的生命周期独立。

节点登记、预览和演练回执按数据库保存，`TACHY_FACTORY_LAB_DB` 和 `TACHY_NODE_REGISTRY` 不再选库。重启后网页会话更新，凭原回执代号核对历史。模型调用摘要只在进程内存在。原库恢复前先关闭相应演示进程。

## 当前边界

管理端与演示端使用同一个 7316。检查通过才交接，不能另换端口保留旧服务。切回管理时用 `python3 -IB tools/console.py --cluster "$PLAN" --observations "$OBS"`。完整栈切换前先关旧栈，再执行 `./tools/start_local_stack.sh --cluster "$PLAN" --observations "$OBS"`。演示库不导入真实节点清单、业务观测或生产身份。实机接入和业务结论请按[管理操作说明](CLUSTER_MANAGEMENT.md)单独验收。

**数据安全和性能两手都要抓，两手都要硬，数据安全和性能在我们的生态系统中永远都是第一位重要的。**

## 更改记录

- v0.2（2026-12-23）　演示必须显式指定 SQLite，更新同端口交接、可选本机模型与回归步骤。
- v0.1（2026-12-23） 明确本机网关换版、单独停止网页和沿用演练库的操作。
