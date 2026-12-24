import { $, S, action, actions, badge, card, colors, empty, esc, go, head, href, icon, link,
  metric, names, number, opts, percent, platform, rows, scopeNames, sum, table, timeBin } from './common.js';
import {accounting,bucket,busyCaption,kindTabs,outputPlot,totals,unit} from './analysis.js';
import {runTable} from './tasks.js';

import {releaseLink} from './release.js';

const stages=['queued','running','tool_wait','blocked','recovering','cancelled','completed'];
const projectList=()=>[...new Set(rows().map(r=>r.project))];
const projectName = id=>scopeNames[id] || '全部项目';
const windowName = n=>10*n+'–'+(10*n+10)+' 秒';
const kindValue = ()=>S.query.get('kind')==='agent'?'agent':'token';
const viewMode = ()=>platform() && S.query.get('map')!=='flow'?'groups':'flow';
const projectValue = ()=>projectList().includes(S.query.get('project'))?S.query.get('project'):'';
const selectedWindow = bins=>bins.some(b=>String(b.i)===S.query.get('slot'))?S.query.get('slot'):'';
function current() {
  return {kind:kindValue(),project:projectValue(),map:viewMode(),slot:S.query.get('slot')};
}
function controls(bins,slot) {
  return `<div class="filters factory-filters">
    <label>项目<select id="factory-project">${opts({'':'全部项目',...Object.fromEntries(projectList().map(p=>[p,projectName(p)]))},projectValue())}</select></label>
    <label>核对时窗<select id="factory-slot">${opts({'':'全部时窗',...Object.fromEntries(bins.map(b=>[b.i,windowName(b.i)]))},slot)}</select></label>
    <span class="small muted">图表保留全时段，选中窗口联动产出、用量和任务。</span></div>`;
}

function capacity(list,params) {
  const {groups,ready_groups,pending_gpus}=S.lab;
  const free=sum(groups,'free_slots'),usable=sum(groups.filter(g=>g.ready),'slot_limit');
  const mode=viewMode();
  const toggle=`<div class="segments" role="group" aria-label="服务视图">
    ${[['groups','推理实例'],['flow','阶段流']].map(([k,title])=>`<button data-do="map" data-value="${k}" aria-pressed="${mode===k}">${title}</button>`).join('')}</div>`;
  const latest=S.lab.events.find(e=>['fail','drain','layout','recover','rollback','reset','revert','activate'].includes(e.action) &&
    list.some(r=>e.affected_run_ids.includes(r.id)));
  const impacted=latest?list.filter(r=>latest.affected_run_ids.includes(r.id)):[];
  const network=`<div class="plant">
    <div class="upstream">${icon('link')}<b>共享上行 × 1</b>
       <span>四个数据目标 · 就绪后领槽</span>${link('查看数据路径','storage',{},'text-link','arrow')}</div>
    <div class="plant-groups">${groups.map(g=>{
      const owned=list.filter(r=>r.group===g.id);
      const q=owned.filter(r=>r.state==='queued').length;
      const on=owned.length-q;
      return `<section class="plant-group ${g.state}"><div class="between">
        <b>${esc(g.cell)} / ${esc(g.id)} · 第 ${g.generation} 代</b>${badge(g.state)}</div>
        <div class="machine-row">${g.members.map(n=>{
          const status=S.lab.nodes.find(x=>x.node===n).state;
          return action('N'+n,'node','N'+n,'small-btn '+status);
        }).join('')}</div>
        <div class="between"><span>${g.ready?'空闲 '+g.free_slots+' / '+g.slot_limit+' 槽':g.pending_gpus+' 卡待核销'}</span>
        ${link(on+' 执行 · '+q+' 排队','runs',{...params,state:'active',group:g.id},'text-link','arrow')}</div>
        ${releaseLink(g)}</section>`;
    }).join('')}</div></div>`;
  return card('服务与任务',`<div class="capacity-strip"><span>当前全场</span><b>${ready_groups} / ${groups.length} 完整实例</b>
      <b>${free} / ${usable} 可服务槽空闲</b><b>${pending_gpus} 卡待核销</b></div>`+
    (mode==='flow'?stageFlow(list,params):network)+
    (latest?`<div class="incident"><div class="between"><b>${esc(actions[latest.action])} · 修订 ${latest.revision} · 当前筛选内影响 ${impacted.length} 项</b>
      ${action('对照变更','compare',latest.revision,'as-link','audit')}</div><div class="affected">${impacted.map(r=>link(r.id+' · '+names[r.state],'runs',{...params,id:r.id},'chip-link')).join('')}</div></div>`:'')+
    `<p class="footnote">推理实例和执行槽由两类工厂共享。组内任务按当前筛选和活动绑定计数。${mode==='flow'?'任务状态互斥，已重试的原尝试消耗仍然保留。':'点节点查看成员，点任务数追踪当前绑定。'}</p>`,toggle);
}
function stageFlow(list,params) {
  const amount=k=>list.filter(r=>r.state===k).length;
  const node=k=>`<a class="stage" href="${esc(href('runs',{...params,state:k}))}" style="--stage:${colors[k]}">
    <span>${names[k]}</span><b>${amount(k)}<small> 项</small></b></a>`;
  const step=keys=>`<div class="stage-step">${keys.map(node).join('')}</div>`;
  return `<div class="stage-stream" aria-label="按当前阶段查看任务">
    ${step(['queued','blocked'])}${icon('arrow',18)}
    ${step(['running','tool_wait','recovering'])}${icon('arrow',18)}
    ${step(['completed','cancelled'])}</div>
    <p class="footnote">排队 → 执行 → 结束 · 箭头表示处理顺序。每个数字代表当前处于该状态的根任务数。</p>`;
}

function waitMap(list, bins, params) {
  const projects=projectList().filter(id=>list.some(r=>r.project===id));
  const body=projects.map(id=>{
    const cells=bins.map(({i,data})=>{
      const rs=data.filter(r=>r.project===id);
      const known=rs.filter(r=>Number.isFinite(r.blocked_ms));
      const val=known.length?sum(known,'blocked_ms')/known.length:null;
      const tone=val===null?'none':val===0?'zero':val<=10?'low':val<=20?'medium':'high';
      const name=projectName(id)+' · '+windowName(i)+' · '+(val==null?'未取得准备时间':'平均阻塞 '+number(val,1)+' ms')+' · '+known.length+' / '+rs.length+' 项可核对';
      return `<td>${!rs.length?'—':`<a class="heat ${tone} ${String(i)===params.slice?'selected':''}" aria-label="${esc(name)}"
          title="${esc(name)}" href="${esc(href('runs',{...params,project:id,slice:i}))}"><b>${val==null?'未知':number(val,1)}</b><small>${known.length}/${rs.length} 项</small></a>`}</td>`;
    });
    return `<tr><th scope="row">${esc(projectName(id))}</th>${cells.join('')}</tr>`;
  });
  return card('数据额外等待',!body.length?empty('当前筛选下没有任务'):
    table(['项目',...bins.map(b=>windowName(b.i))],body.join(''),'按项目和十秒窗口查看平均额外等待','heat-table')+
      '<p class="footnote">每格显示平均毫秒和可核对项数 / 总项数。按任务最后记录分组，准备时间超出排队的部分计入等待。无完整回执的任务不计入均值。</p>',
    '<span class="small muted">浅 → 深 · 毫秒</span>');
}

function factories() {
  const kind=kindValue(),project=projectValue();
  const all=rows().filter(r=>r.kind===kind && (!project || r.project===project));
  const bins=bucket(all,kind);
  const slot=selectedWindow(bins);
  const list=slot?all.filter(r=>timeBin(r)===Number(slot)):all;
  const a=totals(list);
  const params={kind,project,slice:slot,origin:'factories',map:viewMode(),slot};
  const output=kind==='token'?a.tokens:a.agents;
  const working=list.filter(r=>!['completed','cancelled'].includes(r.state));
  const scale=Math.max(1,...bins.map(b=>b.cost));
  const usage=card('同窗任务归因',`<div class="bar-list">${bins.map(b=>
    `<a href="${esc(href('runs',{...params,slice:b.i}))}" class="${String(b.i)===slot?'selected-bin':''}"><span>${10*b.i}–${10*b.i+10}s</span>
      <div><i style="width:${100*b.cost/scale}%"></i></div><strong>${number(b.cost,2)} s</strong></a>`).join('')}</div>
    <div class="card-foot">按任务最后记录归集全部尝试，含共享重叠。去重忙时需合并区间，不能跨窗相加。</div>`,
    link('用量分析','analytics',{kind,project},'text-link','arrow'));
  return head('Token / Agent 工厂','按同一时窗核对交付质量、设备消耗和受影响任务。',
    (platform() && kind==='token'?link('调度推演','token',{view:'prepare'},'btn','scheduling'):'')+
    (platform() && kind==='token'?link('Token 运营','token',{},'btn','token'):'')+kindTabs(kind,'factory')+(platform()?action('提交任务','submit',kind,'primary','plus'):''))+
    controls(bins,slot)+
    `<div class="metrics">${metric('任务总数',list.length,working.length+' 项尚未结束','runs',href('runs',params))}
    ${metric('合格产出',number(output),unit(kind)+' · 仅计质量合格','check',href('runs',{...params,quality:'passed'}))}
    ${metric('已交付合格率',percent(a.passed,a.done),a.pending+' 项待评 · '+(a.done-a.passed-a.pending)+' 项未通过','analytics',href('runs',{...params,state:'completed'}))}
    ${metric('任务归因设备秒',number(a.cost/1000,3),platform()?busyCaption(accounting(list)):'含共享重叠和中断消耗','gpus',href('runs',{...params,sort:'cost'}))}</div>
    <div class="grid two">${outputPlot(all,kind,false,params)}${usage}</div>`+
    (platform()?capacity(list,params):card('任务阶段流',stageFlow(list,params)))+
    (viewMode()==='groups'?card('阶段分布',`<div class="flow steps">${stages.map(k=>
      `<a href="${esc(href('runs',{...params,state:k}))}"><b>${list.filter(r=>r.state===k).length}</b><span>${names[k]}</span></a>`).join('')}</div>`,
      link('全部任务','runs',params,'text-link','arrow')):'')+
    waitMap(all,bins,params)+
    card('待处理与进行中',runTable(working.slice(0,7)),link('查看全部','runs',{...params,state:'open'},'text-link','arrow'));
}
export const views={factories};
export const handlers={
  map:map=>{
    const y=window.scrollY;
    go('factories',{...current(),map});
    window.scrollTo(0,y);
    $('[data-do="map"][aria-pressed="true"]')?.focus({preventScroll:true});
  },
  factory:kind=>go('factories',{...current(),kind}),
};
export function change(el) {
  if (el.id==='factory-project') go('factories',{...current(),project:el.value});
  if (el.id==='factory-slot') go('factories',{...current(),slot:el.value});
}
