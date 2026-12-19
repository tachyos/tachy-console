# 模型仓库与 GPU 节点注册设计

版本 v0.1

## 模型仓库

Console 为 Hugging Face Hub、ModelScope 和用户自定义受控仓库提供统一的来源适配器。模型拉取不是任意 URL 下载，而是一份受控 `ModelPullPlan`。

1. 只接受来源白名单和仓库标识，不接受 URL、Shell 命令或路径遍历。
2. 解析不可变 revision，读取签名 ArtifactManifest。
3. 下载到租户隔离的 quarantine 区域。
4. 校验 SHA-256、签名、SBOM、许可证、文件布局和供应商兼容性。
5. 结合 Warp 能力、显存预算和 Data Layer 目标生成部署候选。
6. 经过人工或已授权策略批准后，发布不可变 artifact ref。

本地 UI 的“生成拉取计划”只返回 dry-run，不下载、不执行节点命令、不激活 Warp Profile。生产 Artifact Service 需要补齐断点续传、并发缓存、撤回、密钥轮换和审计证据。

## 节点主动注册

GPU 节点采用出站注册，避免 Console 直接暴露节点管理端口。

1. 运维人员在 Console 创建一次性、短时有效、绑定 cluster 和 node 的 bootstrap token。
2. `tachy-node-register` 在节点本地生成 nonce，探测 CUDA、nvcc、设备和系统能力。
3. 生产实现由节点生成密钥和 CSR，并通过 TLS/mTLS 发送注册请求。bootstrap token 只用于一次兑换，不落盘。
4. Console 校验 token 哈希、nonce、节点身份、能力声明、租户和策略，签发短期客户端证书或拒绝。
5. 后续心跳只接受 mTLS，并要求签名的 NodeSnapshot、环境纪元、单调序列号和幂等键。
6. 撤销、轮换、失联和时钟偏差都进入审计。未观测占用保持未知，不能获得 Lease 或激活资源。

CLI 的 `--probe` 会输出本机能力快照。`--preview` 只调用本地演示接口，不签发证书。生产网络请求必须使用 HTTPS，必须接入真正的 mTLS 客户端凭据和服务端证书校验。

## GPUWorks 参考边界

Console 借鉴 GPUWorks 公开文档中关于节点、设备、模型部署、状态和操作视图的组织方式。本项目不调用 GPUWorks 服务，不依赖其运行时，不复制其私有接口。Tachy 的标准对象、证据链、租户边界和双优先原则保持独立。
