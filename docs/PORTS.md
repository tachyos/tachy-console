# TachyConsole 端口规范

> 默认端口：`7311`。端口号不得包含数字 `4`。

TachyConsole 是集群运维控制面，默认只绑定管理网地址或本机回环地址。
生产部署必须使用 TLS、身份认证和租户策略。生产 UI 可以与 API 共用
`7311`。本机演示为了让控制 API 和演示网关分别可检查，使用独立的 `7316`。

| 服务 | 默认端口 | 传输 | 用途 |
|---|---:|---|---|
| TachyConsole API | 7311 | HTTP/HTTPS | Query、Command、审批和控制面健康检查 |
| TachyConsole Web demo | 7316 | HTTP | 本机只读管理投影、Plan Studio 和 Ollama 演示 |
| tachy-control gRPC | 8520 | gRPC/mTLS | 数据语义只读查询面 |
| tachy-control HTTP | 8521 | HTTP/HTTPS | 健康检查和 Prometheus 事实面 |
| tachy-control JOIN | 8522 | TCP/mTLS | KV 引擎事实自注册入口 |

端口由 `TACHY_CONSOLE_PORT` 覆盖。改变端口必须同步节点注册、反向代理、
防火墙规则和审计记录。

本机参考服务提供 `GET /healthz`、`GET /v1/cluster` 和
`POST /v1/plan/preview`。Preview 只编译 PlanDraft，不创建资源租约。
Web demo 的 `/api/overview`、`/api/catalog`、`/api/runs` 和
`/api/placement/preview` 只读取或计算本机投影，不授予资源，不激活模型。
