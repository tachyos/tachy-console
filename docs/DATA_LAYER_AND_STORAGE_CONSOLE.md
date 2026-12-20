# Tachy Console 数据层与存储适配器设计

> 文内版本 **v0.2**（2026-12-20）。

## 目标

Console 的 Data Layer 页面展示标准对象的生命周期和证据关系。它不把某个存储产品当作数据权威，也不把性能承诺改写成正确性事实。数据安全和性能双优先原则贯穿查询、适配、调度提示和操作审计。

## 标准模型的可视化

页面用一条可追踪链路表达标准数据模型。

`DataObjectRef → DataDemand → LogicalPlan → PlanBundle → TransferBinding → TransferRequest → Completion`

视图按引用关联。DataLease 及其有效期、fencing 与绑定分别展示，不能把箭头理解为所有场景都必须走远端传输。

- `DataDemand` 描述租户、数据身份、布局、环境纪元和预算。
- `LogicalPlan` 描述与物理后端解耦的访问计划。
- `PlanBundle` 是可签名、可验证和可重放的执行计划证据。
- `TransferRequest` 绑定租户、布局、纪元、幂等身份和能力快照。
- `Completion` 记录本次数据访问的状态、实际路径、有效范围、完整性和消费者可见性。节点执行、业务提交、质量和资源对账分别取证。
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

## 数据域与消费证据

按[租户治理](MULTI_TENANCY.md)先限定资源、数据域、用途和项目，再展示获准的 KV 命名空间、FS 文件版本、Vec 授权集合和 Braid 资源摘要。平台容量视图不展示私有对象列表、查询、键、路径或足以识别共用方的热度分布。原生主路径独立可运行。第三方适配仅作兼容或对照，需另行证明同等安全和性能。

详情页分列稳定状态身份、本次授权与租约、数据完成、执行结果、质量和费用归属。展示 `hit_prefix_blocks`、有效 Token 数、首缺偏移、实际复制、重算与失效原因。45 个 Token 每块 16 个，仅块 0 和 2 命中时显示连续 1 块和首缺偏移 16。尾长未知不能换算为全中。

语义召回、试探预取、精确复用和验证草稿分开。公共前缀仅显示被批准且在本域物化的完整块，交界块归私有。授权撤回后展示副本隔离、索引失效、在飞清理和重签状态。配置共享或迁移需先预览并经受控审批。

## 当前实现边界

本地 Console 已提供标准对象和适配器的只读投影。第三方适配器目前是契约登记和能力展示，尚未直接连接 Mooncake、LMCache 或 Lustre。任何真实连接都必须通过签名扩展包、租户隔离、能力探测、超时、fencing 和可回滚迁移门。

## 更改记录

- v0.2（2026-12-20）：修正数据完成权威范围，补齐分域可见性、连续前缀和撤回证据。
