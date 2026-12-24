import {releaseLink} from './release.js';
import { $, S, checkedServices, active, action, at, badge, card, clock, colors, command, download, empty,
  esc, facts, head, href, icon, layouts, link, message, metric, names, number, opts, pad,
  panel, percent, platform, ratio, rows, scopeNames, sum, table } from './common.js';
import {outputPlot, totals} from './analysis.js';
import {runTable} from './tasks.js';

let nodeTerm='', nodeStatus='';
export function clear() { nodeTerm=nodeStatus=''; }
const bound = g => rows().filter(r => active(r) && r.group === g.id);
const waiting = r => ['blocked','recovering','tool_wait'].includes(r.state);
function groupFor(node) { return S.lab.groups.find(g => g.members.includes(node)); }
function affected(members) {
  return rows().filter(r => r.state === 'recovering' &&
    r.attempt_log.at(-1).members?.some(n=>members.includes(n)));
}
const channels = (count, state) => `<span class="chips ${state}" aria-hidden="true">${'<i></i>'.repeat(count)}</span>`;
const nodeState = n => n.state === 'ready' ? 'online' : n.state;

function topology() {
  const {nodes, groups, layout} = S.lab;
  const cells = [...new Set(groups.map(g=>g.cell))];
  const racks = cells.map(cell => {
    const list = groups.filter(g=>g.cell === cell);
    return `<div class="cell"><div class="cell-head">${icon('deployments',16)}<b>Cell ${esc(cell)}</b>
      <span>${list.filter(g=>g.ready).length} / ${list.length} 个实例可接单</span><i></i></div>
      <div class="rack">${list.map(g=>`<section class="replica ${g.state}">
        <div class="replica-head">${link('实例 '+g.id,'runs',{group:g.id,state:'active'},'group-title')}
          <span>${g.members.length} 机 · ${g.members.length*8} 卡</span>${badge(g.state)}</div>
        <div class="node-grid">${g.members.map(id=>{
          const n = nodes.find(x=>x.node===id);
          return `<button class="server ${n.state}" data-do="node" data-value="N${id}" aria-label="节点 N${id} ${names[nodeState(n)]}" title="N${id} · ${names[nodeState(n)]} · 代次 ${n.generation}">
            <span><i></i>N${id}</span>${channels(8,n.state)}
            <small>${n.state==='ready'?'8 卡':names[n.state]}</small></button>`;
        }).join('')}</div>
        <div class="group-foot">${g.ready ? `<span>${g.free_slots} / ${g.slot_limit} 槽空闲 · ${bound(g).filter(x=>x.state==='queued').length} 排队</span>` :
          `<span>${g.pending_gpus} 卡待核销 · ${affected(g.members).length} 项历史关联</span>`}
          <span>第 ${g.generation} 代</span></div>${releaseLink(g,true)}
      </section>`).join('')}</div></div>`;
  }).join('');
  return card('服务拓扑', `<div class="topology ${layout}">${racks}</div>
    <div class="topology-foot"><span>${icon('link',15)}共享上行 × 1</span>
      ${link('推理实例 · 八卡布局','token',{view:'prepare',focus:'layout'},'text-link','arrow')}${link('存储与网络','storage',{},'text-link','arrow')}</div>`,
    link('全部节点','nodes',{},'text-link','arrow'),'topology-card');
}

function distribution() {
  const list = rows();
  const counts = ['completed','running','queued','blocked','recovering','tool_wait','cancelled']
    .map(state=>[state,list.filter(r=>r.state===state).length]).filter(([,count])=>count);
  let offset = 0;
  const segments = counts.map(([key,n])=>{
    const size = ratio(n,list.length);
    const segment = `<circle cx="64" cy="64" r="52" pathLength="100" stroke="${colors[key]}"
        stroke-dasharray="${Math.max(.2,size-.6)} ${100-Math.max(.2,size-.6)}" stroke-dashoffset="-${offset}"/>`;
    offset+=size;
    return segment;
  });
  return card('任务状态', `<div class="distribution"><a class="ring" href="#runs" aria-label="全部 ${list.length} 个任务">
    <svg viewBox="0 0 128 128" aria-hidden="true" fill="none" stroke-width="12">${segments.join('')}</svg>
    <strong>${list.length}</strong><small>全部任务</small></a>
    <div class="legend-list">${counts.map(([key,n])=>`<a href="#runs?state=${key}"><i style="background:${colors[key]}"></i>${names[key]}<b>${n}</b></a>`).join('')}</div></div>
    <div class="card-foot">${link('查看 '+list.filter(waiting).length+' 项待处理','runs',{state:'attention'},'text-link','arrow')}</div>`,
    link('任务追踪','runs',{},'text-link','arrow'),'distribution-card');
}

function overview() {
  const lab = S.lab;
  const recent = card('近期任务',runTable([...rows()].sort((a,b)=>b.submitted_ms-a.submitted_ms).slice(0,6),platform()),
    link('查看全部','runs',{},'text-link','arrow'),platform()?'overview-recent':'');
  if (!platform()) {
    const summary = totals(rows());
    return head('项目概览', '只读演练视角 · 仅统计当前范围的任务。', link('用量分析','analytics',{},'btn')) +
      `<div class="metrics" id="overview-metrics">
        ${metric('合格词元',number(summary.tokens),'Token 工厂','factories','#factories?kind=token')}
        ${metric('成功任务',number(summary.agents),'Agent 工厂','runs','#factories?kind=agent')}
        ${metric('任务归因设备秒',number(summary.cost/1000,2),'两类工厂合计，含共享重叠','gpus','#analytics')}
        ${metric('待处理',rows().filter(waiting).length,'阻断、待核和重试','warning','#runs?state=attention')}
      </div><div class="grid overview-pair">${outputPlot(rows(),'token')}${distribution()}</div>` +
      recent;
  }
  const online = lab.nodes.filter(n=>n.state!=='offline').length;
  const cards = lab.nodes.length * 8;
  const open = lab.groups.filter(g=>g.ready).reduce((n,g)=>n+g.members.length*8,0);
  const offline = lab.nodes.filter(n=>n.state==='offline');
  const warning = lab.ready_groups < lab.groups.length
    ? message((offline.length ? offline.map(n=>'N'+n.node).join('、')+' 失联。' : '部分节点已排空。') +
      `仍有 ${lab.online_gpus} 张卡在线，${lab.ready_groups} 个完整实例可以接单。${lab.pending_gpus} 张卡待核销。`,
      lab.ready_groups?'warn':'danger') : '';
  const actions = action('切换布局','layout','','','deployments')+action('提交任务','submit','','primary','plus');
  return head('集群概览',`${layouts[lab.layout]} · 每节点 8 张逻辑卡。演练操作只改变本机记录。`,actions) +
    warning + `<div class="metrics" id="overview-metrics">
      ${metric('在线节点',`${online}<small> / ${lab.nodes.length}</small>`,
          `${offline.length} 失联 · ${lab.nodes.filter(n=>n.state==='drained').length} 已排空`,'nodes','#nodes')}
      ${metric('在线加速卡',`${lab.online_gpus}<small> / ${cards}</small>`,
          `${open} 张属于可接单实例`,'gpus','#gpus')}
      ${metric('可接单实例',`${lab.ready_groups}<small> / ${lab.groups.length}</small>`,
          `跨 ${new Set(lab.groups.map(g=>g.cell)).size} 个 Cell · 整组分配`,'deployments','#factories')}
      ${metric('待核销资源',`${lab.pending_gpus}<small> 卡</small>`,
          lab.pending_gpus?'核对原代后方可复配':'无待清理的实例','clock','#gpus')}
    </div>
    <div class="grid overview-pair">${topology()}${distribution()}</div>
    <div class="grid overview-pair">${outputPlot(rows(),S.view,true)}${attention()}</div>
    ${recent}
    ${card('本机控制服务',serviceStrip(),link('监控中心','monitor',{},'text-link','arrow'))}`;
}

function serviceStrip() {
  if (!S.local?.services) return message('未取得本机控制面状态。演练仍可独立运行。');
  return `<div class="services-strip">${checkedServices(S.local).map(s=>`<a href="#monitor" class="service-line">
    <span class="status-dot ${s.state==='ready'?'good':'bad'}"></span>${esc(s.name)}
    <small>${s.state==='ready'?'可达':'未核实'}</small></a>`).join('')}</div>`;
}

function attention() {
  const actionable = rows().filter(waiting);
  const issues = ['recovering','blocked','tool_wait'].map(k=>[k,actionable.filter(r=>r.state===k)])
    .filter(([,list])=>list.length);
  const hints = {blocked:'核对数据交接',recovering:'重新选择完整实例',tool_wait:'查证工具回执'};
  const status = issues.map(([key,list])=>`<a href="#runs?state=${key}" class="event-line">
      <span class="tint ${key}">${icon(key==='blocked'?'data-layer':key==='recovering'?'refresh':'clock',17)}</span>
      <div><b>${hints[key]}</b><small>${esc(list[0].id)} · ${names[key]}</small></div>
      <strong>${list.length}</strong>${icon('next',15)}</a>`).join('');
  const hint = !S.lab.events.length && S.lab.nodes[0].state==='ready' ?
    `<button class="event-line" data-do="node" data-value="N1"><span class="tint">${icon('nodes')}</span>
      <div><b>从 N1 开始故障演练</b><small>预览失联对完整实例的影响</small></div>${icon('next',15)}</button>` :
    link('查看最新操作回执','audit',{},'event-line','arrow');
  return card('需要关注', `<div class="event-list">${status}${hint}</div>`,`<span class="muted small">${actionable.length} 项任务</span>`);
}

function inventory() {
  const q = nodeTerm.trim().toLowerCase();
  const status = nodeStatus;
  const list = S.lab.nodes.filter(n=> (!status || status === n.state) &&
    ['n'+n.node,groupFor(n.node).id,groupFor(n.node).cell,
      ...['推理实例','实例','副本组','副本'].map(v=>v+groupFor(n.node).id)].join(' ').toLowerCase().includes(q.replace(/^(推理实例|实例|副本组|副本)\s+/,'$1')));
  return !list.length ? empty('没有符合条件的节点') : table(['节点','所属 Cell','推理实例','状态','代次','执行与排队','资源状态','操作'],list.map(n=>{
    const g = groupFor(n.node);
    return `<tr><td>${action('N'+n.node,'node','N'+n.node,'as-link','nodes')}</td>
      <td>${esc(g.cell)}</td><td>${esc(g.id)}</td><td>${badge(nodeState(n))}</td><td>${n.generation}</td>
      <td>${link(bound(g).length+' 项','runs',{group:g.id,state:'active'})}</td>
      <td>${g.ready?'已编组':g.state==='fenced'?'整组待核销':'整组已回收'}</td>
      <td>${action('详情','node','N'+n.node,'as-link')}&emsp;${n.state==='ready'?command('排空','drain','N'+n.node,'as-link'):command('恢复','recover','N'+n.node,'as-link')}</td></tr>`;
  }).join(''));
}
function nodes() {
  return head('计算节点','节点在线只说明可达。每个实例须全员就绪，才能接收新任务。',
      link('本机与登记快照','monitor',{},'btn')+action('导出快照','export-nodes','','','download')) +
    topology()+card('逻辑节点', `<div class="filters"><input type="search" id="node-filter" value="${esc(nodeTerm)}" placeholder="搜索 N1、G1、推理实例或副本组" aria-label="筛选节点">
      <select id="node-state" aria-label="节点状态">${opts({'':'全部状态',ready:'在线',offline:'失联',drained:'已排空'},nodeStatus)}</select></div>
      <div id="node-rows">${inventory()}</div>`);
}

function nodeDetail(id) {
  const n = S.lab?.nodes?.find(x=>id==='N'+x.node);
  if (!n) return;
  const g = groupFor(n.node);
  const current = bound(g);
  const interrupted = affected([n.node]);
  const missing = rows().filter(r => r.state==='recovering' && !r.attempt_log.at(-1).members).length;
  const items = (list,history=false) => list.map(r=>{
    const a=r.attempt_log.at(-1);
    const note=history?'原 '+a.group+' · 第 '+a.generation+' 代 · 修订 '+a.revision:'';
    return `<a class="event-line" href="#runs?id=${r.id}"><b>${r.id}</b>
      <div>${esc(r.title)}${note?'<small>'+esc(note)+'</small>':''}</div>${badge(r.state)}${icon('next',15)}</a>`;
  }).join('');
  const latest = S.lab.events.find(e=>e.target === id);
  panel('节点 '+id, `<div class="row">${badge(nodeState(n))} ${badge(g.state)}
    <span class="muted">演练修订 ${S.lab.revision}</span></div>
    ${facts([['所属位置',g.cell+' / '+g.id],['节点代次',n.generation],['实例代次',g.generation],
      ['完整成员',g.ready_members+' / '+g.members.length],['节点资源','8 张逻辑卡'],
      ['空闲执行槽',g.ready?g.free_slots+' / '+g.slot_limit:'停发'],['整组待核销',g.pending_gpus+' 卡'],['最近变更',latest?clock(latest.at_ms,true):'无单节点变更']])}
    <h3>节点操作</h3>
    <p class="muted">${n.state==='ready'?'排空会演练整组有序清理。模拟失联将保留待核销占用并暂停关联任务。':'恢复会生成新代次。已中断的任务仍需单独重试。'}</p>
    <div class="actions">${n.state==='ready'?command('预览排空','drain',id,'primary')+
        command('模拟失联','fail',id,'danger'):command('预览恢复','recover',id,'primary')}</div>
    <div class="actions">${releaseLink(g)||link('部署与 Profile','deployments',{group:g.id},'text-link','deployments')}</div>
    <div class="between"><h3>当前执行与排队 · ${current.length}</h3>${link('查看该组','runs',{group:g.id,state:'active'})}</div>
    ${current.length?items(current):'<p class="muted">没有活动绑定。</p>'}
    <div class="between"><h3>原尝试待重试 · ${interrupted.length}</h3>${link('按原成员查看','runs',{node:id,state:'recovering'})}</div>
    <p class="muted small">按最近一次尝试绑定时的节点清单核对。${missing?'另有 '+missing+' 项缺成员记录，请按修订查证。':''}</p>
    ${items(interrupted,true)}`,'drawer');
}

function gpus() {
  const labs = S.lab;
  const total = labs.nodes.length*8;
  const usable = sum(labs.groups.filter(g=>g.ready).map(g=>({n:g.members.length*8})),'n');
  const released = total-usable-labs.pending_gpus;
  return head('加速器资源','按推理实例核账。物理在线数量与服务资源状态分开计算。',link('查看调度分析','scheduling',{},'btn','arrow')) +
    `<div class="metrics">
      ${metric('物理在线',`${labs.online_gpus}<small> / ${total}</small>`,'不代表可分配数量','gpus','#nodes')}
      ${metric('可服务组内',usable,'完整推理实例的逻辑卡','deployments')}
      ${metric('已回收',released,'已模拟完成整组清理','check')}
      ${metric('待核销',labs.pending_gpus,'包含失联设备，禁止复配','clock')}</div>` +
    card('资源归属', `<div class="pad"><div class="allocation">${labs.groups.map(g=>`<span class="${g.state}" style="flex:${g.members.length}">${g.id} · ${g.members.length*8} 卡</span>`).join('')}</div>
      <div class="formula">${usable} 可服务 + ${released} 已回收 + ${labs.pending_gpus} 待核销 = ${total} 张逻辑卡</div></div>` +
      table(['推理实例','状态','成员','可服务组内','待核销','已回收','空闲执行槽','执行中','排队'],
        labs.groups.map(g=>`<tr><td>${link(g.id,'runs',{group:g.id})}</td><td>${badge(g.state)}</td><td>${g.members.map(n=>'N'+n).join(' · ')}</td>
        <td>${g.ready?g.members.length*8:0}</td><td>${g.pending_gpus}</td><td>${g.state==='drained'?g.members.length*8:0}</td>
        <td>${g.ready?g.free_slots+' / '+g.slot_limit:'停发'}</td><td>${link(bound(g).filter(r=>r.state==='running').length,'runs',{group:g.id,state:'running'})}</td><td>${link(bound(g).filter(r=>r.state==='queued').length,'runs',{group:g.id,state:'queued'})}</td></tr>`).join(''))) +
    card('本机与外部设备', S.resources ? table(['设备','设备类型','容量快照','实测占用','来源'],S.resources.devices.map(d=>`<tr>
      <td>${esc(d.node)}</td><td>${esc(d.kind)}</td><td>${esc(d.memory==='unknown'?'未知':d.memory)}</td>
      <td>未知</td><td>${d.node==='spark'?'外部登记':'本机系统'}</td></tr>`).join('')):empty('设备读模型不可用'),
      link('查看实时服务','monitor',{},'text-link','arrow'));
}
export const views = {overview,nodes,gpus};
export const handlers = {node:nodeDetail,'export-nodes':()=>download('nodes',{
  synthetic:true, scope:S.scope, revision:S.lab.revision, nodes:S.lab.nodes, groups:S.lab.groups})};
export function input(node) {
  if (node.id==='node-filter') nodeTerm=node.value;
  else if (node.id==='node-state') nodeStatus=node.value;
  else return;
  $('#node-rows').innerHTML=inventory();
}
