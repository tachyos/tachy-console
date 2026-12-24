# 用 Console 接入 4 台八卡主机和 2 台 TachyKVBox

> 文内版本 **v1.2**（2026-12-24）。

先看左上角。绿色“管理模式”读取清单、现场观测和授权范围内的运营记录。顶部浅黄色演示标记下的操作使用独立演示库。地址都为 [本机 Console](http://127.0.0.1:7316/)。模型与硬件规划、实际观测、已交付产量、审批结果分开显示。

## 1. 第一次打开

下面的命令在各仓的共同上级目录执行。若只启动网页并需要联合视图，先按 §7.1 构建本机核对程序。已安装的独立工作目录也沿用这个结构。清单、观测目录和演示库分别保存。管理工作目录仅给受托的本机操作员访问，远程使用需要独立的身份、授权和审计设施。

```sh
umask 077
mkdir -p obs
python3 -IB tachy-console/tools/cluster.py init --profile rtx6000d-4x8 \
  --cluster inference --domain kv-shared --output cluster.json
python3 -IB tachy-console/tools/cluster.py check --cluster cluster.json
python3 -IB tachy-console/tools/console.py --cluster cluster.json --observations obs
```

`init` 只运行一次，已有文件会拒绝覆盖。新清单登记四个 `gpu-01` 至 `gpu-04`，各 8 张 RTX 6000D Blackwell 84 GB，分别兼任 DRAM `nodev`。另有 `kvbox-01` 和 `kvbox-02`。共 6 台主机、32 张卡、标称 2,688 GB。容量数来自规划，实际型号、显存 MiB、可用主存和设备统计等采集后再读。初始权重均为 1，主机池预算为空，拟测的三个模型没有默认实例或分配。

只运行 `python3 -IB tachy-console/tools/console.py` 可打开未配置的管理入口。需要本机的 Loom、Warp、Infer、Console API 时，从源码工作区单独选用下面的启动方式，四个 API 端口须已释放。API 健康与引擎有可用窗口分别核对。

```sh
tachy-console/tools/start_local_stack.sh --cluster cluster.json --observations obs
```

演示需显式传 `tachy-console/tools/start_local_stack.sh --demo-db "$PWD/demo.sqlite3"`。同一个 Web 端口先完成交接再起新服务。只切网页时请看[演示指南](LOCAL_DEMO.md)，7311 的运行模式不会随单独的 Web 命令改变。管理页发现控制 API 运行在演示模式会提示核对。

## 2. 先过一遍侧栏

| 工作区 | 用自己的数据可以做什么 | 解读边界 |
|---|---|---|
| 集群概览 | 从拓扑进主机，查看规划、观测进度、实例和模型 | 虚线表示规划关系。缺测保留横线 |
| 监控中心 | 查看本机控制服务、来源时效、池 I/O、实例和回调检查 | 响应正常不保证模型就绪 |
| 调度分析 | 看请求排队、TTFT、TPOT 和任务等待的时间关系 | 引擎排队无法单独归因于 Loom |
| 用量分析 | 按项目核对输出、交付、合格及缺项 | 已知小计只含实报部分 |
| 计算节点 | 检查实机内存与驱动报告，定位单卡归属 | 双角色主机只计一次 |
| 加速器资源 | 筛主机、卡位、利用率、显存与温度 | 未上报卡位保持未知 |
| 存储与网络 | 查看单网口流量、丢包、池计数和失败 | 网口总量含其他业务，不能据此估算 KV 带宽 |
| 模型仓库 | 检查精度、权重索引、布局，登记模型草稿 | 配置声明无法证明物理张量或常驻状态 |
| 推理模板 | 创建、核对和交换本地模板 | 模板与集群、域和代次绑定 |
| 部署与 Profile | 核对 TP、PP、物理卡、引擎与 Connector，下载或准备移除登记 | 不停流、不卸载 |
| 计划工作台 | 选模型、布局和物理卡，生成可下载的下一代清单 | 不占卡、不部署 |
| Token 运营 | 分开核对供数、调度、压测、成本、交付、分摊与价格 | 不预填业务数字，不记账 |
| Token / Agent 工厂 | 切换工厂，按项目、实例和状态检查任务 | 两种工作量分开 |
| 任务追踪 | 查时间线、筛选和导出窗口内的任务 | 只列本次授权窗口 |
| Data Layer | 看六成员、角色、池与通道，修改权重和预算草稿 | 不读写缓存内容，不调整线上路由 |
| 租户与项目 | 查看归属，准备项目和配额申请 | 文件不授予访问权限 |
| 审批与提议 | 查看决定和有效期，下载申请或复核意见 | 不替他人批准或执行 |
| 审计与回放 | 按任务或提议逐步回看、导出已报告事件 | 不补写过程，不重发操作 |
| 设置 | 在当前页面调整刷新间隔与密度 | 采样时效独立于 UI 刷新 |
| TTFT 与吞吐 | 看分位、趋势、同窗输出和客户端对照 | 未过正确性和可比性核对前不作提速结论 |
| 独立会话与权限 | 查看控制接口状态，手工核对 12 项生产条件 | 本机文件交接没有生产授权能力 |
| 数据接入 | 逐个对象复制命令，查缺失、过期、身份和格式错误 | 私有源材料只留采集端 |
| 集群清单 | 选择物理卡、打开 JSON、校验并下载 | 应用由本机操作员完成 |
| 操作指南 | 按接入、基准、复用次序检查 | 预检与实机验收分开 |

`⌘ K` 或 `Ctrl K` 搜索页面、主机、模型、实例、任务、项目和事件。窄屏用左上角菜单。大表格可在表内左右滚动。导出快照会先重读当前来源，只带公开字段，仍须按内部运营资料保管。

## 3. 核实模型和布局

配置清单的代号只用公开标识。权重体积填已核实的字节数，未知保留 `null`。登记模型前在持有权重的受控主机上运行以下检查，将 `CONFIG` 和 `INDEX` 设为该修订的本地配置和同目录索引。没有索引就省略 `--index`。不要把原文件放进 `obs`。

```sh
python3 -B tachy-connector/adapters/vllm/check_model.py \
  --cluster inference --domain kv-shared --generation 1 --model GLM-5.3 \
  --config "$CONFIG" --index "$INDEX" --output model-public.json
python3 -IB tachy-console/tools/cluster.py ingest --cluster cluster.json \
  --observations obs --input model-public.json
```

外部参考版本仅供制定核对项。以现场权重、配置、引擎版本与实际注意力实现为准。

- [DeepSeek-V4.1-Flash 配置](https://huggingface.co/deepseek-ai/DeepSeek-V4.1-Flash/raw/main/config.json) 需核对压缩、跨层复用、滑动窗口和稀疏索引的状态映射。
- [GLM-5.3 配置](https://huggingface.co/zai-org/GLM-5.3/raw/main/config.json) 的数据类型和量化声明不能证明现场有完整 FP16 权重。目标 FP16 须另行核实分片、运行时精度、峰值和各卡余量。
- [GLM-5.3-Flash 配置](https://huggingface.co/zai-org/GLM-5.3-Flash/raw/main/config.json) 需分别核对混合注意力、线性状态和多模态路径。

当前 Connector 的一次性前缀诊断只覆盖受限的单组 FullAttention、连续 NHD、FP16 或 BF16、无量化、PP 与 DP 均为 1 等条件。对这三个计划模型都不能直接套用。可先开 vLLM 原生基线与旁路采集。详见 [Connector 操作说明](../../tachy-connector/adapters/vllm/OPERATIONS.txt)。

在“模型仓库 → 推理模板 → 计划工作台”选择**已经核准**的卡和引擎。下面只说明如何表达一台 8 卡的登记，示例代号不代表该模型能在单台上运行。跨机时重复 `--cards` 并据实填写并行参数。若已从工作台下载 `draft.json` 就跳过 `assign`。

```sh
python3 -IB tachy-console/tools/cluster.py assign --cluster cluster.json \
  --instance "$INSTANCE" --node gpu-01 --engine 0 --model "$PUBLIC_MODEL" \
  --tp 8 --pp 1 --cards gpu-01=0,1,2,3,4,5,6,7 --output draft.json
python3 -IB tachy-console/tools/cluster.py check --cluster draft.json
python3 -IB tachy-console/tools/cluster.py apply --cluster cluster.json \
  --draft draft.json --expect-generation 1
```

卡数等于 TP × PP，禁止重复分配，入口主机须在分配中。检查必须通过才可应用，只有同集群、同域且代次恰好加一才可替换。换代后重新核对实机映射并重新采样，旧代文件不能用来恢复实时状态。回退也以当前代次再提交一代。切换集群或域要使用独立的清单、观测目录并重启管理服务。

## 4. 从采集端到管理机

在“数据接入”选择主机、模型、实例或共享域，复制的命令已带当前代次。采集机和管理机应同步时钟。采集端只发送白名单结果，管理机仅接收已有可信通道交付的文件或标准输入。通道的身份核验、重连和授权由现场维护。不要把原始日志、权重、请求、凭据、IP、完整压测结果或私有映射交给浏览器。

```sh
# Linux GPU 主机的一个来源，示例为清单代次 2
python3 -IB warp-runtime/tools/observe_host.py --cluster inference --domain kv-shared \
  --generation 2 --node gpu-01 --role nodev --host --watch 15

# 管理机持续接收上面的逐行标准输出。每个来源独用一条管道
python3 -IB tachy-console/tools/cluster.py receive --cluster cluster.json \
  --observations obs --node gpu-01
```

- 先确认 [Warp 主机与池统计说明](../../warp-runtime/tools/HOST_OBSERVATION.txt)。主机读取 Linux 的内存统计和 GPU 驱动。使用明确指定的物理网口采两帧，接收端换用 `--link gpu-01`。池统计接受已经完成的 `mk2_sidecar stats` 输出，保留原始采集时间。
- 实例所在主机的 [Infer 观察器](../../tachy-infer/tools/vllm_observer/README.txt) 仅查询 `127.0.0.1:8000/metrics`。按部署实填 `SERVED_NAME`、引擎编号、独占卡数和代次。一个跨机实例采一次。管理机使用 `--instance "$INSTANCE"` 接收。前台采集命令去掉 `--output` 才会输出逐行 JSON。
- 单份结果一律可交给 `cluster.py ingest --cluster cluster.json --observations obs --input "$PUBLIC_RESULT"`，基线增加 `--baseline`。重复同一份只读核对，拒绝倒序及同一时刻的不同观测。观测和控制台同机时，也可直接用采集器的 `--output` 原子维护规定文件。接收通道换代时应停止并重新绑定。
- 用“集群清单 → 公共成员”导出 `inventory.json`。Connector 用同代、经授权的专用空闲 CPU 通道已有 LOAD 采样和本地 SDK 核对身份、顺序与权重，不能复用传输中的会话。私有绑定不得进入公开清单。权重为零仍需通道。

| 管理目录下的文件 | 来源和使用方式 |
|---|---|
| `host.<节点>.json`、`link.<节点>.json`、`pool.<节点>.json` | Warp 主机、网口窗口和共享池统计 |
| `domain.json` | Connector 成员与客户端环核对 |
| `model.<模型>.json` | 同代配置声明，不能证明已加载 |
| `connector.<实例>.json`、`candidate.<实例>.json` | 安装预检、一次性回调边界诊断 |
| `live.<实例>.json` | 实时窗口和带时刻的错误 |
| `offline.<实例>.json` | 离线双帧，永不进入实时总量 |
| `baseline.<实例>.json`、`bench.<实例>.json` | 客户端基线和对照，永不进入实时总量 |
| `operations.json` | 发布方授权的项目、任务、审批与事件窗口 |

现场控制台可用 `tachyctl --json management status` 或 `python3 -IB tachy-console/tools/cluster.py snapshot --cluster cluster.json --observations obs` 分别读取当前服务摘要和本地文件快照。实时采样超过 60 秒失效，观测错误或未知即撤下旧值。使用单一发布方，每一来源只保留最后一份。需要长期趋势时由来源系统保留时序和原始证据。


## 5. 主存与显存要分开核算

按本次只读核对的 TachyKV `68dddbf4` 默认客户端，每个环成员对应通道，缓冲步长为 4,198,400 B。若每个实例一个独立调度进程、每卡一个工作进程，六成员环中每个调度进程的主机内存注册量为 `6 × (4096 × 4198400 + 64)`，合计 103,179,878,784 B，约 96.09 GiB。每个工作进程的 GPU 中转显存为 `6 × (64 × 4198400 + 4096)`，合计 1,612,210,176 B，约 1.50 GiB。实际构建、缓冲配置和进程拓扑变化时重新核对。

| 假定部署 | 每成员数据会话 | 六成员合计 |
|---|---:|---:|
| 1 个 32 卡实例 | 33 | 198 |
| 4 个独立 8 卡实例 | 36 | 216 |

上表未计管理连接和其他开销。按实例查调度进程真实位置、锁页上限、NUMA 与网卡亲和、各卡实际峰值和每分片并发。对 GPU 主机单独预留操作系统、推理进程、模型、调度锁页及回退余量后，再给 `nodev` 定池预算。Web 按“调度进程位于观测入口主机”做初筛，仅有总量差额仍可能无法注册。池槽位或 LOAD 水位不能折算为空闲主存。六成员按客户端环分布，成员可见不保证复制或持久化。重启、驱逐、改权重和切换代次均可能导致重算。

## 6. 让任务、审批和业务用量有出处

```sh
python3 -IB tachy-console/tools/cluster.py records --cluster cluster.json --output records.json
# 由授权系统填入其可公开的单一窗口，核验并接收
python3 -IB tachy-console/tools/cluster.py records --cluster cluster.json --input records.json
python3 -IB tachy-console/tools/cluster.py ingest --cluster cluster.json \
  --observations obs --input records.json
```

`tachy.console.operations.v1` 是至多 512 KiB 的 UTF-8 JSON 对象。使用代号和整数毫秒。字段固定，未知的可空字段填 `null`。五个数组都必须存在，无记录时使用空数组。以 [校验器](../tools/management_records.py) 为准。

| 位置 | 字段和约束 |
|---|---|
| 顶层 | `schema cluster domain generation issuer revision window_start_ms observed_at_ms` 及下列数组。`issuer` 是公开发布方，同一代内固定，修订号为正整数，订正需要递增且采集时间不得倒退 |
| `tenants`，至多 128 行 | `id` |
| `projects`，至多 256 行 | `id tenant gpu_quota`。配额可空，引用租户 |
| `runs`，至多 1000 行 | `id project kind instance model state submitted_ms started_ms first_token_ms finished_ms input_tokens output_tokens delivered_tokens qualified_tokens` |
| `proposals`，至多 256 行 | `id project action target requested_by submitted_ms expires_ms decision reviewed_by reviewed_ms` |
| `events`，至多 2048 行 | `id at_ms actor action target`。任务事件引用任务号，变更事件引用提议号 |

- 各表内代号不分大小写去重，引用精确匹配。使用 1 到 64 个 ASCII 字母、数字、点、下划线或短横线，首字符为字母或数字。使用公开代号，禁止传入地址。
- `kind` 为 `token` 或 `agent`，状态为 `queued running succeeded failed cancelled` 之一。提交时刻必须存在，其余时刻和词元计数可空。已启动才可能有产出。交付只来自成功记录，合格 ≤ 交付 ≤ 输出。失败尝试的已产出与合格量分列。若填实例，模型须一致。
- 变更可为 `drain restore stage deploy retire quota`，各自引用节点、模型、实例或本项目。决定为 `pending approved rejected withdrawn`。待定无审核人和审核时间，批准或拒绝须由不同主体在到期前完成，撤回仅限原提交人。
- 事件按真实顺序上报，仅允许 `submit start first_token finish` 或 `propose approve reject withdraw`。同对象同毫秒也要遵守因果次序，允许省略未记录的事件。核对时间和审批主体，历史窗口禁止给出仍有效的复核意见。
- 文件仅传递已授权范围。接入机没有按浏览者身份切换项目的服务端授权。真实多租户开通前使用可信单操作员环境。只交付来源系统批准共享的最小集合。

## 7. TTFT 和 TPS 如何验收

在“TTFT 与吞吐 → 准备同量压测”选择待测模型或已登记实例，按实填公开负载版本、请求数、到达率、并发和 TTFT / TPOT 上限（毫秒）。达标率最多两位小数。举例，101 个请求、90% 要求每轮至少 91 个同时达标，超限或失败合计最多 10 个。最低达标数按请求向上取整。保持两轮实际请求数相等，未完成整轮时不能套用目标。下载的 `bench-plan.json` 仅含计划、公共标识和共用参数，不接收服务地址、路径或请求内容。切换实例、代次、页面或重载后重填。

[压测参数](https://docs.vllm.ai/en/v0.23.0/cli/bench/serve/)以 vLLM 0.23.0 为参考。经授权后在客户端指定现场端点、负载和权重，分别保留两份结果。短输出只有一个词元时，该版工具对达标计算按 TPOT 为零处理。检查请求长度分布，不能据此推断长回答的流式稳定性。计划不做压测、不启动实例，也不参与服务端数据汇总。

1. **定基线。** 固定实际权重修订、引擎构建、卡位、TP/PP、输入输出分布、请求速率、并发上限和业务时延门槛。先测原生 vLLM。记录服务端与客户端两种时钟。确认所有失败和被取消请求都有归属。
2. **看瓶颈。** 同一引擎按时间窗计算生成词元增量除以秒数，再除以该引擎独占卡数得每卡 TPS。分开看请求排队、TTFT 和 TPOT 的 P50/P95/P99。只有同一模型、覆盖全部且采样区间完全一致时才报集群输出合计。独立时钟偏差 1 ms 也会阻止相加。不同实例的 P95 不求平均。
3. **看客户端。** 从 [vLLM bench serve](https://github.com/vllm-project/vllm/blob/v0.23.0/vllm/benchmarks/serve.py) 单实例摘要导入基线和对照，保存 `--save-result --percentile-metrics ttft,tpot --metric-percentiles 50,95,99` 和双方相同的 `--goodput` 条件。达标请求率乘原始时长核回整数，再除以完成与失败总数。达标请求数不能折算合格词元。采样窗重叠或工作量不一致时单独报告。
4. **再做复用验证。** 先在受支持的布局验证逐步输出、一致前缀、首缺与回退，再做冷请求、重复前缀、跨机、驱逐、重启与成员异常。记录真实消费和重算。客户端环一致、索引命中、候选上限、引擎外部命中均不能单独证明远端 KV 带来了收益。
5. **回到业务。** 在 Token 运营明确时间、资源归属、成本口径、交付及合格量。选择全包、租用或自购折旧，按同一窗口分摊和核价。缺少合格量就保留未知。核账只生成待复核摘要。正式上线仍需受信任的交付回执、批准和持久账本。

## 7.1 从一条接入缺项走到一笔交付

首次从源码单独使用网页或 CLI 时，先运行 `cargo build --locked --release --manifest-path tachy-console/tools/cell-report/Cargo.toml`。使用公共构建目录时，将 `TACHY_CELL_REPORT_BIN` 指向生成的绝对路径。`start_local_stack.sh` 会在管理模式准备该程序。程序只读标准输入，不连节点，不请求模型。若程序不可用，页面仍可查看旧有主机观测。

| 查看位置 | 核对动作 | 继续条件 |
|---|---|---|
| [Data Layer](http://127.0.0.1:7316/#data-layer) | 查六个成员在同一环上的顺序、各自的启动纪元、端口、分片、服务与排队。点成员与实例交叉的格子 | 先查缺项。4 份 TP8 需要 36 个会话到每个成员，一份 TP8 × PP4 需要 33 个。此为每进程到每成员一条会话的规划假设。两台设备的分片 0 分开读。 |
| [计算节点](http://127.0.0.1:7316/#nodes) | 分别展开 nodev 和推理进程，看环境、心跳、核准预算与物理实测。定位具体 NUMA、GPU、网卡及端口 | nodev 停止会使旧外部路径失效。保留许可与模型条件均满足的本地计算。整机退出要摘除依赖它的完整实例。 |
| [部署与 Profile](http://127.0.0.1:7316/#deployments) | 查看整组决定、参与阶段、许可和槽位。核对批准与装载的差异，展开调度进程、工作进程和目标组 | 入口可达仍需核实权重、计算、KV、分词器、后端、索引和分段。7/8 是缺一份登记。点击具体 rank 查看缺项和最近采样时刻。 |
| [任务追踪](http://127.0.0.1:7316/#runs) | 查本地 APC、外部候选、首缺、共同恢复点、目标接收与释放，再看逐 rank 终态 | 每份回执可展开核对成员纪元、分片、原绑定、当前登记和最后读者。同一登记重叠的预留合计不得超过容量。实收与释放成功都不能代替消费。 |
| [调度分析](http://127.0.0.1:7316/#scheduling) | 分开查看派发时目标、旁路预计、客户端发出到派发及派发到首个生成词元。再展开“按当前余量复核” | 实例接单后槽位可能用尽。缺少完整回执时无法还原当时的决定。预计差距不能计入已获收益。 |
| [TTFT 与吞吐](http://127.0.0.1:7316/#performance) | 每个模型有 TTFT 和持续输出两张独立空表。用已批准的同量实验填写，见[字段说明](http://127.0.0.1:7316/#sources/profiles) | 每组先保留 A0/A1，再比较同负载同质量的历史轮次。单流解码速率、引擎输出 TPS 和合格交付 TPS 分开。 |

共享域矩阵中，**上报**指工作进程报告在服，且进程、成员、端口、分片、代次与时效均匹配。**相容**只计入其中能与服务端分片在服总量对上的部分。调度进程单列。点开 rank 查看逐成员原因。数量相容不能证明所有会话都属于这个实例，也不能据此分配剩余额度。

例如，单个 TP8 实例的 8 个工作进程加 1 个调度进程，共向 6 个成员报告 54 条连接。若服务端还未提供分片在服量，双端核对通过数为 0，实际在服量未知。一个成员少报时先核实采样窗口、端口和启动代次。CLI 的 `reported_workers`、`reported_scheduler` 和逐条 `reported` 保留有效客户端报告，原 `workers`、`scheduler` 与 `all_connected` 仍要求两端核对。没有运行帧时实例列的报告数为空。

举一个离线算例。输入 36,864 个词元，本地已有 8,192 个。框架实际使用外部状态到位置 32,768，但明确跳过只到 28,672，随后逐段执行到输入末尾。此时外部使用 24,576，外部少算 20,480，实际前向 8,192。已有状态覆盖的位置中仍有 4,096 个参与计算。八个 rank 报同一笔逻辑输入，只计一次。只有终态汇总时不填逐段证据。回调缺位时保留未知。

在[数据接入](http://127.0.0.1:7316/#sources/cell)逐项检查来源。可用 `python3 -IB tachy-console/tools/cluster.py cell --cluster cluster.json --observations obs` 对照管理页，或核对 `snapshot` 的 `cell` 字段。详情只在同一授权运营修订内可见。接收选项、字段、时间和回退约束见[管理交接说明](../../tachy-ecosystem/tests/integration/compute-cell/observations.txt)。另有[隔离复跑](../../tachy-ecosystem/tests/integration/compute-cell/reproduce.txt)。这些本机样本不得投入管理观察目录。

## 8. 出现空白、过期或冲突

先查 `/api/mode`，再查页面“数据接入 → 接入检查”和“独立会话与权限”。核对名称、数量、代次、时钟、窗口、版本、路径和采集端错误。文件更新建议同目录原子替换。清单不超过 128 KiB。观测目录只存白名单结果。收到陈旧、损坏或越界的观测后，请从原采集端重新交付，禁止用接收时刻重写采样时间。

可在共同上级目录运行 `python3 -IB tachy-ecosystem/tests/integration/vllm-cluster/verify.py`。该测试自建临时目录并自动清理，不会在管理目录添加样例。附加原版客户端环的复跑方法见[联合核对](../../tachy-ecosystem/docs/test/results/TOKEN_CLUSTER_20261223/README.md)。

## 更改记录

- v1.2（2026-12-24）　分别展示客户端上报与分片数量相容的会话，列明缺少服务端采样时的判读。
- v1.1（2026-12-24）　增加四机 Cell 核对步骤、授权尝试回执、实际少算和两类测量档案的判读。
- v1.0（2026-12-23） 说明管理入口、完整侧栏、六成员共享域预算、受控观测、运营记录与实机验收。

## CellReadinessSnapshot v1 与管理页面的消息边界

Console 管理页面、CLI 和下载统一消费生态定义的 [CellReadinessSnapshot v1](https://github.com/tachyos/tachy-ecosystem/blob/main/docs/memo/20261223_003_RTX_6000D_TOKEN_FACTORY/MESSAGE_PROTOCOL_V1.md)。该消息只传递带来源、代次、采样时间和失效时间的只读事实，不授予执行权，不证明外部 KV 复用收益。

管理快照的 `readiness` 摘要包含以下字段。

| 字段 | 语义 |
|---|---|
| `scope`、`subject`、`domain` | 事实所属的集群、对象范围和共享域 |
| `source` | `kind`、`revision`、`generation`、`observed_at_ms`、`expires_at_ms` |
| `source_revision`、`source_state` | 来源修订和来源完整性。缺少来源时分别为 `unknown` 和 `unknown` |
| `generation` | 当前管理清单代次 |
| `observed_at_ms`、`expires_at_ms` | 本次事实的观测时间和失效边界 |
| `counts.planned_members` | 配置清单中计划的成员数量 |
| `counts.observed_members` | 当前有可信成员观测的数量 |
| `reasons` | 标准未就绪原因码，未知预算保持 `unknown` |

计划成员数量不能当作已接入成员数量。客户端连接上报不能替代 TachyKV 服务端在服计数。没有框架逐 rank 消费证据时，实际消费、实际少算和实际前向必须保持未知。没有真实来源时，页面显示待接入，不使用演示数据或历史代次补齐。
