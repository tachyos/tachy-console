import {profiles} from './cell_profiles.js';
import {cellDomain,cellHost} from './cell_members.js';
import {cellInstance} from './cell_instance.js';
import {traceList} from './cell_trace.js';
import {measurement} from './measurement.js';
import {budgets,profile} from './profile.js';
import {esc, num, pct, ms, gib, time, icon, badge, state, stamp, data, label, jump,
  tiles, metric, heading, section, table, choose, bar, keyed} from './format.js';

const current = item => ['current','partial'].includes(item.state) ? item.data : null;
const progress = (value, total, unit) => `${num(value)} / ${num(total)} ${unit}`;
const role = n => n.role === 'nodev' ? 'GPU 主机 · nodev' : 'TachyKVBox';
const owner = (n,gpu,instances) => instances.find(i=>i.allocations.some(r=>r.node===n.id && r.cards.includes(gpu)));
const precision = model => model.precision || '精度待定';
const open = (key,text) => `<a class="link" href="#${key}">${esc(text)}${icon('arrow',15)}</a>`;
const warn = text => `<span class="amber">${esc(text)}</span>`;
const hint = text => `<span class="muted">${esc(text)}</span>`;
const primary = (text,page) => jump(text,page,'btn primary');
const noService = `尚未登记 vLLM 实例。${open('config','配置实例与物理卡')}`;
const lack = {
  no_instances:'先登记实例', incomplete:'等待完整的引擎窗口', unaligned:'时间窗不同，按实例查看',
  mixed_models:'不同模型，按实例查看', over_limit:'总计超出范围',
};

export function controls(services) {
  const titles = {'tachy-console':'Console',loom:'Loom','warp-provider':'Warp','tachy-infer':'Infer'};
  return `<div class="control-title">本机控制服务</div>` + services.map(s=>
    `<div class="control-row" title="${label(s.state)}">
      <i class="dot ${s.state==='responding'?'ok':'warn'}"></i>${titles[s.service]}
      <span class="sr">${label(s.state)}</span><small>${s.port}</small></div>`).join('') +
    `<p>仅检查健康接口</p>`;
}

function slots(node, host, instances) {
  const gpus = current(host)?.gpus;
  return `<div class="slots" aria-label="${node.id} 的规划卡位">` +
    Array.from({length:node.gpu_count}, (_,id)=>{
      const gpu = gpus?.find(r=>r.index===id);
      const alloc = owner(node,id,instances);
      const tip = `GPU ${id} · ${alloc?.id || '未分配'} · ${gpu?`显存 ${num(gpu.used_mib)} / ${num(gpu.total_mib)} MiB`:'待观测'}`;
      return `<span title="${esc(tip)}" aria-label="${esc(tip)}" class="slot ${gpu?'seen':''} ${alloc?'assigned':''}">${id}</span>`;
    }).join('') + '</div>';
}

function topology({plan,observations:o}) {
  const side = (nodes,isGpu) => nodes.map(node=>{
    const r = keyed(o.hosts,node.id);
    const host = current(r.host), stats = current(r.pool)?.stats;
    const detail = isGpu ? `${node.gpu_count} 卡 · nodev` : 'TachyKVBox';
    return `<a class="machine ${isGpu?'compute':'storage'}" href="#nodes/${node.id}">
        <div class="device">${icon(isGpu?'gpu':'box',20)}<div><b>${node.id}</b><small>${detail}</small></div></div>
        ${isGpu ? slots(node,r.host,plan.instances) :
        `<div class="box-status">${stats?`${stats.ndev} 个设备`:'待核对存储'}</div>`}
        <div class="signal" title="主机观测 · ${label(r.host.reason || r.host.state)}">
          <i class="dot ${r.host.state==='current'?'ok':host?'warn':''}"></i></div>
      </a>`;
  }).join('');
  const gpu=plan.nodes.filter(n=>n.role==='nodev'), boxes=plan.nodes.filter(n=>n.role==='kvbox');
  const ring=data(o.domain)?.ring;
  const visual=`<div class="map">
    <div class="group left">${side(gpu,true) || hint('无 GPU 主机')}</div>
    <a class="bus" href="#data-layer">${icon('domain',25)}<b>${plan.domain}</b><small>KV 共享域</small>
      ${badge(ring?label(ring):'规划中',ring==='consistent'?'ok':ring==='mismatch'?'bad':'info')}</a>
    <div class="group right">${side(boxes,false) || hint('无 KVBox')}</div></div>
    <div class="legend"><span><i class="slot"></i>规划卡位</span>
      <span><i class="slot assigned"></i>已分配</span><span><i class="slot seen"></i>已观测</span>
      <span>虚线表示规划成员关系</span></div>`;
  return section('集群拓扑',visual,open('nodes','主机明细'),'','topology');
}

function tasks(s) {
  const {totals:t, observations:o} = s, c=o.counts;
  const rows=[
    ['主机内存',c.hosts_with_ram,t.hosts,'nodes'],['GPU 设备',c.visible_gpus,t.gpus,'gpus'],
    ['KV 节点统计',c.pools,t.hosts,'data-layer'],['共享域环核验',data(o.domain)?.ring==='consistent'?1:0,1,'data-layer'],
    ['vLLM 窗口',c.observed_instances,t.instances,'performance'],
  ];
  return section('接入进度',`<div class="steps">${rows.map(([title,n,m,key])=>
    `<a href="#${key}"><span>${title}</span><b>${m ? progress(n,m,'') : '未配置'}</b>
      ${m ? bar(n,m,title) : '<span class="track"></span>'}</a>`).join('')}</div>`,
    open('sources','采集命令'),'按最近 60 秒的有效观测统计。环核验只说明本次采样的成员顺序。');
}

function modelTable(s) {
  const {plan,observations:o}=s;
  return table(['拟测模型','目标精度','权重体积','规划实例','物理卡','引擎窗口'],plan.models.map(m=>{
    const items = plan.instances.filter(i=>i.model===m.id);
    const live = items.filter(i=>data(keyed(o.engines,i.id).live));
    return [`<b>${m.id}</b>`,precision(m),m.weights_bytes?gib(m.weights_bytes):hint('待核对'),
      items.length?items.map(i=>jump(i.id,'deployments/'+i.id)).join(' · '):hint('未分配'),
      items.length?num(items.reduce((n,i)=>n+i.tp*i.pp,0)):'—',
      live.length ? badge(`${live.length} 个有观测`,'ok') : badge('无观测')];
  }),'请在清单中登记拟测模型。');
}

export function overview(s) {
  const {totals:t, observations:o}=s,c=o.counts;
  const live=o.engines.map(r=>data(r.live)).filter(Boolean);
  const latency=live.filter(d=>d.metrics.ttft_ms[1]!==null);
  const highest=latency.sort((a,b)=>b.metrics.ttft_ms[1]-a.metrics.ttft_ms[1])[0];
  const title=c.observed_instances?'按清单与观测来源核对资源和产出':'规划已载入，等待节点和推理服务上报';
  return heading('集群概览',title,primary('接入数据','sources')) +
    tiles(metric('物理主机',num(t.hosts),'台',`${t.nodev} 台 GPU 主机 · ${t.kvbox} 台 KVBox`,'hosts'),
      metric('规划 GPU',num(t.gpus),'张',`标称显存 ${num(t.nominal_gb)} GB`,'gpu'),
      metric('输出吞吐',num(c.output_tps,3),'token/s',c.state==='current'?
        `${c.observed_instances} 个引擎 · 同窗 ${num(c.elapsed_ms/1000,3)} s`:lack[c.state],'performance'),
      metric(latency.length>1?'实例最高 TTFT P95':'TTFT · P95',num(highest?.metrics.ttft_ms[1],3),'ms',
        highest?`${highest.instance} · 直方图估计`:'等待首词元时延样本','clock'))+
    `<div class="split">${topology(s)}${tasks(s)}</div>`+
    engines(s)+section('模型与服务',modelTable(s),open('deployments','查看全部'),
      '配置目标与实测值分列。物理 GPU 主机兼任易失的 DRAM 缓存节点，只计一次。');
}

export function hosts(s,id) {
  const {plan,observations:o}=s;
  const node=id?keyed(plan.nodes,id):plan.nodes[0];
  if(!node) return missing('计算节点','nodes');
  const selected=keyed(o.hosts,node.id);
  const value=current(selected.host);
  const rows=plan.nodes.map(n=>{
    const r=keyed(o.hosts,n.id), obs=current(r.host);
    return [jump(n.id,'nodes/'+n.id),role(n),state(r.host),
      obs?.ram?`${gib(obs.ram.available_bytes)} / ${gib(obs.ram.total_bytes)}`:'—',
      n.gpu_count ? `${num(obs?.gpus?.length)} / ${n.gpu_count}` : '—',
      state(r.pool,'有快照'), stamp(r.host) || '—'];
  });
  let detail;
  if(node.role==='nodev') {
    detail=`<div class="caption">${node.gpu_model} · 每卡标称 ${node.gpu_gb} GB
      ${state(selected.host)}${stamp(selected.host)}</div>`+
      table(['卡号','规划实例','驱动报告的型号','已用 / 总显存 · MiB','GPU 利用率','温度'],Array.from({length:node.gpu_count},(_,index)=>{
        const card=value?.gpus?.find(g=>g.index===index);
        const instance=owner(node,index,plan.instances);
        return [`GPU ${index}`,instance?jump(instance.id,'deployments/'+instance.id):hint('未分配'),card?.name||'—',
          card?`<div class="capacity">${num(card.used_mib)} / ${num(card.total_mib)}${bar(card.used_mib,card.total_mib,'显存')}</div>`:'—',
          pct(card?.utilization_pct,100),card?.temperature_c!=null?`${card.temperature_c} °C`:'—'];
      }));
  } else {
    const st=current(selected.pool)?.stats;
    detail=`<div class="caption">TachyKVBox · ${st?`检测到 ${st.ndev} 个设备与 ${st.shards} 个分片`:'等待存储统计'}
      ${state(selected.pool)}${open('data-layer','KV 池明细')}</div>`;
  }
  return heading('计算节点','物理主机按标识去重。点击节点查看卡位与内存。',primary('接入主机','sources/n/'+node.id))+
    section('节点清单',table(['主机','角色','主机观测','可用 / 总 DRAM','可见 / 规划卡','KV 统计','主机采样时间'],rows))+
    section(node.id+' · 设备明细',detail,choose('host-choice','主机',plan.nodes,node.id),
      '主机内存独立于 GPU 显存。未检测到的卡保留空值，实际型号与规划标签不同时请核对实机。')+cellHost(s,node.id);
}

function ringBudget(s) {
  const b=s.connector_budget;
  if (!b) return '';
  const a=b.assigned;
  const costs=[
    ['调度进程 · 主存注册',gib(b.per_scheduler_host_bytes),num(a?.schedulers),gib(a?.host_bytes)],
    ['工作进程 · 中转显存',gib(b.per_worker_gpu_bytes),num(a?.workers),gib(a?.gpu_bytes)],
  ];
  const context=a?`每成员 ${num(a.sessions_per_member)} 条会话 · 全环 ${num(a.sessions)} 条`:'未分配实例，仅列单位开销';
  return section('Connector 资源估算',table(['缓冲用途','每进程','规划进程数','分配合计'],costs),
    badge('规划估算','info'),
    `<b>${context}</b>。按 TachyKV 68dddbf4 的六成员环计算，每实例一个调度进程，每卡一个工作进程。零权重成员仍建通道。请另核调度进程所在主机的锁页额度、nodev 池、模型与系统余量，以及分片并发与管理会话。这里不计辅助缓冲，不代表实际占用或可启动性。`,'ring-budget');
}

export function domain(s) {
  const {plan,totals:t,observations:o}=s, ring=data(o.domain)?.ring;
  const rows=plan.nodes.map(n=>{
    const item=keyed(o.hosts,n.id).pool, st=current(item)?.stats;
    return [jump(n.id,'nodes/'+n.id),n.role==='nodev'?'DRAM · nodev':'TachyKVBox',
      n.weight||warn('0 · 排水'),n.pool_gib?num(n.pool_gib)+' GiB':'—',state(item,'有快照'),
      st ? `${st.ndev} / ${st.shards}` : '—',
      st ? `<div class="capacity">${num(st.pool_used)} / ${num(st.pool_slots)}${bar(st.pool_used,st.pool_slots,'池槽位')}</div>`:'—',
      stamp(item)||'—'];
  });
  const detail=plan.nodes.map(n=>{
    const st=current(keyed(o.hosts,n.id).pool)?.stats;
    return [n.id,...['puts','gets','hits','misses','pool_hit','evictions'].map(k=>num(st?.[k])),
      st?.io_failures==null?'—':st.io_failures?badge('有记录','warn'):'未见'];
  });
  return heading('Data Layer · KV 共享域',`${plan.domain} · 代次 ${plan.generation} · 成员仅代表规划`,primary('核验共享域','sources/domain'))+
    tiles(metric('规划成员',t.hosts,'台',`${t.nodev} 个 nodev · ${t.kvbox} 台 KVBox`,'domain'),
      metric('池统计快照',o.counts.pools,'份','角色与设备数相符','clock'),
      metric('成员环',`<span class="word">${ring?label(ring):label(o.domain.state)}</span>`,'',
        stamp(o.domain)||'等待 LOAD 采样','box'),
      metric('外部复用','<span class="word">未放行</span>','','仅做核验，不发起传输','sources'))+
    cellDomain(s)+section('共享域成员',table(['主机','存储角色','权重','主机池预算','统计','设备 / 分片','占用 / 总槽位','采样时间'],rows),
      open('config','导出公共清单'),
      'nodev 的设备数应为 0，重启或驱逐后缓存可能丢失。池槽位与字节数不能换算，配置和快照都不能证明某个前缀仍驻留。')+
    ringBudget(s)+budgets(s)+section('TachyKV 存储计数',table(['主机','写入','读取','索引命中','索引未命中','DRAM 池命中','池驱逐','I/O 失败'],detail),'',
      '来自 sidecar 统计快照，分片计数可能回绕。I/O 失败取自 v14 的全局计数。请求和外部前缀命中请到推理观测中查看。');
}

function modelChecks(s,model) {
  const features = {compressed_kv:'压缩 KV',shared_kv:'共享 KV',sliding_window:'滑动窗口',
    latent_kv:'潜在 KV',sparse_index:'稀疏索引',linear_attention:'线性注意力',multimodal:'多模态'};
  const rows=s.plan.models.filter(m=>!model||m.id===model).map(m=>{
    const r=keyed(s.observations.models,m.id).config, a=r.data;
    const mismatch=m.precision && a && ((a.config_dtype && m.precision!==a.config_dtype)
      || (a.quantized && ['FP16','BF16','FP32'].includes(m.precision)));
    const dtype=a ? (a.config_dtype || '未知') + (a.quantized ? ' · 有量化配置' : a.quantized===false?' · 无量化配置':' · 量化未知') : '—';
    const bytes=a?.weights_bytes;
    return [jump(m.id,'sources/m/'+m.id),mismatch?warn(dtype):dtype,
      num(a?.layers),bytes&&m.weights_bytes&&bytes!==m.weights_bytes?warn(gib(bytes)+' · 不符'):gib(bytes),
      a?.features.map(k=>features[k]).join(' · ')||'—',
      !a?state(r):a.features.length?badge('需专门核验','warn'):badge('待注册核验'),stamp(r)||'—'];
  });
  return section('模型配置核验',table(['模型','配置声明','层数','索引权重','布局特征','KV 接入','检查时间'],rows),'',
    '本代静态检查仅读取本地配置。高亮的精度与目标不一致或有量化配置。权重索引不能推算运行显存。未核验实际张量、精度和布局前，不放行外部复用。');
}

function missing(name,url) {
  return heading(name,'所选对象不属于当前清单。请按当前代次重新选择。',primary('重新选择',url));
}

export function services(s,key) {
  const [id,part,rank,...rest]=key.split('/');
  if(part && (part!=='rank'||rest.length||!/^(?:0|[1-9][0-9]?)$/.test(rank||''))) return missing('部署与 Profile','deployments');
  const {plan,observations:o}=s;
  const item=id?keyed(plan.instances,id):plan.instances[0];
  if((id && !item) || (part && (!item || +rank>=item.tp*item.pp))) return missing('部署与 Profile','deployments');
  const render=plan.instances.map(i=>{
    const obs=keyed(o.engines,i.id);
    return [jump(i.id,'deployments/'+i.id),i.model,`${i.tp} × ${i.pp}`,
      `${i.node} · 引擎 ${i.engine}`,i.allocations.map(a=>jump(a.node,'nodes/'+a.node)+` × ${a.cards.length}`).join(' · '),
      state(obs.live),state(obs.connector,'有预检')];
  });
  let page=heading('部署与 Profile','按服务登记物理卡分配。仅凭规划和进程信息无法确认模型已加载。',primary('准备部署计划','studio'))+
    section('vLLM 实例',table(['实例','模型','TP × PP','观测入口','物理卡分配','引擎窗口','Connector'],render,noService));
  if (!item) return page+cellInstance(s,null)+section('待配置模型',modelTable(s),open('models','模型仓库'),
    '先登记模型、目标精度和物理卡。在计划工作台选择布局，应用清单后可逐个核验部署 Profile。')+modelChecks(s);
  const obs=keyed(o.engines,item.id), probe=data(obs.connector), result=data(obs.candidate);
  const rows=item.allocations.map(a=>{
    const node=keyed(plan.nodes,a.node), host=current(keyed(o.hosts,a.node).host);
    const caps=a.cards.map(id=>host?.gpus?.find(g=>g.index===id));
    const available=caps.every(Boolean)?caps.reduce((n,g)=>n+g.total_mib-g.used_mib,0):null;
    return [jump(node.id,'nodes/'+node.id),a.cards.join(', '),num(node.gpu_gb*a.cards.length)+' GB',
      available===null?'—':num(available)+' MiB'];
  });
  return page + profile(s,item) + cellInstance(s,item) + section(`${item.id} · 分配明细`,
    table(['主机','物理卡号','标称显存','观测时未用显存'],rows),open('performance/'+item.id,'查看性能'),
    '未用显存包含波动，不代表可分配 KV 预算。TP 为张量并行度，PP 为流水线并行度。','allocation-detail')+
    modelChecks(s,item.model)+section('TachyConnector · 接入核验',`<div class="pair">
      <div><h3>启动前检查 ${state(obs.connector,'已检查')}</h3>
        <dl><dt>vLLM V1</dt><dd>${probe?probe.vllm==='missing'?'未安装':label(probe.vllm):'—'}</dd>
        <dt>TachyKV SDK</dt><dd>${probe?label(probe.sdk):'—'}</dd><dt>采样时间</dt><dd>${time(obs.connector.timestamp)}</dd></dl>
      </div>
      <div><h3>前缀核对 ${state(obs.candidate,'单次采样')}</h3>
        <dl><dt>新增候选上限</dt><dd>${num(result?.candidate_tokens)} token</dd>
        <dt>回调在界内</dt><dd>${result?.within_bound==null?'—':result.within_bound?'是':warn('否，停止复用')}</dd>
        <dt>外部复用</dt><dd>未放行</dd></dl></div></div>`,
      open('sources/i/'+item.id,'接入检查'), '连续前缀的候选上限不能作为缓存命中量。预检不覆盖真实传输、数值一致性和故障回退。');
}

function quantiles(m) {
  const axes=['ttft_ms','tpot_ms'];
  if(m?.queue_ms) axes.push('queue_ms');
  return `<div class="pair ${axes.length>2?'with-queue':''}">`+axes.map((key,i)=>{
    const values=m?.[key] || [null,null,null];
    const high=Math.max(...values.filter(Number.isFinite),0);
    return `<div><h3>${['首词元时延 · TTFT','每输出词元耗时 · TPOT','请求排队耗时'][i]}</h3>
      ${values.map((v,k)=>`<div class="quantile"><span>P${[50,95,99][k]}</span>
        ${Number.isFinite(v)?bar(v,high||1,'毫秒'):'<span class="track"></span>'}
        <b>${ms(v)}</b></div>`).join('')}</div>`;
  }).join('')+'</div>';
}

function trend(rows,field,caption) {
  const values=rows.map(d=>field==='output_tps'?d.metrics.output_tps:d.metrics.ttft_ms[1]);
  const points=values.filter(Number.isFinite);
  if (points.length<2) return `<div><h3>${caption}</h3><p class="quiet">等待两个有效时间窗</p></div>`;
  const first=rows[0].end_ms, last=rows.at(-1).end_ms;
  const peak=Math.max(...points);
  const dots=[];
  const path=values.map((v,i)=>{
    if (!Number.isFinite(v)) return '';
    const move=i===0 || !Number.isFinite(values[i-1]) || rows[i].start_ms>rows[i-1].end_ms+100;
    const x=3+(rows[i].end_ms-first)/(last-first)*394, y=84-(v/(peak||1))*76;
    dots.push(`<circle cx="${x}" cy="${y}" r="2.3" fill="currentColor">
      <title>${time(rows[i].end_ms,true)} · ${num(v,3)}</title></circle>`);
    return `${move?'M':'L'}${x},${y}`;
  }).join(' ');
  return `<div><h3>${caption}<small>峰值 ${num(peak,3)}</small></h3>
    <svg class="chart" viewBox="0 0 400 88" preserveAspectRatio="none" role="img" aria-label="${caption}">
      <path d="M0 8H400 M0 47H400 M0 86H400" stroke="#e2e6ee" stroke-dasharray="3 3"/>
      <path d="${path}" stroke="currentColor" stroke-width="2.2" fill="none" vector-effect="non-scaling-stroke"/>${dots.join('')}
    </svg><div class="range"><span>${time(first,true)}</span><span>${time(last,true)}</span></div></div>`;
}

const clock = t => Number.isFinite(t) ? time(t,true)+'.'+String(t%1000).padStart(3,'0') : '—';

function engines(s) {
  if (s.plan.instances.length < 2) return '';
  const items = s.plan.instances.map(i=>{
    const live=keyed(s.observations.engines,i.id).live;
    return {i,live,m:data(live)?.metrics};
  });
  const peak=Math.max(0,...items.map(row=>row.m?.output_tps||0));
  const rows=items.map(({i,live,m})=>{
    const record=data(live);
    const window=record?`${clock(record.start_ms)} – ${clock(record.end_ms)}`:state(live);
    const throughput=m?`<div class="capacity">${num(m.output_tps,3)}${bar(m.output_tps,peak||1,'相对最高实例的输出 TPS')}</div>`:'—';
    return [jump(i.id,'performance/'+i.id),i.model,jump(i.node,'nodes/'+i.node),throughput,
      num(m?.tps_per_gpu,3),ms(m?.ttft_ms[1]),ms(m?.tpot_ms[1]),ms(m?.queue_ms?.[1]),num(m?.waiting),window];
  });
  const c=s.observations.counts;
  const total=c.state==='current'?`同窗合计 ${num(c.output_tps,3)} token/s`:lack[c.state];
  return section('实例对照',table(['实例','模型','采集主机','输出 TPS','每卡 TPS','TTFT P95','TPOT P95','排队 P95','等待请求','本机时间窗'],rows),
    hint(total),'各行取自己的最新窗口。只有全部实例同模型、同起止毫秒且独占物理卡时才汇总。选择实例查看时延分布和历史压测。','engines');
}

const triplet = values => values ? values.map(v=>num(v,3)).join(' / ') : '—';

function historical(obs) {
  const history=[['baseline','基线 · 客户端'],['bench','对照 · 客户端'],['offline','离线 · 引擎']];
  const rows=history.map(([key,title])=>{
    const item=obs[key], record=item.data, m=record?.metrics;
    return [title,state(item),time(item.timestamp),record?num((record.end_ms-record.start_ms)/1000,3):'—',
      num(m?.requests)+' / '+num(m?.failed),num(m?.output_tokens),num(m?.output_tps,3),
      triplet(m?.ttft_ms),triplet(m?.tpot_ms)];
  });
  const summary=section('历史对照',table(['来源','状态','结束时间','时长 · s','完成 / 失败','输出词元','TPS','TTFT · ms','TPOT · ms'],rows),
    hint('时延按 P50 / P95 / P99 排列'),
    '客户端来自 vLLM bench serve。缺少分位时留空。离线引擎窗口单列，不计入实时吞吐。');
  if (!history.some(([key])=>obs[key].data?.metrics.client)) return summary;
  const clients=history.slice(0,2).map(([key,title])=>{
    const record=obs[key].data, m=record?.metrics, c=m?.client;
    const ok=c?.qualified_requests;
    const count=Number.isFinite(m?.failed)?m.requests+m.failed:null;
    const rate=Number.isFinite(ok)?ok*1000/(record.end_ms-record.start_ms):null;
    return [title,c?.request_rate==='inf'?'不限速':num(c?.request_rate,3),num(c?.max_concurrency),
      num(c?.input_tokens),num(ok)+' / '+num(count),pct(ok,count),num(rate,3)];
  });
  return summary+section('客户端达标情况',table(['来源','目标 req/s','并发上限','输入词元','达标 / 全部','达标率','达标 req/s'],clients),'',
    '按压测端指定的门槛统计，全部包含失败请求。未提供达标请求率时不从分位数推断。比较前请核对门槛、版本、负载、输入输出长度、前缀复用、并发与预热条件。');
}

export function performancePage(s,id,history) {
  const {plan,observations:o}=s;
  const item=id?keyed(plan.instances,id):plan.instances[0];
  if(id && !item) return missing('TTFT 与吞吐','performance');
  const header=heading('TTFT 与吞吐','查看单个引擎的时延与输出，区分客户端测量和服务端估计。',
    item ? choose('engine-choice','实例',plan.instances,item.id) : primary('准备部署计划','studio'));
  if (!item) return header+`<div class="strip"><span>${noService}</span>${open('sources','查看接入要求')}</div>`+
    profiles(s)+measurement(s,null)+section('核对采集范围',table(['来源','采集内容','用于核对'],[
      [jump('引擎窗口','scheduling'),'单实例两帧的计数与直方图增量','输出与每卡 TPS、排队、TTFT 和 TPOT 分位'],
      [jump('客户端基线','analytics/baseline'),'原生 vLLM 压测结果','按实际完成和失败总数核对达标请求'],
      [jump('客户端对照','analytics/bench'),'同一负载下的独立摘要','在相同服务目标下复核请求达标率与吞吐'],
    ]),'','客户验收、引擎输出和模型规划分开记录。页面不发起测量。');
  const obs=keyed(o.engines,item.id), live=data(obs.live),m=live?.metrics;
  const series=history.get(item.id)||[];
  const info=live?`${time(live.start_ms,true)} 至 ${time(live.end_ms,true)} · ${num((live.end_ms-live.start_ms)/1000,3)} s`:'等待指标窗口';
  const cards=item.tp*item.pp;
  return header+`<div class="strip"><b>${item.model}</b>${state(obs.live,'引擎窗口')}<span>${info}</span>
      ${open('sources/i/'+item.id,'采集命令')}</div>`+
    tiles(metric('输出吞吐',num(m?.output_tps,3),'token/s',`每卡 ${num(m?.tps_per_gpu,3)} · ${cards} 张卡`,'performance'),
      metric('TTFT · P95',num(m?.ttft_ms[1],3),'ms','引擎直方图估计','clock'),
      metric('TPOT · P95',num(m?.tpot_ms[1],3),'ms','引擎直方图估计','clock'),
      metric('排队请求',num(m?.waiting),'个',`正在处理 ${num(m?.running)} 个`,'services'))+
    section('时延分布',quantiles(m),stamp(obs.live),
      '分位按时间窗内直方图增量插值。无界尾桶和缺失样本留空。不同实例的分位数不能求平均。')+
    (series.length>=2?section('近期趋势',`<div class="pair">${trend(series,'output_tps','输出 · token/s')}
      ${trend(series,'ttft_ms','TTFT P95 · ms')}</div>`,hint('本页最近 30 个采样窗'),'中间缺少采样时折线断开。刷新页面后重新记录。'):'')+
    section('吞吐与缓存',table(['输出词元','完成 / 失败','GPU KV 使用率','本地前缀命中 / 查询','外部前缀命中 / 查询'],
      [[num(m?.output_tokens),num(m?.requests)+' / '+num(m?.failed),pct(m?.kv_usage,1),
        ...['prefix','external'].map(k=>{
          const h=m?.[k+'_hits'],q=m?.[k+'_queries'];
          return `${num(h)} / ${num(q)}　${pct(h,q)}`;
        })]]),'','TPS 用生成词元增量除以窗口秒数。前缀按词元计数，分母为零时比例留空。外部命中不能归因于指定的 KV 节点。')+
    traceList(s,item)+profiles(s)+engines(s)+historical(obs)+measurement(s,item);
}
