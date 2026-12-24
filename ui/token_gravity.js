// Closed local exercise. Recompute each forecast independently of the host,
// including integer rounding on cumulative bytes sharing one physical link.
import {badge,card,link} from './common.js';
import {button,fields,form,picker,toggle,validate,values} from './token_business.js';

export const mark='逻辑时钟 · 预计值 · 不派发';
const spec={
  slot_ms:['G1 排队','ms',600],
  local_ms:['G2 排队','ms',600],
  rate_kib_ms:['有效速率','KiB/ms',64,false,1],
  busy_kib:['已占用','KiB',32],
  resident_ranks:['驻留分片','片',4],
};
const titles={A:'按需取数',B:'就近选址',C:'排队时预取',D:'加入驻留',E:'全量比较',F:'按需比较'};
const methods={
  A:'先选排队最短的组，拿到计算槽后再取数。',
  B:'两组都按需取数，比较哪一组能更早开工。',
  C:'仍选排队最短的组，尽量在等待计算槽时搬完数据。',
  D:'先扣除 G1 已驻留的分片，只搬尚缺的部分。',
  E:'对两组都估算排队和数据准备，选更早开工的一组。',
  F:'先检查排队最短的组。只要备数赶得上，就不用再算另一组的搬运时间。',
};
const reason={local:'已在本地',on_demand:'按需取数',overlap:'提前准备',no_overlap:'无需排队',
  protected:'保护前台',stale:'提示过期'};
const presets={cold:['全部冷读',{resident_ranks:'0'}],
  busy:['出口紧张',{resident_ranks:'0',busy_kib:'17'}],
  close:['近端反超',{resident_ranks:'0',local_ms:'90'}],
  fast:['带宽翻倍',{rate_kib_ms:'2'}]};
export const defaults=()=>({slot_ms:'80',local_ms:'110',rate_kib_ms:'1',busy_kib:'0',resident_ranks:'2',fresh:true,strategy:'F'});
export const preset=k=>Object.hasOwn(presets,k)?{...defaults(),...presets[k][1]}:null;
export function read(d){
  const {result,errors}=values(spec,d);
  return {input:{token_gravity:{...result,fresh:d.fresh}},errors};
}
export const problem=d=>validate(spec,read(d).errors);

export function controls(d){
  return form('同一请求，两组副本',`
    <div class="tc-section"><h3>快速对照</h3>
    <div class="ts-options">${Object.entries(presets).map(([key,[label]])=>
      button('preset',label,key,null,'ts-option')).join('')}</div></div>
    <div class="tc-section"><h3>计算槽 <span>每组 4 个成员</span></h3>
      ${fields(spec,d,['slot_ms','local_ms'])}
      <p>G1 需要四片数据。G2 已有本地副本，仍须等待它自己的计算槽。</p></div>
    <div class="tc-section"><h3>共享出口 <span>上限 80 KiB</span></h3>
      ${fields(spec,d,['rate_kib_ms','busy_kib'])}
      <p>为前台请求保留 16 KiB。在途字节占用余量，四片共用一条链路。</p></div>
    <div class="tc-section"><h3>G1 已驻留 <span>仅 D、E、F 计入</span></h3>
      ${picker('resident_ranks','已驻留的分片数量',{0:'0',1:'1',2:'2',3:'3',4:'4'},d.resident_ranks)}
      <p>每片 12 KiB，依次从第 1 片起驻留。</p>
      ${toggle('fresh','使用当前有效的数据提示',d.fresh)}</div>
    <div class="ts-end ts-actions">${link('就绪选组','token',{view:'ready'},'text-link','arrow')}
    ${link('查看连续供数','token',{view:'window'},'text-link','arrow')}
    ${link('核对四进程','token',{view:'cell'},'text-link','arrow')}</div>`);
}

function candidate(p,id,g){
  const local=g==='G2',slot=local?p.local_ms:p.slot_ms;
  const row={group:g,slot_ms:slot,visible_ms:null,start_ms:null,extra_ms:null,copy_kib:null,preload:false,reason:'stale'};
  if (!p.fresh) return row;
  const n=local?4:'DEF'.includes(id)?p.resident_ranks:0;
  const bytes=(4-n)*12;
  const how=!bytes?'local':'AB'.includes(id)?'on_demand':!slot?'no_overlap':
    bytes+p.busy_kib>64?'protected':'overlap';
  const preload=how==='overlap';
  const v=[18,16,24,52].map((tail,i)=>i<n?0:tail+(preload?0:slot)+Math.ceil(12*(i+1-n)/p.rate_kib_ms));
  const start=Math.max(slot,...v);
  return {...row,preload,reason:how,visible_ms:v,copy_kib:bytes,start_ms:start,extra_ms:start-slot};
}
export function matches(i,r,same){
  const inputs=i.token_gravity;
  const rows=Object.keys(titles).map(policy=>{
    const first=inputs.slot_ms<=inputs.local_ms?'G1':'G2';
    let best=candidate(inputs,policy,first);
    const both=inputs.fresh && ('BE'.includes(policy)||policy==='F'&&best.extra_ms>0);
    if (both) {
      const other=candidate(inputs,policy,first==='G1'?'G2':'G1');
      if (other.start_ms<best.start_ms) best=other;
    }
    return {policy,...best,evaluated:both?2:1};
  });
  return same(r,{schema:'tachy.token.gravity.v1',synthetic:true,source:'projection',
    resource_lease:false,execution_allowed:false,inputs,rows});
}

const ms=n=>n===null?'待复验':n+' ms';
const volume=n=>n===null?'待复验':n+' KiB';
export const metrics=items=>`<section class="card tc-kpis ts-stats" aria-label="结果摘要">
  ${items.map(([label,v,note,tone=''])=>`<div><span>${label}</span>
    <strong class="${tone}">${v}</strong><small>${note}</small></div>`).join('')}</section>`;

function compare(rows,selected){
  const end=Math.max(1,...rows.map(row=>row.start_ms??row.slot_ms));
  const width=n=>(100*n/end).toFixed(4)+'%';
  const bars=rows.map(r=>{
    const line=`<span class="ts-lane" aria-hidden="true">
      <i class="ts-wait" style="width:${width(r.slot_ms)}"></i>
      ${r.extra_ms?`<i class="ts-delay" style="width:${width(r.extra_ms)}"></i>`:''}
      ${r.preload?`<i class="ts-ahead" style="width:${width(Math.min(r.slot_ms,Math.max(...r.visible_ms)))}"></i>`:''}
      ${r.start_ms!==null?`<i class="ts-dot" style="left:${width(r.start_ms)}"></i>`:''}</span>`;
    return button('strategy',`<span class="ts-policy"><b>${r.policy}</b>${titles[r.policy]}</span>
      <span class="ts-group">${r.group}</span>${line}<span class="ts-duration">${ms(r.start_ms)}</span>
      <span class="ts-extra">${r.extra_ms===null?'待复验':'等数据 '+ms(r.extra_ms)}</span>`,
      r.policy,selected,'ts-row');
  }).join('');
  return card('六种做法，何时开工',`<div class="ts-compare">
      <div class="ts-key"><span>排队</span><span>等数据</span><span>与排队重叠的准备时间</span><span>开工</span></div>
      <div class="ts-rows" role="group" aria-label="选择做法查看分片">${bars}</div>
      <p class="ts-note">共用 0 至 ${end} ms 时间尺。选择任意一行核对分片。时钟从请求入队起算。</p>
    </div>`,badge('','slate','逻辑毫秒'),'ts-card');
}

function detail(p,r){
  const stale=r.reason==='stale';
  const end=Math.max(1,r.start_ms??r.slot_ms);
  const last=r.visible_ms?Math.max(...r.visible_ms):null;
  const parts=[0,1,2,3].map(j=>{
    const v=r.visible_ms?.[j];
    const label=stale?'未知':v===0?'本地':ms(v);
    return `<div><span>分片 ${j+1}</span><strong>${label}</strong>
      <div class="ts-part"><i style="width:${100*(v||0)/end}%"></i></div></div>`;
  }).join('');
  const why=stale?'提示已过期。只按排队长短选择，取数时间和字节数保留未知。':
    r.reason==='protected'?`需搬 ${volume(r.copy_kib)}，提前准备仅剩 ${volume(64-p.busy_kib)}，保留前台余量，改为按需取数。`:
    r.reason==='local'?'所选副本无需新增复制，消费前仍要重新核对四份回执。':
    `最后一片在 ${ms(last)} 就绪，计算槽在 ${ms(r.slot_ms)} 可用。${r.extra_ms?'还要等 '+ms(r.extra_ms)+'。':'数据能赶上。'}`;
  return card(`${r.policy} · ${titles[r.policy]} · ${r.group}`,`<div class="ts-detail">
      <div class="ts-parts">${parts}</div>
      <div class="ts-why"><p>${methods[r.policy]}</p><p>${why}</p></div>
      <div class="ts-meta"><span>预计复制 <b>${volume(r.copy_kib)}</b></span>
        <span>备数估算 <b>${r.evaluated} 组</b></span><span>预取余量 <b>${volume(64-p.busy_kib)}</b></span></div>
    </div>`,badge('',stale||r.reason==='protected'?'amber':'blue',reason[r.reason]));
}
export function report({inputs:p,rows},d){
  const [a,,,,,f]=rows;
  const selected=rows.find(r=>r.policy===d.strategy)||f;
  const saved=f.start_ms===null?null:a.start_ms-f.start_ms;
  return metrics([
    ['按需比较 F · '+f.group,ms(f.start_ms),'预计最早开工'],
    ['比 A 提前',ms(saved),'A 按需取数 '+ms(a.start_ms),saved?'tk-gain':''],
    ['F 额外等数据',ms(f.extra_ms),'排队 '+ms(f.slot_ms),f.extra_ms?'tk-warn':''],
    ['F 预计搬入',volume(f.copy_kib),reason[f.reason]]
  ])+compare(rows,selected.policy)+detail(p,selected)+
    `<details class="card ts-method"><summary>如何推算，哪些还没有测量</summary>
    <p>每片按顺序使用同一出口。将累计搬入量除以速率，向上取整，再分别加上 18、16、24、52 ms 的布局和同步时间。开工取排队与最晚可见时刻中的较大值。</p>
    <p>这里只对照固定请求。后台驻留本身有成本，本次只计新增复制。网络、GPU、实际模型吞吐、运行费用和客户交付均未测量。</p></details>`;
}
