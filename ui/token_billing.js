// The single-request draft is deliberately separate from the two accepted
// requests in the statement. Revisions contain only the evidence known then.
import {number, card, icon} from './common.js';
import {button, choose, columns, count, fields, form, metrics, money, picker, toggle, tone, validate, values} from './token_business.js';
const spec={
  normal:['常规输入','元',1000000,true],hit:['命中读取','元',1000000,true],
  writeRate:['缓存写入','元',1000000,true],outputRate:['输出','元',1000000,true],
  input:['总输入','',1e9],read:['命中读取','',1e9],write:['缓存写入','',1e9],output:['输出','',1e9],
  context:['单次上下文','Token',1e6,false,1],
  boundary:['换价时点','分',59,false,1],commitment:['最低承诺','元',1e6,true]
};
const stages=['外购估计','账单替换','确认结算','冲回退款','记录回款'];
const descriptions=[
  '本期外购只有估计金额，尚未收到供应商账单。',
  '本期外购已用供应商账单替换估计。销售结算仍待核。',
  '按本期应计金额确认结算。到账信息仍待核。',
  '退款按同一业务键冲减一次。可重放该笔退款，核对净额是否保持不变。',
  '本期款项按退款后净额到账。外购设备小时仍无独立依据。'
];
const presets={A:{normal:'2',hit:'0.04',outputRate:'8'},B:{normal:'1',hit:'0.02',outputRate:'4'}};
export const defaults=()=>({...presets.A,writeRate:'4',input:'10000000',read:'8000000',write:'1000000',output:'1000000',
  writeMode:'exclusive',context:'32768',batch:false,boundary:'30',commitment:'0',revision:'1',repeat:false});
export function edit(d,key,value) {
  if (key==='copy') Object.assign(d,presets[value]);
  else d[key]=value;
  if (Number(d.revision)<4) d.repeat=false;
}
export function read(d) {
  const {result:v,errors}=values(spec,d);
  if (v.read>v.input) errors.read||='命中读取不能超过总输入。';
  if (v.write>v.input) errors.write||='缓存写入不能超过总输入。';
  if (d.writeMode==='exclusive' && v.write+v.read>v.input)
    errors.write||='互斥模式下，命中读取与缓存写入之和不能超过总输入。';
  if (v.context>32768 && d.batch) errors.context||='长上下文整单价与批处理半价不能叠加，请关闭其中一项。';
  const input={schema:'tachy.token.billing.v1',
    usage:{input:v.input,read:v.read,write:v.write,output:v.output},
    rates:{normal:v.normal,hit:v.hit,write:v.writeRate,output:v.outputRate},
    write_mode:d.writeMode,context:v.context,batch:d.batch,boundary:v.boundary,commitment:v.commitment,
    revision:Number(d.revision),repeat:d.repeat};
  return {input,errors};
}
export const problem=d=>validate(spec,read(d).errors);
export function matches(i,r,same) {
  if (r.schema!=='tachy.token.billing.report.v1' || r.synthetic!==true || !same(i,r.inputs) ||
      r.supplier_device_hours!==null || Object.keys(r).length!==8 || r.duplicates!==Number(i.repeat) ||
      !columns(r.quote,['normal','factor','total']) || !count(r.quote.total) ||
      r.quote.factor!==(i.batch?50:i.context>32768?200:100) ||
      r.quote.normal!==i.usage.input-i.usage.read-(i.write_mode==='exclusive'?i.usage.write:0) ||
      r.sales?.length!==2 || r.history?.length!==i.revision) return false;
  if (!r.sales.every((s,j)=>columns(s,['plan','amount','accepted','delivered']) &&
      s.accepted===29+j && s.delivered===31+j && s.plan===(s.accepted<i.boundary?'A':'B') &&
      s.amount===(s.plan==='A'?1232:616))) return false;
  // A valid server quote is within half a fen of the sum of displayed lines,
  // with ties rounded up. Never substitute a browser-computed amount.
  const terms=[[r.quote.normal,i.rates.normal],[i.usage.read,i.rates.hit],[i.usage.write,i.rates.write],
    [i.usage.output,i.rates.output]];
  const diff=terms.reduce((v,[n,p])=>v+BigInt(n)*BigInt(p),0n)*BigInt(r.quote.factor)-
    BigInt(r.quote.total)*100000000n;
  if (diff < -50000000n || diff >= 50000000n) return false;
  const quoted=r.sales[0].amount+r.sales[1].amount;
  return r.history.every((h,j)=>Object.keys(h).length===12 && h.revision===j+1 &&
    ['cost','quoted','accrued','supplier','rental','other','refund'].every(k=>count(h[k])) &&
    h.cost===h.rental+h.other+h.supplier && h.estimated===(j===0) && h.quoted===quoted &&
    h.accrued===Math.max(quoted,i.commitment) && h.refund===(j<3?0:200) &&
    h.settled===(j<2?null:h.accrued-h.refund) && h.cash===(j<4?null:h.settled) &&
    h.margin===(j<2?null:h.settled-h.cost));
}
export function controls(d) {
  const versions=Object.fromEntries(stages.map((name,j)=>[j+1,`第 ${j+1} 次 · ${name}`]));
  return form('核账设置',`<div class="tc-section">
    <h3>混合采购账期 <span>一小时 · UTC+8</span></h3>
    ${choose('revision',versions,d.revision,'查看修订')}
    ${fields(spec,d,['boundary','commitment'])}
    ${toggle('repeat','重放同一笔退款',d.repeat,Number(d.revision)<4)}
    <p>第 4 次修订起可重放。调整换价时点或最低承诺会重新演算整段历史。</p></div>
    <div class="tc-section"><h3>单笔报价草案 <span>元 / 百万 Token</span></h3>
    <div class="tb-copy">${button('copy','复制方案 A','A',null,'btn small-btn')}
     ${button('copy','复制方案 B','B',null,'btn small-btn')}</div>
    ${fields(spec,d,['normal','hit','writeRate','outputRate'])}
    <p>只复制常规、命中和输出三种价格。写入价独立保留，草案不改动历史账单。</p></div>
    <div class="tc-section"><h3>单笔用量 <span>Token</span></h3>
    ${fields(spec,d,['input','read','write','output'])}
    ${picker('writeMode','缓存写入方式',{exclusive:'互斥写入',additive:'附加写入'},d.writeMode)}
    ${fields(spec,d,['context'],true)}${toggle('batch','批处理半价',d.batch)}
    <p>上下文超过 32,768 时整单按两倍价，与批处理折扣互斥。整单最后舍入到分。</p></div>`);
}

function timeline(r,h) {
  const actions=stages.map((label,j)=>button('revision',`<span>${j+1}</span><b>${label}</b>`,
    j+1,h.revision,j+1<h.revision?'tb-past':'')).join('');
  const rows=r.history.map(v=>`<tr class="${h===v?'tc-chosen':''}">
    <th scope="row">${v.revision} · ${stages[v.revision-1]}</th>
    <td data-key="采购成本">${money(v.cost)}${v.estimated?'（估）':''}</td>
    <td data-key="应计">${money(v.accrued)}</td><td data-key="累计退款">${money(v.refund)}</td>
    <td data-key="结算净额">${money(v.settled)}</td><td data-key="回款">${money(v.cash)}</td>
    <td data-key="经营差额" class="${tone(v.margin)}">${money(v.margin)}</td></tr>`).join('');
  return card('账单修订',`<div class="tb-history" role="group" aria-label="选择账单修订">${actions}</div>
    <div class="tb-revision">${descriptions[h.revision-1]}
    ${h.revision>=4?`已识别 ${r.duplicates} 条重复退款。`:''}</div>
    <div class="tk-scroll" role="region" aria-label="逐次修订金额" tabindex="0"><table class="tk-table tb-ledger">
    <thead><tr><th>修订</th><th>采购成本</th><th>应计</th><th>累计退款</th><th>结算净额</th><th>回款</th>
    <th>经营差额</th></tr></thead><tbody>${rows}</tbody></table></div>
    <p class="tk-foot">成本 = 租金 ${money(h.rental)} + 其他 ${money(h.other)} + 外购${h.estimated?'估计':'账单'} ${money(h.supplier)}。
    经营差额按同窗结算净额减完整成本。这里的金额均为虚构样例。</p>`,
    `<span class="tk-note">截至第 ${h.revision} 次 · 仅本次演练</span>`);
}

function pricing(r,h) {
  const cut=r.inputs.boundary;
  const events=r.sales.map((s,j)=>`<div class="tb-order"><span>请求 ${j+1}</span>
    <span>第 ${s.accepted} 分钟受理</span><span>第 ${s.delivered} 分钟交付</span>
    <b class="tb-price-${s.plan}">方案 ${s.plan}</b><strong>${money(s.amount)}</strong></div>`).join('');
  return card('按受理时间选价',`<div class="tb-pricing">
    <div class="tb-band"><i style="width:${100*cut/60}%"></i>
      <span style="left:${100*29/60}%" aria-hidden="true"></span><span style="left:50%" aria-hidden="true"></span></div>
    <div class="tb-rates"><b>从 0 分钟起用 A</b><b>从第 ${cut} 分钟起用 B</b></div>
    ${events}<div class="tb-pair"><span>合计报价 <b>${money(h.quoted)}</b></span>
      <span>最低承诺 <b>${money(r.inputs.commitment)}</b></span><span>本窗应计 <b>${money(h.accrued)}</b></span></div></div>
    <p class="tk-foot">每笔均为 200 万常规输入、800 万命中输入和 100 万输出。标记为受理时点。默认 A 方案每百万依次为 2、0.04、8 元，B 为 1、0.02、4 元。应计取合计报价与最低承诺中的较高者。</p>`);
}

function draft(r) {
  const q=r.quote,i=r.inputs,exclusive=i.write_mode==='exclusive';
  const bars=[['常规输入',q.normal,i.rates.normal],['命中读取',i.usage.read,i.rates.hit],
    [exclusive?'互斥写入':'附加写入',i.usage.write,i.rates.write],['输出',i.usage.output,i.rates.output]];
  const max=Math.max(1,...bars.map(row=>row[1]));
  return card('独立单笔试算',`<div class="tb-quote">
    <div>${bars.map(([name,n,price])=>`<div><span>${name}</span><span><i style="width:${100*n/max}%"></i></span>
      <strong>${number(n)}</strong><b>${money(price)} / 百万</b></div>`).join('')}</div>
    <div><span>单笔报价</span><strong class="${money(q.total).length>10?'tb-large':''}">${money(q.total)}</strong>
    <small>${q.factor===200?'长上下文 × 2':q.factor===50?'批处理 × 0.5':'常规 × 1'}</small></div></div>
    <p class="tk-foot">${exclusive?'总输入已包含互斥的读取与写入，常规输入扣除两项。':'总输入仅扣除命中读取，写入作为附加项另行计价。'}
    本笔与上方两笔账期业务独立。</p>`,`<span class="tk-note">${icon('guide',14)} 不计入账单</span>`);
}
export function report(r) {
  const h=r.history.at(-1);
  return metrics([['单笔试算',r.quote.total,'独立报价草案'],['整窗采购成本',h.cost,h.estimated?'含外购估计':'外购账单已替换估计'],
    ['结算净额',h.settled,h.settled==null?'仅有报价与应计':'累计退款 '+money(h.refund)],
    ['经营差额',h.margin,h.margin==null?'等待结算依据':'结算净额减成本',tone(h.margin)]])+
    timeline(r,h)+pricing(r,h)+draft(r);
}
