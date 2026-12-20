# NodeAgent 注册与心跳 preview

> 版本 v0.1。本文描述本机 Console 参考服务的安全校验路径，不提供生产注册能力。

## 安全边界

`/v1/nodes/register/preview` 和 `/v1/nodes/heartbeat/preview` 只做契约校验和拒绝路径演示。无论成功或失败，响应都明确包含 `mode=preview` 和 `state_written=false`。接口不会写入节点账本、租户状态、环境纪元、能力快照或心跳状态，也不会授予资源、签发证书或触发 NodeAgent 动作。

当前服务返回 `mtls=not-connected`。生产注册必须经过一次性 bootstrap token 兑换、节点生成密钥、CSR、mTLS 证书签发、租户权限和持久化幂等账本。preview 不能替代这些闸门，也不能被当作节点已经加入集群的证明。

## 启动本机参考服务

```sh
cargo run --manifest-path Cargo.toml -p tachy-console-service
```

服务默认只绑定 `127.0.0.1:7311`。生产服务不应复用这个明文 HTTP 参考端点。

## 使用 tachyctl

准备注册请求文件。示例中的 `token_proof` 只是测试用 SHA-256 形状，不是有效生产凭据。

```json
{
  "cluster_id": "local-dev",
  "tenant_id": "tenant-a",
  "node_id": "m6-local",
  "node_identity": "node:m6-local:key-1",
  "node_agent_version": "node-agent.v0.1",
  "environment_epoch": "env-local-1",
  "capability_revision": "cap:metal:v1",
  "idempotency_key": "idem:register:m6-local:1",
  "token_proof": "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
  "request_version": "tachy-node-enrollment.v0.1",
  "observed_at_ms": 1797690641000
}
```

```sh
cargo run --manifest-path Cargo.toml -p tachyctl -- \
  --url http://127.0.0.1:7311 --json \
  --body-file /tmp/node-register.json node register-preview
```

心跳文件使用同样的集群、租户、节点身份、版本、纪元和能力修订，并增加 `status`，取值只能是 `ready`、`degraded`、`draining` 或 `offline`。

```sh
cargo run --manifest-path Cargo.toml -p tachyctl -- \
  --url http://127.0.0.1:7311 --json \
  --body-file /tmp/node-heartbeat.json node heartbeat-preview
```

也可以运行一条本机安全矩阵脚本。它会启动临时 Console 参考服务，验证注册和心跳成功路径、空租户拒绝路径、`state_written=false`、`mtls=not-connected`，并检查 `tachyctl` 输出不包含 token proof、bootstrap token 或私钥字段。

```sh
bash tools/e2e_node_preview.sh
```

查看不包含节点数据的安全策略摘要：

```sh
cargo run --manifest-path Cargo.toml -p tachyctl -- \
  --url http://127.0.0.1:7311 --json node preview-policy
```

该查询返回当前拒绝类别、允许的心跳状态、必须满足的安全闸门和生产接入前置工作。它是物化策略摘要，不读取或写入任何节点状态，且明确标记 `production_registration=unavailable` 和 `mtls=not-connected`。

查看本机只读安全事件摘要：

```sh
cargo run --manifest-path Cargo.toml -p tachyctl -- \
  --url http://127.0.0.1:7311 --json audit list
```

该接口只展示参考投影中的注册/心跳 preview 结果，不是追加式生产审计账本。响应中的 `materialized=false`、`authority=reference-only`、`state_written=false` 和 `mtls=not-connected` 是强制边界，不能据此证明生产集群已经发生注册或心跳写入。

该脚本只绑定本机回环地址，结束时会停止临时服务并删除临时文件。它不连接 Spark，不安装 NodeAgent，不申请 GPU，也不改变集群状态。

成功 preview 的关键字段如下：

```json
{
  "accepted": true,
  "mode": "preview",
  "security_gate": "passed-reference-validation",
  "state_written": false,
  "mtls": "not-connected"
}
```

## 拒绝矩阵

| 场景 | 预期结果 | 写状态 |
| --- | --- | --- |
| 缺少或为空的 `tenant_id`、`cluster_id`、`node_id` | HTTP 422，`InvalidFormat` | 否 |
| `node_identity` 不以 `node:` 开头或不包含 `node_id` | HTTP 422，节点身份拒绝 | 否 |
| 缺少幂等键或包含空白字符 | HTTP 422，幂等键拒绝 | 否 |
| 注册 `token_proof` 不是小写 `sha256:` 加 64 位摘要 | HTTP 422，proof 拒绝 | 否 |
| 请求版本不是 `tachy-node-enrollment.v0.1` 或 `tachy-node-heartbeat.v0.1` | HTTP 422，版本拒绝 | 否 |
| `environment_epoch` 或 `capability_revision` 为空 | HTTP 422，纪元/能力修订拒绝 | 否 |
| 心跳状态不在允许集合 | HTTP 422，状态拒绝 | 否 |
| 观察时间为零或明显超前 | HTTP 422，时间窗拒绝 | 否 |
| JSON 含未知字段或非法 JSON | HTTP 400，契约拒绝 | 否 |

测试命令：

```sh
cargo test --manifest-path Cargo.toml -p tachy-console-contracts
cargo test --workspace
```

契约测试覆盖上述注册和心跳负向矩阵，并确认未知字段不会被静默忽略。HTTP preview 还会返回幂等键摘要，避免回显原始凭据或长期密钥。

`tachyctl` 对所有 JSON 响应做客户端二次脱敏。即使服务错误地返回 `token_proof`、`bootstrap_token`、`private_key`、`secret`、`credential`、`authorization` 或 `csr` 字段，CLI 也只显示 `[REDACTED]`。这道防线不能替代服务端最小响应和 mTLS，它用于降低错误响应、调试日志和人工复制过程中的泄漏风险。

## 生产接入前的剩余工作

1. 绑定真实身份提供方和 mTLS 中间件。
2. 以一次性 token 兑换节点公钥，验证 CSR 和证书用途。
3. 将注册和心跳写入带租户范围、幂等键、版本和环境纪元的持久化节点账本。
4. 将能力快照和心跳事件异步投影到 Console Read Model 与 Tachy Data Layer。
5. 由 Loom/Warp 的授权控制面决定资源租约，禁止注册请求直接获得 GPU 或执行权限。

在这些工作完成前，生产注册命令必须保持不可用，Console UI 只能显示 preview 和拒绝证据。
