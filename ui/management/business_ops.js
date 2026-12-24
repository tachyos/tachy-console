// Only management snapshots. Keep engine measurements and operator task records separate.
import {badge,bar,data,esc,gib,heading,jump,keyed,label,metric,ms,num,option,pct,section,
  state,table,tiles,time} from './format.js';
import {covered} from './business_math.js';

const phases={queued:'排队',running:'执行中',succeeded:'成功',failed:'失败',cancelled:'取消'};
const volume=n=>n==null?'—':n.toLocaleString('zh-CN');
const runLink=r=>jump(r.id,'runs/'+r.id);
const instanceLink=id=>id?jump(id,'deployments/'+id):'—';
const to=(name,path)=>jump(name,path,'btn');
const note=text=>`<div class="biz-note">${text}</div>`;
export const records=s=>['current','historical'].includes(s.operations?.state)?s.operations.data:null;
export const tokenRows=s=>records(s)?.runs.filter(r=>r.kind==='token')??[];
// Outside the identifier alphabet. Losing a selected project must never mean "all".
export const changedProject='!';
export function selector(name,title,entries,value) {
  return `<label class="pick">${esc(title)}<select id="biz-${name}" data-biz-select="${name}">
    ${value===changedProject?'<option value="!" disabled selected>归属变化，请重新选择项目</option>':''}
    ${entries.map(([v,k])=>option(v,k,value)).join('')}</select></label>`;
}
export function source(s) {
  const r=records(s);
  if(!r) return `<div class="strip">${badge('运营记录未接入','warn')}
    <span>核对来源与代次后接入任务、交付和合格量。引擎计数无法证明交付。</span>${jump('接入检查','sources/operations')}</div>`;
  return `<div class="strip">${badge(s.operations.state==='historical'?'历史运营窗口':'运营窗口',s.operations.state==='historical'?'info':'ok')}
    <span>${time(r.window_start_ms)} 至 ${time(r.observed_at_ms)}</span>
    <span>${esc(r.issuer)} · 修订 ${num(r.revision)}</span>${jump('任务追踪','runs')}</div>`;
}
function coverage(rows,key) {
  const field=covered(rows,key);
  return `${volume(field.total)} <small>${num(field.count)} / ${num(rows.length)} 条</small>`;
}
function counter(rows,field,title) {
  const result=covered(rows,field);
  return metric(title,volume(result.total),'Token',`有值 ${num(result.count)} / ${num(rows.length)} 条`,'services');
}
function flow(rows) {
  const complete=rows.filter(r=>r.state==='succeeded' &&
    [r.output_tokens,r.delivered_tokens,r.qualified_tokens].every(Number.isSafeInteger));
  const amounts=['output_tokens','delivered_tokens','qualified_tokens'].map(k=>covered(complete,k).total);
  const [output,delivery,qualified]=amounts;
  return section('从输出到合格交付',`<div class="biz-flow">${['实际输出','已交付','合格输出'].map((name,i)=>{
    const value=amounts[i];
    return `<div><span>${name}</span><strong>${volume(value)}</strong>
      ${output?bar(Number(value),Number(output),name+'占实际输出'):'<span class="track"></span>'}
      <small>${i?('占实际输出 '+(output?pct(Number(value),Number(output)):'—')):'同一批任务 · Token'}</small></div>`;
  }).join('')}</div>`,badge(`三项齐全 ${num(complete.length)} / ${num(rows.length)}`),
    complete.length?`仅取三项齐全的成功任务。未交付 ${volume(output-delivery)}，已交付未合格 ${volume(delivery-qualified)}。`:
      '尚无三项齐全的成功任务。缺失记录不作零处理，成功任务数也不能替代达标请求数。');
}
function list(rows,page) {
  const last=Math.max(0,Math.ceil(rows.length/12)-1), n=Math.min(page,last);
  const buttons=last?`<div class="actions"><button type="button" data-biz-page="${n-1}" ${!n?'disabled':''}>上一页</button>
    ${n+1} / ${last+1}<button type="button" data-biz-page="${n+1}" ${n===last?'disabled':''}>下一页</button></div>`:jump('所有任务','runs');
  const ordered=[...rows].sort((a,b)=>b.submitted_ms-a.submitted_ms);
  const tones={failed:'bad',running:'info',succeeded:'ok',queued:'warn'};
  return section('逐任务核对',table(['任务','项目','实例','窗口末状态','实际输出','已交付','合格输出','提交','首词元用时'],
    ordered.slice(12*n,12*n+12).map(r=>[runLink(r),esc(r.project),instanceLink(r.instance),badge(phases[r.state],tones[r.state]),
      num(r.output_tokens),num(r.delivered_tokens),num(r.qualified_tokens),time(r.submitted_ms),
      r.first_token_ms==null?'—':ms(r.first_token_ms-r.submitted_ms)]),'所选范围没有可核对的任务。'),buttons,
    '按提交时间倒序。数量均为 Token，空值表示没有可核对的记录。点击任务查看详情。','biz-run-list');
}
function stages(rows,v,available) {
  return `<div class="biz-stages">${Object.entries({all:'全部',...phases}).map(([key,text])=>{
    const n=key==='all'?rows.length:rows.filter(r=>r.state===key).length;
    return `<button type="button" data-biz-phase="${key}" aria-pressed="${v.phase===key}" ${available?'':'disabled'}>
      <span>${text}</span><strong>${available?num(n):'—'}</strong>${bar(n,rows.length,text+'占比')}</button>`;
  }).join('')}</div>`;
}
function projects(rows,token) {
  const grouped=new Map();
  for(const row of rows) {
    if(!grouped.has(row.project)) grouped.set(row.project,[]);
    grouped.get(row.project).push(row);
  }
  const entries=Array.from(grouped,([name,group])=>{
    const success=group.filter(r=>r.state==='succeeded').length;
    return [`<button type="button" class="link" data-biz-project="${esc(name)}">${esc(name)}</button>`,num(group.length),
      `<div class="capacity">${pct(success,group.length)}${bar(success,group.length,'成功任务占比')}</div>`,
      num(group.filter(r=>r.state==='failed').length),coverage(group,'output_tokens'),
      coverage(group,token?'qualified_tokens':'input_tokens')];
  });
  return section('项目产出',table(['项目','任务','成功占比','失败','输出 · 覆盖',token?'合格 · 覆盖':'输入 · 覆盖'],
    entries,'等待该类任务的项目归属记录。'),jump('租户与项目','tenants'),
    '数量仅汇总有值的任务，覆盖分母为筛选后的任务数。点击项目代号可查看其任务。');
}
export function factoryView(s,kind,v) {
  const op=records(s), token=kind==='token';
  const all=op?.runs.filter(r=>r.kind===kind)??[];
  const rows=all.filter(r=>(!v.project||r.project===v.project)&&(!v.filter||r.instance===v.filter));
  const selected=v.phase==='all'?rows:rows.filter(r=>r.state===v.phase);
  const switches=['token','agent'].map(k=>`<a href="#factories/${k}" ${k===kind?'aria-current="page"':''}>${k==='token'?'Token':'Agent'} 工厂</a>`).join('');
  const selectProject=selector('project','项目',[['','全部项目'],...(op?.projects||[]).map(p=>[p.id,p.id])],v.project);
  const selectInstance=selector('filter','实例',[['','全部实例'],...s.plan.instances.map(i=>[i.id,i.id])],v.filter);
  return heading('Token / Agent 工厂',token?'查看各项目在窗口末的任务状态与交付量。':'核对 Agent 执行结果、输入和输出。工具调用结果需要独立回执。',
      to(token?'Token 运营':'任务追踪',token?'token/cost':'runs'))+
    `<div class="biz-switch"><div class="biz-toggle">${switches}</div><div class="actions">${selectProject}${selectInstance}</div></div>`+
    source(s)+section('窗口末任务分布',stages(rows,v,!!op),jump('用量分析','analytics'),
      '按窗口内提交的任务计数，状态互斥。点击状态筛选下方结果。排队和执行中均为采集当时的记录。')+
    tiles(metric('所选任务',op?num(selected.length):'—','条',`${token?'Token':'Agent'} · ${phases[v.phase]||'全部状态'}`,'overview'),
      counter(selected,'input_tokens','有记录的输入'),counter(selected,'output_tokens','有记录的输出'),
      token?counter(selected,'qualified_tokens','有记录的合格量'):
        metric('关联实例',op?num(new Set(selected.map(r=>r.instance).filter(Boolean)).size):'—','个','不代表独占 GPU','gpu'))+
    (token?flow(selected):section('Agent 执行核对',table(['核对项','有记录','所选任务'],[
      ['已关联实例',selected.filter(r=>r.instance).length],['已关联模型',selected.filter(r=>r.model).length],
      ['有开始时间',selected.filter(r=>r.started_ms!=null).length],['有结束时间',selected.filter(r=>r.finished_ms!=null).length]
    ].map(([name,n])=>[name,op?num(n):'—',op?num(selected.length):'—'])),jump('审批与提议','approvals'),
      '没有工具调用、重试账单或人工验收记录时，请从任务回执及已授权系统交叉核对。'))+
    projects(selected,token)+list(selected,v.page)+inventory(s);
}
export function inventory(s) {
  const t=s.totals,c=s.observations.counts;
  return section('共享生产资源',`<div class="biz-links">
    ${[['GPU 清单',num(t.gpus)+' 张 · 已分配 '+num(t.allocated_gpus),'gpus'],
      ['推理实例',num(t.instances)+' 个 · 有当前窗口 '+num(c.observed_instances),'deployments'],
      ['KV 共享域',num(t.nodev)+' 台计算主机 · '+num(t.kvbox)+' 台 KVBox','data-layer']].map(([name,text,path])=>
      `<a href="#${path}"><span>${name}</span><b>${text}</b></a>`).join('')}</div>`,jump('监控中心','monitor'),
    '按当前集群清单列出，未按项目分摊。规划与观测分开统计，缺少观测不能推断设备未工作。');
}
function delivery(s,view,v) {
  const rows=tokenRows(s), success=rows.filter(r=>r.state==='succeeded');
  const ended=rows.filter(r=>['failed','cancelled'].includes(r.state));
  const lost=view==='loss';
  const count=condition=>records(s)?num(rows.filter(condition).length):'—';
  return source(s)+(lost?
    tiles(metric('失败任务',count(r=>r.state==='failed'),'条','失败原因请查任务回执','clock'),
      metric('取消任务',count(r=>r.state==='cancelled'),'条','不推断退款或重试','sources'),
      counter(ended,'output_tokens','失败或取消前的输出'),
      metric('成功但验收量缺失',count(r=>r.state==='succeeded'&&r.qualified_tokens==null),'条','需补验收记录','services')) :
    tiles(metric('成功任务',records(s)?num(success.length):'—','条','任务成功不代表客户验收','services'),
      counter(rows,'output_tokens','已记录输出'),counter(success,'delivered_tokens','已记录交付'),counter(success,'qualified_tokens','已记录合格量')))+
    flow(rows)+list(lost?ended:rows,v.page)+
    (lost?section('实例与故障证据',table(['推理实例','引擎采集','失败请求计数','等待请求','检查'],
      s.observations.engines.map(e=>[instanceLink(e.id),state(e.live),num(data(e.live)?.metrics.failed),
        num(data(e.live)?.metrics.waiting),jump('查看窗口','performance/'+e.id)]),'尚未登记实例。'),jump('监控中心','monitor'),
      '这里是当前引擎窗口，不能据此断定上述任务的失败原因。故障归因需要请求关联、重试链和服务回执。'):'');
}

const yesNo=b=>b==null?'—':b?badge('界内','ok'):badge('越界','bad');
function cell(s) {
  const o=s.observations;
  const rows=s.plan.instances.map(i=>{
    const limit=keyed(s.plan.models,i.model), check=keyed(o.models,i.model)?.config;
    const weights=check?.state==='static'?check.data.weights_bytes:null;
    const cards=i.allocations.flatMap(a=>{
      const host=data(keyed(o.hosts,a.node)?.host);
      return a.cards.map(id=>host?.gpus?.find(c=>c.index===id));
    });
    const free=cards.every(Boolean)?cards.reduce((sum,c)=>sum+c.total_mib-c.used_mib,0):null;
    return [instanceLink(i.id),esc(i.model),esc(limit?.precision||'—'),gib(limit?.weights_bytes),gib(weights),
      `${i.tp} × ${i.pp}`,num(cards.length),free==null?'—':num(free)+' MiB',jump('观测','performance/'+i.id)];
  });
  return inventory(s)+section('实例与模型体积',table(['实例','模型','规划精度','清单权重','索引权重','TP × PP','卡数','观测未用显存','查看'],
    rows,'尚未登记 vLLM 实例。可在清单中分配物理卡。'),jump('核对部署','deployments'),
    '仅在全部分配卡都有当前完整采集时汇总未用显存。权重之外还需运行时、KV、临时缓冲及分片余量，不能据此确认模型已加载。')+
    section('物理分配',table(['实例','主机','物理 GPU 编号','单卡规格','主机观测'],
      s.plan.instances.flatMap(i=>i.allocations.map(a=>{
        const n=keyed(s.plan.nodes,a.node);
        return [instanceLink(i.id),jump(a.node,'nodes/'+a.node),a.cards.join(' · '),
          esc(n.gpu_model)+' · '+num(n.gpu_gb)+' GB',state(keyed(o.hosts,n.id)?.host)];
      })),'还没有分配记录。'),jump('加速器资源','gpus'));
}
function supply(s,ready) {
  const o=s.observations,ring=data(o.domain)?.ring;
  const pools=o.hosts.filter(h=>data(h.pool));
  const evidence=s.plan.instances.map(i=>{
    const engine=keyed(o.engines,i.id), probe=data(engine.connector), bound=data(engine.candidate);
    const exact=i.allocations.filter(a=>data(keyed(o.hosts,a.node)?.host)).length;
    const issues=[];
    if(exact!==i.allocations.length) issues.push('主机观测');
    if(!data(engine.live)) issues.push('引擎观测');
    if(pools.length!==o.hosts.length) issues.push('存储快照不足');
    if(o.hosts.some(h=>h.pool?.data?.stats.io_failures)) issues.push('有 I/O 失败记录');
    if(pools.some(h=>data(h.pool).stats.io_failures==null)) issues.push('I/O 状态未知');
    if(ring!=='consistent') issues.push('成员环');
    if(probe?.vllm!=='verified'||probe?.sdk!=='linked') issues.push('适配器');
    if(bound?.within_bound!==true) issues.push('前缀边界');
    return ready?[instanceLink(i.id),`${exact} / ${i.allocations.length}`,state(engine.live),
      issues.length?issues.join(' · '):badge('本页检查项齐全','info'),jump('查看接入','sources/i/'+i.id)]:
      [instanceLink(i.id),probe?label(probe.vllm):state(engine.connector),probe?label(probe.sdk):'—',
        num(bound?.candidate_tokens),yesNo(bound?.within_bound),jump('采集命令','sources/i/'+i.id)];
  });
  return tiles(metric('成员环',`<span class="word">${ring?label(ring):label(o.domain.state)}</span>`,'','核对成员与顺序','domain'),
    metric('当前存储快照',num(pools.length),'/ '+o.hosts.length,'仅完整观测','box'),
    metric('有前缀核验',num(o.engines.filter(e=>data(e.candidate)).length),'/ '+o.engines.length,'候选上限不能计为命中','sources'),
    metric('外部复用','<span class="word">未放行</span>','','仅做本地核验','services'))+
    section(ready?'按实例检查证据缺口':'计算前的前缀核查',
      table(ready?['实例','主机观测','引擎窗口','还需核查','操作']:['实例','vLLM V1','SDK','候选上限 · Token','回调边界','操作'],
        evidence,'尚未登记实例。'),jump(ready?'调度分析':'共享域详情',ready?'scheduling':'data-layer'),
      '检查结果仅用于排查。缺少请求授权、状态身份、新鲜租约及目标执行许可，不能派发，也不能证明数据已经位于消费设备。')+
    section('各成员的供数条件',table(['主机','角色','成员权重','存储快照','池槽位使用','I/O 失败','采样时间'],
      s.plan.nodes.map(n=>{
        const pool=keyed(o.hosts,n.id)?.pool, stats=data(pool)?.stats;
        return [jump(n.id,'nodes/'+n.id),esc(n.role),n.weight||'0 · 排水',state(pool),
          stats?num(stats.pool_used)+' / '+num(stats.pool_slots):'—',
          stats?.io_failures==null?'—':stats.io_failures?badge('有记录','bad'):'未见',time(pool?.timestamp)];
      })),jump('采集成员环','sources/domain'),
      '池槽位不能折成 KV 字节数。主机状态与层级缓存驻留时间不同，仍要核对实际读取与设备确认。');
}
function engineChoice(s,v) {
  return selector('engine','推理实例',s.plan.instances.map(i=>[i.id,i.id]),v.engine);
}
function compare(s,v,item,engine) {
  const read=k=>engine[k]?.state==='historical'?engine[k].data:null;
  const left=read('baseline'),right=read('bench');
  const quantiles=values=>values?values.map(v=>num(v,3)).join(' / '):'—';
  const rows=[left,right].map((record,i)=>{
    const m=record?.metrics, c=m?.client;
    return [i?'对照':'基线',time(record?.end_ms),num(m?.requests),num(m?.failed),
      num(c?.qualified_requests),num(c?.input_tokens),num(m?.output_tokens),
      num(c?.max_concurrency),c?.request_rate==='inf'?'不限':num(c?.request_rate,3),
      num(m?.output_tps,3),quantiles(m?.ttft_ms),quantiles(m?.tpot_ms)];
  });
  const a=left?.metrics,b=right?.metrics;
  const keys=m=>[m.requests,m.failed,m.client?.input_tokens,m.output_tokens,m.client?.max_concurrency,m.client?.request_rate];
  const mismatches=[];
  if(a&&b) {
    const A=keys(a),B=keys(b);
    const fields=['完成数','失败数','输入量','输出量','最大并发','请求速率'];
    A.forEach((value,i)=>{
      if(value==null || B[i]==null) mismatches.push(fields[i]+'缺失');
      else if(value!==B[i]) mismatches.push(fields[i]+'不同');
    });
    if(!a.requests||!b.requests) mismatches.push('无完成请求');
    if(left.start_ms<right.end_ms && right.start_ms<left.end_ms) mismatches.push('压测窗口重叠');
  } else mismatches.push('需要同一实例的基线与对照两份客户端记录');
  const comparable=!mismatches.length;
  const good=r=>r?.metrics.client?.qualified_requests==null?null:r.metrics.client.qualified_requests*1000/(r.end_ms-r.start_ms);
  const delta=(x,y)=>comparable&&Number.isFinite(x)&&Number.isFinite(y)?num(y-x,3):'—';
  return section('客户端同量对照',table(['记录','结束','完成','失败','达标请求','输入','输出','并发','请求速率','输出 TPS','TTFT · ms','TPOT · ms'],rows),
      engineChoice(s,v),'时延按 P50 / P95 / P99 排列，缺失值留空。达标单位为请求。还需人工核对模型版本、质量门槛、预热、长度分布和缓存状态。')+
    `<div class="strip">${badge(comparable?'已核对总量与负载':'暂不比较',comparable?'info':'warn')}${esc(mismatches.join('，')||'差值为对照减基线，未做因果归因。')}
      ${jump('采集说明','sources/i/'+item.id)}</div>`+
    tiles(metric('基线达标速率',num(good(left),3),'请求/s','按基线窗口计','clock'),
      metric('对照达标速率',num(good(right),3),'请求/s','按对照窗口计','clock'),
      metric('输出吞吐差',delta(a?.output_tps,b?.output_tps),'Token/s','需要两窗同量','performance'),
      metric('达标速率差',delta(good(left),good(right)),'请求/s','需确认相同 SLO','services'));
}
function series(s,v,history,isSupply) {
  const item=keyed(s.plan.instances,v.engine);
  if(!item) return inventory(s)+section('等待推理实例',note('请先在清单中登记模型、观测入口及物理卡。'),to('登记实例','config'));
  const e=keyed(s.observations.engines,item.id);
  if(v.tab==='batch') return compare(s,v,item,e);
  const live=data(e.live);
  const rows=live?[...(history.get(item.id)??[])]:[];
  if(live && rows.at(-1)?.end_ms!==live.end_ms) rows.push(live);
  const field=isSupply?'external_queries':'waiting',view=isSupply?'外部前缀查询':'排队请求';
  const peak=rows.reduce((n,r)=>Math.max(n,r.metrics[field]??0),0);
  const values=rows.map((r,i)=>{
    const m=r.metrics,gap=i?r.start_ms-rows[i-1].end_ms:null;
    const interval=!i?'首窗':gap===0?badge('相接','ok'):gap>0?badge('缺 '+num(gap)+' ms','warn'):badge('重叠','warn');
    const detail=isSupply?[num(m.prefix_hits)+' / '+num(m.prefix_queries),num(m.external_hits),pct(m.external_hits,m.external_queries)]:
      [num(m.running),ms(m.queue_ms?.[1]),ms(m.ttft_ms[1]),ms(m.tpot_ms[1])];
    return [time(r.end_ms,true),num((r.end_ms-r.start_ms)/1000,3),interval,
      `<div class="capacity">${num(m[field])}${bar(m[field],peak||1,view)}</div>`,...detail,num(m.output_tps,3)];
  });
  const metrics=live?.metrics;
  return section(isSupply?'供数窗口接续':'连续调度观测',table(['窗口结束','时长 · s','与前窗',view,
      ...(isSupply?['本地命中 / 查询','外部命中','外部命中率']:['执行中','排队 P95','TTFT P95','TPOT P95']),'输出 TPS'],
    values.reverse(),'暂无当前引擎窗口。请检查实例采集和时间戳。'),engineChoice(s,v),
    '按结束时间倒序，最多 30 个页面已读取的窗口。断档与重叠分开标记。'+
      (isSupply?'外部命中不能证明指定 KVBox 的连续供应，缺少分片到达时间及消费端确认。':'排队分位来自引擎窗口，不能判定具体请求的调度耗时。'))+
    `<div class="strip">${state(e.live)}${esc(item.id)} · ${esc(item.model)}
      <span>最近产出 ${num(metrics?.output_tokens)} Token</span>${jump('性能明细','performance/'+item.id)}</div>`+
    (isSupply?supply(s,false):prepare(s,v,tokenRows(s).filter(r=>r.instance===item.id)));
}
function prepare(s,v,rows=tokenRows(s)) {
  const target=/^\d{1,9}$/.test(v.budget)&&Number(v.budget)>0?Number(v.budget):null;
  const observed=rows.filter(r=>r.started_ms!=null && r.first_token_ms!=null);
  const details=observed.map(r=>{
    const queue=r.started_ms-r.submitted_ms, after=r.first_token_ms-r.started_ms, limit=target==null?null:target-after;
    return [runLink(r),instanceLink(r.instance),ms(queue),ms(after),ms(queue+after),limit==null?'—':ms(Math.max(0,limit)),
      limit==null?'—':limit<0?badge('仅压缩排队不足','warn'):queue>limit?badge('需缩短 '+ms(queue-limit),'warn'):badge('在预算内','ok')];
  });
  return source(s)+section('首词元时间预算',
    `<div class="biz-inline"><label>目标首词元时延 · ms<input id="biz-budget" data-biz-budget type="text" inputmode="numeric"
      autocomplete="off" maxlength="9" value="${esc(v.budget)}" placeholder="输入正整数"></label>
      ${target?badge('已按目标核算','info'):badge(v.budget?'目标须为正整数':'填写目标后核算','warn')}
      ${jump('查看调度分析','scheduling')}</div>`+
    table(['任务','实例','提交至开始','开始至首词元','首词元用时','可留给排队','核对结果'],details,
      '等待具备提交、开始和首词元时间的 Token 任务。'),
    badge(`有时间链 ${num(observed.length)} / ${num(rows.length)}`),
    '保持开始至首词元的耗时不变，排队预算等于目标减去该耗时。链路还包含准入与执行开销，无法推断实际供数收益或请求达标。');
}
export function operationalView(s,v,history) {
  if(['loss','delivery'].includes(v.tab)) return delivery(s,v.tab,v);
  if(v.tab==='cell') return cell(s);
  if(v.tab==='gravity' || v.tab==='ready') return supply(s,v.tab==='ready');
  if(v.tab==='prepare') return prepare(s,v);
  return series(s,v,history,v.tab==='window');
}
