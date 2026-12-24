// One trace per request. The browser verifies the result before rendering,
// and selecting a row only changes the view of that same immutable report.
import {badge,card,link,number} from './common.js';
import {button,fields,form,toggle,validate,values} from './token_business.js';
import {metrics} from './token_gravity.js';

export const mark='准入回放 · 未实际搬运';
const spec={
  gap_ms:['到达间隔','ms',200,false,1],
  root_kib:['作业预取上限','KiB',384],
  link_kib_ms:['有效速率','KiB/ms',8,false,1],
  protect_kib_ms:['前台保留速率','KiB/ms',8],
  held_kib:['已有在途占用','KiB',144],
};
const presets={
  exact:['速率刚好',{gap_ms:'48',phase:'3'}],
  full:['在途满',{gap_ms:'24',link_kib_ms:'3',phase:'4'}],
  budget:['预算不足',{gap_ms:'100',root_kib:'95',phase:'2'}],
  cancel:['首笔取消',{cancel_first:true,phase:'2'}],
};
export const defaults=()=>({gap_ms:'32',root_kib:'384',link_kib_ms:'2',protect_kib_ms:'1',held_kib:'0',
  cancel_first:false,fresh:true,phase:'2'});
export const preset=key=>Object.hasOwn(presets,key)?{...defaults(),...presets[key][1]}:null;
export function read(d){
  const {result,errors}=values(spec,d);
  if(!errors.protect_kib_ms&&!errors.link_kib_ms&&result.protect_kib_ms>result.link_kib_ms)
    errors.protect_kib_ms='前台保留速率不能超过有效速率。';
  return {input:{token_window:{...result,cancel_first:d.cancel_first,fresh:d.fresh}},errors};
}
export const problem=d=>validate(spec,read(d).errors);
export function controls(d){
  return form('八次申请，共用一个出口',`
    <div class="tc-section"><h3>快速对照</h3>
      <div class="ts-options">${Object.entries(presets).map(([key,[label]])=>
        button('preset',label,key,null,'ts-option')).join('')}</div></div>
    <div class="tc-section"><h3>同一作业 <span>每笔 48 KiB</span></h3>
      ${fields(spec,d,['gap_ms','root_kib'])}
      <p>八个阶段依次申请，每笔四片。作业预取上限累计计算，取消和退出都不退回。</p></div>
    <div class="tc-section"><h3>共享速率 <span>最多积存 48 KiB</span></h3>
      ${fields(spec,d,['link_kib_ms','protect_kib_ms'])}
      <p>扣除前台保留量后，余下的带宽按毫秒补充预取额度。每笔需攒够 48 KiB 才能预取。</p></div>
    <div class="tc-section"><h3>在途空间 <span>160 KiB 中保留 16 KiB</span></h3>
      ${fields(spec,d,['held_kib'],true)}
      <p>已有占用在本窗内保持不变。新预取独占空间，核销后才释放。</p>
      ${toggle('cancel_first','首笔获准后立即取消',d.cancel_first)}
      ${toggle('fresh','使用当前有效的数据提示',d.fresh)}</div>
    <div class="ts-end">${link('查看实际的四进程退出','token',{view:'cell'},'text-link','arrow')}</div>`);
}

export function matches(input,report,same) {
  const p=input.token_window, net=p.link_kib_ms-p.protect_kib_ms;
  const rows=[],ends=[[],[]];
  let credit=net?48:0,used=0,peak=p.held_kib,end=0,cancelled=0;
  for(let i=0;i<8;i++) {
    const at_ms=i*p.gap_ms;
    for(const group of ends) while(group.length&&group[0]<=at_ms) group.shift();
    const held=p.held_kib+48*(ends[0].length+ends[1].length);
    const room=144-held, budget=p.root_kib-used;
    const g=ends[0].length<2?0:1;
    const outcome=!p.fresh?'stale':budget<48?'budget':room<48?'space':credit<48?'rate':
      i===0&&p.cancel_first?'cancelled':'admitted';
    const granted=outcome==='admitted'||outcome==='cancelled';
    const release_ms=granted?at_ms+52+Math.ceil(48/net):null;
    rows.push({phase:i+1,at_ms,group:'G'+(g+1),room_kib:room,credit_kib:credit,
      budget_kib:budget,outcome,release_ms});
    if(granted) {
      ends[g].push(release_ms);
      used+=48;
      credit=0;
      peak=Math.max(peak,held+48);
      if(outcome==='cancelled') cancelled++;
    }
    end=Math.max(end,at_ms,release_ms??0);
    credit=Math.min(48,credit+p.gap_ms*net);
  }
  const grants=used/48;
  const totals={grants,cancelled,deferred:8-grants,charged_kib:used,peak_held_kib:peak,
    final_held_kib:p.held_kib,end_ms:end,required_kib_s:Math.ceil(48000/p.gap_ms),
    available_kib_s:net*1000,rate_fit:net*p.gap_ms>=48};
  return same(report,{schema:'tachy.token.window.v1',source:'admission-replay',
    synthetic:true,execution_allowed:false,resource_lease:false,inputs:p,rows,totals});
}

const reason={admitted:'已批准',cancelled:'取消待退出',space:'在途满',rate:'速率不足',budget:'作业额度不足',stale:'提示过期'};
function trace(rows,end,chosen){
  const list=rows.map(r=>{
    const ok=r.release_ms!==null;
    const width=ok?100*(r.release_ms-r.at_ms)/end:0;
    const segment=`<span class="tw-axis" aria-hidden="true">
      <i class="tw-mark ${ok?r.outcome:'defer'}" style="left:${100*r.at_ms/end}%;width:${width}%"></i></span>`;
    return button('phase',`<span class="ts-policy"><b>${r.phase}</b>${r.group}</span>
      <span class="tw-arrive">${r.at_ms} ms</span>${segment}
      <span class="tw-release">${ok?'核销 '+r.release_ms+' ms':'未占用'}</span>
      <span class="tw-result ${r.outcome==='admitted'?'tk-gain':'tk-warn'}">${reason[r.outcome]}</span>`,
      r.phase,chosen,'ts-row tw-row');
  }).join('');
  return card('从申请到核销',`<div class="ts-compare">
    <div class="ts-key tw-key"><span>批准后占用</span><span>取消后等待退出</span><span>推迟预取</span></div>
    <div role="group" aria-label="选择申请查看当时的三项余量">${list}</div>
    <p class="ts-note">横轴共用 0 至 ${end} ms。点选一笔核对它到达时的余量。两组各有两个准备位置，优先用 G1。</p>
    </div>`,badge('','slate','逻辑时钟'),'ts-card');
}

function detail(r,t) {
  const data=[['在途空间',r.room_kib],['速率额度',r.credit_kib],['作业余量',r.budget_kib]];
  const held=r.release_ms!==null;
  const explanation={
    stale:'数据提示已经过期。本地余量仍可读，先停用提前供数。',
    budget:'作业累计的剩余额度不足 48 KiB。核销已有传输也不会补回这笔额度。',
    space:'在途空间不足 48 KiB。必须等先前的传输退出，保护区留给前台和恢复。',
    rate:'本笔的速率额度尚未攒到 48 KiB。退出只能释放在途空间，不能补回速率额度。',
    cancelled:`首笔已取消，在 ${r.release_ms} ms 前仍占用空间。速率额度按时间补充，作业已用量不变。`,
    admitted:`三项均足够。占用至 ${r.release_ms} ms，再释放 48 KiB 在途空间。`,
  };
  return card(`第 ${r.phase} 笔 · ${r.at_ms} ms · ${r.group}`,`<div class="ts-detail">
    <div class="ts-parts tw-balances">${data.map(([name,n])=>`<div>
      <span>${name}</span><strong>${n} KiB</strong>
      <div class="ts-part"><i class="${n<48?'tw-short':''}" style="width:${100*Math.min(48,n)/48}%"></i></div></div>`).join('')}</div>
    <div class="ts-why"><p>${explanation[r.outcome]}</p></div>
    <p class="ts-note">每条进度以单笔 48 KiB 为满格。全部核销后，仍有 ${t.final_held_kib} KiB 原占用。全窗未领取计算槽。</p>
    </div>`,badge('',held&&r.outcome==='admitted'?'green':'amber',reason[r.outcome]));
}

export function report({rows,totals:t,inputs:p},d) {
  const selected=rows.find(r=>String(r.phase)===d.phase)||rows[0];
  const note=!p.fresh?'数据提示已过期，八笔都不预取。':
    !t.rate_fit?'按这个间隔连续到达，预取需求超过共享出口可用速率。':
    t.deferred?'平均速率足够，仍有申请受在途空间或作业上限约束。':
    '平均速率足够，本窗八笔申请都获得预取许可。';
  return metrics([
    ['预取获准',t.grants+' / 8',`推迟 ${t.deferred} 笔 · 取消 ${t.cancelled} 笔`],
    ['所需速率',number(t.required_kib_s),'KiB/s · 每笔 48 KiB'],
    ['可用速率',number(t.available_kib_s),'KiB/s · 已扣前台保留',t.rate_fit?'tk-gain':'tk-warn'],
    ['峰值在途',t.peak_held_kib+' KiB',`作业累计 ${t.charged_kib} KiB`]
  ])+`<div class="ts-callout${t.deferred?' ts-caution':''}">${note}</div>`+
    trace(rows,t.end_ms,selected.phase)+detail(selected,t)+`
    <details class="card ts-method"><summary>怎样核算，哪些还需另测</summary>
    <p>每笔 48 KiB，按间隔推算每秒需求并向上取整。净速率为有效速率减去前台保留。净速率大于零时，初始可批准一笔。速率达标只说明平均带宽足够。</p>
    <p>本页固定采用冷读。核销时刻按 48 KiB 除以净速率向上取整，再加 52 ms 的同步时间。先核销同一时刻的旧项，再申请下一笔。未批准的预取仍要另行按需供数。</p>
    <p>仅回放本机的准入和核销。没有实际搬运、推理、扣费或交付，前台的按需流量也未计入。生产吞吐与服务时限仍须实测。</p></details>`;
}
