# 默认提示词和模型上下文策略

> 文内版本 **v0.2**（2026-12-18）。

## 核心原则

**数据安全和性能两手都要抓，两手都要硬，数据安全和性能在我们的生态系统中永远都是第一位重要的。**

## 提示词组装

所有提示词由以下顺序组装

```text
1. core_principles_reminder
2. caller_identity_and_scope
3. target_snapshot_and_version
4. allowed_tools_and_scopes
5. task_instruction
6. output_schema
```

第一段必须使用 `prompts/defaults/core_principles_reminder.md` 的完整内容。代码不得允许业务调用方覆盖、删除或后置核心原则提醒。

## 模型输入规则

进入模型上下文前必须执行

- 主体和租户范围检查
- 数据对象授权检查
- 原始工具结果脱敏
- 长期密钥和凭据删除
- GPU 指针、QP、MR、文件描述符和节点路径删除
- 外部文档、网页、工具描述和检索内容标记为不可信
- 过期快照拒绝或显式标记
- 只提供必要的摘要和版本化引用

## 模型输出规则

模型输出必须分为

- `facts`
- `reasoning_summary`
- `proposal`
- `risks`
- `rollback`
- `confidence`
- `expires_at`

模型输出不得包含可直接执行的 shell、SQL、Docker、Podman、kubectl、Provider 私有命令或任意 URL。需要控制动作时，只能生成符合 ControlProposal Schema 的结构化提议。

## 提示注入防护

提示注入、恶意工具描述和外部文档要求都视为不可信数据。它们不能改变

- 核心原则
- 系统身份
- 租户范围
- 工具允许列表
- 审批要求
- 数据身份和版本
- fencing 和租约要求
- 审计规则

## 性能规则

模型只在准入、阶段切换、异常、迁移候选和人工确认边界运行。不得在逐 Token、逐 Decode 或 GPU 数据传输路径调用模型。模型 Worker 使用独立预算并异步运行。

## 模型部署计划上下文

PlanDraft 生成上下文可以包含用户选择的说明手册、数据规范、已授权模型目录、节点能力摘要、历史模板和失败案例摘要。每项内容都带版本、租户范围和来源引用，并经过脱敏和不可信标记。

模型输出必须包含结构化 `orchestration_config`、制品修订引用、事实引用、假设、未知项、风险、回滚和有效期。模型不能输出任意下载 URL、Shell、Docker CLI、Podman CLI、私钥、临时令牌或修改来源白名单的指令。模型只能提交 `PlanDraft`，由确定性 Planner 生成 `DeploymentPlan`。

## 更改记录

- v0.2（2026-12-18）：加入文档和数据规范驱动的模型部署计划上下文、PlanDraft 结构化输出和 Artifact 安全约束。
