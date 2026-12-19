# Spark 能力基线

采集时间为 2026-12-19。采集方式是从本机通过已授权 SSH 做只读命令探测。没有安装 NodeAgent，没有改变远端配置，没有启动模型或 GPU 任务。

| 项目 | 观测值 |
|---|---|
| 主机名 | `spark-da8c` |
| 内核和架构 | Linux 6.17.0-1021-nvidia aarch64 |
| GPU | NVIDIA GB10 |
| 驱动 | 580.159.03 |
| CUDA 编译器 | CUDA 13.0，`nvcc` 13.0.88 |
| Python | 3.12.3 |

## 处理规则

这份基线只能证明工具链和硬件身份可被只读探测。它不证明显存空闲、驱动与 Warp Profile 兼容、模型已经部署或运行正确。Console 仍将 Spark 标为 `external-unobserved`，Loom 不为它授予 Lease。下一步必须通过 `tachy-node-register` 和生产 NodeAgent 获取带签名、环境纪元、序列号、显存占用和能力摘要的 NodeSnapshot，才可以进入 Placement Preview。
