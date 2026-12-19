# Tachy Console UI

## 视觉和交互基线

首版使用白色背景、充足留白、细边框和清晰的文字层级。北大红作为主强调色，初始设计令牌为 `#8C1D40`。危险状态使用独立的状态色，颜色不能成为传达安全结论的唯一方式。页面必须支持键盘操作、可见焦点、高对比度和屏幕阅读器。

推荐使用 TypeScript 与 SvelteKit。UI 只调用 Console API 的 Query、Command、Plan 和 Deployment 端点，浏览器不接收节点 Shell、Provider socket、GPU 句柄、长期凭据或未经脱敏的工具原文。

## 文本优先工作台

工作台采用三栏布局

```text
左栏 说明手册、数据规范、模型目录和模板
中栏 PlanDraft 文本编辑器、Schema 诊断、假设和差异
右栏 编排图、节点能力、风险、资源影响、审批和测试证据
```

任务编排以版本化文本配置为权威来源。大模型根据用户选择的说明手册和数据规范生成 `PlanDraft`，人工可以编辑文本或用表单调整。图形视图由配置派生，图形操作产生可审阅的 JSON Patch，不产生隐藏动作。用户可以在没有拖拽的情况下完成模型下载、校验、部署、测试和回滚。

## 页面顺序

1. Fleet，节点、Provider、驱动和能力快照
2. Library，说明手册、数据规范、模型制品和模板
3. Plan Studio，需求、模型草案、Schema 诊断和配置差异
4. Deployment，下载、摘要、签名、预热、Canary、健康检查和回滚
5. Run，Loom Run、Warp Bubble、资源、日志摘要和测试结果
6. Review，风险、人工审批、双人审批和执行证据
7. Timeline，命令、审计、版本和可重放事实

当前本机 Web demo 已提供 Fleet、Catalog、Plan Studio 和 Runs & Evidence 四个
可查看区域。它通过 `tools/demo_server.py` 读取 7311、7312、7313 和 7315 的
安全控制面投影，并在 Placement Preview 中把未知的 Spark 占用作为阻断条件。
这些投影不等同于生产 Read Model。真实节点管理、部署激活、排空、升级、撤回
和审计查询仍需要 NodeAgent、身份认证、持久化事件和 Command API。

模型和人工使用同一个版本化 API 和策略链。模型可以提交计划草案和审批请求，不能自行批准、扩大能力、改变来源白名单或绕过制品验证。
