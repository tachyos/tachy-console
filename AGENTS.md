# Tachy Console Agent 入口

## 统一开工检查指针

七命令的唯一权威版本位于 `tachy-ecosystem/AGENTS.md` 的“模型首屏开工检查”。进入本仓库先读取该段并按其顺序执行。本文件只保留引用，不复制命令清单。

> 入口版本 **v0.1**（2026-12-25）。生态宪法正文位于 `tachy-ecosystem:docs/governance/AGENTS_CONSTITUTION.md` v0.1。文档落点规则位于 `tachy-ecosystem:docs/governance/DOCUMENT_TAXONOMY.md` v0.1。

本仓职责范围是 集群运维、租户治理、Web、CLI 与模型监督。进入仓库先读取本文件、`docs/MULTI_TENANCY.md`、生态 `docs/COLLABORATION.md` 和对应任务卡。

- 先检查当前分支、上游、工作树、基线提交和写集。保留其他窗口的未提交改动。
- 跨仓契约、字段、枚举和状态机先在生态仓对表，再修改本仓消费或提供面。
- Console 只消费已授权的控制面事实，不把 UI 状态当作数据面真相；敏感配置和凭据不得进入日志、截图或 fixture。
- 性能数字必须标注 measured、derived、unmeasured 或 design_target，并保留环境和方法。
- 新增或升版文档与根 `AGENTS.md` 必须通过 ledger 登记 Artifact 与 Version。交接必须写入任务卡或仓库文档，聊天消息只作通知。

创建或升版文档前先运行 `python3 tachy-ecosystem/tools/doc_route.py`，无法唯一判断时保留 `unknown` 并停止扩写。

本入口不复制生态宪法。组件内部语义以本仓架构文档为准，跨仓纪律以生态宪法、`COLLABORATION.md` 和 `tachy-ledger/AGENTS.md` 为准。

## TachyFS + Braid 远程开发安全边界引用

本仓遵循 `tachy-ecosystem/AGENTS.md` 的“ TachyFS + Braid 联合开发的安全边界”。软件数据安全要求不能因开发机无生产数据而放宽。联合开发主计划位于 `tachy-fs/docs/dev/JOINT_DEVELOPMENT_PLAN.md`，本仓只通过公开契约协作，不复制 FS/Braid 私有状态。

## 611 机房开发机边界引用

本仓遵守 `tachy-ecosystem/AGENTS.md` 的“611 机房开发机与数据安全、性能边界”。该节是九台开发服务器、Mac mini 限制、设备操作授权、代码同步和数据安全与性能门的唯一事实源。本仓不复制该节内容，涉及这些主题时先回指生态仓该节。
