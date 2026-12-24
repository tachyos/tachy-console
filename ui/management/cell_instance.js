import {badge,esc,jump,num,table} from './format.js';
import {box,chip,chips,count,detail,facts,group,note,present,rowFor,short,unavailable,why} from './cell_common.js';
import {connectionPlans} from './cell_members.js';

const state={active:'已激活',prepared:'已准备',reserved:'已预留',fenced:'已隔离',released:'已释放',
  commit:'已提交',abort:'已撤销',pending:'等待决定'};
const adapter={observed:'已观测',unsupported:'不支持',cold_only:'仅本地计算',diagnostic:'仅诊断',unchecked:'未检查'};

function ranges(indices) {
  const segments=[];
  for(const n of indices) {
    const last=segments.at(-1);
    if(last && last.end===n-1) last.end=n;
    else segments.push({start:n,end:n});
  }
  return segments.map(r=>r.start===r.end?String(r.start):r.start+'–'+r.end).join('、');
}

function stages(layout) {
  if(!layout) return note('等待匹配模型的必要状态清单。');
  const alias=layout.aliases.map(a=>note(`${group(a.group)} 由第 ${a.owner} 层产生，第 ${ranges(a.consumers)} 层复用。同一物理状态只计一次。`)).join('');
  const items=layout.stages.map((p,index)=>{
    const ranks=layout.ranks.filter(r=>r.pp===index);
    const label=`PP ${index}　层 ${p.start}–${p.end-1}　·　rank ${ranges(ranks.map(r=>r.rank))}`;
    return detail('stage-'+layout.model+'-'+index,`<b>${label}</b> ${badge(p.groups.length+' 个必要组')}`,
      `<div class="ce-groups">${p.groups.map(g=>`<div><span><b>${group(g.group)}</b>
        <small>${g.checkpoint?'恢复点':'连续范围'}${g.tail_tokens?' · 尾部 '+num(g.tail_tokens)+' 个词元':''}</small></span>
        <span title="从零起算的层编号">${ranges(g.layers)}</span></div>`).join('')}</div>`,index===0);
  });
  return items.join('')+alias;
}

export function requirements(s,model) {
  if (!present(s)) return '';
  const m=s.cell.models.find(v=>v.model===model);
  if(!m?.outline) return '';
  const intro={
    'GLM-5.3-Flash':'恢复点要在所有递归和卷积状态间取交集，再核对稀疏索引与尺度。',
    'DeepSeek-V4.1-Flash':'逐层核对压缩状态、滑窗与历史。近似重放单独验证。',
    'GLM-5.3':m.precision==='FP16'?'严格 FP16 同时核对权重、计算和 KV。仅支持 BF16 的候选后端不满足该要求。':'权重、计算和 KV 精度分别核对。',
  }[m.model];
  return box(m.model+' · 必要状态',note(intro)+stages(m.outline),
    badge('参考结构 · '+m.layers+' 层','info'),
    '这里用 TP8 单段展示依赖关系。实际的并行切分、制品与加载结果见 '+jump('部署与 Profile','deployments')+'。层号和 rank 从 0 开始。');
}

function sessions(rows) {
  return table(['成员','端口','分片','客户端已报在服','服务端核对','最后观测'],rows.map(r=>[
    jump(r.node,'nodes/'+r.node),num(r.port),num(r.shard),r.reported?'已报':'—',chip(r.reason,'数量相容'),short(r.at)]));
}

function workers(view) {
  const sch=view.scheduler;
  const instances=detail('scheduler-'+view.instance,`<strong>调度进程</strong>　${esc(sch.node)}
    ${chip(sch.reason,'进程匹配')} ${short(sch.at)}`,sessions(sch.links));
  const rows=view.workers.map(w=>{
    const p=w.position;
    const n=w.links.filter(l=>!l.reason).length;
    const reported=w.links.filter(l=>l.reported).length;
    const reason=w.groups.find(g=>g.reason);
    const problem=reason && (w.reason==='target_missing'||w.reason==='group_count')
      ?badge(group(reason.group)+' · '+why(reason.reason),'warn'):chip(w.reason,'已登记');
    const tag=!w.at?'未采集':`上报 ${reported} / ${w.links.length} · 相容 ${n}`;
    const line=`<span class="ce-worker"><b>rank ${w.rank}</b><span>${esc(w.node)} · GPU ${w.card}</span>
      <span>${p?`TP ${p.tp} · PP ${p.pp} · EP ${p.ep} · DP ${p.dp}`:'位置待核'}</span>
      <span>${tag}</span>${problem}${short(w.at)}</span>`;
    const groups=table(['状态组','分配代次','注册代次','容量 · B','登记核对','最后观测','有效期至'],
      w.groups.map(g=>[group(g.group),num(g.allocation),num(g.registration),num(g.capacity),
         chip(g.reason,'有效'),short(g.at),short(g.expires_ms)]),'模型的必要组尚不明确。');
    return detail('worker-'+view.instance+'-'+w.rank,line,groups+sessions(w.links));
  });
  return instances+rows.join('');
}

function decision(v) {
  const d=v.decision;
  if(!d) return note('尚未收到 Loom 的整组部署记录。缺少单个必要节点也会影响整个实例。');
  const rows=d.participants.map(p=>[jump(p.node,'nodes/'+p.node),state[p.phase]||'—',chip(p.reason,'已核对'),short(p.at)]);
  return detail('decision-'+v.instance,`<b>整组部署</b> ${badge(state[d.decision],d.decision==='commit'?'info':'warn')}
    <span>任期 ${num(d.term)} · 部署 ${num(d.deployment)} · 尝试 ${num(d.attempt)}</span>${short(d.at)}`,
    facts([['空闲槽位',num(d.slots_free)],['部署有效期至',short(d.expires_ms)],['许可有效期至',short(d.grant_until_ms)]])+
    table(['参与节点','阶段','进程核对','最后观测'],rows),d.participants.some(p=>p.reason));
}

const differences={expired:'已失效',deployment:'部署代次',model:'模型',revision:'模型修订',
  tokenizer:'分词器',plan:'推理计划',layout:'布局标识',backend:'后端或后端版本',precision:'精度',
  parallelism:'并行布局',stages:'分层边界',page:'页长',index:'稀疏索引',execution:'执行方式',incompatible:'不满足模型约束'};

function launch(v) {
  const a=v.requirements,r=v.runtime;
  if(!a) return note('等待独立的批准布局。仅凭引擎自报的版本，无法核实制品和并行切分。');
  const diff=a.differences;
  const list=diff?.map(k=>badge(differences[k]||'待核对','warn')).join(' ');
  const invalid=v.diagnosis.reasons.some(s=>s.startsWith('requirements_'));
  const result=invalid?badge('请核对差异','warn'):diff?badge('两端一致','ok'):badge('等待引擎观测');
  const fields=[
    ['模型修订',l=>l.revision],['分词器',l=>l.tokenizer],['布局标识',l=>l.layout],
    ['权重 / 计算 / KV',l=>[l.weights,l.compute,l.kv].map(x=>x.toUpperCase()).join(' / ')],
    ['TP / PP / DP / EP',l=>[l.tp,l.pp,l.dp,l.ep].join(' / ')],
    ['分段右边界 · 不含',l=>l.layer_ends?.join('、')],['页长 · 词元',l=>num(l.page_tokens)],
    ['索引 Top K',l=>num(l.index_topk)]];
  return detail('required-'+v.instance,`<b>批准布局与实际装载</b> ${result} <span>部署 ${num(a.deployment)} · 有效期至 ${short(a.valid_until_ms)}</span>`,
    (list?note('差异项　'+list):'')+table(['检查项','批准布局','引擎报告'],
       fields.map(([name,value])=>[name,esc(value(a.expected)??'—'),r?esc(value(r)??'—'):'—']))+
    note('页面只显示制品标识的前 12 位。核对使用完整标识，成功后还需核实各卡加载、算子和数值。'),invalid);
}

export function cellInstance(s,item) {
  if (!present(s)) return unavailable(s);
  if (!item) return box('登记计算实例',note('先在'+jump('计划工作台','studio')+
    '指定模型、卡位和 TP / PP。登记后，逐节点核对整组决定，再逐 rank 检查连接与必要组。')+
    connectionPlans(s),jump('核对共享域','data-layer'));
  const v=rowFor(s,item.id);
  if(!v) return '';
  const d=v.diagnosis,r=v.runtime;
  const issues=[...new Set([...d.reasons,...d.warnings,...(r?.issues||[]),...(v.requirements?.issues||[])])];
  const access=facts([['本地计算条件',d.local_ready?badge('已核对','ok'):badge('待核对')],
    ['目标登记 · rank',r?count(d.registered,v.workers.length):'— / '+v.workers.length],
    ['逐成员会话',r?d.all_connected?badge('数量相容','ok'):badge('会话待核','warn'):'—'],
    ['外部复用',badge('未放行')]])+
    (issues.length?note(chips(issues.map(e=>chip(e)))):note('本次采样的连接与登记条件已核对。实际是否使用外部状态，须查框架回调。'))+
    decision(v)+launch(v);
  const model=r?facts([['权重 / 计算 / KV',[r.weights,r.compute,r.kv].map(v=>esc(v.toUpperCase())).join(' / ')],
    ['后端',r.backend==='flash_infer_sm120_v035'?'FlashInfer · SM120 · 0.35':'其他后端'],
    ['并行布局',`TP ${r.tp} · PP ${r.pp} · DP ${r.dp} · EP ${r.ep}`],['连接器',adapter[r.connector]||'—']])+
    note(`制品修订 ${esc(r.revision||'—')} · 页长 ${num(r.page_tokens)} · ${r.exact?'精确路径':'近似路径'} · 采集于 ${short(r.at)}`):'';
  return box(item.id+' · 整组与接入',access,jump('共享域矩阵','data-layer'),
    '调度进程和所有工作进程分别核对。储池失联时，已获准的本地计算条件单独显示。')+
    box('调度进程与工作进程',workers(v),jump('检查采集来源','sources/cell'),
       '逐行展开，检查负责的卡位、成员分片和必要状态。连接成功不能代替目标注册。')+
    box('推理布局与必要状态',model+stages(v.layout),
        badge(v.layout_source==='approved'?'批准布局':v.layout_source==='runtime'?'引擎报告':'按清单推算','info'),
        '层号从 0 起算，PP 分段先列批准布局，和实际切分的差异见上方。计划值不证明已加载或兼容。');
}
