# Tachy Console 数据层与存储适配器设计

版本 v0.1

## 目标

Console 的 Data Layer 页面展示标准对象的生命周期和证据关系。它不把某个存储产品当作数据权威，也不把性能承诺改写成正确性事实。数据安全和性能双优先原则贯穿查询、适配、调度提示和操作审计。

## 标准模型的可视化

页面用一条可追踪链路表达标准数据模型。

`DataDemand → LogicalPlan → PlanBundle → TransferRequest → Completion`

- `DataDemand` 描述租户、数据身份、布局、环境纪元和预算。
- `LogicalPlan` 描述与物理后端解耦的访问计划。
- `PlanBundle` 是可签名、可验证和可重放的执行计划证据。
- `TransferRequest` 绑定租户、布局、纪元、幂等身份和能力快照。
- `Completion` 是正确性、摘要、fencing 和资源结算的权威事实。
- `DataPerformanceCommitment` 是可选的前馈信号。Loom 可以用它做候选排序和预留可行性判断，但它不能修改 Completion，也不能绕过安全硬门。

每个对象都必须能追溯到租户范围、版本、签名、环境纪元和审计 trace。旧版本、摘要不匹配、租户越界、布局漂移或 Completion 未验证时，页面显示阻断状态。

## 存储适配器

Tachy Storage Adapter 是物理存储和标准数据模型之间的边界。适配器可以报告能力、性能窗口和完整性证据，但不能取得数据模型的所有权。

| 后端 | 生态定位 | Console 状态 |
|---|---|---|
| TachyKV | 低延迟 KV、KVCache 和 DataObjectRef 的热数据映射 | reference adapter |
| TachyFS | 模型制品、数据集和分片文件的并行持久数据面 | reference adapter |
| Mooncake | 分布式 KVCache 与 Prefill/Decode 传输 | planned adapter |
| LMCache | GPU、CPU、NVMe 和远端之间的多层 KVCache | planned adapter |
| Lustre | 面向大文件和数据集的并行文件系统 | planned adapter |

第三方系统只通过适配器纳入。适配器需要提供 `tenant_scope`、`DataObjectRef`、`layout_fingerprint`、`environment_epoch`、`capability_snapshot`、`integrity_evidence`、`performance_window` 和 `fencing`。适配器不能泄漏裸 GPU 指针、长期密钥、未限定路径或未经验证的完成事实。

## 性能和安全的联动

Loom 可以把 Data Layer 的可选性能承诺和自身动态观测合并为候选评分。硬约束优先于评分。承诺过期、签名无效、置信度不足、布局漂移或环境纪元不一致时，承诺从候选中退出。运行时反馈只能产生性能事实和重规划建议，不能覆盖数据正确性。

## 当前实现边界

本地 Console 已提供标准对象和适配器的只读投影。第三方适配器目前是契约登记和能力展示，尚未直接连接 Mooncake、LMCache 或 Lustre。任何真实连接都必须通过签名扩展包、租户隔离、能力探测、超时、fencing 和可回滚迁移门。
