# Tachy Console 性能设计

> 文内版本 **v0.2**（2026-12-18）。

## 核心原则

**数据安全和性能两手都要抓，两手都要硬，数据安全和性能在我们的生态系统中永远都是第一位重要的。**

## 性能边界

控制台是控制和监督面。它不进入 Token、Decode、GPU、KV 或数据传输热路径。

## 读路径

- RunEvent、Completion、UsageRecord 和资源事件异步投影为 Read Model。
- Query API 读取 Read Model，不同步扫描 Loom Journal 或 Warp 本地状态。
- UI 使用分页、摘要、时间范围和增量事件。
- WebSocket 或 SSE 只推送状态摘要和版本变化。
- 详细正文使用受控引用按需读取。

## 命令路径

- Command API 默认异步返回 `accepted`、`pending` 或 `rejected`。
- 命令使用幂等键和目标版本，重复命令不重复产生副作用。
- 高风险策略判断可以阻止命令，但不等待 UI 完成。
- 紧急停止使用独立安全通道并快速返回确认。

## 模型 Worker

- 模型 Worker 使用独立 CPU、内存、网络和请求预算。
- 模型不占用 Token Provider 的 GPU 配额。
- 模型只在准入、阶段切换、异常、迁移候选和人工确认边界运行。
- 模型不可在逐 Token 或逐 Decode 路径同步调用。

## 指标

控制台需要单独报告

- Query p50、p95、p99
- 命令接受和完成延迟
- 读模型新鲜度
- 审批等待时间
- 模型 Worker CPU、内存和网络
- 事件投影延迟
- 审计写入延迟
- UI 推送丢弃和背压
- 控制台故障对已授权 Run 的影响

性能实验保留直接 Loom API、启用 Console API 和启用模型 Worker 的对照，不把控制台收益或开销混入 Token 工厂的单独基线。

## 模型部署和规划开销

- 模型下载、摘要校验、签名验证、SBOM 扫描、预热和健康测试在部署控制面计量，不混入逐 Token 热路径。
- PlanDraft、Planner、模型 Worker 和 Artifact Service 使用独立 CPU、内存、网络和存储预算。
- 断点续传和分片校验可以并行，但激活前必须完成完整摘要校验。并行下载不能降低验证强度。
- UI 展示部署阶段的等待、复制字节、缓存命中、预热和回滚时间。模型权重传输不伪装成推理吞吐。
- M6 与 Spark 报告实际执行单元、统一内存压力、swap 或回收事件、CUDA/Metal 启动时间、TTFT、TPOT、E2E 和失败总体。
- 性能实验至少比较人工计划、模型计划和无模型 Worker 路径，并记录控制台对已授权 Run 的旁路影响。

## 更改记录

- v0.2（2026-12-18）：加入模型制品部署、规划器、M6/Spark Provider 和控制面开销计量。
