// Independent fixtures: journal revisions, request-relative event times, and
// the review window of a delivered result are three distinct coordinates.
import { actions, card, esc, icon, ms, names, number, opts, scopeNames, sum } from './common.js';

const datasets={retry2:'双四机 · 换组重试',retry3:'双四机 · 原组换代',single8:'单八机 · 无备用组'};
const qualities={passed:'按时合格',pending:'等待评价',late:'跨窗补评通过',failed:'质量不合格',timeout:'超过交付时限'};
const cases={ready:'完整供数',missing:'缺末片',hole:'前缀有洞',stale:'错代回执',cancelled:'90 ms 时取消',
  duplicate:'重发代替末片',unauthorized:'读授权已撤回',unused:'预取后未使用'};
const labels={queue:'排队',supply:'备数完成',prefill:'Prefill',decode:'Decode',commit:'提交',confirm:'确认',review:'评价'};
const states={...names,unused:'未使用',blocked:'已阻断',fenced:'已隔离',drained:'已排空',ready:'可接单'};
const outcomes={...actions,initial:'初始',cancelled:'取消',blocked:'阻断',unused:'未消费'};
const get=(values,k,fallback)=>Object.hasOwn(values,k)?k:fallback;
const amount=ms=>number(ms/1000,3)+' s';

export function request(view,query) {
  const quality=get(qualities,query.get('quality'),'passed');
  return {token_delivery:view==='loss'?get(datasets,query.get('dataset'),'retry2'):'four',
    case:view==='loss'?'ready':get(cases,query.get('case'),'ready'),quality};
}
const count=n=>Number.isSafeInteger(n) && n>=0;
// Closed T001 fixture. The reader status and timestamps remain required even
// for an unavailable prefix. A prefetch can be ready without being consumed.
export function supplyMatches(key,s,same) {
  const ready=key==='ready'||key==='unused',used=key==='ready';
  const pages={unauthorized:0,cancelled:9,missing:9,duplicate:9,hole:11}[key]??12;
  const visible=ready?45:key==='hole'?16:0;
  return same(s,{allowed:ready,reason:ready?'ready':key,logical_tokens:45,visible_tokens:visible,
    consumed_tokens:used?45:0,unused_tokens:used?0:visible,complete_shards:ready?4:pages?3:0,
    transferred_bytes:pages*4096,unused_bytes:used?0:pages*4096,completed_readers:used?12:0,
    released:key!=='unauthorized',data_ready_ms:ready?100:null,start_ms:ready?100:null,blocked_ms:ready?20:null});
}
function validAttempt(a,index,trace,key,same) {
  const g=trace.get(a.revision)?.groups.find(g=>g.id===a.group);
  const s=a.supply;
  return a.attempt===index+1 && g?.ready===true && g.generation===a.generation &&
    a.members.length===g.members.length && a.members.every((m,j)=>m===g.members[j]) &&
    a.cards===g.members.length*8 && count(a.compute_ms) && a.device_ms===a.cards*a.compute_ms &&
    typeof a.published==='boolean' && a.published===(a.outcome==='completed') &&
    a.stages.length===7 && a.stages.every((t,j)=>t.name===Object.keys(labels)[j] &&
      (t.at_ms===null || count(t.at_ms))) && supplyMatches(key,s,same);
}
export function matches(i,r,same) {
  const four=i.token_delivery==='four';
  if (r.schema!=='tachy.token.delivery.v1' || r.synthetic!==true || r.dataset!==i.token_delivery ||
      r.case!==i.case || r.quality!==i.quality || !count(r.revision) || r.source_requests!==(four?3:100) ||
      !Array.isArray(r.trace) || r.trace.at(-1)?.revision!==r.revision || !same(r.groups,r.trace.at(-1).groups) ||
      !Array.isArray(r.requests) || r.requests.length!==(four?3:1)) return false;
  const trace=new Map();
  let last=0,work=0;
  for (const e of r.trace) {
    if (!count(e.revision) || e.revision<=last || !count(e.device_ms) || e.device_ms<work ||
        !count(e.pending_gpus) || !count(e.online_gpus) || !count(e.ready_groups) || !count(e.deliveries) ||
        !e.groups.every(g=>count(g.generation) && count(g.ready_members) && g.ready_members<=g.members.length &&
          count(g.free_slots) && count(g.pending_gpus) && g.members.every(count))) return false;
    trace.set(e.revision,e);
    last=e.revision;
    work=e.device_ms;
  }
  return r.requests.every((row,index)=>{
    const tenant=index?'beta':'alpha';
    return row.id===(four?'T00'+(index+1):'R001') && row.tenant===tenant && row.project===tenant+'-one' &&
      row.result_key===`host-v1/${r.dataset}/${tenant}/${row.project}/token/${row.id}/whole` &&
      Array.isArray(row.attempts) && row.attempts.length && row.attempts.every((a,j)=>validAttempt(a,j,trace,i.case,same)) &&
      row.deliveries===row.attempts.filter(a=>a.published).length && row.deliveries<=1 &&
      row.device_ms===sum(row.attempts,'device_ms') && count(row.delivered_tokens) &&
      count(row.qualified_at_close) && count(row.pending_tokens) && count(row.qualified_tokens) &&
      row.qualified_tokens+row.pending_tokens<=row.delivered_tokens && row.next_window_tokens===0;
  }) && work===sum(r.requests,'device_ms') && trace.get(last).deliveries===sum(r.requests,'deliveries');
}
export function controls(view,i) {
  const picker=(name,field,items)=>`<label>${name}<select data-token-case="${field}">${opts(items,i[field])}</select></label>`;
  return `<div class="tk-flow-filter">
    ${view==='loss'?picker('历史轨迹','token_delivery',datasets):picker('供数条件','case',cases)}
    ${picker('交付评价','quality',qualities)}
    <span>${icon('clock',15)} 仅回放样例，不改变当前集群</span></div>`;
}
function overview(r) {
  const list=r.requests, history=r.dataset!=='four';
  const caption=history?'百请求中仅汇总 R001':'3 个请求 · 2 个租户';
  const kpi=(name,text,hint)=>`<div><span>${name}</span><strong>${text}</strong><small>${hint}</small></div>`;
  return `<section class="card tc-kpis tf-kpis" aria-label="本次回放总计">
    ${kpi('合格输出 Token',sum(list,'qualified_tokens'),caption)}
    ${kpi('已确认输出 Token',sum(list,'delivered_tokens'),sum(list,'deliveries')+' 份交付 · '+sum(list,'pending_tokens')+' 个待评')}
    ${kpi('实际尝试数',list.reduce((n,a)=>n+a.attempts.length,0),'同一逻辑结果仅交付一次')}
    ${kpi('归因逻辑设备秒',amount(sum(list,'device_ms')),'其中中断 '+amount(sum(list,'lost_device_ms'))+' · 不折价')}
    </section>`;
}
function heatmap(r,step) {
  const chosen=r.trace.find(s=>s.revision===step)||r.trace.find(s=>s.action==='fail')||r.trace.at(-1);
  const n=r.trace.length;
  const hint=e=>`修订 ${e.revision}，${outcomes[e.action]||e.action} ${e.target}，${e.pending_gpus} 卡待核销`;
  const cells=r.trace.map(e=>`<button data-do="token-step" data-value="${e.revision}"
      aria-pressed="${e===chosen}" title="${esc(hint(e))}" aria-label="${esc(hint(e))}">
      <b>${e.revision}</b>${e.groups.map(g=>`<span class="tf-${esc(g.state)}">${g.ready?'●':g.pending_gpus?'!':'–'}</span>`).join('')}
      <small>${e.pending_gpus}</small></button>`).join('');
  const now=chosen.groups.map(g=>`<section class="tf-group">
    <div><strong>${esc(g.id)} · 第 ${g.generation} 代</strong>
    <span class="tf-${esc(g.state)}">${esc(states[g.state]||g.state)}</span></div>
    <div class="tf-members">${g.members.map(m=>`<span>N${m}</span>`).join('')}</div>
    <small>就绪成员 ${g.ready_members} / ${g.members.length}　待核销 ${g.pending_gpus} 卡　空闲 ${g.free_slots} / ${g.slot_limit} 槽</small>
  </section>`).join('');
  return card('副本状态与故障范围',`<div class="tf-map">
      <div class="tf-map-label"><b>修订</b>${r.groups.map(g=>`<b>${esc(g.id)}</b>`).join('')}<b>待核销卡</b></div>
      <div class="tf-map-scroll"><div class="tf-grid" style="--steps:${n}">${cells}</div></div>
    </div><div class="tf-legend"><span>● 可接单</span><span>! 隔离待核销</span><span>– 已排空</span>
      <small>按修订选择观察点，列宽不代表时间。</small></div>
    <div class="tf-point"><strong>修订 ${chosen.revision} · ${esc(outcomes[chosen.action]||chosen.action)} ${esc(chosen.target)}</strong>
      <span>${chosen.online_gpus} 卡在线　${chosen.ready_groups} 个可接组　R001 交付 ${chosen.deliveries} 次　已归因 ${amount(chosen.device_ms)}</span></div>
    <div class="tf-groups">${now}</div>
    <p class="tk-foot">${r.dataset==='single8'?'唯一副本受损，无备用组。未见完整恢复证明，仍保留整组占用。':
      r.dataset==='retry3'?'同一组经历排空、换代、两成员失联和回退。只恢复一名成员时保留整组占用。末次重置保留此前交付。':
      'G1 失联后由 G2 重试。交付与 G1 清理分开核对，不能用成功交付代替资源回收。'}</p>`,
    `<span class="tk-note">${datasets[r.dataset]} · ${n} 个观察点</span>`);
}
function requests(r,id) {
  return `<div class="tf-roots" role="group" aria-label="选择请求">${r.requests.map(row=>
    `<button data-do="token-target" data-value="${row.id}" aria-pressed="${row.id===id}">
      <strong>${esc(row.id)} · ${row.mode==='online'?'在线':'离线批次'}</strong>
      <span>${esc(scopeNames[row.project])} · ${row.delivered_tokens} 个已确认</span>
      <small>${row.mode==='batch'?'同批并发 · ':''}${esc(states[row.attempts.at(-1).outcome])}</small></button>`).join('')}</div>`;
}
function supply(a) {
  const s=a.supply;
  const bar=(label,v,unit,max,classes='')=>`<div class="tf-bar ${classes}"><span>${label}</span>
    <div><i style="width:${100*v/max}%"></i></div><b>${number(v)} ${unit}</b></div>`;
  const observed=s.reason==='unauthorized'?'未申请缓冲':s.released?'缓冲已归还':'待核对';
  return `<div class="tf-evidence"><div>
    ${bar('逻辑前缀',s.logical_tokens,'',45)}
    ${bar('连续可见',s.visible_tokens,'',45,'tf-visible')}
    ${bar('实际消费',s.consumed_tokens,'',45,'tf-read')}
    <small>按逻辑位置计数，跨分片不重复。${s.unused_tokens} 个可见位置未用。</small>
    </div><div>
    ${bar('传输',s.transferred_bytes/1024,'KiB',48)}
    ${bar('未用搬运',s.unused_bytes/1024,'KiB',48,'tf-unused')}
    ${bar('完成读者',s.completed_readers,'/ 12',12,'tf-read')}
    <small>完整分片 ${s.complete_shards} / 4　${observed} · 仅本次内存缓冲</small></div></div>`;
}
function attempt(a) {
  const s=a.supply;
  const stepText=(x)=>x.at_ms==null?(a.compute_ms && ['prefill','decode'].includes(x.name)?'未分段':'—'):'+'+ms(x.at_ms);
  const pipeline=a.stages.map(t=>`<div class="${t.at_ms==null?'tf-absent':''}">
    <span>${labels[t.name]}</span><b>${stepText(t)}</b></div>`).join('');
  return `<section class="tf-attempt">
    <div class="tf-title"><strong>尝试 ${a.attempt} · ${esc(a.group)} / 第 ${a.generation} 代</strong>
      <span>${a.members.map(n=>'N'+n).join(' · ')}</span>
      <b class="${a.published?'tk-gain':'tk-warn'}">${esc(states[a.outcome])}${a.published?' · 唯一提交':''}</b></div>
    <div class="tf-ribbon">${pipeline}</div>
    <div class="tf-details">
      <span>槽可用 <b>${ms(a.queue_ms)}</b></span><span>供数就绪 <b>${ms(s.data_ready_ms)}</b></span>
      <span>额外等待 <b>${ms(s.blocked_ms)}</b></span><span>计算 <b>${ms(a.compute_ms)} × ${a.cards} 卡</b></span>
      <span>本次归因 <b>${amount(a.device_ms)}</b></span></div>
    ${s.reason!=='ready'||!s.consumed_tokens?`<p class="tf-explain">${esc(cases[a.outcome==='unused'?'unused':s.reason])} · 未计为有效复用或合格交付，已发生的搬运单列。</p>`:''}
    ${supply(a)}
  </section>`;
}
function details(row) {
  const verdict=row.deliveries===0?'未确认交付':qualities[row.quality];
  const tick=(label,n)=>`<div><span>${label}</span><b>${n}</b></div>`;
  return card(esc(row.id)+' · 完整请求',row.attempts.map(attempt).join('')+
    `<div class="tf-window">${tick('已交付',row.delivered_tokens)}
      ${tick('原窗封窗时合格',row.qualified_at_close)}${tick('补证后原窗合格',row.qualified_tokens)}
      ${tick('下一窗新增',row.next_window_tokens)}${tick('仍待评价',row.pending_tokens)}</div>
    <p class="tk-foot">${row.quality==='late'?'在第 2 窗补评通过，仅修订第 1 窗。':
      row.quality==='failed'?'评价未通过，保留交付记录和全部损耗。':row.quality==='timeout'?'超过样例交付时限，实际消耗仍保留。':
      row.quality==='pending'?'评价未到，合格产量待核。':''}
      时间线相对根请求入队，槽位和供数耗时相对本次尝试。每窗 10 秒，右边界属于下一窗。供数和设备时间来自合成回放。</p>
    <details class="tk-method"><summary>${icon('guide',15)} 结果标识与依据</summary>
      <p>${esc(row.result_key)}</p><p>${row.model?`Host 参考模型 ${esc(row.model)}，分词 ${esc(row.tokenizer)}。阶段按逻辑步计时，已消费前缀不代表实际节支。`:
        '供数为按尝试重放的本机样例，历史仅记录合计计算与绑定。模型、分词和分段时延缺少独立证据。交付确认与时限评价是新增模拟条件。'}</p>
      <p>多次尝试的搬运与计算各自保留。不同轨迹分别核对，逻辑设备秒不直接换算成费用。</p></details>`,
    `<span class="tk-note">${esc(scopeNames[row.project])} · ${esc(verdict)}</span>`);
}
export function report(r,target,step) {
  const row=r.requests.find(x=>x.id===target)||r.requests[0];
  return overview(r)+(r.dataset==='four'?requests(r,row.id):heatmap(r,step))+details(row);
}
