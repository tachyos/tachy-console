// Management only. One provisional ledger per tab and plan generation.
import {badge,bar,data,esc,heading,icon,jump,keyed,num,pct,section,time} from './format.js';
import {apportion,covered,localTime,production,reconciliation,yuan} from './business_math.js';
import {changedProject,factoryView,operationalView,records,selector,tokenRows} from './business_ops.js';

const tabs={cost:'生产成本',delivery:'交付追踪',loss:'故障复盘',allocation:'成本分摊',billing:'价格核账',cell:'实例核对',
  gravity:'提前供数',ready:'就绪选组',window:'连续供数',stream:'连续调度',batch:'同量对照',prepare:'调度推演'};
const modes={bundle:'整组全包',lease:'按卡租用',owned:'自购摊销'};
const bases={shares:'协议权重',cards:'占用卡时',qualified:'合格输出量'};
const draft=()=>({scope:'',mode:'bundle',basis:'shares',weights:['',''],targets:['','']});
let session, context;
export function clearBusiness() {
  session=null;
  context=null;
}
const action=(name,text,disabled=false,cls='')=>`<button type="button" data-biz-action="${name}"
  class="${cls}" ${disabled?'disabled':''}>${text}</button>`;
const format=n=>n==null?'—':n.toLocaleString('zh-CN');
const fee=n=>n==null?'—':yuan(n)+' 元';
const line=(name,value)=>`<div><dt>${name}</dt><dd>${value}</dd></div>`;
const panel=(title,body,head='',foot='')=>section(title,body,head,foot,'biz-panel');
const raw=(f,key)=>key.startsWith('weight-')?f.weights[Number(key.slice(7))]:f[key]??'';
function field(f,key,title,unit='',type='decimal') {
  const date=type==='date';
  return `<label class="biz-field"><span>${title}<small>${unit}</small></span>
    <input id="biz-${key}" data-biz-input="${key}" autocomplete="off"
    ${date?'type="datetime-local" step="0.001"':'type="text" maxlength="23" inputmode="'+type+'"'}
    value="${esc(raw(f,key))}"></label>`;
}
const grid=(title,items,note='')=>`<fieldset><legend>${title}</legend><div class="biz-fields">${items.join('')}</div>
  ${note?`<p>${note}</p>`:''}</fieldset>`;
const form=(title,control,body)=>panel(title,`<div class="biz-form">${body}</div>`,control);
function reference(s,f) {
  const op=records(s);
  if(!op||op.window_start_ms>=op.observed_at_ms) return null;
  const rows=tokenRows(s).filter(r=>!f.scope||r.instance===f.scope);
  if(!rows.length || rows.some(r=>r.state!=='succeeded') || (f.scope && tokenRows(s).some(r=>!r.instance))) return null;
  const counts=['output_tokens','delivered_tokens','qualified_tokens'].map(k=>covered(rows,k));
  if(counts.some(c=>c.count!==rows.length||c.total>9999999999999999n)) return null;
  const [output,delivered,qualified]=counts.map(c=>String(c.total));
  return {start:localTime(op.window_start_ms),end:localTime(op.observed_at_ms),output,delivered,qualified,
    revision:op.revision,issuer:op.issuer,sourceDuration:op.observed_at_ms-op.window_start_ms};
}
function costForm(s,f,cards) {
  const input=(key,title,unit='元')=>field(f,key,title,unit);
  const count=(key,title,unit='Token')=>field(f,key,title,unit,'numeric');
  const items=f.mode==='bundle'?[input('bundle','全包时价','元 / 小时')]:
    [...(f.mode==='owned'?[input('purchase','购置总额'),input('residual','预计残值'),input('life','折旧总小时数','小时')]:
      [input('rent','每卡时租','元 / 卡时')]),input('electricity','设施电量','kWh'),
      input('tariff','每度电价','元 / kWh'),input('other','其他费用')];
  const controls=selector('scope','核算范围',[['',`整组 · ${s.totals.gpus} 张卡`],
    ...s.plan.instances.map(i=>[i.id,`${i.id} · ${i.tp*i.pp} 张卡`])],f.scope);
  const ref=reference(s,f);
  return form('生产成本档案',controls,
    `<div class="biz-toggle">${Object.entries(modes).map(([k,t])=>`<button type="button" data-biz-mode="${k}" aria-pressed="${f.mode===k}">${t}</button>`).join('')}</div>`+
    grid('核算窗口 · 本机时间',[field(f,'start','开始','','date'),field(f,'end','结束','','date')],
      '切换核算范围会清空草稿。所有输入只在本页内存保留，刷新或切换集群代次后清除。')+
    grid('生产支出 · 人民币',items,f.mode==='bundle'?'全包时价已含供电、网络、存储与运维，按窗口时长计费。':
      `${f.mode==='lease'?'按清单预留的 '+num(cards)+' 张卡计算，空闲仍计费。':'以购置额扣除残值后按小时直线摊销。'}电量和其他费用填写本窗总数，含配套存储和运维。已包含的费用请填 0。`)+
    grid('产出与验收 · 可留空',[count('output','实际输出量'),count('delivered','已交付输出量'),count('qualified','合格输出量')],
      '按同一窗口填入去重且通过时限和质量验收的输出。共享硬件需先核对费用归属。')+
    `<div class="biz-import">${action('reference','引用运营窗口和验收量',!ref)}<p>${ref?
      '请先核对本批任务的费用归属。引用会替换时间和产量，并清除电量、其他费用、请求数、分摊与核账输入。':
      '需接入全量成功、产出与验收字段完整的 Token 任务记录，或手工填写。'}</p></div>`+
    grid('服务质量 · 可留空',[count('requests','请求总数','次'),count('good','达标请求数','次')],
      '按相同服务标准独立核对。任务数、达标请求数和合格 Token 不能互相代替。'));
}
function allocationForm(s,f) {
  const choices=records(s)?.projects??[];
  const items=f.weights.map((w,i)=>{
    const index='target-'+i;
    const picker=selector(index,'归属',[['','对象 '+(i+1)],...choices.map(p=>[p.id,p.id])],f.targets[i]);
    return `<div class="biz-weight">${picker}${field(f,'weight-'+i,bases[f.basis],
      f.basis==='cards'?'卡时':f.basis==='qualified'?'Token':'',f.basis==='qualified'?'numeric':'decimal')}
      ${action('remove-'+i,'移除',f.weights.length<=2,'link')}</div>`;
  });
  return form('分摊依据',selector('basis','口径',Object.entries(bases),f.basis),
    `<p>${f.basis==='shares'?'按合同相对权重分配全部成本。权重之和必须大于零。':
       f.basis==='cards'?'请填本窗实际归属卡时，空闲与未归属的部分单列。':'按本窗合格输出量分摊。未归属的合格量单列。'}
      改变口径会清空权重。已登记项目可直接选择，也可使用匿名对象。</p>`+items.join('')+
    `<div class="actions">${action('add','添加分摊对象',items.length>=64)}${jump('修改生产成本','token/cost')}</div>`);
}
function billingForm(f) {
  const count=(name,title)=>field(f,name,title,'Token','numeric');
  const price=(name,title)=>field(f,name,title,'元 / 百万');
  return form('合同计价与回款',jump('修改生产成本','token/cost'),
    grid('可计价用量',[count('input','计价输入总量'),count('cache','其中命中输入'),count('sale','计价输出量')],
      '命中量取结算认可的输入子集，不能使用引擎前缀命中量。计价输出限本窗合格量。')+
    grid('本窗适用单价',[price('regular','常规输入单价'),price('discount','命中输入单价'),price('rate','输出单价')],
      '仅核对同币种、同税口径、单一费率窗口。不同合同和价格档分窗处理，未收费的项填 0。')+
    grid('结算记录',[field(f,'credit','合同减免及退款','元'),field(f,'billed','账单净额 · 可留空','元'),
      field(f,'received','已收净额 · 可留空','元')],'只核对本窗口已发生的金额，退款填写正值。'));
}
function costReport(cost) {
  const {total,unit,hourly,qualified,perRequest,requests,good,duration,parts}=cost;
  return `<div class="biz-hero"><span>每百万合格输出成本 · 元</span><strong>${yuan(unit)}</strong>
      <small>${qualified==null?'等待验收量':qualified===0n?'本窗合格量为零，单位成本不适用':'按本窗全部生产支出计算，含配套输入成本'}</small></div>
    <dl class="biz-lines">${line('窗口总成本',fee(total))}${line('每小时成本',fee(hourly))}
      ${line('本窗清单卡时',num(Number(duration)*cost.cards/3600000,4)+' 卡时')}
      ${line('合格产出速率',qualified==null?'—':num(Number(qualified)*1000/Number(duration),4)+' Token/s')}
      ${line('达标请求比例',requests?pct(Number(good??NaN),Number(requests)):'—')}
      ${line('每次达标请求成本',fee(perRequest))}</dl>
    <div class="biz-composition">${[modes[cost.mode],'电力','其他'].slice(0,cost.mode==='bundle'?1:3).map((title,i)=>
      `<div><span>${title}</span>${bar(Number(parts[i]),Number(total||1n),title+'成本占比')}<b>${fee(parts[i])}</b></div>`).join('')}</div>`;
}
function allocate(s,cost,f) {
  const named=f.targets.filter(Boolean);
  if(named.includes(changedProject)) throw new Error('归属发生变化，请重新选择项目并填写分摊依据。');
  if(new Set(named).size!==named.length) throw new Error('同一项目重复，请合并该项目的权重。');
  if(named.some(id=>!records(s)?.projects.some(p=>p.id===id))) throw new Error('项目归属已变化，请重新选择分摊对象。');
  const a=apportion(cost,f.basis,f.weights);
  const labels=a.rows.map(r=>r.index===f.weights.length?'未归属':f.targets[r.index]||'对象 '+(r.index+1));
  const html=`<dl class="biz-lines">${line('窗口总成本',fee(cost.total))}${line('已分摊',fee(cost.total-a.unassigned))}
    ${line('未归属',fee(a.unassigned))}</dl>
    <div class="biz-alloc">${a.rows.map((r,i)=>`<div><span>${esc(labels[i])}</span>
      <span>${pct(r.share,1)}</span><b>${fee(r.amount)}</b>${bar(r.share,1,'分摊占比')}</div>`).join('')}</div>`;
  return {html,allocation:{basis:f.basis,amounts_fen:a.rows.slice(0,f.weights.length).map(r=>r.amount),unassigned_fen:a.unassigned}};
}
function bill(cost,f) {
  const b=reconciliation(f,cost);
  return {html:`<div class="biz-hero"><span>核算应收 · 元</span><strong>${yuan(b.net)}</strong>
    <small>${b.delta==null?'等待账单净额':b.delta===0n?'与账单净额相符':'请复核账单差额'}</small></div>
    <dl class="biz-lines">${line('计价合计',fee(b.gross))}${line('减免及退款',fee(b.credit))}
      ${line('账单减应收',fee(b.delta))}${line('已收净额',fee(b.received))}
      ${line(b.balance<0n?'多收金额':'账单未收',fee(b.balance<0n?-b.balance:b.balance))}
      ${line('应收减生产成本',fee(b.spread))}</dl>`,
    billing:{gross_fen:b.gross,credit_fen:b.credit,net_fen:b.net,difference_fen:b.delta,
      balance_fen:b.balance,received_fen:b.received,spread_fen:b.spread}};
}

const methods={
  cost:'合格单位成本 = 窗口成本 × 1,000,000 ÷ 合格输出量。金额按精确值计算，最后四舍五入到分。分项显示可能相差一分。',
  allocation:'总成本先四舍五入到分。各份按比例向下取整，余分按小数余量从大到小分配，并列时按输入顺序。',
  billing:'常规输入量扣除命中量，三项用量分别乘以单价并除以一百万。合计后四舍五入到分，再扣减免。应收与生产成本的差额不代表净利润。'
};
function countCards(s,f) {
  const i=keyed(s.plan.instances,f.scope);
  return i?i.tp*i.pp:s.totals.gpus;
}
function evaluate({s,v,f}) {
  let cost;
  try {
    cost=production(f,countCards(s,f));
    const extra=v.tab==='allocation'?allocate(s,cost,f):v.tab==='billing'?bill(cost,f):{html:costReport(cost)};
    return {cost,...extra};
  } catch(error) {
    if(!(error instanceof Error)) throw error;
    const missing=!cost && v.tab!=='cost';
    const hint=missing?'需要先填写生产成本窗口。'+jump('前往生产成本','token/cost'):esc(error.message);
    return {error:error.key||'incomplete',html:`<div class="biz-prompt">${icon('sources',24)}
      <h3>${missing?'等待生产成本':'核算条件'}</h3><p>${hint}</p></div>`};
  }
}
function summary(ctx,r=evaluate(ctx)) {
  const {v,f}=ctx;
  const title={cost:'生产成本核算',allocation:'分摊结果',billing:'核账结果'}[v.tab];
  const report=records(ctx.s);
  const unchanged=report?.revision===f.revision && report?.issuer===f.issuer;
  const where=f.revision!=null?`已引用运营记录修订 ${num(f.revision)}。${unchanged?'引用数量保持不变。':'当前来源已变化，请核对是否需要重新引用。'}`:'金额和用量均以操作员输入为准。';
  return panel(title,`<div aria-live="polite">${r.html}</div>
    <div class="biz-foot"><p>${where} 本机草稿不入账。下载仅包含汇总数，不含名称、任务、路径或单价。</p>
      ${action('save','下载核算汇总',!!r.error,'primary')}</div>`,
    badge(r.error?'待核对':'本机试算',r.error?'warn':'info'),methods[v.tab]);
}
function save(ctx) {
  const {cost:c,allocation,billing,error}=evaluate(ctx);
  if(error) return;
  const report={schema:'tachy.console.business-draft.v1',execution_allowed:false,source:'local_draft',
    currency:'CNY',window_ms:c.duration,cards:c.cards,cost_method:c.mode,total_fen:c.total,hourly_fen:c.hourly,
    output_tokens:c.output,delivered_tokens:c.delivered,qualified_tokens:c.qualified,requests:c.requests,
    qualified_requests:c.good,per_million_qualified_fen:c.unit,per_qualified_request_fen:c.perRequest,
    allocation,billing};
  const content=JSON.stringify(report,(_,value)=>typeof value==='bigint'?String(value):value,2);
  const a=document.createElement('a');
  a.href=URL.createObjectURL(new Blob([content+'\n'],{type:'application/json'}));
  a.download='token-'+ctx.v.tab+'-summary.json';
  a.click();
  setTimeout(()=>URL.revokeObjectURL(a.href),2000);
}
function evidence(s,f) {
  const o=s.observations, op=records(s), scope=keyed(s.plan.instances,f.scope);
  const observed=scope?data(keyed(o.engines,scope.id)?.live)?.metrics.output_tps:o.counts.output_tps;
  const rows=tokenRows(s).filter(r=>!scope||r.instance===scope.id);
  const accepted=covered(rows,'qualified_tokens');
  const facts=[
    line('清单卡数',num(countCards(s,f))+' 张'),
    line('当前引擎输出',observed==null?'—':num(observed,3)+' Token/s'),
    line('窗口内 Token 任务',op?num(rows.length)+' 条':'—'),
    line('已报合格量',accepted.total==null?'—':format(accepted.total)+' Token'),
    line('合格量覆盖',op?num(accepted.count)+' / '+num(rows.length)+' 条':'—')
  ];
  const desc=op?`${esc(op.issuer)} · 修订 ${num(op.revision)}<br>${time(op.window_start_ms)} 至 ${time(op.observed_at_ms)}`:
    '缺少运营记录，费用和交付凭证可手工录入。';
  return panel('核算依据',`<dl class="biz-lines">${facts.join('')}</dl><div class="biz-foot"><p>${desc}</p>
    <div class="actions">${jump('交付追踪','token/delivery')}${jump('核对物理卡','token/cell')}
    ${jump('接入记录','sources/operations')}</div></div>`,
    badge(op?(s.operations.state==='historical'?'历史运营窗口':'运营窗口'):'待接入记录',op?'info':'warn'),
    '当前引擎读数与任务窗口分开呈现。合格量仅汇总有验收记录的任务，试算不会自动使用实测吞吐。');
}
function ledger(ctx) {
  const {s,v,f}=ctx;
  const fields=v.tab==='cost'?costForm(s,f,countCards(s,f)):v.tab==='allocation'?allocationForm(s,f):billingForm(f);
  const scope=f.scope?esc(f.scope):'整组';
  return `<div class="biz-window">
    <span><b>${scope}</b> · ${num(countCards(s,f))} 张清单卡 · ${modes[f.mode]}</span>
    <span>${f.start && f.end?esc(f.start.replace('T',' '))+' 至 '+esc(f.end.replace('T',' ')):'核算窗口待填写'}</span>
    <div class="actions">${action('result','查看核算结果',false,'biz-result-link')}${action('reset','清空全部试算',false,'link')}</div></div>
    <div class="biz-split">${fields}
      <div class="biz-results"><div data-biz-result tabindex="-1">${summary(ctx)}</div>
      ${v.tab==='cost'?evidence(s,f):''}</div></div>`;
}
function navigation(active) {
  const row=(title,list)=>`<div><b>${title}</b>${list.map(([key,name])=>`<a href="#token/${key}"
    ${key===active?'aria-current="page"':''}>${name}</a>`).join('')}</div>`;
  const links=Object.entries(tabs);
  return `<div class="biz-nav" role="navigation" aria-label="Token 运营工作区">
    ${row('经营',links.slice(0,6))}${row('运行',links.slice(6))}</div>`;
}
function content(ctx) {
  const {s,v,history,area}=ctx;
  if(area==='factories') return factoryView(s,v.tab,v);
  return heading('Token 运营','按清单核对生产资源，按运营记录追踪交付，按合同和实付凭证试算。',
    jump('工厂视图','factories/token','btn'))+navigation(v.tab)+
    (Object.hasOwn(methods,v.tab)?ledger(ctx):operationalView(s,v,history));
}
function open(area,s,id,history) {
  const identity=JSON.stringify([s.plan.cluster,s.plan.domain,s.plan.generation]);
  if(session?.identity!==identity) session={identity,f:draft(),v:{page:0,phase:'all',filter:'',project:'',budget:''}};
  const {v,f}=session;
  const tab=area==='factories'?(id==='agent'?'agent':'token'):Object.hasOwn(tabs,id)?id:'cost';
  if(tab!==v.tab) {v.page=0;v.phase='all';}
  v.tab=tab;
  // A stable project label is not enough if its tenant or reporting authority changed.
  const op=records(s);
  const owners=new Map((op?.projects??[]).map(p=>[p.id,JSON.stringify([op.issuer,p.tenant])]));
  const changed=key=>key && key!==changedProject && owners.get(key)!==session.owners?.get(key);
  if(changed(v.project)) v.project=changedProject;
  f.targets.forEach((key,i)=>{
    if(changed(key)) { f.targets[i]=changedProject; f.weights[i]=''; }
  });
  session.owners=owners;
  if(!keyed(s.plan.instances,v.engine)) v.engine=s.plan.instances[0]?.id??'';
  context={area,s,v,f,history:history??new Map()};
  return `<div class="biz">${content(context)}</div>`;
}
export const business={
  token:(s,id,history)=>open('token',s,id,history),
  factories:(s,id,history)=>open('factories',s,id,history)
};

function redraw(root,id) {
  root.innerHTML=content(context);
  if(id) document.getElementById(id)?.focus({preventScroll:true});
}
function input(event) {
  const el=event.target, root=el.closest('.biz');
  if(!root || !context) return;
  const {v,f}=context;
  if(el.hasAttribute('data-biz-budget')) {
    v.budget=el.value;
    const pos=el.selectionStart;
    redraw(root,el.id);
    document.getElementById(el.id)?.setSelectionRange(pos,pos);
    return;
  }
  const key=el.dataset.bizInput;
  if(!key) return;
  if(key.startsWith('weight-')) f.weights[Number(key.slice(7))]=el.value;
  else f[key]=el.value;
  if(['start','end','output','delivered','qualified'].includes(key)) delete f.revision;
  if(key==='start'||key==='end') delete f.sourceDuration;
  const result=evaluate(context);
  root.querySelector('[data-biz-result]').innerHTML=summary(context,result);
  for(const field of root.querySelectorAll('[data-biz-input]')) {
    field.setAttribute('aria-invalid',String(field.value!=='' && result.error===field.dataset.bizInput));
  }
  if(key==='start'||key==='end') root.querySelector('.biz-window span:nth-child(2)').textContent=
    f.start && f.end ? f.start.replace('T',' ')+' 至 '+f.end.replace('T',' '):'核算窗口待填写';
}
function change(event) {
  const el=event.target, root=el.closest('.biz'), key=el.dataset.bizSelect;
  if(!root||!context||!key) return;
  const {v,f}=context;
  if(key==='scope') session.f=context.f={...draft(),scope:el.value,mode:f.mode};
  else if(key==='basis') {f.basis=el.value;f.weights.fill('');}
  else if(key.startsWith('target-')) f.targets[Number(key.slice(7))]=el.value;
  else if(['engine','project','filter'].includes(key)) {v[key]=el.value;v.page=0;}
  redraw(root,el.id);
}
function click(event) {
  const btn=event.target.closest('button'),root=btn?.closest('.biz');
  if(!root||!context||btn.disabled) return;
  const {s,v,f}=context;
  const {bizAction:key,bizMode:mode,bizPage:page,bizPhase:phase,bizProject:project}=btn.dataset;
  if(key==='save') {save(context);return;}
  if(key==='result') {
    const result=root.querySelector('[data-biz-result]');
    result.focus({preventScroll:true});
    result.scrollIntoView({block:'start'});
    return;
  }
  if(mode) f.mode=mode;
  else if(phase) {v.phase=phase;v.page=0;}
  else if(project) {v.project=project;v.page=0;}
  else if(page!=null) v.page=Number(page);
  else if(key==='reset') session.f=context.f=draft();
  else if(key==='add'&&f.weights.length<64) {f.weights.push('');f.targets.push('');}
  else if(key?.startsWith('remove-')&&f.weights.length>2) {
    const i=Number(key.slice(7));
    f.weights.splice(i,1);f.targets.splice(i,1);
  } else if(key==='reference') {
    const ref=reference(s,f);
    if(!ref) return;
    const next={...draft(),...ref,mode:f.mode,scope:f.scope};
    for(const k of ['rent','bundle','purchase','residual','life','tariff']) next[k]=f[k];
    session.f=context.f=next;
  } else return;
  redraw(root);
  if(page!=null) root.querySelector('.biz-run-list')?.scrollIntoView({block:'start'});
  if(project) root.querySelector('#biz-project')?.focus();
  if(key==='add') root.querySelector('#biz-weight-'+(f.weights.length-1))?.focus();
  if(mode||phase) root.querySelector('[aria-pressed=true]')?.focus({preventScroll:true});
}
if(typeof document!=='undefined') {
  document.addEventListener('input',input);
  document.addEventListener('change',change);
  document.addEventListener('click',click);
}
