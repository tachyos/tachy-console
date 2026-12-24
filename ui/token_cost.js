// Numeric labels are returned by the Rust projection. The graph interpolates
// fixed-price scenarios only; it is never the source of an amount or a threshold.
import { $, action, card, esc, icon, number, opts } from './common.js';

const schema='tachy.token.cost.v1';
export const defaults=()=>({
  environment:'demo',purchase:'rental',rent:'12',other:'16',hourly:'400',
  principal:'3200000',residual:'10',years:'4',energy:'it',kw:'24',pue:'1.25',kwh:'30',electricity:'0.8',
  tps:'10000',ratio:'10',hit_pct:'80',price:'A',normal:'2',hit:'0.04',output:'8',
});
const purchases={rental:'租用',owned:'自购',inclusive:'全包价'};
const prices={A:'方案 A',B:'方案 B',custom:'自定义',none:'仅算成本'};
const specs={
  rent:['每卡租金','元 / 时',1000000],other:['其他费用','元 / 时',1000000],
  hourly:['整组全包价','元 / 时',1000000],principal:['整组购置成本','元',1e12],
  residual:['残值率','%',100,2],years:['折旧期','年',100,0,1],
  kw:['IT 平均功率','kW',1e5],pue:['PUE','',10,6,1],
  kwh:['整窗设施电量','kWh',1e5],electricity:['电价','元 / kWh',100],
  tps:['合格输出吞吐','Token/s',1e7,0],ratio:['输入 / 输出','倍',1000],
  hit_pct:['计价命中率','%',100,2],normal:['常规输入','元 / 百万',10000],
  hit:['命中输入','元 / 百万',10000],output:['输出','元 / 百万',10000]
};
function problem(key,v) {
  const [name,,max,digits=6,min=0]=specs[key];
  if (v==='') return '请填写'+name+'。';
  const [whole,frac='']=v.split('.');
  if (!/^(?:0|[1-9][0-9]*)(?:\.[0-9]+)?$/.test(v) ||
      frac.length>digits || Number(whole)<min || Number(whole)>max ||
      (Number(whole)===max && /[1-9]/.test(frac)))
    return `${name}须在 ${min} 至 ${max} 之间，${digits?'最多 '+digits+' 位小数':'使用整数'}。`;
  return '';
}
export function validate(d) {
  if (d.environment==='production') return '';
  const keys=d.purchase==='rental'?['rent','other']:d.purchase==='inclusive'?['hourly']:
    ['principal','residual','years',...(d.energy==='it'?['kw','pue']:['kwh']),'electricity','other'];
  keys.push('tps','ratio','hit_pct');
  if (d.price==='custom') keys.push('normal','hit','output');
  let first='';
  for (const k of keys) {
    const err=problem(k,d[k]);
    const input=$(`#tc-${k}`);
    input?.setAttribute('aria-invalid',String(!!err));
    first ||= err;
  }
  return first;
}
export function request(d) {
  if (d.environment==='production') return {schema,environment:'production'};
  const purchase=d.purchase==='rental'?{kind:'rental',rent:d.rent,other:d.other}:
    d.purchase==='inclusive'?{kind:'inclusive',hourly:d.hourly}:
    {kind:'owned',purchase:d.principal,residual_percent:d.residual,years:Number(d.years),
      energy:d.energy==='it'?{kind:'it',kw:d.kw,pue:d.pue}:{kind:'facility',kwh:d.kwh},
      electricity:d.electricity,other:d.other};
  const price=d.price==='custom'?{kind:'custom',normal:d.normal,hit:d.hit,output:d.output}:{kind:d.price};
  return {schema,environment:'demo',purchase,qualified_tps:Number(d.tps),input_ratio:d.ratio,
    hit_percent:d.hit_pct,price};
}

export function matches(i,r,same) {
  if (r.schema!=='tachy.token.cost.report.v1' || r.environment!==i.environment || r.settled!==null ||
      r.execution_allowed!==false || r.resource_lease!==false || r.capacity_state!=='unmeasured') return false;
  const nullable=['inputs','window_seconds','nodes','cards','currency','tax','qualified','cost','parts',
    'unit','selected','quotes'];
  if (Object.keys(r).length!==nullable.length+9 || !nullable.every(k=>Object.hasOwn(r,k))) return false;
  if (i.environment==='production') {
    return r.synthetic===false && nullable.every(k=>r[k]===null) && r.unit_state==='missing' &&
      same(r.missing,['cost_profile','qualified_usage','price','settlement']);
  }
  const price=i.price.kind;
  const money=(v,signed=false)=>typeof v==='string' && v!=='-0.00' && (signed||v[0]!=='-') &&
    /^-?(0|[1-9]\d{0,22})\.\d{2}$/.test(v);
  if (!(r.synthetic===true && same(i,r.inputs) && r.window_seconds===3600 && r.nodes===4 && r.cards===32 &&
    r.qualified===i.qualified_tps*3600 && r.currency==='CNY' && r.tax==='pre_tax' &&
    money(r.cost) && (r.qualified===0?r.unit===null && r.unit_state==='no_output':
      money(r.unit) && r.unit_state==='available'))) return false;
  const fields={rental:['rental','other'],owned:['depreciation','power','other'],inclusive:['inclusive']};
  if (!r.parts || Object.keys(r.parts).length!==6 || !money(r.parts.rounding,true) ||
      !['rental','other','depreciation','power','inclusive'].every(k=>
        fields[i.purchase.kind].includes(k)?money(r.parts[k]):r.parts[k]===null)) return false;
  if (price==='none') return r.selected===null && r.quotes===null && same(r.missing,['price','settlement']);
  if (r.selected!==price || !r.quotes || Object.keys(r.quotes).length!==3 || !same(r.missing,['settlement'])) return false;
  return ['A','B','custom'].every(k=>{
    const q=r.quotes[k];
    if (k==='custom' && price!=='custom') return q===null;
    return q && Object.keys(q).length===8 && money(q.quote) && money(q.delta,true) && money(q.blended) &&
      ['normal','hit','output'].every(name=>typeof q[name]==='string' && !problem(name,q[name]) &&
        (k!=='custom' || q[name]===i.price[name])) &&
      (q.breakeven===null ? q.breakeven_state==='no_contribution' :
        Number.isSafeInteger(q.breakeven) && q.breakeven>=0 &&
        (q.breakeven===0?['balanced','no_fixed_cost'].includes(q.breakeven_state):q.breakeven_state==='finite'));
  });
}
function pick(key,items,value,label) {
  return `<div class="segments tk-seg" role="group" aria-label="${label}">${Object.entries(items).map(([k,text])=>
    `<button data-do="token-pick" data-token="${key}" data-value="${k}" aria-pressed="${k===value}">${text}</button>`).join('')}</div>`;
}
function mode(d) {
  return `<div class="segments tk-seg" role="group" aria-label="核算环境">${[['demo','演示试算'],['production','接入清单']].map(([k,label])=>
    `<button data-do="token-environment" data-value="${k}" aria-pressed="${k===d.environment}">${label}</button>`).join('')}</div>`;
}
export function syncControl(key,value) {
  const field=$(`#tc-${key}`);
  if (field && field.value!==value) field.value=value;
  const slider=$('#tc-speed');
  if (key==='tps' && slider && !problem('tps',value)) {
    if (Number(value)>Number(slider.max)) slider.max=Math.min(1e7,Math.ceil(Number(value)/5000)*5000);
    slider.value=value;
  }
}
export function controls(d,saved) {
  if (d.environment==='production') return `<div class="tk-env">${mode(d)}
    <span>仅说明所需资料，仍处于演示模式。</span></div>`;
  const field=(k,wide=false)=>{
    const [label,u,,digits]=specs[k];
    return `<div class="tc-field${wide?' tc-wide':''}"><label for="tc-${k}">${label}</label><div>
      <input id="tc-${k}" data-token="${k}" inputmode="${digits===0?'numeric':'decimal'}" value="${esc(d[k])}" maxlength="20"
        autocomplete="off" spellcheck="false" aria-describedby="tc-${k}-unit">
      <span id="tc-${k}-unit">${u}</span></div></div>`;
  };
  const owned=()=>field('principal',true)+field('residual')+field('years')+
    `<label class="tc-wide">计量位置<select data-token="energy" id="tc-energy">${opts({it:'IT 电表 × PUE',facility:'设施总表 · 已含制冷'},d.energy)}</select></label>`+
    (d.energy==='it'?field('kw')+field('pue'):field('kwh',true))+field('electricity')+field('other');
  const config=d.purchase==='owned'?owned():d.purchase==='rental'?field('rent')+field('other'):field('hourly',true);
  const hints={rental:'租金已含机房与电力，其他费用只填未覆盖项。',owned:'直线折旧按每年 8,760 小时估算。',inclusive:'覆盖整组全部费用，单项不重复叠加。'};
  const speed=!problem('tps',d.tps)?Number(d.tps):0;
  return `<section class="card tc-form" aria-label="成本档案">
    <div class="card-head"><h2>成本档案</h2>${action('重置','token-reset','','as-link','refresh')}</div>
    ${mode(d)}
    <div class="tc-section"><h3>算力来源 <span>4 台 × 8 卡</span></h3>
      ${pick('purchase',purchases,d.purchase,'采购方式')}<div class="tc-fields">${config}</div>
      <p>${hints[d.purchase]}</p></div>
    <div class="tc-section"><h3>业务负载 <span>1 小时</span></h3>
      <div class="tc-fields">${field('tps',true)}
        <input type="range" class="tc-wide" aria-label="调节合格输出吞吐" id="tc-speed" min="0"
          max="${Math.max(25000,Math.ceil(speed/5000)*5000)}" step="1" value="${speed}" data-token="tps">
        ${field('ratio')}${field('hit_pct')}</div>
      <p>假设计价输出等于合格输出，计价命中与物理复用分开。</p></div>
    <div class="tc-section"><h3>销售情景</h3>
      ${pick('price',prices,d.price,'销售情景')}
      ${d.price==='custom'?`<div class="tc-fields">${field('normal')}${field('hit')}${field('output',true)}</div>`:''}
      <p>${d.price==='none'?'未选择价格，仅核算生产成本。':'方案均为虚构测试价格，无实际结算。'}</p></div>
    <div class="tc-save">${action(saved?'更新暂存':'暂存档案','token-save','','small-btn')}
      ${saved?action('恢复档案','token-restore','','small-btn'):''}<small>仅本页保留</small></div>
  </section>`;
}

const fmt=s=>String(s).replace(/\B(?=(\d{3})+(?!\d))/g,',');
const cash=(n,signed=false)=>n==null?'—':(Number(n)<0?'−':signed && Number(n)>0?'+':'')+
  '¥'+esc(fmt(String(n).replace(/^-/,'').split('.')[0])+'.'+(String(n).split('.')[1]||'00'));
const tone=q=>q==null?'':Number(q.delta)<0?'tk-loss':Number(q.delta)>0?'tk-gain':'';
const required=q=>q?.breakeven_state==='no_contribution'?'无有限保本点':q?number(q.breakeven)+' Token/s':'待配置';
function production() {
  const rows=[
    ['成本档案','成本待核','确认资产范围、租赁合同或自购凭证，补充计量范围和费用依据。'],
    ['合格用量','用量待核','绑定模型、观察窗和获准的交付记录，核对质量与时限。'],
    ['销售价格','尚未配置','按客户、服务档、生效期和计价单位核对合同。缺价格仍可单算成本。'],
    ['客户结算','未接入','待到账单、折让和退款明细核准后，再计算实际经营差额。']
  ];
  return card('生产所需资料',`<div class="tk-required">
    <p>演示模式不读取生产账目。演示输入和暂存档案已清除，缺项不会按零处理。</p>
    ${rows.map(([name,status,desc])=>`<div><strong>${name}</strong>
    <span>${status}</span><p>${desc}</p></div>`).join('')}
    <p>正式接入需授权、凭证与生效审批，本页没有生产写入或结算入口。</p></div>`);
}

function composition(r) {
  const labels={rental:'算力租金',depreciation:'折旧',power:'电力',other:'其他',inclusive:'全包费用'};
  const parts=Object.entries(labels).filter(([k])=>r.parts[k]!==null);
  return card('小时成本构成',`<div class="tc-composition">
    <div class="tc-bar" aria-hidden="true">${parts.map(([k],i)=>`<i class="tc-part-${i}" style="flex-grow:${Number(r.parts[k])}"></i>`).join('')}</div>
    <div class="tc-items">${parts.map(([k,label],i)=>`<span><i class="tc-part-${i}"></i>${label} <b>${cash(r.parts[k])}</b></span>`).join('')}
    ${Number(r.parts.rounding)?`<span>尾差 ${cash(r.parts.rounding,true)}</span>`:''}</div>
    </div>`,`<span class="tk-note">${purchases[r.inputs.purchase.kind]} · ${cash(r.cost)} / 小时</span>`);
}

function quoteTable(r) {
  if (!r.quotes) return card('同量报价','<p class="tk-pad">未配置销售价格。切换方案后可比较同一负载下的假设结果。</p>');
  const body=Object.entries(r.quotes).filter(([,q])=>q).map(([k,q])=>
    `<tr class="${k===r.selected?'tc-chosen':''}"><th scope="row">${prices[k]}${k===r.selected?' · 当前':''}</th>
      <td data-key="常规 / 命中 / 输出">${esc(q.normal)} / ${esc(q.hit)} / ${esc(q.output)}</td>
      <td data-key="综合报价">${cash(q.blended)}</td><td data-key="整窗报价">${cash(q.quote)}</td>
      <td data-key="销售差额" class="${tone(q)}">${cash(q.delta,true)}</td><td data-key="保本吞吐">${required(q)}</td></tr>`).join('');
  return card('同量报价对比',`<div class="tk-scroll" role="region" tabindex="0" aria-label="价格方案明细">
    <table class="tk-table"><thead><tr><th>方案</th><th>常规 / 命中 / 输出</th><th>综合报价</th>
    <th>整窗报价</th><th>销售差额</th><th>保本吞吐</th></tr></thead><tbody>${body}</tbody></table></div>
    <p class="tk-foot">各单价为元 / 百万 Token。综合报价含配套输入。保本点按未舍入金额上取整，实际需求与产能均未测。</p>`,
    '<span class="tk-note">实际收入待核</span>');
}
function ticks(limit) {
  const p=10**Math.floor(Math.log10(Math.max(1,limit)));
  return Math.ceil(limit*4/p)*p/4 || 1;
}
const compact=n=> n>=1e8?number(n/1e8,2)+'亿':n>=1e4?number(n/1e4,2)+'万':number(n,1);
const tick=n=>n>=1e8?number(n/1e8,1)+'亿':n>=1e4?number(n/1e4,1)+'万':number(n,1);
function graph(r,q) {
  const i=r.inputs, t=i.qualified_tps, cost=Number(r.cost);
  // Rendering only. Money and break-even values displayed in the table come from Rust.
  const p=Number(i.hit_percent)/100;
  const rate=q?(Number(q.output)+Number(i.input_ratio)*((1-p)*Number(q.normal)+p*Number(q.hit)))*.0036:0;
  const frontier=q?.breakeven;
  if (cost<.1 && (cost>0 || q?.breakeven_state==='finite' || q?.breakeven_state==='no_contribution')) {
    return card('吞吐与保本点',`<p class="tk-pad">小时成本不足一角，按分绘图会放大舍入误差。保本吞吐按未舍入金额计算，${required(q)}。</p>`);
  }
  const horizon=ticks(Math.max(10000,t*1.22,(frontier||0)*1.2));
  const upper=ticks(Math.max(1,cost,rate*horizon)*1.07);
  // Percentage coordinates let the plot use both dimensions independently.
  // Only the shaded areas scale. Axis text, line weights and markers stay in px.
  const x=n=>100*n/horizon, y=n=>100-100*n/upper;
  const end=cost>0 && rate>0?Math.min(horizon,cost/rate):null;
  const baseline=`<line y1="${y(cost)}%" y2="${y(cost)}%" x2="100%" stroke="var(--amber)" stroke-width="2" stroke-dasharray="6 4"/>`;
  const guide=Array.from({length:5},(_,k)=>`<g class="tc-tick-${k}"><line y1="${100-k*25}%" y2="${100-k*25}%" x2="100%" stroke="#e6ebf2"/>
    <text x="-10" y="${100-k*25}%" dy="4" text-anchor="end">${tick(upper*k/4)}</text>
    <text x="${k*25}%" y="100%" dy="22" text-anchor="middle">${tick(horizon*k/4)}</text></g>`).join('');
  const segment=q?`<line y1="100%" x2="100%" y2="${y(rate*horizon)}%" stroke="var(--green)" stroke-width="2.5" />
    ${end!=null?`<svg viewBox="0 0 100 100" preserveAspectRatio="none">
    <path fill="var(--green)" opacity=".09" d="M${x(end)} ${y(cost)} H100 V${y(rate*horizon)} Z"/>
    <path fill="var(--brand)" opacity=".055" d="M0 100 L${x(end)} ${y(cost)} H0 Z"/></svg>`:''}
    ${frontier!=null?`<circle cx="${x(frontier)}%" cy="${y(cost)}%" r="5" fill="white" stroke="var(--amber)" stroke-width="2"/>`:''}`:'';
  const label=q?'价格与负载结构固定时，销售额随合格吞吐变化，保本要求为 '+required(q):'固定成本与当前合格吞吐。销售价格尚未配置';
  const summary=!q?'未选择价格，暂不计算销售差额。':frontier===null?'单位贡献为零，增加产量无法覆盖当前固定成本。':
    q.breakeven_state==='balanced'?'固定费用和单位收入均为零。':!frontier?'固定费用为零，有交付就有正贡献。':
    t===frontier?'当前吞吐达到最低整数保本要求。':
    `当前比保本要求${t>frontier?'多':'少'} ${number(Math.abs(t-frontier))} Token/s。`;
  return card('吞吐与保本点',`<div class="tc-chart">
    <div class="tc-axis"><span>元 / 时</span><div>${q?'<span class="tc-key tk-gain">同量报价</span>':''}
    <span class="tc-key tc-rent">整组成本</span><span class="tc-key tc-current">当前吞吐</span></div></div>
    <svg role="img" aria-label="${esc(label)}">
      ${guide}${segment}${baseline}
      <line x1="${x(t)}%" x2="${x(t)}%" y2="100%" stroke="var(--brand)" stroke-width="1.5" stroke-dasharray="3 4"/>
      <circle cx="${x(t)}%" cy="${y(q?t*rate:cost)}%" r="5" fill="var(--brand)" stroke="white" stroke-width="2"/>
    </svg>
    <div class="tc-axis tc-caption"><span>${summary}</span><span>合格输出 · Token/s</span></div>
    </div>`,`<span class="tk-note">固定成本情景 · 非实测</span>`);
}
export function report(r) {
  if (r.environment==='production') return production();
  const q=r.quotes?.[r.selected];
  const item=(name,n,caption,cls='')=>`<div><span>${name}</span>
    <strong class="${cls}">${n}</strong><small>${caption}</small></div>`;
  return `<section class="card tc-kpis" aria-label="一小时试算">
    ${item('每百万合格输出成本',cash(r.unit),r.qualified?'含配套输入成本':'无合格产出，单价不适用')}
    ${item('合格输出量',compact(r.qualified),number(r.inputs.qualified_tps)+' Token/s × 3,600 s')}
    ${item('假设销售差额',cash(q?.delta,true),q?prices[r.selected]+' · 每小时':'销售价格未配置',tone(q))}
    ${item('保本吞吐',q?.breakeven!=null?number(q.breakeven):'—',q?.breakeven!=null?'Token/s · 向上取整':required(q))}
  </section>`+graph(r,q)+composition(r)+quoteTable(r)+
    `<details class="tk-method"><summary>${icon('guide',15)} 核算依据与边界</summary><p>合格输出为完整交付、达到质量和时限要求的唯一输出。这里使用手工假设值，未引用演练的逻辑设备秒。单位成本按整窗费用除以合格输出量再乘以一百万。</p>
    <p>本窗合格输出 ${number(r.qualified)} 个。综合报价 = 输出单价 + 输入输出比 ×（常规输入单价 × 未命中率 + 命中输入单价 × 命中率）。保本吞吐按每小时固定成本 × 一百万 ÷（3,600 × 综合报价）计算。按精确值计算后再显示到分。</p>
    <p>本例假设组内没有额外边际费用，收入随吞吐线性变化。曲线仅供试算，跨越新增副本、分时计价或服务上限后需另算。没有客户结算明细，实际收入与经营差额待核。</p></details>`;
}
