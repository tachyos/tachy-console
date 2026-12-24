// All three paths include demand traffic. Changing the focused phase
// or path never changes the payload, the source or the exported report.
import {action,badge,card,link} from './common.js';
import {timing} from './token_decision.js';
import {button,fields,form,picker,toggle,validate,values} from './token_business.js';
import {metrics} from './token_gravity.js';

export const mark='本机合成时刻 · CPU 参考计算';
const spec={
  gap_ms:['到达间隔','ms',120,false,1],lead_ms:['提前量','ms',160,false,1],
  wire_kib_ms:['出口总速率','KiB/ms',4,false,1],held_kib:['原有占用','KiB',112],
  root_kib:['预取上限','KiB',384],target_ms:['开工目标','ms',1600,false,1],
};
const modes={demand:'全按需',once:'仅到达时',queued:'事件重试'};
const keys=Object.keys(modes);
const cases={normal:'正常供数',late:'读者晚退',cancel:'复制后取消',corrupt:'末页内容不符',rebound:'临读换代'};
const presets={
  slow:['晚退反例',{case:'late',phase:'1'}],
  fast:['速率翻倍',{wire_kib_ms:'2',phase:'6'}],
  edge:['占用 64 KiB',{held_kib:'64',phase:'2'}],
  blocked:['占用 65 KiB',{held_kib:'65',phase:'2'}],
};
export const defaults=()=>({case:'normal',gap_ms:'32',lead_ms:'80',wire_kib_ms:'1',held_kib:'0',
  root_kib:'384',target_ms:'180',phase:'6',mode:'queued',expand:false,objective:'f'});
export function preset(k,current){
  if(k==='single') return {...defaults(),expand:true,gap_ms:'120',lead_ms:'160',wire_kib_ms:'4'};
  return Object.hasOwn(presets,k)?{...defaults(),expand:!!current?.expand,...presets[k][1]}:null;
}
export function read(d){
  const {result,errors}=values(spec,d);
  const key=d.expand?'token_expand':'token_batch';
  return {input:{[key]:{case:d.case,...result}},errors};
}
export const problem=d=>validate(spec,read(d).errors);
export function controls(d){
  return form('同量对照 · 八笔请求',`
    <div class="tc-section"><h3>快速对照 <span>重置后应用预设</span></h3>
      <div class="ts-options">${Object.entries(presets).map(([k,[label]])=>button('preset',label,k,null,'ts-option')).join('')}</div>
      ${toggle('expand','只展开中选组',d.expand)}
      <p>勾选后同时核对两种规划，查看逐笔分片明细数。</p></div>
    <div class="tc-section"><h3>到达与开槽 <span>每笔 48 KiB</span></h3>
      ${fields(spec,d,['gap_ms','lead_ms'])}
      <p>每笔到达后，等完提前量，两组同时开槽。只要有到期请求，下一笔优先按需发送。</p></div>
    <div class="tc-section"><h3>单条共享链路 <span>总容量 160 KiB</span></h3>
      ${fields(spec,d,['wire_kib_ms','held_kib'])}
      ${fields(spec,d,['root_kib','target_ms'])}
      <p>前台保留 48 KiB。预取累计不退，按需不扣预取额度。已发整笔不能中断。目标仅用于事后核对。</p></div>
    <div class="tc-section"><h3>故障与回收 <span>只改变首笔</span></h3>
      <div class="ts-options ss-cases">${Object.entries(cases).map(([k,label])=>button('case',label,k,d.case,'ts-option')).join('')}</div>
      <p>晚退把开工后持有时间从 8 延长到 72 ms。取消、校验失败或换代会拦截首笔开工。</p>
      <div class="ts-actions">${action('重跑一次','token-retry','','small-btn','refresh')}${link('连续调度','token',{view:'stream'},'text-link','arrow')}</div></div>`);
}

function candidates(live,now,gate,rate){
  const options=[];
  for(const [group,tails] of [['G1',[18,16,24,52]],['G2',[8,8,8,10]]]){
    if(live.filter(x=>x.group===group).length>=2) continue;
    const visible_ms=tails.map((t,k)=>now+t+(k+1)*12/rate);
    options.push({group,visible_ms,predicted_ms:Math.max(gate,...visible_ms)});
  }
  return options;
}

// Derive every transfer from arrivals, gates and live exits. A synthetic
// release only affects this same simulation and cannot authorize a new read.
function simulate(p,mode){
  const rate=p.wire_kib_ms, rows=Array(8).fill(null), waits=[];
  const pending=rows.map((_,i)=>({i,a:i*p.gap_ms,gate:i*p.gap_ms+p.lead_ms}));
  let now=0, live=[], peak=p.held_kib, prepaid=0, end=0;
  while(pending.length){
    const first=pending[0];
    now=Math.max(now,first.a);
    live=live.filter(x=>x.release_ms>now);
    const held=p.held_kib+48*live.length;
    let pick=-1;
    if(now>=first.gate){
      if(held<=112) pick=0;
    }else if(held<=64 && prepaid*48+48<=p.root_kib){
      if(mode==='queued') pick=0;
      if(mode==='once') pick=pending.findIndex(x=>x.a===now);
    }
    if(pick<0){
      const times=[first.gate,...live.map(x=>x.release_ms),...pending.map(x=>x.a)];
      now=Math.min(...times.filter(t=>t>now));
      continue;
    }
    const [{a,i,gate}]=pending.splice(pick,1);
    const fault=i?'normal':p.case, ok=fault==='normal'||fault==='late';
    const groups=candidates(live,now,gate,rate);
    const selected=groups.reduce((x,y)=>y.predicted_ms<x.predicted_ms?y:x);
    const count=groups[0].predicted_ms===gate?1:groups.length;
    const start=selected.predicted_ms;
    if(fault==='corrupt') selected.visible_ms[3]=null;
    if(ok) waits.push(start-a);
    if(now<gate) prepaid++;
    const handoff={...selected,slot_ms:Math.max(gate,now),admit_ms:now,start_ms:ok?start:null,
      release_ms:start+(fault==='late'?72:8),e_groups:groups.length,f_groups:count,index_groups:count,
      guard_calls:Number(ok||fault==='rebound'),readers:ok?12:0,input_tokens:ok?45:0,
      tokens:ok?[87,131,218]:[],copy_kib:48,unread_kib:ok?0:48};
    live.push(handoff);
    end=Math.max(end,handoff.release_ms);
    peak=Math.max(peak,held+48);
    rows[i]={phase:i+1,arrival_ms:a,gate_ms:gate,route:now<gate?'prefetch':'demand',
      outcome:ok?'started':fault,wire_end_ms:now+48/rate,handoff};
    now+=48/rate;
  }
  const n=waits.length;
  return {rows,totals:{starts:n,prefetch:prepaid,demand:8-prepaid,charged_kib:prepaid*48,copy_kib:384,
    met:waits.filter(t=>t<=p.target_ms).length,unread_kib:(8-n)*48,readers:n*12,input_tokens:n*45,
    output_tokens:n*3,worst_start_ms:n===8?Math.max(...waits):null,
    last_start_ms:n===8?Math.max(...rows.map(r=>r.handoff.start_ms)):null,
    end_ms:end,wire_ms:384/rate,peak_held_kib:peak,final_held_kib:p.held_kib}};
}
export function matches(input,r,same){
  if(!input||Object.keys(input).length!==1) return false;
  const expand=Object.hasOwn(input,'token_expand');
  const p=expand?input.token_expand:input.token_batch;
  if(!p||!Object.hasOwn(cases,p.case)||typeof p.case!=='string'||Object.keys(p).length!==7 ||
     !Object.entries(spec).every(([k,[,,max,,min=0]])=>Number.isSafeInteger(p[k])&&p[k]>=min&&p[k]<=max)) return false;
  const paths=Object.fromEntries(keys.map(k=>[k,simulate(p,k)]));
  if(expand) for(const path of Object.values(paths)){
    const groups=path.rows.reduce((sum,row)=>sum+row.handoff.f_groups,0);
    path.work={published_shards:64,groups,matched:8,reference_shards:4*groups,planned_shards:32};
  }
  const kind=expand?'expand':'batch';
  return same(r,{schema:`tachy.token.${kind}.v1`,source:'host-'+kind,synthetic:true,execution_allowed:false,
    resource_lease:false,inputs:p,comparable:keys.every(k=>paths[k].totals.starts===8),...paths});
}

const diff=(n,base)=>n===base?'持平':(n<base?'早 ':'晚 ')+Math.abs(n-base)+' ms';
const wait=r=>r.handoff.start_ms==null?null:r.handoff.start_ms-r.arrival_ms;
const at=t=>t==null?'未启动':t+' ms';
const route=r=>r.route==='prefetch'?'预取':'按需';
const facts=items=>`<dl class="ss-facts">${items.map(([k,v])=>`<div><dt>${k}</dt><dd>${v}</dd></div>`).join('')}</dl>`;
function summary(d){
  const q=d.queued.totals, base=d.demand.totals;
  const copy=['每路总复制',q.copy_kib+' KiB',`含未读 ${q.unread_kib} KiB`];
  return metrics(d.comparable?[
    ['重试 · 整批归还',q.end_ms+' ms',q.end_ms===base.end_ms?'与全按需持平':'比全按需'+diff(q.end_ms,base.end_ms),'tc-current'],
    ['重试 · 目标内开工',q.met+' / 8',`全按需 ${base.met} 笔 · 一次 ${d.once.totals.met} 笔`],
    ['重试 · 最慢等待',q.worst_start_ms+' ms',`目标 ≤ ${d.inputs.target_ms} ms`,q.met===8?'tk-gain':'tk-warn'],copy]:[
    ['同量对照','已暂停','三路均缺首笔开工','tk-warn'],
    ['各路实际启动',q.starts+' / 8','保留其余逐笔证据'],
    ['各路参考输出',q.output_tokens+' 词元',`实际输入 ${q.input_tokens} 词元`],copy]);
}
function wire(d,idx,mode){
  const end=Math.ceil(Math.max(...keys.map(k=>d[k].totals.end_ms))/20)*20;
  const rows=keys.map(k=>{
    const t=d[k].totals;
    const blocks=[...d[k].rows].sort((a,b)=>a.handoff.admit_ms-b.handoff.admit_ms).map(r=>{
      const x=r.handoff.admit_ms, len=r.wire_end_ms-x;
      const label=`${modes[k]}第 ${r.phase} 笔 · ${route(r)} · ${x}–${r.wire_end_ms} ms`;
      return `<button type="button" data-do="business-option" data-value="trace/${k}.${r.phase}"
        class="bt-block bt-${r.route}${idx+1===r.phase?' chosen':''}" aria-pressed="${mode===k && r.phase===idx+1}" aria-label="${label}" title="${label}"
        style="left:${100*x/end}%;width:${len*100/end}%"><span>${r.phase}</span></button>`;
    }).join('');
    return `<div class="bt-lane"><strong>${modes[k]}</strong>
      <div class="bt-track">${blocks}<i style="left:${t.end_ms*100/end}%"></i></div>
      <span>${t.prefetch} / ${t.demand}</span><b>${t.end_ms} ms</b></div>`;
  }).join('');
  const q=d.queued.totals, o=d.once.totals;
  const met=q.met===o.met?'达标笔数相同':`达标${q.met>o.met?'多':'少'} ${Math.abs(q.met-o.met)} 笔`;
  const sentence=d.comparable?
    `与仅到达时尝试一次相比，事件重试整批归还${diff(q.end_ms,o.end_ms)}，${met}。三路各发送 ${q.wire_ms} ms。`:
    `首笔${cases[d.inputs.case]}，每路已复制 48 KiB 未读。归还时刻只用来查占用，不计算同量收益。`;
  const row=d[mode].rows[idx], h=row.handoff;
  return card('同一出口 · 三次独立运行',`<div class="ss-body">
    <div class="ss-legend"><span class="bt-pre">提前预取</span><span class="bt-fg">按需发送</span>
      <span class="bt-stop">全部归还</span>数字为请求编号</div>
    <div class="bt-lane bt-title"><span>策略</span><div class="ss-axis">
      ${[0,1,2,3,4].map(n=>`<span>${n*end/4}${n===4?' ms':''}</span>`).join('')}</div>
      <span>预取 / 按需</span><span>归还</span></div>
    ${rows}
    <div class="ss-note bt-finding"><b>${d.comparable?'同量核对':'未齐八笔'}</b><span>${sentence}</span></div>
    <div class="bt-selection"><b>第 ${idx+1} 笔 · ${modes[mode]}</b><span>${route(row)} ${h.admit_ms}–${row.wire_end_ms} ms</span>
      <span>${h.group} ${h.start_ms===null?'未开工':at(h.start_ms)+' 开工'}</span><span>${at(h.release_ms)} 归还</span>
      ${d[mode].work?`<span class="bx-inline">本笔明细 ${4*h.f_groups} → 4 条</span>`:''}</div>
    <p class="ss-help">全按需等开槽再取。仅到达时尝试一次预取，错过就转按需。事件重试在出口空闲或空间归还时重查队首。点传输条可选中对应笔次和策略。</p>
    </div>`,badge('','slate',`${d.inputs.wire_kib_ms} KiB/ms · 串行发送`),'ss-card bt-wire');
}
function matrix(d,idx){
  const goal=d.inputs.target_ms;
  const columns=d.queued.rows.map((row,j)=>{
    const times=keys.map(k=>wait(d[k].rows[j]));
    const delta=times[2]-times[1];
    const label=`第 ${j+1} 笔，`+keys.map((k,i)=>modes[k]+(times[i]==null?'未开工':'等 '+at(times[i]))).join('，');
    return `<button class="bt-phase" data-do="business-option" data-value="phase/${j+1}"
      aria-pressed="${idx===j}" aria-label="${label}"><b>第 ${j+1} 笔</b>
      ${times.map(t=>`<span class="${t==null?'bt-na':t<=goal?'bt-ok':'bt-miss'}">${t??'—'}</span>`).join('')}
      <strong class="${!d.comparable?'':delta>0?'tk-warn':delta<0?'ss-ok':''}">${!d.comparable?'—':delta>0?'+'+delta:delta<0?'−'+Math.abs(delta):'0'}</strong></button>`;
  }).join('');
  const labels=keys.map(k=>`<span>${modes[k]}</span>`).join('');
  const counts=keys.map(k=>`<b>${d[k].totals.met}/8</b>`).join('');
  const later=d.queued.rows.filter((r,j)=>wait(r)>wait(d.once.rows[j])).map(r=>r.phase);
  const info=d.comparable?(later.length?`重试让第 ${later.join('、')} 笔更晚开工。`:'逐笔核对，事件重试没有推迟任何一笔。'):
    '缺少实际开工时刻，停用等待差值。';
  return card('逐笔开工等待 · ms',`<div class="ss-body">
    <div class="bt-grid" role="group" aria-label="按请求编号查看等待">
      <div class="bt-label"><b>策略</b>${labels}<small>重试 − 一次</small></div>
      ${columns}
      <div class="bt-count"><span>达标</span>${counts}<small>笔</small></div>
    </div>
    <div class="bt-foot"><span class="ss-ok">达标 ≤ ${goal} ms</span><span class="tk-warn">超时 &gt; ${goal} ms</span><span>— 未开工或不可比</span></div>
    <div class="ss-impact">${info}</div>
    <p class="ss-help">等待从各自到达开始算。差值用事件重试减去仅到达时的等待，负数表示提前。点选笔次可查看交接。</p>
    </div>`,badge('','slate','含开槽前等待'),'ss-card bt-waits');
}

// Each small rectangle represents the four shards of one group. Only a
// completed, independently checked expansion report can draw this panel.
function expansion(d,idx,mode){
  if(d.schema!=='tachy.token.expand.v1') return '';
  const panels=keys.map(k=>{
    const w=d[k].work;
    const saved=w.reference_shards-w.planned_shards;
    const buttons=d[k].rows.map((r,j)=>{
      const h=r.handoff;
      const states=['G1','G2'].map(g=>g===h.group?'full':h.f_groups===2?'summary':'skip');
      const labels=states.map(key=>({full:'展开',summary:'只读摘要',skip:'未评估'})[key]);
      const marks=states.map((key,i)=>`<span class="bx-${key}">G${i+1}</span>`).join('');
      const name=`${modes[k]}第 ${j+1} 笔，G1 ${labels[0]}，G2 ${labels[1]}，在线明细 ${4*h.f_groups} 条变为 4 条`;
      return `<button type="button" data-do="business-option" data-value="work/${k}.${j+1}"
        aria-pressed="${mode===k&&idx===j}" aria-label="${name}" title="${name}"><b>${j+1}</b>${marks}</button>`;
    }).join('');
    return `<section class="bx-panel"><div class="bx-name"><b>${modes[k]}</b>
      <span>${w.groups} 组次 · ${w.matched}/8 笔一致</span></div>
      <div class="bx-count"><strong>${w.reference_shards} → ${w.planned_shards}</strong>
        <span>${saved?'少展开 '+saved+' 条':'原规划已早停 · 持平'}</span></div>
      <div class="bx-matrix" role="group" aria-label="${modes[k]}每笔选组">${buttons}</div></section>`;
  }).join('');
  const r=d[mode].rows[idx], h=r.handoff;
  const note=h.f_groups===2?`两组都需评估。只为 ${h.group} 生成 4 条明细，另一组只看摘要。`:
    h.e_groups===1?`只有 ${h.group} 可用。新旧规划均生成 4 条明细。`:
    `${h.group} 可以准时开工，原规划已在第一组停止。两边均生成 4 条明细。`;
  return card('在线生成的分片明细',`<div class="ss-body">
    <div class="bx-caption"><div class="ss-legend"><span class="bx-done">展开 4 片</span><span class="bx-read">只看摘要</span>
      <span class="bx-none">未评估</span>数字为请求编号</div>
      ${button('preset','预设 · 首组即满足','single',null,'ts-option')}</div>
    <div class="bx-set">${panels}</div>
    <div class="ss-note"><b>第 ${idx+1} 笔 · ${modes[mode]}</b><span>${note}${h.start_ms==null?'该笔未启动，仍计入规划核对。':''}</span></div>
    <p class="ss-help">每路提前汇总 ${d.queued.work.published_shards} 片的相对时差。在线重查授权、槽位和余量，逐笔核对目标、时刻和预取量，再提交新计划。明细条数只计在线规划，未含前期汇总、核对或临读开销，不能换算为吞吐提升。</p>
    </div>`,badge('','slate','逐组展开 → 只展开中选组 · 条'),'ss-card bx-card');
}

function evidence(d,idx,mode){
  const r=d[mode].rows[idx], h=r.handoff;
  const ready=h.visible_ms.every(t=>t!==null)?Math.max(...h.visible_ms):null;
  const message=r.outcome==='started'?
    (h.admit_ms===r.gate_ms?'这笔恰好在开槽时发送，走按需通道。':
      r.route==='prefetch'?`提前 ${r.gate_ms-h.admit_ms} ms 发出，预扣 48 KiB。`:
      `开槽后 ${h.admit_ms-r.gate_ms} ms 开始按需发送。`)+
      (ready<=r.gate_ms?`开槽时数据已齐。`:`开槽后 ${ready-r.gate_ms} ms 数据到齐。`)+
      (d.inputs.case==='late'&&!idx?'开工 8 ms 后仍有读者，直到第 72 ms 才能归还。':''):
    ({corrupt:'第四片缺少完整回执，不进入借页复核。',cancel:'此前复制成功，取消后禁止借页开工。',rebound:'四片都曾可见，临读时注册代次改变，复核拦截。'})[r.outcome];
  const factsByPath=keys.map(k=>{
    const x=d[k].rows[idx], y=x.handoff;
    return `<button class="bt-choice" data-do="business-option" data-value="mode/${k}" aria-pressed="${mode===k}">
      <b>${modes[k]}</b><span>${route(x)} · ${y.group}</span>
      <span>${y.admit_ms}–${x.wire_end_ms}</span><span>${y.start_ms??'—'}</span><span>${y.release_ms}</span></button>`;
  }).join('');
  return card(`第 ${idx+1} 笔 · 交接核对`,`<div class="ss-body">
    <div class="ss-meta"><span>到达 ${r.arrival_ms} ms · 开槽 ${r.gate_ms} ms</span><span>绝对时刻 · ms</span></div>
    <div class="bt-choice bt-head"><span>选策略</span><span>取数</span><span>传输</span><span>开工</span><span>归还</span></div>
    ${factsByPath}
    <div class="ss-note"><b>${modes[mode]}</b><span>${message}</span></div>
    <h3>${h.group} · 四片可见 <small>各成员持有 3 页</small></h3>
    <div class="ss-ranks">${h.visible_ms.map((t,i)=>`<span class="${t==null?'failed':''}">成员 ${i+1}<b>${t==null?'未通过':at(t)}</b></span>`).join('')}</div>
    ${facts([['预计开工',at(h.predicted_ms)],['实际开工',at(h.start_ms)],['等待',wait(r)==null?'—':at(wait(r))],
      ['评估组数 E / F / 索引',`${h.e_groups} / ${h.f_groups} / ${h.index_groups}`],
      ['临读复核',h.guard_calls+' 次'],['原页读者',h.readers+' 个'],['逻辑输入',h.input_tokens+' 词元'],
      ['参考输出',h.tokens.join(' · ')||'无']])}
    <p class="ss-help">只读索引事先汇总两组的 8 片提示。E 检查全部可用组，F 找到能准时开工的首组即可停止。三者都复核当下余量，只有 F 的完整计划能发起准备。</p>
    </div>`,badge('',h.start_ms==null?'amber':'green',h.start_ms==null?cases[r.outcome]:'已启动'),'ss-card bt-detail');
}
function usage(d){
  const rows=keys.map(k=>{
    const t=d[k].totals;
    const prep=t.charged_kib, demand=t.copy_kib-prep;
    const ready=d[k].rows.filter(r=>r.handoff.start_ms===r.gate_ms).length;
    const work=['e','f','index'].map(v=>d[k].rows.reduce((sum,r)=>sum+r.handoff[v+'_groups'],0));
    return `<div class="bt-usage"><div class="bt-item"><b>${modes[k]}</b><span>预取 ${prep} · 按需 ${demand} KiB</span></div>
      <div class="bt-strip" aria-hidden="true"><i style="width:${100*prep/t.copy_kib}%"></i></div>
      <div class="ss-meta"><span>峰值 ${t.peak_held_kib} KiB · 归还后 ${t.final_held_kib} KiB</span>
        <span>最晚开工 ${t.last_start_ms===null?'—':at(t.last_start_ms)}</span></div>
      <div class="ss-meta"><span>开槽即开工 ${ready} 笔</span><span>评估组数 E / F / 索引　${work.join(' / ')}</span></div></div>`;
  }).join('');
  const t=d.queued.totals;
  return card('预取量与选组工作量',`<div class="ss-body">
    ${rows}
    ${facts([['每路启动',t.starts+' 笔'],['原页读者',t.readers+' 个'],['逻辑输入',t.input_tokens+' 词元'],['参考输出',t.output_tokens+' 词元']])}
    <p class="ss-help">每路都复制 8 × 48 KiB。预取改变发送时机，不减少本例的总复制量。未读部分已包含在内。仅在三路八笔都启动且逐笔输入输出吻合时比较全批时差。</p>
    <p class="ss-help">本页两组同时开槽，链路包含按需流量。「连续调度」只运行预取获批的部分，参数含义不同。整批归还表示读者已退出、在途空间已释放，客户交付、GPU 吞吐与生产成本尚未测量。</p>
    <div class="ts-actions">${link('查看连续调度','token',{view:'stream'})}${link('核对单笔选组','token',{view:'ready'},'text-link','arrow')}</div>
    </div>`,badge('','slate','每路独立计量'),'ss-card bt-ledger');
}
// A read-only derivation of the selected admission. Rebuild capacity at
// admission time, even when request order and transmission order differ.
// The historical report has no measured decode duration or first token.
function firstToken(d,idx,{mode,objective}){
  const {rows}=d[mode], r=rows[idx], h=r.handoff;
  const title=`第 ${idx+1} 笔 · 开工与首词元`;
  const live=rows.map(x=>x.handoff).filter(x=>x.admit_ms<h.admit_ms&&h.admit_ms<x.release_ms);
  const options=candidates(live,h.admit_ms,r.gate_ms,d.inputs.wire_kib_ms);
  const next=link('另用 T001 核对下界与平局','token',{view:'prepare',focus:'choice'},'text-link','arrow');
  if(h.start_ms==null || options.length!==h.e_groups || !options.some(x=>x.group===h.group&&x.predicted_ms===h.start_ms))
    return card(title,`<div class="ss-body bt-shadow"><p>本笔未通过开工复核，停止首词元比较。实际首词元未采集。</p>${next}</div>`,
      badge('','amber','停止比较'),'ss-card');
  const optionsByTime=options.map(o=>{
    const target=o.group, start_ms=o.predicted_ms-r.arrival_ms;
    const decode_ms=r.gate_ms-r.arrival_ms+(target==='G1'?150:0);
    return {target,start_ms,decode_ms,gate_ms:h.slot_ms-r.arrival_ms,work_ms:40,
      first_ms:Math.max(start_ms+40,decode_ms)+10,tail_ms:10};
  });
  const best=optionsByTime.reduce((x,y)=>y.first_ms<x.first_ms?y:x);
  const selected=objective==='f'?h.group:best.target;
  const max=Math.max(...optionsByTime.map(o=>o.first_ms));
  const proof=options.map(o=>`<span>${o.group} 最后一片预计 ${Math.max(...o.visible_ms)-r.arrival_ms} ms 可见</span>`).join('');
  return `<div class="pp-host">${card(title,`<div class="pp-body pp-duo bt-shadow">
    <div class="pp-diagram">
      <div class="pp-eyebrow"><h3>${modes[mode]} · ${selected}</h3><span>相对本笔到达 · 预测</span></div>
      ${optionsByTime.map(x=>timing(x,max,selected)).join('')}
      <div class="pp-key prediction"><span>等待开工</span><span>预填充与交接</span><span>等待解码</span><span>生成首词元</span></div>
      <div class="pp-meta">${proof}</div>
    </div>
    <aside class="pp-note">
      <h3>原 F 选 ${h.group} · 首词元推演选 ${best.target}</h3>
      <p>准入时 ${options.length} 个可选。开工取预填充可用与末片可见的较晚时刻。解码耗时没有可证下界，全部展开，平局按实例编号。</p>
      <p>假设预填充与交接共 40 ms。虚线为解码可用，G1 在开槽后 150 ms，G2 在开槽时。两者就绪后再用 10 ms 生成首词元。</p>
      <p>本笔实际首词元未采集。只用原交接记录在页面推演，不改动后续请求或导出。</p>${next}
    </aside></div>`,picker('objective','本笔目标',{f:'最早开工 F',shadow:'最早首词元'},objective),'pp-card')}</div>`;
}

export function report(d,view){
  const idx=Number(view.phase)-1;
  return summary(d)+wire(d,idx,view.mode)+matrix(d,idx)+
    `<div class="bt-pair"><div class="bt-preview">${firstToken(d,idx,view)}</div>${expansion(d,idx,view.mode)}${evidence(d,idx,view.mode)}${usage(d)}</div>`;
}
