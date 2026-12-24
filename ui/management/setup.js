import {esc, num, label, badge, state, jump, stamp, keyed, option, pages, heading, table, section, icon} from './format.js';

export const cli = 'python3 -IB tachy-console/tools/cluster.py';
const start = 'python3 -IB tachy-console/tools/console.py --cluster cluster.json --observations obs';
const download = (id,text,disabled=false) => `<button class="btn" type="button" data-download="${id}"${disabled?' disabled':''}>${icon('export',16)}${text}</button>`;
export const command = (title,code,description='') => `<div class="instruction">
  <h3>${esc(title)}</h3>${description ? `<p>${esc(description)}</p>` : ''}
  <div class="snippet"><code>${esc(code)}</code><button type="button" data-copy aria-label="复制${esc(title)}" title="复制命令">${icon('copy',16)}</button></div></div>`;

const need={
  monitor:['服务与观测检查','本机健康检查可先看。接入清单后逐台核对采样时效、连接器状态和 I/O 错误。'],
  scheduling:['区分排队与执行','登记引擎后接收 vLLM 请求排队和首词元直方图。任务时序另需授权的提交、启动与首词元时间。'],
  analytics:['分开核对各类用量','引擎窗口反映生成，项目用量来自获准的运营记录。按同一窗口核对归属、缺项与失败产出。'],
  performance:['准备 TTFT 与 TPS 测量','每个实例只登记一个采集入口。首词元、排队、TPOT 与输出 TPS 分列，基线和对照从单实例客户端摘要导入。'],
  nodes:['登记物理节点','先核对主机代号、角色、GPU 数量与标称容量，再用各机的 Warp 观测检查实机。兼任缓存的 GPU 主机只计一次。'],
  gpus:['核对物理卡位','需要 GPU 主机清单和设备观测。未上报的卡不推断使用率、健康或空闲。'],
  storage:['检查共享池与主机链路','接入每台主机的独立池统计。链路只取明确指定网卡的两帧增量，不能等同于推理流量。'],
  models:['核对拟测权重','登记公开模型代号和目标精度，再交付本地配置与索引的脱敏摘要。原始文件保留在现场。'],
  templates:['创建推理模板','模板要绑定真实的集群、共享域、代次和模型。接入后可保存、导入或交给计划工作台。'],
  deployments:['登记推理实例','准备引擎序号、入口主机、模型、TP 与 PP、物理卡号。登记后逐个下载部署 Profile、核对实测。'],
  studio:['准备下一代部署清单','先为目标集群登记物理卡与模型。选卡后生成整份草稿，在集群清单页检查和下载。'],
  token:['准备成本与交付核算','费用输入需要绑定集群或实例。请准备统一时段、资源归属、含税口径、成本凭据和交付量。合格量按业务确认。'],
  factories:['按工厂核对任务','将服务清单与获准的项目、任务和交付窗口绑定。Token 与 Agent 分列，不从引擎计数推算任务。'],
  runs:['接入任务时间线','需要获准的运营窗口，包括任务代号、项目、执行状态、已知时刻和产量。接入后可按项目或工厂筛选和导出。'],
  'data-layer':['规划共享域成员','登记实际的 nodev 和 KVBox 角色、权重与主存预算。检查客户端环、节点统计及分片证据后再评估复用。'],
  tenants:['核对租户与项目','须由授权来源交付租户代号、项目归属和配额。管理页可准备本地申请，不能切换访问身份。'],
  approvals:['准备变更复核','登记清单后可按对象生成本地申请。对已接入且仍有效的提议可附复核建议，执行由授权系统承担。'],
  audit:['核对已上报的轨迹','通过授权运营窗口导入按时序排列的事件。可区分任务与变更并按对象回看。未上报的过程不补写。'],
};

export function firstRun(s,key='overview') {
  const title=key==='overview'?'':pages[key];
  const intro=need[key];
  const path=['runs','tenants','audit','approvals','factories','analytics'].includes(key)
    ?command('核验运营记录',cli+' records --cluster cluster.json --input records.json',
      '由授权来源填写项目和任务，不要传入原始请求或凭据。'):'';
  const health=key==='monitor'||key==='overview'?section('本机控制服务',
    table(['服务','端口','健康接口'],(s.services||[]).map(r=>[r.service,r.port,label(r.state)])),
    jump('查看会话与权限','session'),'健康检查不代表有可用实例。'):'';
  const context=intro?section(intro[0],`<div class="prose"><p>${esc(intro[1])}</p>${path}</div>`,jump('查看操作指南','guide')):'';

  const wording={
    unconfigured:['尚未接入集群','通过本地清单登记物理主机、KV 角色和推理服务。未指定数据源时，工作区保持为空。'],
    invalid:['无法读取清单','清单文件缺失、损坏或不符合要求。修复文件后刷新即可重新读取。'],
    conflict:['清单代次冲突','集群或域已变化、代次倒退，或同一代次有不同配置。请核对当前文件。'],
    changing:['清单正在更新','本次读取期间文件有变化，请重新刷新。'],
  }[s.configuration];
  return heading(...(title?[title,wording[0]+'。'+wording[1]]:wording),jump('检查清单','config','btn primary'))+
    context+health+section('接入现有集群',`<div class="prose">
      ${command('1　准备集群清单',cli+' check --cluster cluster.json',
        '从工作区根目录执行。使用公开代号，清单中不要填写 IP、密码、令牌、模型路径或设备地址。')}
      ${command('2　启动本机管理页','mkdir -p obs\n'+start,
        '清单与观测分开存放。使用原端口 7316，新进程会在检查成功后接替旧进程。')}
      <h3>3　逐台接入观测</h3><p>在节点上运行 Warp，再将脱敏的主机与推理观测放进 obs 目录。接入后可逐节点复制命令、核对缺失项与时效。</p>
    </div>`)+section('没有现成清单',`<div class="prose">${command('可选硬件配置',cli+' init --profile rtx6000d-4x8 --cluster my-inference --domain my-kv --output cluster.json',
      '仅当实际规划为 4 台 8 卡 RTX 6000D 主机和 2 台 KVBox 时使用。请按实修改物理规格、模型和成员权重。该命令不会创建观测或启动实例。')}</div>`);
}

function guides(s,selected) {
  const p=s.plan;
  const list=[['domain','共享域'],['operations','运营记录'],...p.nodes.map(n=>['n/'+n.id,'主机 · '+n.id]),
    ...p.models.map(m=>['m/'+m.id,'模型 · '+m.id]),...p.instances.map(i=>['i/'+i.id,'实例 · '+i.id]),['cell','计算 Cell 与消费追踪'],['profiles','模型测量档案']];
  if(selected && !list.some(r=>r[0]===selected)) return section('采集对象已变化',
    '<div class="empty">找不到所选对象，请按当前清单重新选择。</div>',jump('重新选择','sources','btn'));
  const key=selected || list[2]?.[0] || 'domain';
  const chooser=`<label class="pick">采集对象<select id="source-choice">${list.map(r=>option(r[0],r[1],key)).join('')}</select></label>`;
  const tag=`--cluster ${p.cluster} --domain ${p.domain} --generation ${p.generation}`;
  const [category,id]=key.split('/');
  const ck='python3 -B tachy-connector/adapters/vllm/';
  const infer='python3 -IB tachy-infer/tools/vllm_observer';
  let body='';
  if(category==='profiles') {
    const instructions=command('接收一份已批准的测量档案',
      cli+' ingest --cluster cluster.json --observations obs --input "$APPROVED_PROFILE"',
      '在 TTFT 与吞吐页按模型分别下载两份空白表。每次导入该目标的完整档案，保留旧轮次和失败项。采集端审核后填写 approved_history 来源与最后一轮结束时间。');
    return section('模型测量档案',instructions+table(['字段','填报内容'],[
      ['control','模型、分词器、布局、硬件、后端的版本摘要，同一批负载、种子、预热和阈值'],
      ['engines','每个不重叠实例一份同窗的 vLLM 输出增量观测。跨机实例只计一次'],
      ['clients','每个请求一行，按窗口起点填发出、首个和末个生成词元的相对微秒，注明失败或取消'],
      ['pair / path','同组 A0 与 A1 后追加对照。不同目标的测量须分开导入'],
      ['quality_checked','数值和输出质量已独立核准才可填 true'],
    ]),chooser,'两份表均不触发压测。'+jump('返回 TTFT 与吞吐','performance'));
  }
  if(category==='cell') {
    const node=p.nodes.find(n=>n.role==='nodev');
    const local=cli+' receive --cluster cluster.json --observations obs';
    const join=command('检查同一份管理快照',cli+' cell --cluster cluster.json --observations obs',
      '先在本地构建 tools/cell-report 或配置 TACHY_CELL_REPORT_BIN。读取不主动连接机器。');
    const pulse=node?command('在 Linux 计算节点采集心跳',
      'python3 -IB warp-runtime/tools/node_agent.py --spec "$SPEC" --state-dir "$AGENT_STATE" --interval 5',
      '使用本机专用的进程登记文件和状态目录。节点标识、启动代次和进程由现场核对，使用受控管道传给管理机。')+
      command('在计算节点核对本机资源归属',
      'python3 -IB warp-runtime/tools/observe_topology.py --mapping "$PRIVATE_MAP" --interval 10',
      '本机映射只保留在 Linux 节点。先登记 NUMA、卡号、RNIC 及端口。管理机按节点使用 --topology 接收，另用 --budget 核对核准额度。')+
      command('在管理机固定接收节点',local+' --agent '+node.id,
      '本例固定接收 '+node.id+'。同一入口可按对象改用 --budget、--member、--deployment、--requirements 或 --runtime。每行一份完整的 JSON 观测。'):'';
    const usage=command('在授权的框架观测端核对一次尝试',
      'python3 -IB tachy-infer/tools/vllm_observer/usage.py < "$RANK_FINAL"',
      '第一行标明独立的尝试范围和 rank 数，后续每行一份框架终态记录。将结果交给归集端，禁止用命中数填补回调。');
    const last=command('在管理机接收授权窗口',local+' --traces',
      '仅限脱敏的本机可信输入。发布方、修订、采样时间和任务归属须与 operations.json 一致。');
    return section('计算 Cell 与消费追踪',`<div class="prose">${join}${pulse}${usage}${last}</div>`,chooser,
      '成员、部署、运行时和接收事件由各自的现场来源提供。演示库和离线样例不得进入管理目录。');
  }
  if(category==='operations') return section('运营记录',`<div class="prose"><p>在管理机接收一份已批准的运营窗口。任务、交付、项目与审批共用同一个修订。</p></div>`,chooser);
  if(category==='n') {
    const node=keyed(p.nodes,id);
    const base=`python3 -IB warp-runtime/tools/observe_host.py ${tag} --node ${id} --role ${node.role}`;
    body=command('主机与设备',`${base} --host --watch 15 --output "obs/host.${id}.json"`,
      '在此主机前台运行，每 15 秒更新一次。Ctrl+C 停止。仅在 GPU 主机查询 nvidia-smi。')+
      command('观察单张主机网卡',`python3 -IB warp-runtime/tools/observe_link.py ${tag} --node ${id} --role ${node.role} --interface "$INTERFACE" --watch --output "obs/link.${id}.json"`,
        '请在该主机明确指定 INTERFACE，只统计该接口的收发总量。若按行传输，接收命令将 --node 改成 --link。')+
      command('导入已采集的池统计',`${base} --stats "$STATS_FILE" --observed-at-ms "$CAPTURE_MS" --output "obs/pool.${id}.json"`,
        'STATS_FILE 为已完成的 mk2_sidecar stats 输出，CAPTURE_MS 为采集时的 Unix 毫秒。导入时保留原始时间。');
  } else if (category==='m') {
    body=command('核对模型布局与精度',`${ck}check_model.py ${tag} --model ${id} --config "$CONFIG" --output "obs/model.${id}.json"`,
      'CONFIG 指向已核实的本地 config.json。可增加 --index "$INDEX" 读取同目录权重索引。更换模型版本时请更新清单代次。');
  } else if (category==='i') {
    const item=keyed(p.instances,id);
    const identity=`${tag} --node ${item.node} --instance ${id} --model ${item.model}`;
    const flags=`${identity} --engine ${item.engine} --gpus ${item.tp*item.pp} --model-name "$SERVED_NAME"`;
    body=command('引擎测量',`${infer} ${flags} --live --interval 5 --watch --output "obs/live.${id}.json"`,
      `在 ${item.node} 上运行。SERVED_NAME 为实际 model_name。只读取本机 8000 端口的 /metrics，Ctrl+C 停止。`)+
      command('Connector 安装预检',`${ck}preflight.py ${identity} --sdk-prefix "$SDK" --slice-dir "$SLICE" --output "obs/connector.${id}.json"`,
        'SDK 指向安装目录，SLICE 指向审核过的适配器。预检不创建推理实例。')+
      command('客户端压测结果',`${infer} ${flags} --bench "$RESULT" --end-ms "$END_MS" --output "obs/bench.${id}.json"`,
        `RESULT 为一次 vLLM bench serve 的摘要，SERVED_NAME 使用该次 model_id。END_MS 取实际结束毫秒。基线和对照请分别保存，基线改用 baseline.${id}.json。`)+
      `<p>在已批准的单实例压测上采用 <code>--save-result --percentile-metrics ttft,tpot --metric-percentiles 50,95,99</code>。若需达标率，请按业务目标配置 <code>--goodput</code> 并留存门槛。请勿导入跨实例的负载均衡汇总。</p>`+
      command('导入双帧',`${infer} ${flags} --frames "$FIRST" "$LAST" --start-ms "$START_MS" --end-ms "$END_MS" --output "obs/offline.${id}.json"`,
        '使用同一引擎相隔 1 至 300 秒的原始指标。归为离线窗口，不计入实时吞吐。')+
      `<h3>单次前缀核验</h3><p>授权后按 Connector 操作说明采样。只接收 candidate.${id}.json 中的上界和回调判读。请勿上传实际提示、token 序列或 KV 内容。</p>`;
  } else {
    body=command('公共成员清单',cli+' inventory --cluster cluster.json --output inventory.json',
      '仅导出成员代号、角色和权重。本版环核验覆盖四个 nodev 与两台 KVBox。')+
      command('核对 LOAD 身份与成员环',`${ck}check_domain.py --inventory inventory.json --capture "$CAPTURE" --slice-dir "$SLICE" --sdk-so "$SO" --output obs/domain.json`,
        '在受控主机上使用同一代的私有 LOAD 记录、适配器目录和 SDK 动态库。私有映射与地址留在现场，禁止放进 obs 目录。');
  }
  if (category==='i'||category==='n') {
    const flag=category==='i'?'--instance':'--node';
    body+=command('管理机持续接收',`${cli} receive --cluster cluster.json --observations obs ${flag} ${id}`,
      '采集端的 --watch 命令去掉 --output 及其文件名。通过现场已认证的独立通道，将该进程的标准输出逐行送入此命令。每个来源独用一条通道，清单更新后请重启采集和接收。');
  }
  return section('采集命令',`<div class="prose">${body}</div>`,chooser,
    '从同级仓库的上级目录运行，先在本机创建 obs。跨机请通过已有的可信通道原子替换同名输出文件，统一时钟。仅导入检查过的公开结果。');
}

export function sources(s,id) {
  if(!s.plan) return firstRun(s);
  const {observations:o,directory:d}=s;
  const status={configured:'已指定目录',unavailable:'目录不可读',over_limit:'目录文件过多',disabled:'未指定目录'};
  const checks=table(['目标文件','状态','原因'],o.checks.map(r=>[r.file,label(r.state),label(r.reason||r.state)]),
    d.state==='configured'?'暂无拒收、过期或不完整的记录。':'当前无法读取观测目录。');
  const rows=[
    ['operations.json',s.operations],['domain.json',o.domain],
    ...o.hosts.flatMap(h=>[['host.'+h.id+'.json',h.host],['link.'+h.id+'.json',h.link],['pool.'+h.id+'.json',h.pool]]),
    ...(s.cell?.profiles||[]).flatMap(m=>['latency','throughput'].filter(k=>m[k]).map(k=>[k+'.'+m.model+'.json',m[k]])),
    ...(s.cell?.sources||[]).map(row=>[row.file,row]),
    ...o.models.map(m=>['model.'+m.id+'.json',m.config]),
    ...o.engines.flatMap(r=>['live','connector','candidate','bench','baseline','offline'].map(k=>[k+'.'+r.id+'.json',r[k]])),
  ];
  return heading('数据接入','清单定义归属，主机与引擎分别采集。实时观测在 60 秒后失效。',jump('集群清单','config','btn'))+
    guides(s,id)+(id==='cell'?'':section('计算 Cell 与消费追踪',
      '<div class="ce-note">登记进程与主机预算，核对成员、实例与目标，再跟踪每次框架消费。</div>',
      jump('查看接入指引','sources/cell')))+section('管理机接收',`<div class="prose">${command('检查归属与采样顺序',cli+' ingest --cluster cluster.json --observations obs --input "$PUBLIC_RESULT"',
      'PUBLIC_RESULT 为管理机上已核实来源的单份脱敏结果。文件名按清单生成。接收客户端基线时加 --baseline。命令不传输文件。')}</div>`)+
    section('接入检查',checks,badge(status[d.state],d.state==='configured'?'ok':'warn'),
      `忽略 ${num(d.unrecognized)} 个非约定文件。每个来源仅接收一个固定文件，过期或异常时不沿用上一次的值。`)+
    section('观测文件',table(['文件名','读取状态','采样时间'],rows.map(([name,r])=>[`<code>${name}</code>`,state(r),stamp(r)||'—'])))+
    section('本机服务',table(['服务','端口','健康接口'],s.services.map(r=>[r.service,r.port,label(r.state)])),'',
      '控制服务的响应与模型可用性分开核对。');
}

function allocation(plan) {
  const used = new Set();
  for(const item of plan.instances) for(const part of item.allocations) {
    for(const card of part.cards) used.add(part.node+'/'+card);
  }
  const nodes=plan.nodes.filter(n=>n.gpu_count);
  if(!nodes.length || !plan.models.length) return '';
  return section('添加实例',`<form id="assignment" class="prose">
    <div class="fields">
      <label>实例代号<input name="instance" required maxlength="64" autocomplete="off" placeholder="填写实际实例代号"></label>
      <label>模型<select name="model">${plan.models.map(m=>option(m.id,m.id)).join('')}</select></label>
      <label>观测入口<select name="node">${nodes.map(n=>option(n.id,n.id)).join('')}</select></label>
      <label>引擎序号<input name="engine" required type="number" min="0" max="65535" value="0"></label>
      <label>TP<input name="tp" required type="number" min="1" max="256" value="1"></label>
      <label>PP<input name="pp" required type="number" min="1" max="64" value="1"></label>
    </div>
    <fieldset><legend>选择未分配的物理卡</legend>${nodes.map(n=>`<div class="gpu-list">
      <button class="link" type="button" data-node="${n.id}" aria-label="切换 ${n.id} 全部可选卡">${n.id}</button>
      ${Array.from({length:n.gpu_count},(_,i)=>`<label><input type="checkbox" name="cards" value="${n.id}/${i}"
        ${used.has(n.id+'/'+i)?'disabled':''}><span>${i}</span></label>`).join('')}</div>`).join('')}
    </fieldset>
    <div class="actions"><button class="btn primary" type="submit">生成下一代草稿</button>
      <output id="assigned">已选 0 张卡</output></div>
    <p id="form-error" class="error" role="alert"></p></form>`,badge('本地草稿','info'),
    '点击主机名可整机选择。单实例卡数须等于 TP × PP，同一个观测入口的引擎序号不能重复。生成草稿以当前清单为基础。');
}

export function config(s) {
  const p=s.plan;
  return heading('集群清单','仅处理规划。网页可以核验和下载清单，应用需要由本机操作员执行。',
    p?`<div class="actions">${download('inventory','公共成员') }${download('plan','当前清单')}</div>`:'')+
    (p?allocation(p):'')+
    section('核验与导出',`<div class="prose">
      <div class="actions"><label class="btn upload">打开 JSON 清单<input type="file" accept=".json,application/json" id="upload"></label>
        ${p?'<button class="btn" type="button" id="load-current">从当前清单编辑</button>':''}</div>
      <textarea id="draft" aria-label="清单 JSON" spellcheck="false" rows="9" placeholder="打开或粘贴集群清单。不要输入私有端点、账户或访问密钥。"></textarea>
      <div class="actions"><button class="btn primary" type="button" id="validate">检查清单</button>
        ${download('draft','下载草稿',true)}</div>
      <div role="status" id="validation"></div></div>`,'',
      '只接受 UTF-8 JSON，最大 128 KiB。检查的内容不会保存在服务端，切换页面前请先下载。')+
    section('本机应用',`<div class="prose">${p?
      command('核对代次后应用',cli+` apply --cluster cluster.json --draft draft.json --expect-generation ${p.generation}`,
        '将文件放到工作目录并使用实际清单路径。代次须恰好递增一代。应用后重新采集新一代的观测，旧文件不会继续生效。'):
      command('指定新清单启动','mkdir -p obs\n'+start.replace('cluster.json','draft.json'))}</div>`,
      p?badge(`当前代次 ${p.generation}`):'','修改清单不会发起模型加载、占用 GPU、变更 KV 域或切换流量。');
}
