import {shadow} from './cell_trace.js';
import {esc, num, pct, ms, time, jump, data, keyed, badge, bar, tiles, metric, heading, section, table} from './format.js';
import {tabs, picker, interval, historyData, measured, status, muted, countPair, panel} from './insights_ui.js';

const records = s => data(s.operations) || historyData(s.operations);
const taskNames = {queued:'排队',running:'执行',succeeded:'成功',failed:'失败',cancelled:'取消'};
const taskState = row => badge(taskNames[row.state],row.state==='succeeded'?'ok':row.state==='failed'?'warn':'');
const deltas = (a,b) => Number.isFinite(a) && Number.isFinite(b) && b>=a ? b-a : null;

function provenance(s) {
  const report=records(s);
  if (!report) return panel(`${status(s.operations)} 未取得可用的运营记录。${jump('核对任务来源','runs')}`);
  return panel(`${badge(s.operations.state==='current'?'运营快照':'历史运营快照','info')}
    发布方 ${esc(report.issuer)} · 修订 ${num(report.revision)} · 提交区间 ${time(report.window_start_ms)} 至 ${time(report.observed_at_ms)}。
    任务状态截至采样时刻。`);
}

function taskTiming(s) {
  const report=records(s);
  const rows=(report?.runs || []).map(run=>{
    const waiting=run.state==='queued';
    const wait=deltas(run.submitted_ms,waiting?report.observed_at_ms:run.started_ms);
    return {run,waiting,wait};
  }).sort((a,b)=>(b.wait??-1)-(a.wait??-1));
  const peak=Math.max(1,...rows.map(r=>r.wait||0));
  const values=rows.slice(0,12).map(({run:r,waiting,wait})=>[
    jump(r.id,'runs/'+r.id),taskState(r),r.instance?jump(r.instance,'deployments/'+r.instance):muted('未指定'),
    `<div class="capacity">${waiting && wait!==null?'≥ ':''}${ms(wait)}${bar(wait,peak,'提交后的等待时间')}</div>`,
    ms(deltas(r.submitted_ms,r.first_token_ms)),ms(deltas(r.submitted_ms,r.finished_ms))]);
  return section('任务等待时长',provenance(s)+(report?table(
    ['任务','快照状态','实例','提交至启动','提交至首词元','提交至结束'],values,'该提交区间没有任务。'):''),
    jump('全部任务','runs'),'按等待时长列出前 12 项。排队中的任务截至采样时刻仅有下界。这里使用任务记录的时钟，与引擎直方图分开核对。');
}

function candidateRows(s,items) {
  const o=s.observations;
  const rows=items.map(i=>{
    const e=keyed(o.engines,i.id);
    const conn=data(e.connector), evidence=data(e.candidate);
    const visible=i.allocations.reduce((n,a)=>{
      const gpus=measured(keyed(o.hosts,a.node)?.host)?.gpus;
      return n+a.cards.filter(id=>gpus?.some(c=>c.index===id)).length;
    },0);
    const ready=conn && conn.vllm==='verified' && conn.sdk==='linked';
    return [jump(i.id,'deployments/'+i.id), countPair(visible,i.tp*i.pp),
      conn?badge(ready?'版本与链接通过':'待核验',ready?'ok':'warn'):status(e.connector),
      evidence?num(evidence.candidate_tokens):status(e.candidate),
      evidence?.within_bound==null?'—':evidence.within_bound?badge('界内','info'):badge('超出上限','warn'),
      jump('查看窗口','performance/'+i.id)];
  });
  return section('同模型实例的准备条件',table(['实例','可见卡 / 规划','连接器预检','候选上限 · token','回调边界','观测'],rows),
    jump('检查共享域','data-layer'),'可见卡按规划的主机和卡号核对。候选上限不能证明命中或状态可用。缺少授权、数据交接和执行就绪回执时，不推算启动时间。');
}

function latencyBars(items,p,at) {
  const series=[['排队','queue_ms','ix-blue'],['首词元 TTFT','ttft_ms','ix-wine'],['后续 TPOT','tpot_ms','']];
  const rows=items.map(({i,r})=>({i,r,values:series.map(([,k])=>data(r)?.metrics[k]?.[at])}));
  const peak=Math.max(0,...rows.flatMap(r=>r.values.filter(Number.isFinite)));
  return `<div class="ix-charts">${rows.map(({i,r,values})=>{
    const live=data(r), m=live?.metrics;
    return `<article><h3>${jump(i.id,'performance/'+i.id)}${live?muted(interval(live)):status(r)}</h3>
      ${series.map(([name,,cls],j)=>`<div class="ix-scale ${cls}"><span>${name}</span>
        ${bar(values[j],peak||1,name+' '+p) || '<span class="track ix-unmeasured"></span>'}
        <b>${ms(values[j])}</b></div>`).join('')}
      <div class="ix-meta">运行 ${num(m?.running)} · 等待 ${num(m?.waiting)} · KV 占用 ${pct(m?.kv_usage,1)}</div></article>`;
  }).join('')}</div>`;
}

function prerequisites(s) {
  const rows=s.plan.nodes.map(n=>{
    const h=keyed(s.observations.hosts,n.id);
    const cards=measured(h.host)?.gpus;
    const count=Array.isArray(cards)?cards.filter(c=>c.index>=0&&c.index<n.gpu_count).length:null;
    const coverage=n.gpu_count?countPair(count,n.gpu_count):muted('仅存储');
    return [jump(n.id,'nodes/'+n.id),coverage,status(h.host),status(h.link),status(h.pool),
      jump('采集命令','sources/n/'+n.id)];
  });
  const models=(s.plan.models||[]).map(m=>{
    const cfg=keyed(s.observations.models,m.id)?.config;
    return [jump(m.id,'sources/m/'+m.id),esc(m.precision||'待定'),status(cfg),
      cfg?.data?.features?.length?badge('需专项核验','warn'):muted('待核实运行时布局')];
  });
  return section('部署前的节点条件',table(['主机','可见卡 / 规划','主机采集','网络采样','KV 池','来源'],rows),
    jump('共享域明细','data-layer'),'仅按本代可见卡号核对，缺测留空。采集成功不能证明资源空闲或已有可复用的前缀。')+
    section('核实模型与状态',table(['模型配置入口','目标精度','本代配置','KV 布局'],models,'尚未登记候选模型。'),
    jump('模型仓库','models'),'先核实权重精度和状态布局，再登记实例和物理卡。接入引擎双帧后分别检查排队、首词元和解码时间。');
}

function scheduling(s,id,history) {
  const [requested,rank]=id.split('/');
  const p=['50','95','99'].includes(rank)?rank:'95';
  const at=['50','95','99'].indexOf(p);
  const selected=keyed(s.plan.instances,requested)||s.plan.instances[0];
  const route=(key,q)=>`scheduling/${key}/${q}`;
  const select=selected?picker('关注实例',s.plan.instances.map(i=>[route(i.id,p),i.id]),route(selected.id,p)):jump('登记实例','config','btn');
  const title=heading('调度分析','核对引擎排队、数据准备和任务启动，分开查看三种证据。',select);
  if (!selected) return title+prerequisites(s)+shadow(s,null)+taskTiming(s);
  if (requested && requested!==selected.id) return title+panel(`所选实例不在本代清单中。${jump('重新选择实例','scheduling')}`);
  const items=s.plan.instances.filter(i=>i.model===selected.model);
  const groups=items.map(i=>({i,r:keyed(s.observations.engines,i.id).live}));
  const m=data(groups.find(g=>g.i.id===selected.id).r)?.metrics;
  const controls=tabs('时延分位',['50','95','99'].map(q=>[route(selected.id,q),'P'+q]),route(selected.id,p));
  const focus=jump(selected.id,'performance/'+selected.id);
  return title+tiles(
    metric('排队时间 P'+p,ms(m?.queue_ms?.[at]),'',focus+' · 已结束请求','clock'),
    metric('等待中',num(m?.waiting),'项','末帧队列长度','services'),
    metric('本机前缀命中',pct(m?.prefix_hits,m?.prefix_queries),'',`${num(m?.prefix_hits)} / ${num(m?.prefix_queries)} token`,'gpu'),
    metric('外部前缀命中',pct(m?.external_hits,m?.external_queries),'',`${num(m?.external_hits)} / ${num(m?.external_queries)} token`,'domain'))+
    section(selected.model+' · 引擎时延 P'+p,latencyBars(groups,'P'+p,at),controls,
      '按各实例当前窗口的直方图独立估算，条带共用毫秒刻度。不同分位不可相减或相加。外部前缀计数无法指明后端或推断跨机命中。')+
    shadow(s,selected.model)+candidateRows(s,items)+taskTiming(s);
}

const usageFields=[['input_tokens','输入','sources'],['output_tokens','输出','performance'],
  ['delivered_tokens','交付','services'],['qualified_tokens','合格','check']];

// Only total complete cohorts. A missing measurement differs from an actual zero.
function total(rows,key) {
  const known=rows.filter(row=>Number.isSafeInteger(row[key]));
  const sum=known.reduce((v,row)=>v+row[key],0);
  const complete=rows.length && known.length===rows.length;
  const note=known.length && !complete && Number.isSafeInteger(sum)?` · 已知小计 ${num(sum)}`:'';
  return {value:complete && Number.isSafeInteger(sum)?sum:null,
    note:complete && !Number.isSafeInteger(sum)?'合计超出范围':`已报告 ${known.length} / ${rows.length} 项${note}`};
}

function byTask(s,kind,project,tenant) {
  const report=records(s);
  if (!report) return section('任务归属',provenance(s),'','没有项目和任务记录时，不能将引擎计数归于客户或推断交付量。');
  const projects=report.projects||[];
  const chosen=keyed(projects,project);
  if (project && !chosen) return provenance(s)+panel(`当前记录没有所选项目。${jump('返回全部项目','analytics/'+kind)}`);
  if (tenant && tenant!==chosen?.tenant) return provenance(s)+panel(`项目归属已变化。${jump('重新选择项目','analytics/'+kind)}`);
  const path=p=>'analytics/'+kind+(p?'/'+p.id+'/'+p.tenant:'');
  const options=[[path(),'所有项目'],...projects.map(p=>[path(p),p.id+' · '+p.tenant])];
  const filter=picker('项目',options,path(chosen));
  const runs=report.runs.filter(r=>(kind==='all'||r.kind===kind) && (!chosen || r.project===chosen.id));
  const summary=usageFields.map(([key,name,icon])=>{
    const t=total(runs,key);
    return metric(name+'词元',num(t.value),'',t.note,icon);
  });
  const totals=projects.filter(p=>!chosen || p.id===chosen.id).map(p=>{
    const list=runs.filter(r=>r.project===p.id);
    return [jump(p.id,path(p)),esc(p.tenant),num(list.length),
      num(list.filter(r=>r.state==='succeeded').length),
      ...usageFields.map(([k])=>num(total(list,k).value))];
  });
  const count=state=>runs.filter(r=>r.state===state).length;
  const bands=Object.entries(taskNames).map(([key,name])=>`<div class="ix-scale ${key==='failed'?'ix-wine':''}">
    <span>${name}</span>${bar(count(key),runs.length,name+'占提交任务的比例') || '<span class="track"></span>'}
    <b>${num(count(key))} 项</b></div>`).join('');
  return provenance(s)+tiles(...summary)+
    section('按项目核对',table(['项目','租户','提交','成功','输入词元','输出词元','交付词元','合格词元'],totals,
      '运营记录没有项目。'),filter,'每列独立核算，缺少任何一项就不合计该列。任务成功与词元合格分别以回执为准。')+
    section('提交任务的状态分布',runs.length?`<div class="ix-bands">${bands}</div>`:panel('该范围内没有提交记录。'),
      jump('查看任务','runs'));
}

const sources=[['live','实时引擎'],['offline','离线引擎'],['baseline','客户端基线'],['bench','客户端对照']];
function byWindow(s,kind) {
  const client=kind==='bench' || kind==='baseline';
  const entries=s.observations.engines.map(e=>{
    const item=e[kind], obs=kind==='live'?data(item):historyData(item);
    return {id:e.id,item,obs,m:obs?.metrics};
  });
  const peak=Math.max(0,...entries.map(e=>e.m?.output_tokens||0));
  const rows=entries.map(({id,item,obs,m})=>{
    const c=m?.client;
    const n=Number.isSafeInteger(m?.requests) && Number.isSafeInteger(m?.failed)?m.requests+m.failed:null;
    const ratio=Number.isSafeInteger(n)?pct(c?.qualified_requests,n):'—';
    const rate=c?.request_rate;
    const target=rate==='inf'?'未设上限':rate>0 && rate<0.000001?'&lt; 0.000001':num(rate,6);
    const details=client?[num(c?.qualified_requests),ratio,target,
      num(c?.max_concurrency)]:[num(m?.running),num(m?.waiting)];
    return [jump(id,'performance/'+id),obs?time(obs.end_ms):status(item),obs?num((obs.end_ms-obs.start_ms)/1000,3):'—',
      ...(client?[num(c?.input_tokens)]:[]),`<div class="capacity">${num(m?.output_tokens)}${bar(m?.output_tokens,peak||1,'输出词元')}</div>`,
      num(m?.output_tps,3),num(m?.requests),num(m?.failed),...details];
  });
  return section('按实例核对用量',table(['实例','窗口结束','时长 · s',...(client?['输入词元']:[]),
    '输出词元','输出 token/s','完成请求','失败请求',...(client?['达标请求','达标占比','配置请求/s','并发上限']:['运行中','等待中'])],
    rows,`尚未登记实例。${jump('配置清单','config')}`),badge(`${kind==='live'?'当前窗口':'历史记录'} · ${entries.filter(e=>e.obs).length} 份`,'info'),
    client?'按客户端各次压测独立核算。达标占比的分母为完成与失败请求之和。未报告门槛结果或分母不完整时不推算。':
      '每个实例按自己的窗口展示输出增量和末帧队列。未合计跨窗、不同模型或离线用量。');
}

function analytics(s,id,history) {
  const [selected,project,tenant]=id.split('/');
  const options=[['all','全部任务'],['token','Token 任务'],['agent','Agent 任务'],...sources];
  const kind=options.some(([key])=>key===selected)?selected:records(s)?'all':'live';
  const path=k=>'analytics/'+k+(project && tenant && ['all','token','agent'].includes(k)?'/'+project+'/'+tenant:'');
  const rubric=records(s)?'':section('用量核对口径',
    table(['来源','统计范围','需要的证据'],[
      [jump('引擎输出','analytics/live'),'实例内本窗生成的词元','当前有效的引擎增量'],
      [jump('项目交付','analytics/token'),'项目实际收到的去重输出','授权任务的交付回执'],
      [jump('合格输出','token/cost'),'通过业务验收的已交付词元','同一项目的验收数量与核算窗口'],
    ]),jump('查看接入检查','sources/operations'),
    '每项产量单独核对。只有提交、启动和生成的记录时，交付量与合格量仍为空。');
  return heading('用量分析','按运营记录、引擎窗口和客户端压测分别核对。',jump('Token 运营','token','btn'))+
    tabs('用量来源',options.map(([k,name])=>[path(k),name]),path(kind))+
    (sources.some(([key])=>key===kind)?byWindow(s,kind)+panel(`引擎和客户端的计数无法证明项目归属、交付或合格词元。${jump('核对运营记录','analytics/all')}`):
      byTask(s,kind,project,tenant))+rubric;
}

export {scheduling, analytics};
