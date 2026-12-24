// Token operations are immutable Host reports. No report changes the live lab
// or a customer contract. This module owns all draft and download lifetimes.
import { $, S, action, api, empty, esc, go, head, href, icon, link, platform, toast } from './common.js';
import * as cost from './token_cost.js';
import * as flow from './token_flow.js';
import * as allocation from './token_allocation.js';
import * as billing from './token_billing.js';
import * as gravity from './token_gravity.js';
import * as admission from './token_window.js';
import * as cell from './token_cell.js';
import * as stream from './token_stream.js';
import * as batch from './token_batch.js';
import * as prepare from './token_prepare.js';
import * as ready from './token_ready.js';

const tabs = {cost:'生产成本', prepare:'调度推演', delivery:'交付追踪', gravity:'提前供数', ready:'就绪选组', window:'连续供数', stream:'连续调度', batch:'同量对照', cell:'实例核对', loss:'故障复盘', allocation:'成本分摊', billing:'价格核账'};
const statements={prepare,allocation,billing,gravity,ready,stream,batch,window:admission,cell};
const fresh=()=>Object.fromEntries(Object.entries(statements).map(([key,page])=>[key,page.defaults()]));
let drafts=fresh(), pendingFocus=null;
const statement=()=>statements[tab()];
const profile=()=>drafts[tab()];
const projection=()=>tab()==='cost'?cost:statement()||flow;
let generation = 0, timer, current, draft = cost.defaults(), saved = null;
let target = 'T001', step = null;
const tab = () => Object.hasOwn(tabs,S.query.get('view')) ? S.query.get('view') : 'cost';
const production = () => tab()==='cost' && draft.environment==='production';
const active = () => platform() && S.page==='token' && S.lab && S.readings.status()==='current';
const same = (a,b) => a===b || (a && b && typeof a==='object' && typeof b==='object' &&
  Array.isArray(a)===Array.isArray(b) && Object.keys(a).length===Object.keys(b).length &&
  Object.keys(a).every(k=>Object.hasOwn(b,k) && same(a[k],b[k])));

function invalidate() {
  generation++;
  clearTimeout(timer);
  current=null;
  for (const btn of document.querySelectorAll('[data-do="token-export"],[data-do="token-save"]'))
    btn.disabled=true;
}
export function leave(next,query) {
  invalidate();
  pendingFocus=null;
  const view=tab();
  if (next==='token' && view!=='cost' && query.get('view')===view &&
      flow.request(view,query).token_delivery===flow.request(view,S.query).token_delivery) return;
  target='T001';
  step=null;
}
export function clear() {
  leave();
  draft=cost.defaults();
  drafts=fresh();
  saved=null;
}
export function sync() {
  const area=$('#token-report');
  if (area && S.page==='token' && !active() && !area.hasAttribute('data-stale')) {
    invalidate();
    area.setAttribute('data-stale','');
    area.style.minHeight='';
    area.removeAttribute('aria-busy');
    area.innerHTML=empty('等待读取当前来源','保留本页编辑。重新读取后再核对结果。',
      action('重新读取','refresh','','small-btn','refresh'));
  }
}
function inputs() {
  if (statement()) return statement().read(profile()).input;
  return tab()==='cost' ? cost.request(draft) : flow.request(tab(),S.query);
}
function warning(text) {
  return empty('无法生成可核对的结果',text,action('重试','token-retry','','small-btn','refresh'));
}

function show() {
  const area=$('#token-report');
  if (!current || !active() || !area) return;
  const page=projection();
  area.innerHTML=page===flow?flow.report(current.result,target,step):page.report(current.result,profile());
  area.style.minHeight='';
  area.removeAttribute('aria-busy');
  const viewport=$('.tf-map-scroll',area);
  const chosen=$('.tf-grid button[aria-pressed=true]',area);
  if (viewport && chosen) {
    viewport.scrollLeft=chosen.getBoundingClientRect().left-viewport.getBoundingClientRect().left+
      (chosen.offsetWidth-viewport.clientWidth)/2;
  }
  for (const btn of document.querySelectorAll('[data-do="token-export"],[data-do="token-save"]'))
    btn.disabled=production();
  if (pendingFocus) {
    $(pendingFocus)?.focus({preventScroll:true});
    pendingFocus=null;
  }
}
function schedule(delay=0) {
  invalidate();
  const v=generation;
  const area=$('#token-report');
  if (!area || !active()) return sync();
  const error=tab()==='cost'?cost.validate(draft):statement()?.problem(profile());
  if (error) {
    area.innerHTML=empty('请补全试算参数',error);
    area.style.minHeight='';
    area.removeAttribute('aria-busy');
    return;
  }
  if (area.querySelector('.tc-kpis')) {
    area.style.minHeight=area.offsetHeight+'px';
  }
  area.setAttribute('aria-busy','true');
  area.innerHTML='<div class="token-loading" role="status">正在重新核对输入与结果…</div>';
  timer=setTimeout(async()=>{
    if (generation!==v || !active()) return sync();
    const input=inputs(), key=projection()===flow?'delivery':tab();
    try {
      const packet=await api('/api/lab/token/'+key,{scope:'platform',input});
      if (generation!==v || area!==$('#token-report') || !active()) return sync();
      if (Object.keys(packet).length!==8 || packet.scope!=='platform' || !same(packet.input,input) ||
          !same(inputs(),input) || !packet.result ||
          !projection().matches(input,packet.result,same)) {
        throw new Error('输入、来源或投影版本不一致，请重新核对。');
      }
      current=packet;
      show();
    } catch (e) {
      if (generation!==v || area!==$('#token-report') || !active()) return sync();
      invalidate();
      area.style.minHeight='';
      area.removeAttribute('aria-busy');
      area.innerHTML=warning(e.message);
    }
  },delay);
}

function token() {
  invalidate();
  const mode=tab();
  if (mode==='prepare') prepare.enter(profile());
  const titles={prepare:'T001 · 从计算依赖到首词元，核对一笔请求和五档负载',cost:'四机单副本 · 按一小时核算合格交付与保本需求',
    delivery:'单 Cell · 四个成员 · 双租户在线与离线请求',
    gravity:'Loom 调度对照 · 两组各四个成员，比较同一请求何时能开工',
    ready:'同一次 G1 备数，四个时点对照 Loom 的选组建议与实际读取',
    stream:'两组各四个成员，共用一个出口。对照仅到达时检查和等待事件后重试。',
    batch:'三条策略处理相同的八笔输入，比较逐笔等待、整批归还和实际搬运量。',
    window:'同一作业连续申请八次预取，逐笔核对两个推理实例共用的出口',
    cell:'四个本机进程 · 逐个核对激活、分片可见、消费和退出',
    loss:'八节点 · 按固定历史轨迹检查设备占用和唯一交付',
    allocation:'单卡一小时 · 按费用来源核对共享批次、重试与空闲',
    billing:'混合采购 · 按受理时间核价，逐次查看结算、退款与回款'};
  const mark=generation;
  queueMicrotask(()=>{if(generation===mark) schedule();});
  const exportButton=production() ? '' :
    `<button class="btn" data-do="token-export" disabled>${icon('download')}导出核对单</button>`;
  const back={factories:'返回工厂视图',analytics:'返回用量分析',runs:'返回当前任务',
    models:'返回模型仓库',nodes:'返回计算节点',overview:'返回概览',deployments:'返回部署',scheduling:'返回调度分析'};
  const origin=S.tokenOrigin;
  const returnLink=origin && Object.hasOwn(back,origin.page) && origin.hash.startsWith('#'+origin.page) ?
    `<a class="btn" href="${esc(origin.hash)}">${back[origin.page]}${icon('arrow',15)}</a>`:
    link('工厂总览','factories',{kind:'token'},'btn','factories');
  return head('Token 运营',production()?'接入清单 · 演练说明':titles[mode],
    returnLink+action('操作指南','guide','','','guide')+exportButton,false)+
    `<div class="token-nav"><nav aria-label="Token 运营">
      ${Object.entries(tabs).map(([k,label])=>`<a href="${esc(href('token',k==='cost'?{}:{view:k}))}"
       ${mode===k?'aria-current="page"':''}>${label}</a>`).join('')}</nav>
      <span class="token-mark ${production()?'tk-warn':''}">${statement()?.mark || (production()?'演练说明':projection()!==flow?'模拟试算 · 人民币 / 税前':'固定样例 · 合成数据')}</span></div>
    <div class="token-view ${mode==='prepare'?'pp-host':projection()!==flow&&!production()?'token-split':''} ${statement()?.mark?'ts-split':''}">
      ${statement()?statement().controls(profile()):mode==='cost'?cost.controls(draft,!!saved):flow.controls(mode,inputs())}
      <div id="token-report" aria-live="polite" aria-label="核对结果"></div></div>`;
}
function redraw(selector) {
  const top=window.scrollY;
  S.render();
  if (selector) $(selector)?.focus({preventScroll:true});
  window.scrollTo(0,top);
}
function edit(name,value) {
  draft[name]=value;
  if (['purchase','energy','price'].includes(name)) {
    redraw(`[data-token="${name}"][data-value="${value}"], select[data-token="${name}"]`);
  } else {
    cost.syncControl(name,value);
    schedule(190);
  }
}

function businessEdit(key,value,selector) {
  if (!platform() || S.page!=='token' || !statement()) return;
  if (key==='preset' && statement().preset) {
    const next=statement().preset(value,profile());
    if (next) {
      const inReport=selector && $(selector)?.closest('#token-report');
      drafts[tab()]=next;
      redraw(selector);
      if (inReport) pendingFocus=selector;
    }
    return;
  }
  const d=profile();
  if (tab()==='batch' && (key==='trace'||key==='work')) {
    const [mode,phase]=value.split('.');
    if (!['demand','once','queued'].includes(mode)||!/^[1-8]$/.test(phase)) return;
    d.mode=mode;
    key='phase';
    value=phase;
  }
  if (key!=='copy' && !Object.hasOwn(d,key)) return;
  if (tab()==='billing') billing.edit(d,key,value);
  else d[key]=value;
  if (tab()==='stream' && key==='case') d.phase=value==='normal'?'2':'1';
  if (tab()==='batch' && key==='case') d.phase=value==='normal'?'6':'1';
  if (tab()==='ready' && key==='sample') d.tick='3';
  if ((tab()==='prepare' && prepare.localKeys.includes(key)) || key==='period' || key==='project' || (key==='strategy' && tab()==='gravity') ||
      (key==='phase' && tab()==='window') || (key==='objective' && tab()==='batch') || (['stream','batch'].includes(tab()) && ['phase','mode'].includes(key)) || (['tick','queries'].includes(key) && tab()==='ready')) {
    if (current && active()) {show();$(selector)?.focus({preventScroll:true});}
  } else if (selector) {
    redraw(selector);
    if (key==='revision' && selector.startsWith('[')) pendingFocus=selector;
  } else schedule(190);
}

export const views={token};
export const handlers={
  'business-option':v=>{
    const [key,value]=v.split('/');
    businessEdit(key,value,`[data-do=business-option][data-value="${v}"]`);
  },
  'business-reset':()=>{
    if (!statement()) return;
    drafts[tab()]=statement().defaults();
    redraw('[data-do=business-reset]');
  },
  'token-retry':()=>schedule(),
  'token-environment':value=>{
    if (!platform() || S.page!=='token' || !['production','demo'].includes(value)) return;
    if (draft.environment===value) return;
    clear();
    if (value==='production') draft={environment:value};
    redraw(`[data-do="token-environment"][data-value="${value}"]`);
  },
  'token-pick':(v,el)=>edit(el.dataset.token,v),
  'token-reset':()=>{draft=cost.defaults();redraw('[data-do="token-reset"]');},
  'token-save':()=>{
    if (!active() || production() || !current || tab()!=='cost' || !same(inputs(),current.input))
      return toast('请先核对当前试算。',true);
    saved={...draft};
    redraw('[data-do="token-save"]');
    toast('已在本页暂存。切换视角、打开接入清单或刷新浏览器会清除。');
  },
  'token-restore':()=>{if (saved && !production()) {draft={...saved};redraw('[data-do="token-restore"]');}},
  'token-export':()=>{
    if (!active() || production() || !current || !same(inputs(),current.input))
      return toast('请重新读取后再导出。',true);
    const blob=new Blob([JSON.stringify(current,null,2)+'\n'],{type:'application/json'});
    const url=URL.createObjectURL(blob);
    const a=document.createElement('a');
    const name=current.result.case && tab()==='cell' ? current.result.case :
      tab()==='prepare' ? current.input.token_prepare.case :
      tab()==='stream' ? current.input.token_stream.case :
      tab()==='batch' ? (current.input.token_expand?'expand-'+current.input.token_expand.case:current.input.token_batch.case) :
      tab()==='ready' ? current.input.token_ready.case : tab()==='gravity' ? 'policies' : tab()==='window' ? 'admissions' :
      current.result.dataset || current.result.selected || current.input.supply ||
      (tab()==='billing'?'r'+current.input.revision:'no-price');
    a.download=`tachy-token-${tab()}-${name}-demo.json`;
    a.href=url;
    a.click();
    setTimeout(()=>URL.revokeObjectURL(url),0);
  },
  'token-target':id=>{
    if (!current?.result.requests?.some(row=>row.id===id)) return;
    target=id;show();
    $(`[data-do="token-target"][data-value="${id}"]`)?.focus({preventScroll:true});
  },
  'token-step':id=>{
    if (!current?.result.trace?.some(r=>r.revision===Number(id))) return;
    step=Number(id);show();
    $(`[data-do="token-step"][data-value="${step}"]`)?.focus({preventScroll:true});
  }
};
export function change(el) {
  if (S.page!=='token' || !platform()) return;
  if (el.matches('select[data-business],input[type=checkbox][data-business]'))
    businessEdit(el.dataset.business,el.type==='checkbox'?el.checked:el.value,'#'+el.id);
  if (el.matches('select[data-token]')) edit(el.dataset.token,el.value);
  if (el.matches('select[data-token-case]')) {
    const config={...inputs(),[el.dataset.tokenCase]:el.value};
    go('token',{view:tab(),dataset:config.token_delivery,case:config.case,quality:config.quality});
    $(`select[data-token-case="${el.dataset.tokenCase}"]`)?.focus({preventScroll:true});
  }
}
export function input(el) {
  if (el.matches('input[type=text][data-business]')) businessEdit(el.dataset.business,el.value);
  if (S.page==='token' && platform() && el.matches('input[data-token]')) edit(el.dataset.token,el.value);
}
