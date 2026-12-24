// The one-card rent and the four-member T001 data receipt are separate samples.
// Filters change the visible detail only. A hidden row keeps its original share.
import {card, link, number} from './common.js';
import {supplyMatches} from './token_flow.js';
import {choose, columns, count, fields, form, metrics, money, picker, toggle, validate, values} from './token_business.js';

const spec={rent:['整卡小时租金','元',100000000,true],alpha:['甲方权重','',10000],beta:['乙方权重','',10000]};
const evidence={ready:'完整供数',unused:'预取未用',cancelled:'传输中取消',hole:'前缀有洞',stale:'旧代回执'};
const labels={alpha:'甲 · 直接与共享',beta:'乙 · 共享',idle:'留厂空闲',unallocated:'待分摊'};
const windows={all:'整窗',shared:'共享批次',retry:'甲方重试',idle:'确认空闲'};
export const defaults=()=>({rent:'12',alpha:'2',beta:'1',noAlpha:false,noBeta:false,repeat:false,
  supply:'ready',period:'all',project:'both'});
const absent=d=>[...(d.noAlpha?['alpha']:[]),...(d.noBeta?['beta']:[])];
export function read(d) {
  const {result:v,errors}=values(spec,d,absent(d));
  return {errors,input:{token_allocation:'hour-v1',hourly_cents:v.rent,alpha_weight:v.alpha,beta_weight:v.beta,
    repeat:d.repeat,supply:d.supply}};
}
export const problem=d=>validate(spec,read(d).errors);
export function matches(i,r,same) {
  if (r.schema!=='tachy.token.allocation.v1' || r.synthetic!==true || !same(r.inputs,i) ||
      r.cash_savings!==null || r.capacity_gain!==null || Object.keys(r).length!==8 ||
      r.segments?.length!==3 || !r.supply) return false;
  const t=r.totals,s=r.supply;
  const amounts=Object.keys(labels);
  if (!columns(t,['total','direct','shared','idle','unallocated','alpha','beta','unique_events',
    'duplicates','busy_minutes','idle_minutes']) || !Object.values(t).every(count) ||
    t.total!==i.hourly_cents || t.unique_events!==3 || t.duplicates!==Number(i.repeat) ||
    t.alpha+t.beta!==t.direct+t.shared || t.total!==t.alpha+t.beta+t.idle+t.unallocated ||
    t.busy_minutes!==45 || t.idle_minutes!==15) return false;
  const ranges=[[0,30],[30,45],[45,60]];
  return r.segments.every((a,j)=>columns(a,['id','start','end','cost',...amounts]) &&
    a.id===['shared','retry','idle'][j] && count(a.cost) &&
    same([a.start,a.end],ranges[j]) && amounts.every(k=>count(a[k])) &&
    amounts.reduce((v,k)=>v+a[k],0)===a.cost) &&
    [...amounts,'cost'].every(k=>r.segments.reduce((v,a)=>v+a[k],0)===t[k==='cost'?'total':k]) &&
    supplyMatches(i.supply,s,same);
}
export function controls(d) {
  return form('分摊设置',`<div class="tc-section">
    <h3>租赁费用 <span>单卡 · 60 分钟</span></h3>${fields(spec,d,['rent'],true)}
    <p>固定租约覆盖整小时。重试仍有消耗，空闲仍支付租金。</p></div>
    <div class="tc-section"><h3>共享批次 <span>前 30 分钟</span></h3>
    ${fields(spec,d,['alpha','beta'],false,absent(d))}
    <div class="tb-options">${toggle('noAlpha','缺甲权重',d.noAlpha)}${toggle('noBeta','缺乙权重',d.noBeta)}</div>
    ${toggle('repeat','重放首段费用',d.repeat)}
    <p>缺少任一权重，或两项都为零时，共享池整段待分摊。</p></div>
    <div class="tc-section"><h3>数据复用 <span>独立四机样例</span></h3>
    ${choose('supply',evidence,d.supply,'T001 供数条件')}
    <p>按实际消费判断复用，不影响上方租赁金额或计价命中率。</p></div>`);
}

function shares(r) {
  const t=r.totals,keys=Object.keys(labels);
  const price=n=>money(n).length>9?
    `<strong class="tb-large">${money(n).replace(/\.00$/,'')}</strong>`:`<strong>${money(n)}</strong>`;
  let acc=0;
  const steps=keys.map(k=>{
    const a=acc;acc+=t.total?100*t[k]/t.total:0;
    return `var(--tb-${k}) ${a}% ${acc}%`;
  });
  const segments=r.segments.map(s=>`<div class="tb-segment">
    <span>${windows[s.id]}</span>${price(s.cost)}
    <div aria-hidden="true">${keys.filter(k=>s[k]).map(k=>`<i style="background:var(--tb-${k});flex-grow:${s[k]}"></i>`).join('')}</div></div>`).join('');
  return card('整窗费用去向',`<div class="tb-rent">
    <div class="tb-hour"><div class="tb-track">${segments}</div>
    <div class="tb-time"><span>0 分</span><span>30 分</span><span>45 分</span><span>60 分</span></div>
    <p>共享时段只计一次。合计忙时 ${t.busy_minutes} 分钟，确认空闲 ${t.idle_minutes} 分钟。</p></div>
    <div class="tb-distribution">
    <div class="tb-ring" style="background:${t.total?`conic-gradient(${steps.join(',')})`:'var(--line)'}">
      <div><span>合计</span>${price(t.total)}</div></div>
    <div class="tb-legend">${keys.map(k=>`<div><i style="background:var(--tb-${k})"></i>${labels[k]}<b>${money(t[k])}</b></div>`).join('')}</div></div></div>
    <div class="tb-equation">整窗 ${money(t.total)} = 直接 ${money(t.direct)} ＋ 已分共享 ${money(t.shared)} ＋ 空闲 ${money(t.idle)} ＋ 待分摊 ${money(t.unallocated)}</div>`,
    `<span class="tk-note">3 条独立费用 · 已去重 ${t.duplicates} 条</span>`);
}

function segments(r,d) {
  const visible=r.segments.filter(a=>d.period==='all'||a.id===d.period);
  const keys=d.project==='both'?['alpha','beta']:[d.project];
  const project={both:'全部项目',alpha:'甲方',beta:'乙方'};
  const rows=visible.map(a=>`<tr><th scope="row">${windows[a.id]} · ${a.start}–${a.end} 分</th>
    <td data-key="整段费用">${money(a.cost)}</td>
    ${keys.map(k=>`<td data-key="${project[k]}">${money(a[k])}</td>`).join('')}
    <td data-key="留厂空闲">${money(a.idle)}</td><td data-key="待分摊">${money(a.unallocated)}</td></tr>`).join('');
  return card('分段明细',`<div class="tb-filters">
    ${picker('period','时段',windows,d.period)}${picker('project','项目',project,d.project)}</div>
    <div class="tk-scroll"><table class="tk-table tb-ledger"><thead><tr><th>时段</th><th>整段费用</th>
    ${keys.map(k=>`<th>${project[k]}</th>`).join('')}<th>留厂空闲</th><th>待分摊</th></tr></thead>
    <tbody>${rows}</tbody></table></div>
    <p class="tk-foot">仅筛选明细，整段费用和全厂分配不变。第一段含甲方失败的尝试。整窗先按时长分摊，再按权重分配共享费用。余分按最大余数分配，同余数按时间或项目顺序。</p>`);
}
function reuse(r) {
  const s=r.supply,key=r.inputs.supply;
  const stage=(label,v,limit,unit)=>`<div><span>${label}</span>
    <div><i style="width:${100*v/limit}%"></i></div><b>${number(v)} ${unit}</b></div>`;
  return card('物理复用与未用搬运',`<div class="tb-transfer">
    <div>${stage('可见',s.visible_tokens,45,'/ 45')}${stage('消费',s.consumed_tokens,45,'/ 45')}
      ${stage('退出读者',s.completed_readers,12,'/ 12')}</div>
    <div>${stage('已搬运',s.transferred_bytes/1024,48,'KiB')}${stage('未使用',s.unused_bytes/1024,48,'KiB')}
      <small>现金节约、产能变化均未测</small></div></div>
    <p class="tk-foot">${evidence[key]} · 仅核对 T001。四个分片共享 45 个逻辑位置。计价命中率按合同另算。没有同窗实机对照与账单证据，保持原调度规则。</p>`,
    link('查看 T001','token',{view:'delivery',case:key},'btn','runs'));
}
export function report(r,d) {
  const t=r.totals;
  const incomplete=r.inputs.alpha_weight==null||r.inputs.beta_weight==null||
    r.inputs.alpha_weight+r.inputs.beta_weight===0;
  return metrics([['整窗租金',t.total,'单卡 · 一小时'],['甲方已归属',t.alpha,incomplete?'仅已确认的直接费用':'含重试与共享'],
    ['乙方已归属',t.beta,incomplete?'共享费用待核':'按权重分配'],['待分摊',t.unallocated,incomplete?'权重不足':'权重已齐',incomplete?'tk-warn':'']])+
    shares(r)+segments(r,d)+reuse(r);
}
