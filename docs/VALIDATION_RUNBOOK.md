# 本机控制面验证运行手册

> 文内版本 **v0.3**（2026-12-23）。

## 核心原则

**数据安全和性能两手都要抓，两手都要硬，数据安全和性能在我们的生态系统中永远都是第一位重要的。**

本手册把“参考实现已经验证”和“HTTP 服务已经接入”分开记录。单元测试通过不能替代真实服务上的权限、幂等和版本门测试。

## 当前状态

| 验证面 | Rust 参考实现 | HTTP 服务 | 当前判断 |
| --- | --- | --- | --- |
| 契约 | Loom、Warp、TachyInfer、Console 契约与负向测试 | 契约引用和 PlanDraft 已有请求校验 | 已完成本机参考验证 |
| 权限 | `console-policy` 覆盖主体、人工审批、双人审批、模型自批拒绝 | 尚无 Command API 和身份认证中间件 | 参考实现完成，服务接入未完成 |
| 版本 | Loom 运行纪元、Warp fencing、Console 策略目标版本有单测 | Plan preview 只检查 `policy_revision` 非空 | 参考实现完成，服务接入未完成 |
| 幂等 | Loom submission、Completion、Warp Provider 和资源释放有单测 | 四个最小服务不保存命令去重状态 | 参考实现完成，服务接入未完成 |
| 端口 | 7311、7312、7313、7315、7316、8520、8521、8522 的规范和启动检查 | localhost 健康检查可重复执行，`tachyctl verify ports` 覆盖控制面和数据语义入口 | 已完成本机服务验证 |
| 拒绝路径 | 旧引用、半对引用、陈旧 epoch、跨租户、重复事实、过期租约等有负向测试 | 无效 JSON、未知计划、错误引用返回 4xx | 已完成已接入路径，命令拒绝待接入 |

`tachyctl` 当前可执行集群、节点、Provider、路由、完成、审计查询、节点预览与健康预检。完整只读清单见[控制接口](CONTROL_API.md)。预检会如实报告身份、租户、持久化幂等、真实 Completion 和回滚尚未接入，并阻止性能比较。它不代表 Command API 已经生产化。

NodeAgent 注册和心跳当前只开放 preview。使用 `tachyctl --body-file FILE node register-preview` 或 `node heartbeat-preview` 可以验证租户、节点身份、版本、环境纪元、能力修订、幂等键和时间窗。preview 成功也必须返回 `state_written=false`、`mode=preview` 和 `mtls=not-connected`。它不会写入节点状态、签发证书或开放生产注册。完整请求格式、拒绝矩阵和操作步骤见 [`NODE_REGISTRATION_PREVIEW.md`](NODE_REGISTRATION_PREVIEW.md)。

## 验证顺序

按 C34 顺序记录数据安全、权限、租户、计算正确性、版本、幂等、端口、纪元、fencing、Completion、回滚。参考服务仍缺生产身份、真实多租户隔离、计算验证及持久化执行证据。HTTP 成功或 `ok=true` 只表示返回了预检结果。当前联合脚本预期 `result=blocked`、`performance_comparison_allowed=false`，且 CLI 的预检应返回非零状态。禁止将脚本通过填成生产条件通过。

后续[多租户验收](VALIDATION.md)须在隔离环境分别输入两租户同键、同项目改参、同租户跨项目、旧订阅、撤权重放与回滚，记录实际执行次数和资源余额。当前尚无 `tenant` 写命令，不能用演示站点的成功页面替代。

### 1. 契约验证

1. 运行四仓服务联调

   ```sh
   bash /Users/kongl/Documents/Axon/KVBox/tachy-console/tools/e2e_services.sh
   ```

2. 运行共享引用契约链

   ```sh
   bash /Users/kongl/Documents/Axon/KVBox/tachy-console/tools/e2e_contract_chain.sh
   ```

3. 用同一份引用分别发送到 TachyInfer、Loom 和 Warp。完整的
   `owner:kind:id@version#sha256=digest` 成功，旧 opaque 引用、错误属主、错误
   kind、缺少摘要和只提供一半引用必须返回 422。

### 2. 权限验证

参考实现先运行

```sh
cargo test --manifest-path /Users/kongl/Documents/Axon/KVBox/tachy-console/Cargo.toml -p console-policy
```

本机默认配置必须覆盖模型只能提议、模型不能批准自身提议、高风险操作需要两名不同人工主体、服务主体不能替代人工审批、跨范围主体被拒绝。真实服务验收需要 Command API 接入身份、租户、资源范围和策略版本之后再执行以下请求矩阵

| 请求 | 预期 |
| --- | --- |
| 无主体或无租户 | 401 或 403 |
| 主体有身份但没有目标 Cell 范围 | 403 |
| 模型主体直接执行高风险命令 | 403 |
| 同一人工主体重复完成双人审批 | 409 或明确拒绝 |
| 经过授权且审批齐全 | 接受命令并返回异步 command 状态 |

### 3. 版本和陈旧事实验证

参考实现运行 Loom、Warp 和 Console 的全量测试。服务接入 Command API 后，对同一目标连续发送以下情况

1. `expected_version` 与当前版本相同，接受。
2. `expected_version` 早于当前版本，拒绝并返回陈旧原因。
3. `policy_revision` 已撤回，拒绝。
4. `run_epoch` 或 `environment_epoch` 不匹配，拒绝。
5. 请求在 `expires_at` 之后到达，拒绝。

### 4. 幂等验证

参考实现运行 Loom 和 Warp 的重复提交、重复 Completion、重复释放测试。服务接入命令存储后，使用相同租户、主体、动作和 `idempotency_key` 发送两次完全相同的请求。第二次必须返回第一次的命令事实或明确的重复响应，不能再次产生外部副作用。相同幂等键配不同请求摘要必须返回冲突，不能覆盖第一次请求。

### 5. 端口验证

| 服务 | 端口 | 绑定 | 传输范围 |
| --- | ---: | --- | --- |
| Tachy Console control | 7311 | 127.0.0.1 | 控制面 JSON |
| Loom service | 7312 | 127.0.0.1 | 调度契约校验 |
| Warp Provider | 7313 | 127.0.0.1 | Profile 契约校验 |
| TachyInfer Provider | 7315 | 127.0.0.1 | InferPlan 契约校验 |
| Console Web | 7316 | 127.0.0.1 | 管理与显式演练互斥 |
| tachy-control gRPC | 8520 | 127.0.0.1 | 数据语义只读查询 |
| tachy-control HTTP | 8521 | 127.0.0.1 | 健康检查和 Prometheus |
| tachy-control JOIN | 8522 | 127.0.0.1 | KV 引擎自注册 |

端口号不得包含数字 4。控制端口不传输 GPU 指针、KV 队列、模型权重或节点 Shell 数据。使用 `lsof` 检查监听地址，并使用健康接口确认服务实例属于当前启动批次。

### 6. 拒绝路径验证

每个拒绝结果都要记录 HTTP 状态、稳定错误类别、请求摘要、租户、主体、目标版本、环境纪元和审计引用。最低负向集合如下

- 缺字段、未知字段、非法 JSON
- 旧契约引用、错误 owner/kind、缺摘要、半对引用
- 过期 PlanDraft、过期命令和过期租约
- 跨租户 DataObjectRef 或 StateBinding
- 陈旧 `expected_version`、`run_epoch`、`environment_epoch`
- 缺少权限范围、模型直接执行、人工审批不足
- 相同幂等键的不同请求摘要
- 端口已占用或服务试图绑定非 localhost 地址

### 7. Web 管理台验证

本机 Web 管理台的自动化检查使用 `tools/e2e_console_ui.sh`。它按当前模式验证管理摘要和演练排除，或演示导航、M6 候选预览和 Spark 未知占用阻断。页面按钮不代表已经执行副作用，NodeAgent、身份认证、命令账本和审计链未接入前，写操作必须保持禁用或明确拒绝。

### 8. CLI 验证

```sh
cargo test --manifest-path /Users/kongl/Documents/Axon/KVBox/tachy-console/Cargo.toml -p tachyctl --offline
cargo run --manifest-path /Users/kongl/Documents/Axon/KVBox/tachy-console/Cargo.toml -p tachyctl -- cluster list --json
cargo run --manifest-path /Users/kongl/Documents/Axon/KVBox/tachy-console/Cargo.toml -p tachyctl -- verify ports --json
cargo run --manifest-path /Users/kongl/Documents/Axon/KVBox/tachy-console/Cargo.toml -p tachyctl -- verify preflight --json
```

最后一条在当前阶段预期以非零状态结束，结果必须为 `blocked`，且 `performance_comparison_allowed` 必须是 `false`。这是一条安全行为，不是测试失败。

## 纪律审核

每一步结束后检查以下项目

1. 是否同时记录成功和拒绝证据。
2. 是否把控制面测试误写成真实 GPU、Provider 或模型执行能力。
3. 是否保留请求摘要、版本、租户和审计关联。
4. 是否验证重复请求没有重复副作用。
5. 是否确认新端口没有数字 4，且没有把旧历史硬件端口伪装成新标准端口。

在 Command API、持久化幂等存储、身份认证中间件和真实 NodeAgent 接入之前，本机服务只能作为控制契约参考服务，不能作为生产集群控制器。

## 管理版入场验证

按[操作说明](CLUSTER_MANAGEMENT.md)核对六台主机与 32 张规划卡，初次启动的可见卡数应为零，TTFT 和 TPS 应为空。完整现场验收仍待硬件。以下离线测试需要同级仓、已构建的 Console 与演练程序，以及 Chrome、Playwright。它们使用临时目录和隔离的回环端口。

```sh
python3 -IB ../tachy-ecosystem/tests/integration/vllm-cluster/verify.py
python3 -B -m unittest discover -s tools -p 'test_*.py'
node tools/test_management_browser.cjs
node tools/test_admin_browser.cjs
node tools/test_insights.cjs
node tools/test_business.cjs
node tools/test_planning.cjs
```

用不同演示库核对身份切换、原回执、浏览器旧请求与重新打开。管理版逐一点击侧栏业务和管理工具。删除观测、使用旧代和不同时窗，核对原值及时撤下。管理网页不发令，操作员核验草稿后用 `cluster.py apply` 明确推进代次。

## 联合服务预检

在本机执行以下脚本可启动 `tachy-control`、Loom、Warp、TachyInfer 和 Console，验证能力事实、有效引用、旧引用拒绝、Console 聚合预检及 `tachyctl` 的安全阻断行为：

```bash
bash tools/e2e_joint_preflight.sh
```

脚本只运行控制面验证，不启动模型、GPU kernel 或数据面任务。预检成功的含义是“拒绝路径和事实边界正确”，不代表已经具备生产执行能力。

## Spark 节点能力探测

Spark 探测是只读操作，默认目标为 `kongl@222.29.100.59`。它只收集架构、CUDA、驱动、容器运行时、cgroup 和节点注册快照，不安装软件、不上传代码、不启动任务：

```bash
bash tools/spark_capability_probe.sh
```

目标可通过 `TACHY_SPARK_SSH_TARGET` 覆盖。探测结果只能作为 NodeAgent 注册前的能力事实，必须带观察时间、来源修订和环境纪元进入 Console Read Model，不能直接授予执行权限。

## 更改记录

- v0.3（2026-12-23）　纳入双模式、侧栏、四仓采集与真机试验前置核对。
- v0.2（2026-12-20）：补全参考预检的预期阻断、租户拒绝路径和性能比较前置条件。
