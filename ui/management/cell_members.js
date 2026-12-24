import {badge,esc,gib,jump,num,table} from './format.js';
import {box,chip,chips,count,detail,facts,group,note,present,short,unavailable,why} from './cell_common.js';

function room(n) {
  const state=n.agent?.state;
  const r=n.agent?.heartbeat;
  if (!r) return chip(state || 'agent_missing');
  return badge('心跳 '+num(r.sequence),'ok');
}

function shardView(n) {
  const rows=(n.member?.ports || []).flatMap(p=>p.shards.map(shard=>[
    num(p.port),num(shard.shard),num(shard.claims),num(shard.serving),num(shard.queued),num(shard.limit),
    chip(shard.reason,'数量相容')]));
  return table(['端口','分片','本 Cell 报告','服务中','排队','上限','两端核对'],rows,'未收到该成员的端口与分片记录。')+
    (rows.length?note('本 Cell 按调度进程和工作进程的同代连接分别计数。服务端还可能包含其他客户端。采样时间不同也可能造成差异。'):'');
}

function summaryNode(n) {
  const title=jump(n.node,'nodes/'+n.node);
  return `<div class="ce-member">
    <span>${title}<small>${n.expected_cards?'nodev':'KVBox'}</small></span>
    <div>${chip(n.reason,'在线')}</div>
    <small>${n.agent?room(n):'专用存储'}</small>
  </div>`;
}

function topology(s) {
  const {nodes,instances}=s.cell;
  const compute=nodes.filter(n=>n.agent);
  const boxes=nodes.filter(n=>!n.agent);
  const cards=compute.reduce((sum,n)=>sum+n.expected_cards,0);
  const racks=(title,summary,rows)=>rows.length?`<div class="ce-rack">
    <h3>${title} <small>${summary}</small></h3>
    <div class="ce-members">${rows.map(summaryNode).join('')}</div></div>`:'';
  const horizontal=compute.length===4 && boxes.length===2;
  return `<div class="ce-topology ${horizontal?'ce-six':''}">
    ${racks('计算 Cell',`${compute.length} 机 · 规划 ${num(cards)} 卡`,compute)}
    ${racks('TachyKVBox',`${boxes.length} 台`,boxes)}
    <div class="ce-bus"><span>KV 共享域 · ${esc(s.plan.domain)}</span>
      <span>${nodes.length} 个成员　${s.cell.ring?'顺序已核对':'顺序待核对'}</span></div>
  </div>`+(instances.length?'':note(
    '清单还没有计算实例。先'+jump('选择模型和布局','studio')+'，应用清单后，这里会按实例列出每个成员的连接情况。'));
}

function blockers(views) {
  const issues=[];
  for (const v of views) {
    if (!v.runtime || v.diagnosis.targets_ready) continue;
    const missing=v.workers.filter(w=>w.reason || w.links.some(l=>l.reason));
    const w=missing[0],g=w?.groups.find(t=>t.reason);
    const member=(w?.links || v.scheduler.links).find(l=>l.reason);
    const message=g && (!w.reason||['group_count','target_missing'].includes(w.reason))
      ?group(g.group)+' · '+why(g.reason)
      :w?.reason?why(w.reason):member?esc(member.node)+' · '+why(member.reason)
      :why(v.diagnosis.reasons[0] || v.diagnosis.warnings[0]);
    const name=`${v.instance}${w?' · rank '+w.rank:member?' · 调度进程':''}`;
    const other=missing.length>1?'　另有 '+(missing.length-1)+' 个 rank 待核对':'';
    const to='deployments/'+v.instance+(w?'/rank/'+w.rank:'');
    issues.push(`<div>${jump(name,to)}　${message}${other}</div>`);
  }
  return issues.length?`<div class="ce-alert" aria-label="接入缺项">${issues.join('')}</div>`:'';
}

function matrix(views) {
  if (!views.length) return '';
  const names=views[0].members.map(m=>m.node);
  return blockers(views)+`<div class="ce-matrix">${table(['实例 / 目标登记',...names],views.map(i=>[
    `<b>${jump(i.instance,'deployments/'+i.instance)}</b><small class="${i.runtime && i.diagnosis.registered<i.workers.length?'ce-gap':''}">登记 ${i.runtime?count(i.diagnosis.registered,i.workers.length):'— / '+i.workers.length}</small>`,
    ...i.members.map(m=>{
      const complete=m.scheduler && m.workers===i.workers.length;
      const unknown=!i.runtime || !Number.isFinite(m.reported_workers);
      const scheduler=m.scheduler?'调度已核':m.reported_scheduler?'调度已报':'调度待核';
      const reported=unknown?'—':'上报 '+count(m.reported_workers,i.workers.length);
      const verified=unknown?'未采集':'相容 '+num(m.workers)+' · '+scheduler;
      return `<a href="#deployments/${esc(i.instance)}" class="ce-cross ${unknown?'':complete?'is-ok':'is-warn'}"
        aria-label="${esc(i.instance)} × ${esc(m.node)} 查看 rank">
        <b>${reported}</b>
        <small>${verified}</small></a>`;
    })
  ]))}</div>`;
}

export function connectionPlans(s) {
  if (!s.cell?.scenarios) return '';
  const {scenarios,channels}=s.cell;
  const rows=scenarios.map(v=>[`${v.instances} 份 × TP${v.tp}${v.pp>1?' × PP'+v.pp:''}`,
    num(v.instances),num(v.workers),num(v.per_member),`<b>${num(v.sessions)}</b>`]);
  return detail('session-plan','部署方案与连接预算　'+badge('规划','info'),
    table(['布局','调度进程','工作进程','每成员连接','全域合计'],rows)+note(
      `六成员兼容路径按每卡另留 ${gib(channels.worker_device)} 中转显存，每个调度进程另留 ${gib(channels.scheduler_host)} 注册主存。写侧并发批量上限取 63 时，每个工作进程的主存高水位为 ${gib(channels.worker_host)}。`));
}

function readiness(s) {
  const r=s.readiness;
  if (!r) return note('尚未生成 Cell 就绪摘要。请从接入证据查看来源。');
  const reasons=(r.reasons||[]).map(why).join(' · ')||'没有阻断原因';
  const state=r.state==='ready'?badge('证据齐备','ok'):badge('待接入','warn');
  return detail('readiness',`<b>CellReadinessSnapshot v1</b> ${state}`,
    facts([['摘要状态',r.state==='ready'?'可核对':'待核对'],['计划成员',num(r.counts?.planned_members)],['已观测成员',num(r.counts?.observed_members)],
      ['实例',num(r.counts?.instances)],['rank',num(r.counts?.ranks)],['请求',num(r.counts?.requests)]])+
    note(`范围 ${esc(r.scope||'—')} · 域 ${esc(r.domain||'—')} · 代次 ${num(r.generation)} · 来源修订 ${esc(r.source_revision||'未知')} · 有效至 ${short(r.expires_at_ms)}`)+
    note(`<b>未就绪原因</b> ${esc(reasons)}。未知项不会由演示数据填补。`));
}

function evidence(s) {
  const e=s.execution_evidence || s.observations?.evidence;
  if (!e) return detail('evidence','<b>execution.evidence</b> '+badge('未采集','warn'),
    note('尚未收到旁路证据文件。未知数据保持未知，不使用演示数据补齐。'));
  const state=e.state==='current'?badge('已核验','ok'):e.state==='partial'?badge('部分核验','warn'):
    e.state==='missing'?badge('未采集','warn'):badge('需复核','warn');
  const reasons=(e.reasons||[]).map(why).join(' · ')||'没有附加阻断原因';
  const rows=(e.events||[]).slice(0,64).map(v=>[
    esc(v.event_kind||'—'),esc(v.state||'—'),esc(v.source||'—'),esc(v.subject?.id||'—'),
    v.rank==null?'—':num(v.rank),v.tokens==null?'—':num(v.tokens),short(v.observed_at_ms)
  ]);
  return detail('evidence',`<b>execution.evidence 旁路</b> ${state}`,
    facts([['消息',num(e.messages)],['接纳',num(e.accepted_messages)],['事件',num(e.events?.length)],
      ['尝试',num(e.attempts?.length)],['来源',num(e.owners?.length)],['最后事件',short(e.last_event_ms)]])+
    (rows.length?table(['事件','状态','来源','目标','rank','tokens','观测时间'],rows):note('尚未收到可用于投影的事件。'))+
    note(`<b>复核</b> ${esc(reasons)}。此旁路只展示脱敏证据，不授予执行权，也不把 receive 推断为 consume。`)+
    note(`消息状态 ${esc(e.state||'unknown')} · 合同 ${esc(e.contract||'tachy.connector_exec.message')} · 过期事件 ${num(e.stale_events)} · 未来事件 ${num(e.future_events)}`));
}

export function cellDomain(s) {
  if (!present(s)) return unavailable(s);
  const {nodes,instances}=s.cell;
  const members=nodes.map(n=>detail('member-'+n.node,`<b>${esc(n.node)}</b> ${chip(n.reason,'在线')}
    <span>环序 ${num(n.member?.index)} · 启动代次 ${num(n.member?.epoch)}</span>
    ${short(n.member?.at)}`,shardView(n)));
  const label=nodes.some(n=>n.member)?`${nodes.filter(n=>!n.reason).length} / ${nodes.length} 已核对`:'等待成员观测';
  return box('共享域与计算实例',readiness(s)+evidence(s)+topology(s)+matrix(instances)+connectionPlans(s)+
    detail('shards','逐成员查看端口、分片与会话',members.join('')),
    chips([badge(label),jump('接入证据','sources/cell')]),
    '上报为身份和时间匹配的工作进程数。相容为其中通过分片在服数量核对的进程数，调度进程另列。相容为零时先查服务端计数，不能直接判定断连。目标登记见左列。');
}

const lifecycle={starting:'启动中',running:'运行中',draining:'停止接单',stopped:'已停止',failed:'失败',lost:'失联'};
const resource = v=>v.resource==='sessions'?num:gib;

function placement(b,id) {
  const t=b.topology;
  if(!t)return note('等待同一环境代次的节点拓扑。请分别检查 NUMA、显卡和端口归属。');
  const result=issues=>issues.length?chips(issues.map(k=>chip(k))):badge('匹配','ok');
  const nodes=t.nodes.map(n=>[num(n.numa),gib(n.total),gib(n.huge),num(n.online),result(n.issues)]);
  const rows=t.placements.map(p=>[p.card==null?'RNIC '+p.nic+' · 端口 '+p.port:'GPU '+p.card,
    num(p.expected),num(p.observed),p.active==null?'—':p.active?'已激活':'未激活',result(p.issues)]);
  return detail('topology-'+id,`<b>NUMA、显卡与网卡端口</b> ${short(b.topology_at)}`,
    table(['NUMA','主存总量','已配置巨页','在线逻辑 CPU','核对'],nodes)+
    table(['位置','计划 NUMA','实测 NUMA','端口状态','核对'],rows)+
    note('内存总量包含配置的巨页。这里核对物理归属和额度上限，实际进程绑核与可分配余量仍需现场核实。'),!t.matches);
}

function checks(b,id) {
  if (!b?.report) return note(why(b?.reason || b?.state)+'。请使用同一环境代次的核准额度、亲和关系与模型加载峰值。');
  const rows=b.report.checks.map(c=>{
    const where=c.card!=null?'GPU '+c.card:c.nic!=null?`RNIC ${c.nic} · 端口 ${c.port}`:'主机';
    const fmt=resource(c);
    return [num(c.numa),where,why(c.resource),fmt(c.available),fmt(c.needed),fmt(c.available-c.needed),
      c.fits?badge('预算内','ok'):badge('超限','bad')];
  });
  const limits=b.limits.map(c=>[c.card==null?'整机主存 · 普通内存与巨页':'GPU '+c.card+' · 显存',
    gib(c.measured),gib(c.approved),c.fits==null?badge('未采集'):c.fits?badge('额度可容纳','ok'):badge('超过物理容量','bad')]);
  return placement(b,id)+detail('physical-'+id,'按主机与单卡复核物理上限',
    table(['物理资源','实测总量','核准额度','核对'],limits)+
    note('整机容量只给出上限。各 NUMA、端口和锁页额度还需分别确认。已锁页内存只计入物理总量一次。'),
    b.state.startsWith('physical_'))+table(['NUMA','位置','资源','核准额度','峰值所需','余量','结果'],rows);
}

export function cellHost(s,id) {
  if (!present(s)) return '';
  const n=s.cell.nodes.find(r=>r.node===id);
  if (!n) return '';
  if (!n.agent) return box(id+' · 存储进程',shardView(n),
    chips([chip(n.reason,'在线'),jump('返回共享域','data-layer')]),'分片号仅在对应成员与端口内解释。');
  const h=n.agent.heartbeat;
  const processes=(h?.processes||[]).map(p=>[
    p.instance?jump(p.instance,'deployments/'+p.instance):'TachyKV · nodev',p.cards.length?p.cards.join(', '):'主存',
    num(p.epoch),badge(lifecycle[p.state]||'未知',p.state==='running'?'ok':'warn')]);
  const b=n.budget;
  const est=n.plan;
  return box(id+' · Warp 进程',facts([
    ['环境代次',num(h?.environment)],['心跳序号',num(h?.sequence)],['最近采样',short(n.agent.at)],
    ['有效期至',short(h?.expires_ms)]])+table(['进程','卡号','进程代次','状态'],processes,
    '等待本机 NodeAgent 登记，主机探测不能替代进程心跳。'),chips([room(n),jump('采集指引','sources/cell')]),
    'nodev 和推理进程分别核对。进程失联后，原有的外部状态证据不能沿用。')+
    box('nodev · 端口与分片',shardView(n),chip(n.reason,'在线'))+
    box('GPU 与 nodev 共处预算',checks(b,id)+detail('peak-'+id,'查看兼容路径的分配估算',
      facts([['调度进程',num(est.scheduler_count)],['注册主存',gib(est.scheduler_host_bytes)],
        ['中转显存合计',gib(est.worker_device_bytes)],['峰值写缓冲',gib(est.aux_host_bytes)]])),
      chips([badge(why(b.state),b.state==='fits'?'ok':b.report?'warn':''),short(b.at),b.valid_until_ms?'额度有效期至 '+short(b.valid_until_ms):'']),
      `计算和存储共用物理节点。巨页与普通内存分别计量，锁页额度另核。${b.report?'本机核准储池 '+gib(b.report.pool_bytes)+'。':''}调整计划可前往 ${jump('共享域','data-layer')}。`);
}
