# Tachy Console

> 文内版本 **v0.9**（2026-12-23）。本机 Console 默认进入集群管理。指定独立的演示库才能使用工厂演练。

## 核心原则

**数据安全和性能两手都要抓，两手都要硬，数据安全和性能在我们的生态系统中永远都是第一位重要的。**

任何 UI、API、模型建议、提示词、策略、命令和实现都必须先保护数据身份、权限、完整性、隔离、可回退和审计，再在相同安全边界内追求性能。性能收益不能换取数据泄露、错误计算、权限扩大、不可审计副作用或未经验证的正确性。

## 选择工作区

```sh
# 从本仓根目录启动未配置的管理工作区
python3 -IB tools/console.py

# 有清单和观测目录时运行这个命令
python3 -IB tools/console.py --cluster "$PLAN" --observations "$OBS"

# 演示专用，首次创建独立的 SQLite 文件
./tools/start_factory_lab.sh --demo-db "$PWD/demo.sqlite3"
```

[本机 Web](http://127.0.0.1:7316/) 固定 7316，控制 API 固定 7311。完整服务用 `./tools/start_local_stack.sh` 并传同一组模式参数。管理模式保留 19 个业务入口，另有性能、会话、接入、清单和指南。操作员能校验、复核、导出和手工应用清单，不会通过网页向设备发令。

[4+2 集群操作与验收](docs/CLUSTER_MANAGEMENT.md) · [显式演示](docs/LOCAL_DEMO.md) · [演练与历史回执](tools/FACTORY_LAB.txt)

## 系统定位

Tachy Console 是 Loom Orchestrator 的控制与监督面。它为人工用户提供简洁的运行管理界面，为大模型提供受限的 Query API 和 Control Proposal API，并把所有改变运行事实的动作交给 Loom 的策略、租约、版本和 fencing 边界。

Tachy Console 不直接连接 Warp Provider、GPU、Docker socket、Podman socket、节点 Shell 或 Tachy 数据库。控制台故障、模型 Worker 故障和观测故障不能阻塞已经授权的 Run。

```text
人工用户界面
      │
      ▼
Tachy Console API
  ├── Query API → 物化读模型
  ├── Command API → Loom 策略和命令入口
  ├── Model Control Adapter → 只读工具和提议工具
  └── Audit and Trace → 追加式审计
      │
      ▼
Loom Orchestrator → Warp Runtime → Provider / GPU / Sandbox
```

## 目录

- `docs/CORE_PRINCIPLES.md` 核心原则和设计闸门
- `docs/ARCHITECTURE.md` 控制台、API、模型、人工监督和数据流
- `docs/CONTROL_API.md` Query、Command、Proposal、Approval 和审计契约
- `docs/PROMPT_POLICY.md` 默认提示词、模型输入、脱敏和提示注入防护
- `docs/SECURITY.md` 身份、权限、审批、敏感数据和审计
- `docs/PERFORMANCE.md` 物化读模型、异步命令、资源预算和性能门
- `docs/VALIDATION.md` C0—C6 设计、实现和验收路线
- `docs/DEV_PLAN.md` Console 与 Web 工作台开发计划
- `docs/MODEL_DEPLOYMENT_AND_PLAN_WORKBENCH.md` 模型部署、制品供应链和文本优先编排工作台
- `docs/CLUSTER_OPERATIONS_ARCHITECTURE.md` 集群运维、节点、工厂、镜像、Profile 和服务化架构
- `docs/COMMERCIAL_CONSOLE_UI_DESIGN.md` 商业级 Console 信息架构、UI、GPUWorks 借鉴和生产验收
- `docs/DATA_LAYER_AND_STORAGE_CONSOLE.md` 标准数据对象、TachyKV/TachyFS 和第三方存储适配器
- `docs/MODEL_REGISTRY_AND_NODE_ENROLLMENT.md` 模型仓库准入和 GPU 节点注册安全设计
- `docs/NODE_REGISTRATION_PREVIEW.md` NodeAgent 注册/心跳 preview 操作指引和拒绝矩阵
- `docs/SPARK_CAPABILITY_BASELINE.md` Spark 只读 CUDA 能力基线
- `docs/REVIEW_MATRIX.md` 对 Loom、Warp 和跨仓文档的审阅结果
- `schema/` Control API、模型建议、审批和追加式审计的版本化 JSON Schema
- `examples/` 模型提议、人工审批和安全回退示例
- `prompts/defaults/` 所有默认提示词，均包含核心原则提醒
- `crates/` Rust 契约、策略和 API 服务骨架
- `ui/` Web UI 边界和页面设计

仅在显式演示模式中，模型仓库页面可以为 Hugging Face、ModelScope 和用户自定义受控仓库生成 `stage-preview`。预览执行来源和标识校验，但不会下载、执行 Shell 或激活节点。Data Layer 页面展示 `DataDemand → LogicalPlan → PlanBundle → TransferRequest → Completion`，并登记 TachyKV、TachyFS 以及第三方存储适配器。

演示节点可以使用 CLI 生成能力快照或调用本地注册预览。`--probe` 输出包含 `nvidia_smi` 原始结果，并单独采集操作系统可见内存总量（`system_memory_total_kib`、`system_memory_source`）；在统一内存节点上两者会分开标注，不把系统内存当作独立显存。

```sh
./tools/tachy-node-register.py --probe
./tools/tachy-node-register.py --cluster-id local-dev --node-id spark \
  --bootstrap-token tachy-bootstrap-REDACTED --preview http://127.0.0.1:7316

# 演示网关本地注册登记（只写本地 demo 注册表，不保存 token、不签发证书）
./tools/tachy-node-register.py --cluster-id local-dev --node-id spark \
  --bootstrap-token - --register http://127.0.0.1:7316 <<< "$BOOTSTRAP_TOKEN"
```

Rust Console 参考服务还提供 `node register-preview` 和 `node heartbeat-preview`。它们只校验租户、节点身份、版本、环境纪元、能力修订、幂等键和时间窗，永远返回 `state_written=false`。这两个 preview 接口没有接入 mTLS，不代表节点已注册，也不会签发证书或改变集群状态。详见 [`docs/NODE_REGISTRATION_PREVIEW.md`](docs/NODE_REGISTRATION_PREVIEW.md)。

CLI 会对 preview 的 JSON 响应做二次脱敏。`token_proof`、bootstrap token、私钥、secret、credential、authorization 和 CSR 等敏感字段不会通过 `tachyctl` 输出。可运行 `bash tools/e2e_node_preview.sh` 验证成功路径、拒绝路径和输出脱敏。

运维人员可以使用 `tachyctl node preview-policy` 查看只读安全策略摘要、拒绝类别和生产接入前置闸门。该查询不读取节点状态，不写状态，不接入 mTLS，并始终把生产注册标记为不可用。

当 7311 带 `--demo-db` 启动时，`tachyctl audit list` 可以查看本机 preview 安全事件摘要。它只展示 `reference-only`、`materialized=false`、`state_written=false` 的只读投影，不是生产审计账本，也不代表节点状态已经持久化。

集群运维 CLI 归属本仓，命令为 `tachyctl`。当前只开放 Query 和安全预检：

```sh
cargo run --manifest-path Cargo.toml -p tachyctl -- --json management status
# 后两项参考查询仅对 7311 的演示模式开放
cargo run --manifest-path Cargo.toml -p tachyctl -- cluster list
cargo run --manifest-path Cargo.toml -p tachyctl -- node list
# 联合预检用管理模式
cargo run --manifest-path Cargo.toml -p tachyctl -- verify preflight
```

`tachyctl` 只能访问 Console Query API，不直接访问 `tachy-control`、Loom、Warp、NodeAgent 或数据面。生产写命令要等身份、租户、持久化幂等、Completion 和回滚闸门通过后才开放。

生产注册必须使用一次性 bootstrap token、节点生成的密钥、CSR 和 mTLS。演示接口不会签发证书，也不会保存 token。

High 和 Critical 风险控制命令采用两名不同人工复核者审批。模型只能提出建议，不能批准或直接执行，提议人本人和服务主体也不能充当高风险复核者。

## 当前实现边界

管理面以同代清单、Warp 主机和池统计、Infer 的 vLLM 单引擎时窗、Connector 自检、运营授权快照为输入。控制面参考服务仍保留策略和 PlanDraft 校验。没有接入模型、实例、实时观测或批准时不显示演练值。演示库、演示会话与管理端静态资源、接口分离。生产身份、租约、真实远程 KV 复用和实机性能仍需另验。

## 检查

```sh
python3 tools/check_design.py
cargo test --workspace --locked
```

## 开源策略与许可

本仓库依据 Apache License 2.0 开源，完整条款见 `LICENSE`。

我们保留调整、修改开源策略和许可条款的权利。调整后的策略和条款适用于其公布后的版本；既有版本仍以发布时附带的许可条款为准。

## 版本记录

- v0.9（2026-12-23）　区分默认管理与显式演练，补入 4+2 集群接入、状态查询和完整侧栏操作。
- v0.7（2026-12-19）：增加商业级 Console UI 信息架构、监控中心、算力资源、模型仓库、工厂、Data Layer、审计和受控 AI Assistant 的本机只读实现。
- v0.8（2026-12-19）：加入 `tachyctl` 只读 CLI 和安全预检，明确 `tachy-control` 只读事实适配边界。
- v0.5（2026-12-19）：加入本机 Ollama 小模型演示网关、PlanDraft 校验、核心原则注入、真实模型输出审计和操作手册。演示服务只绑定 localhost，不宣称生产 API。
- v0.4（2026-12-18）：加入 TachyInfer 计划、框架选择和推理证据监督。

- v0.3（2026-12-18）：加入模型制品获取、验证、部署、测试、回滚、文本优先编排工作台、北大红视觉令牌以及 M6/Spark 联合开发计划。
- v0.2（2026-12-18）：实现模型提议、人工审批、High/Critical 双人审批、主体隔离和执行后验证的本机策略状态机。
- v0.1（2026-12-17）：建立 Tachy Console 设计、Rust 服务骨架、控制契约、默认提示词、人工监督和安全性能验收边界。
