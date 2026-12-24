import {bindReceipts} from './cell_trace.js';
import {initSheets} from './cell_profiles.js';
import {clearMeasurement,initMeasurement} from './measurement.js';
import {resetPools,initProfiles} from './profile.js';
import {selectPage,initNavigation,closeNavigation,indexSearch} from './navigation.js';
import {business,clearBusiness} from './business.js';
import {insights} from './insights.js';
import {desk,initDesk,clearDesk,recordHelp} from './desk.js';
import {guide,session as sessionPage,settings,initGuide,clearGuide} from './guide.js';
import {planning, clearPlanning} from './planning.js';
import {takeDraft} from './workspace.js';
import {$, icon, data, jump, time} from './format.js';
import {overview, hosts, domain, services, controls, performancePage} from './views.js';
import {config, sources, firstRun} from './setup.js';

const renderers = {...planning,...insights,...business,...desk,overview,nodes:hosts,'data-layer':domain,
  deployments:services,performance:performancePage,sources,config,settings,guide,session:sessionPage};
const anytime=['config','settings','guide','session'];
function clearInputs() {
  takeDraft();
  clearPlanning();
  clearMeasurement();
  resetPools();
  clearDesk();
  clearBusiness();
  clearGuide();
  indexSearch(null);
}
const historyByEngine = new Map();
let last, active, pageId, session, identity, draft, generated=false, request=0, pending, toastTimer, draftRequest=0;
const page=$('#page');
let expiresAt=Infinity, expiryTimer;

function expiry(s) {
  const o=s.observations;
  if (!o) return Infinity;
  const observed=[o.domain,s.operations,...o.hosts.flatMap(h=>[h.host,h.link,h.pool]),
    ...o.engines.flatMap(i=>[i.connector,i.candidate,i.live])];
  return Math.min(s.cell?.expires_ms??Infinity,...observed.filter(r=>r.state==='current'||r.state==='partial'||(r.state==='error' && r.timestamp))
    .map(r=>r.timestamp+s.ttl_ms+1));
}

function clearExpired() {
  if (performance.now()<expiresAt) return false;
  expiresAt=Infinity;
  $('#export').disabled=true;
  historyByEngine.clear();
  $('#time').textContent='观测已到期，正在核对';
  if (last) {
    if (active!=='config') page.replaceChildren();
    indexSearch(null);
    last=null;
  }
  return true;
}

function scheduleExpiry(s,started) {
  clearTimeout(expiryTimer);
  expiresAt=started+Math.max(0,expiry(s)-s.now_ms);
  if (!Number.isFinite(expiresAt)) return;
  const delay=()=>Math.min(2**31-1,Math.max(1,expiresAt-performance.now()));
  expiryTimer=setTimeout(function tick() {
    if (clearExpired()) refresh();
    else if (Number.isFinite(expiresAt)) expiryTimer=setTimeout(tick,delay());
  },delay());
}

$('#refresh').innerHTML=icon('refresh',17)+'<span>刷新</span>';
$('#export').innerHTML=icon('export',17)+'<span>导出快照</span>';
$('#export').setAttribute('aria-label','导出快照');

function notify(text) {
  const toast=$('#toast');
  toast.textContent=text;
  toast.hidden=false;
  clearTimeout(toastTimer);
  toastTimer=setTimeout(()=>{toast.hidden=true;},3500);
}

function serialize(value) {
  const pretty=JSON.stringify(value,null,2);
  return new TextEncoder().encode(pretty).length < 131072 ? pretty : JSON.stringify(value);
}

function save(name,obj) {
  const url=URL.createObjectURL(new Blob([serialize(obj)],{type:'application/json'}));
  const anchor=document.createElement('a');
  anchor.href=url;
  anchor.download=name;
  anchor.click();
  setTimeout(()=>URL.revokeObjectURL(url),2000);
}

function route() {
  const was=active;
  ({active,pageId}=selectPage());
  if(was!==active) clearDesk();
  if(was==='performance' && active!==was) clearMeasurement();
  if(was==='data-layer' && active!==was) resetPools();
  if(was==='config' && active==='config' && $('#draft')) return;
  if(was==='config' && active!=='config') clearDraft();
  if(last) render();
  const plan=takeDraft();
  if(active==='config' && plan && last?.plan && $('#draft')) {
    setDraft(plan);
    validate(true);
    $('#draft').scrollIntoView({block:'center'});
    return;
  }
  if(active==='nodes' && pageId && last?.plan) {
    $('#host-choice')?.closest('.panel')?.scrollIntoView({block:'start'});
  } else if(active==='deployments' && pageId && last?.plan) {
    if(!revealWorker()) $('.deployment-profile')?.scrollIntoView({block:'start'});
  } else if (pageId && last?.plan && ['gpus','runs','audit','approvals','tenants'].includes(active)) {
    const section=$('.ix-facts,.run-detail,.proposal-detail,.event-detail,.project-detail');
    if(section) section.closest('.panel')?.scrollIntoView({block:'start'});
    else if (window.scrollY) window.scrollTo(0,0);
  } else if(window.scrollY) window.scrollTo(0,0);
}

function revealWorker() {
  if(active!=='deployments') return false;
  const [instance,part,rank]=pageId.split('/');
  if(part!=='rank') return false;
  const row=Array.from(page.querySelectorAll('details[data-fold]'))
    .find(d=>d.dataset.fold==='worker-'+instance+'-'+rank);
  if(!row) return false;
  row.open=true;
  row.scrollIntoView({block:'start'});
  return true;
}

function track(s) {
  for(const row of s.observations?.engines || []) {
    const live=data(row.live);
    if(!live) {historyByEngine.delete(row.id); continue;}
    let frames=historyByEngine.get(row.id) || [];
    const tail=frames.at(-1);
    if (tail && live.end_ms===tail.end_ms && JSON.stringify(live)===JSON.stringify(tail)) continue;
    if (tail && (live.end_ms<=tail.end_ms || live.start_ms<tail.end_ms-2)) frames=[];
    historyByEngine.set(row.id,[...frames,live].slice(-30));
  }
}

let foldedFor;
function render() {
  const s=last;
  const el=page.contains(document.activeElement)?document.activeElement:null;
  const focus=el?.id;
  const same=JSON.stringify([identity,active,pageId,s.operations?.data?.issuer,
    ['runs','scheduling'].includes(active)?s.operations?.data?.revision:null]);
  const folds=new Map();
  if(same===foldedFor) for(const d of page.querySelectorAll('details[data-fold]')){
    folds.set(d.dataset.fold,{open:d.open,focus:el===d.firstElementChild,
      scroll:[...d.querySelectorAll('.scroll')].map(e=>e.scrollLeft)});
  }
  foldedFor=same;
  const selection=el && el.selectionStart!=null?[el.selectionStart,el.selectionEnd]:null;
  let next=!s.plan && !anytime.includes(active)?firstRun(s,active)
    :renderers[active](s,pageId,historyByEngine);
  if(s.plan && ((active==='sources' && pageId==='operations') ||
      (active==='analytics' && !s.operations?.data))) next+=recordHelp();
  if(active==='config') clearDraft();
  page.innerHTML=next;
  if(folds.size) for(const d of page.querySelectorAll('details[data-fold]')){
    const stored=folds.get(d.dataset.fold);
    if(!stored) continue;
    d.open=stored.open;
    if(stored.focus) d.firstElementChild.focus({preventScroll:true});
    if(d.open) d.querySelectorAll('.scroll').forEach((e,i)=>{e.scrollLeft=stored.scroll[i]||0;});
  }
  if(active==='runs')bindReceipts(page,s);
  if (focus) {
    const replaced=document.getElementById(focus);
    replaced?.focus({preventScroll:true});
    if(selection && replaced?.selectionStart!=null) replaced.setSelectionRange(...selection);
  }
}

function cellVersion(s) {
  return s.cell?JSON.stringify({...s.cell,now_ms:null}):'';
}
function apply(s,manual,started) {
  const p=s.plan;
  const key=JSON.stringify([s.configuration,p?.cluster,p?.domain,p?.generation,p]);
  const changed=key!==identity;
  if(changed) {
    if (identity && active==='config') notify('清单发生变化，请重新核对当前代次。');
    historyByEngine.clear();
    clearInputs();
    identity=key;
  }
  const update=changed||manual||!last||JSON.stringify(last.observations)!==JSON.stringify(s.observations)
    ||cellVersion(last)!==cellVersion(s)
    ||JSON.stringify(last.operations)!==JSON.stringify(s.operations)
    ||JSON.stringify(last.directory)!==JSON.stringify(s.directory)||JSON.stringify(last.services)!==JSON.stringify(s.services);
  last=s;
  if (update) indexSearch(s);
  scheduleExpiry(s,started);
  track(s);
  $('#breadcrumb').textContent=p?`${p.cluster}　/　代次 ${p.generation}`:'未连接清单';
  $('#control').innerHTML=controls(s.services);
  $('#time').textContent='核对于 '+time(s.now_ms,true);
  $('#export').disabled=!p;
  const warnings=s.observations?.checks.length||0;
  const issues=[];
  if(warnings) issues.push(`${warnings} 份观测异常或已过期`);
  if(s.directory?.unrecognized) issues.push(`${s.directory.unrecognized} 个文件已忽略`);
  if(p && s.directory.state!=='configured') issues.push(s.directory.state==='disabled'?'尚未指定观测目录':'观测目录不可用');
  if(s.services.some(r=>r.state==='wrong_mode')) issues.push('Console 控制 API 模式不符');
  $('#notice').innerHTML=issues.length ? `<div class="notice">${issues.join('，')} ${jump('查看接入检查','sources')}</div>`:'';
  if (changed || (active==='config' ? !$('#draft') : update)) render();
  if(changed) revealWorker();
  if(manual) notify('已重新核对本地来源');
}

async function json(path,options={}) {
  const res=await fetch(path,{cache:'no-store',redirect:'error',...options});
  const body=await res.json();
  if(!res.ok) throw new Error(res.status===422 && body.message ? body.message : '无法核对当前来源');
  return body;
}

async function checkMode(signal) {
  const res=await fetch('/api/mode',{cache:'no-store',redirect:'error',signal});
  const mode=await res.json();
  const key=res.headers.get('X-Console-Session');
  if (!res.ok || !['management','demo'].includes(mode.mode)) throw new Error('无法核对服务模式');
  if (mode.mode==='demo' || (session && session!==key)) {
    ++request;
    ++draftRequest;
    clearTimeout(expiryTimer);
    closeNavigation();
    clearInputs();
    document.body.hidden=true;
    location.replace('/');
    throw new Error('管理会话已切换');
  }
  if (!/^[0-9a-f]{16}$/.test(key || '')) throw new Error('请检查本地管理服务');
  session=key;
}

async function refresh(manual=false) {
  if(!manual && (pending || document.hidden)) return;
  const seq=++request;
  pending?.abort();
  const ctl=new AbortController();
  pending=ctl;
  const timer=setTimeout(()=>ctl.abort(),4000);
  $('#refresh').setAttribute('aria-busy','true');
  try {
    await checkMode(ctl.signal);
    if(seq!==request) return;
    const started=performance.now();
    const value=await json('/api/management/snapshot',{signal:ctl.signal,headers:{'X-Console-Session':session}});
    if(seq!==request) return;
    if(value.mode!=='management'||value.schema!=='tachy.console.management.v1') throw new Error();
    apply(value,manual,started);
    if (clearExpired()) {
      setTimeout(refresh,0);
      return;
    }
    return value;
  } catch {
    if(seq!==request) return;
    clearTimeout(expiryTimer);
    expiresAt=Infinity;
    historyByEngine.clear();
    clearInputs();
    identity=null;
    last=null;
    clearDraft();
    $('#export').disabled=true;
    $('#notice').replaceChildren();
    $('#time').textContent='连接中断';
    $('#breadcrumb').textContent='来源不可用';
    $('#control').replaceChildren();
    page.innerHTML='<section class="panel prose"><h1>暂时无法读取管理服务</h1><p>已清空上一次观测。请核对本机服务，页面会自动重试。</p></section>';
  } finally {
    clearTimeout(timer);
    if(seq===request) {
      pending=null;
      $('#refresh').removeAttribute('aria-busy');
    }
  }
}

function clearDraft() {
  draft=null;
  generated=false;
  draftRequest++;
  const button=$('[data-download="draft"]');
  if (button) button.disabled=true;
  $('#validation')?.replaceChildren();
}

function setDraft(value) {
  clearDraft();
  $('#draft').value=typeof value==='string' ? value : serialize(value);
}

async function validate(fromForm=false) {
  const built=generated||fromForm;
  clearDraft();
  generated=built;
  const marker=draftRequest, raw=$('#draft').value;
  const feedback=$('#validation');
  try {
    if(!raw.trim() || new TextEncoder().encode(raw).length>131072) throw new Error('清单为空或已超过 128 KiB');
    await checkMode(AbortSignal.timeout(4000));
    if(marker!==draftRequest || raw!==$('#draft')?.value) return;
    const result=await json('/api/management/validate',{method:'POST',body:raw,
      headers:{'Content-Type':'application/json','X-Console-Session':session},signal:AbortSignal.timeout(5000)});
    if(marker!==draftRequest || raw!==$('#draft')?.value) return;
    const p=result.plan,t=result.totals,c=last?.plan;
    if (c && (p.cluster!==c.cluster || p.domain!==c.domain || p.generation!==c.generation+1))
      throw new Error('请使用当前集群、共享域并递增一代。其他集群请单独启动。');
    draft=p;
    feedback.textContent=`检查通过 · ${p.cluster} / ${p.domain} · 代次 ${p.generation} · ${t.hosts} 台主机 · 分配 ${t.allocated_gpus} / ${t.gpus} 张卡 · ${t.instances} 个实例。尚未应用。`;
    feedback.className='valid';
    $('[data-download="draft"]').disabled=false;
  } catch(e) {
    if (marker!==draftRequest) return;
    feedback.textContent=e.message;
    feedback.className='error';
  }
}

page.addEventListener('input',e=>{
  if(e.target.id==='draft') clearDraft();
  if(e.target.closest('#assignment')) {
    if (generated) setDraft('');
    else clearDraft();
    $('#assigned').textContent=`已选 ${document.querySelectorAll('[name=cards]:checked').length} 张卡`;
    $('#form-error').textContent='';
  }
});

page.addEventListener('submit',async event=>{
  event.preventDefault();
  if(event.target.id!=='assignment' || !last?.plan) return;
  const form=new FormData(event.target);
  const selected=form.getAll('cards').map(val=>val.split('/'));
  const allocations=last.plan.nodes.map(n=>({node:n.id,cards:selected.filter(r=>r[0]===n.id)
    .map(r=>Number(r[1]))})).filter(a=>a.cards.length);
  const item={id:form.get('instance'),model:form.get('model'),node:form.get('node'),engine:form.get('engine'),
    tp:Number(form.get('tp')),pp:Number(form.get('pp')),allocations};
  if (!selected.length || selected.length!==item.tp*item.pp) {
    $('#form-error').textContent='请核对物理卡数量与 TP × PP';
    return;
  }
  setDraft({...last.plan,generation:last.plan.generation+1,instances:[...last.plan.instances,item]});
  generated=true;
  await validate(true);
  $('#validation')?.scrollIntoView({block:'center'});
});

page.addEventListener('change',async event=>{
  const el=event.target;
  const routeMap={'deployment-choice':'deployments','host-choice':'nodes','engine-choice':'performance','source-choice':'sources'};
  if (routeMap[el.id]) location.hash=routeMap[el.id]+'/'+el.value;
  if(el.id==='upload' && el.files.length) {
    const file=el.files[0];
    el.value='';
    const marker=++draftRequest;
    try {
      if(file.size>131072) throw new Error();
      const text=new TextDecoder('utf-8',{fatal:true}).decode(await file.arrayBuffer());
      if(marker===draftRequest) setDraft(text);
    } catch { if(marker===draftRequest) notify('请选择 128 KiB 以内的 UTF-8 JSON 清单'); }
  }
});

page.addEventListener('click',async event=>{
  const el=event.target.closest('button');
  if(!el || !last) return;
  if(el.hasAttribute('data-copy')) {
    const code=el.parentElement.querySelector('code');
    try { await navigator.clipboard.writeText(code.textContent); notify('已复制命令'); }
    catch { window.getSelection().selectAllChildren(code);notify('命令已选中，请手动复制'); }
  }
  if(el.dataset.node) {
    const cards=[...el.parentElement.querySelectorAll('input:enabled')];
    const select=cards.some(c=>!c.checked);
    cards.forEach(c=>{c.checked=select;});
    el.dispatchEvent(new Event('input',{bubbles:true}));
  }
  if(el.id==='load-current') setDraft({...last.plan,generation:last.plan.generation+1});
  if(el.id==='validate') await validate();
  const kind=el.dataset.download;
  if(kind==='draft' && draft) save('draft.json',draft);
  if(kind==='plan') save('cluster.json',last.plan);
  if(kind==='inventory') {
    const {cluster,domain,generation,nodes}=last.plan;
    save('inventory.json',{cluster,domain,generation,members:nodes.map(n=>({node:n.id,role:n.role,weight:n.weight}))});
  }
});

$('.skip').addEventListener('click',event=>{
  event.preventDefault();
  $('#main').focus();
});
$('#refresh').addEventListener('click',()=>refresh(true));
$('#export').addEventListener('click',async()=>{
  const current=identity;
  const fresh=await refresh(true);
  if(fresh?.plan && current===identity && fresh===last && performance.now()<expiresAt) {
    save('tachy-'+fresh.plan.cluster+'-'+fresh.now_ms+'.json',fresh);
  } else notify('来源已变化，核对后再导出。');
});
window.addEventListener('hashchange',route);
window.addEventListener('pagehide',()=>{
  ++request;
  clearTimeout(expiryTimer);
  expiresAt=Infinity;
  pending?.abort();
  pending=null;
  last=null;
  identity=null;
  clearInputs();
  clearDraft();
  page.replaceChildren();
  historyByEngine.clear();
});
window.addEventListener('pageshow',e=>{if(e.persisted)refresh();});
document.addEventListener('visibilitychange',()=>{if(!document.hidden){clearExpired();refresh();}});
let refreshTimer;
function schedule(seconds) {
  clearInterval(refreshTimer);
  refreshTimer=setInterval(refresh,seconds*1000);
}
initNavigation(route);
initMeasurement(page,save);
initSheets(page,save,()=>last);
initDesk(()=>last,save);
initProfiles(()=>last,save);
initGuide(schedule,async path=>{
  const signal=AbortSignal.timeout(5000);
  await checkMode(signal);
  return json(path,{signal,headers:{'X-Console-Session':session}});
});
route();
refresh();
schedule(5);
