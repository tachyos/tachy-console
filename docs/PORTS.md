# TachyConsole 端口规范

> 文内版本 **v0.3**（2026-12-23）。

> 默认端口：`7311`。端口号不得包含数字 `4`。

TachyConsole 是集群运维控制面，默认只绑定管理网地址或本机回环地址。
生产部署必须使用 TLS、身份认证和租户策略。生产 UI 可以与 API 共用
`7311`。本机管理与演练使用独立的 `7316`。

| 服务 | 默认端口 | 传输 | 用途 |
|---|---:|---|---|
| TachyConsole API | 7311 | HTTP/HTTPS | Query、Command、审批和控制面健康检查 |
| TachyConsole Web | 7316 | HTTP | 默认集群管理，显式指定演示库后为工厂演练 |
| tachy-control gRPC | 8520 | gRPC/mTLS | 数据语义只读查询面 |
| tachy-control HTTP | 8521 | HTTP/HTTPS | 健康检查和 Prometheus 事实面 |
| tachy-control JOIN | 8522 | TCP/mTLS | KV 引擎事实自注册入口 |

控制 API 端口由 `TACHY_CONSOLE_PORT` 覆盖。改变端口必须同步节点注册、反向代理、
防火墙规则和审计记录。

本机开发和手动演示固定访问 `http://127.0.0.1:7316/`。运行
`python3 -IB tools/console.py --cluster "$PLAN" --observations "$OBS"` 或演示专用的 `./tools/start_factory_lab.sh --demo-db "$DB"` 更新 Web 时，先准备新版程序，再让同一用户的
旧网关完成在途请求并退出，最后复用 7316。遇到无法交接的占用者会报错。
浏览器、书签、操作指南与 `tachyctl lab` 均保持同一地址。只停止该网关可以用
`./tools/stop_demo.sh --web`。自动化测试另用临时回环监听及独立数据目录。

本机参考服务的 `GET /healthz` 报告模式。只有演示模式提供 `GET /v1/cluster`。两种模式均提供
`POST /v1/plan/preview`。Preview 只编译 PlanDraft，不创建资源租约。
Web 通过 `/api/mode` 声明模式。`tachyctl management status` 使用 7316 的管理摘要。演示模式的 `/api/overview`、`/api/catalog`、`/api/runs` 和
`/api/placement/preview` 只读取或计算本机投影，不授予资源，不激活模型。

## 更改记录

- v0.3（2026-12-23）　管理和显式演练共用同一个 Web 入口，控制 API 单独标明模式。
- v0.2（2026-12-23） 区分控制 API 与本机演示入口，固定 7316 换版、停服和命令行行为。
