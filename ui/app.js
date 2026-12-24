import { $, $$, S, checkSession, journalKey, ReadingWindow, probeSummary, readingText, api, esc, action, close, clock, empty, go, href, icon, inScope,
  link, panel, platform, pref, rows, save, scopeNames, toast, unavailable } from './common.js';
import * as cluster from './cluster.js';
import * as tasks from './tasks.js';
import * as analysis from './analysis.js';
import * as local from './local.js';
import * as operations from './operations.js';
import * as histories from './history.js';
import * as factory from './factory.js';
import * as release from './release.js';
import * as token from './token.js';

const modules = [cluster, tasks, analysis, local, operations, histories, factory, release, token];
const views = Object.assign({}, ...modules.map(m => m.views));
const localPages = new Set(['monitor','studio','templates','models']);
const isLocalPage = () => localPages.has(S.page) || release.hasLocalPlan();
const shared = new Set(['overview','runs','factories','analytics','tenants','settings']);
const pages = new Map();
const allowed = page => platform() || shared.has(page);
let autoTimer;
// A project switch clears all display data. Keep only the cutoff for old
// platform confirmations in this tab, including across a full page reload.
let cutoff=0;
function readingWindow(scope) {
  if (scope!=='platform') return new ReadingWindow(scope);
  try {
    const time=Number(sessionStorage.getItem(journalKey('invalidated-through')));
    if (Number.isSafeInteger(time) && time>cutoff) cutoff=time;
  } catch { cutoff=Math.max(Date.now(),cutoff); }
  return new ReadingWindow(scope,cutoff,time=>{
    cutoff=time;
    try { sessionStorage.setItem(journalKey('invalidated-through'),String(time)); } catch { /* tab memory only */ }
  });
}

for (const item of $$('[data-page]')) {
  pages.set(item.dataset.page, item.textContent);
  item.insertAdjacentHTML('afterbegin', icon(item.dataset.page));
}
$('.sidebar-help').insertAdjacentHTML('afterbegin', icon('guide'));
$('#search').innerHTML = icon('search') + '<span>搜索任务、节点</span><kbd>⌘ K</kbd>';
$('#mobile-menu').innerHTML = icon('menu',21);
$('#refresh').innerHTML = icon('refresh',18);
$('#command-center').innerHTML = icon('approvals',18);
$('#ai-assistant').innerHTML = icon('spark') + '<span>AI 助手</span>';
document.body.dataset.density = pref('density','standard') === 'compact' ? 'compact' : 'standard';

function drawer(visible) {
  $('#sidebar').classList.toggle('open',visible);
  $('#shade').hidden = !visible;
  $('#mobile-menu').setAttribute('aria-expanded',String(visible));
  if (visible) $('#navigation a:not([hidden])')?.focus();
}

function tenancyEntry() {
  const control = S.local?.checks?.console;
  const entry = $('#tenancy-entry');
  const enabled = platform() && probeSummary(S.local).rows[0].state==='ready'
    && ['127.0.0.1','localhost'].includes(location.hostname)
    && control?.ok === true && control.service === 'tachy-console'
    && control.mode === 'demo' && control.tenant_preview === true && control.port === 7311;
  entry.hidden = !enabled;
  if (enabled) entry.href = 'http://127.0.0.1:7311/tenancy';
  else entry.removeAttribute('href');
}

function updateHeader() {
  const mixed = S.page==='models' && !!S.lab;
  const real = isLocalPage() && !mixed;
  const timestamp = real ? S.local?.as_of : S.lab?.projected_at_ms;
  const code = real ? probeSummary(S.local).code : S.readings.status();
  const stale = code!=='current' && code!=='waiting';
  const state = stale ? readingText[code] : timestamp ? clock(timestamp) : '读取中';
  const title = mixed ? '本机仓库' : real ? '本机服务' : '集群演练';
  const tag = mixed ? '制品演练' : real ? '只读探测' : '合成数据';
  $('#environment').innerHTML = `<strong>${icon(real?'monitor':'deployments',18)}${title}</strong>
    <span class="source ${real ? 'real' : ''}">${tag}</span>
    <span class="freshness ${stale?'stale':''}">${state}</span>`;
  $('#environment').setAttribute('aria-label',`查看来源与时效，${title}，${tag}，${state}`);
  $('#environment').classList.toggle('source-alert',stale);
  histories.syncReadStatus(real);
  token.sync();
  $('#command-center').hidden = !platform();
  $('#ai-assistant').hidden = !platform();
  $('#command-center').classList.toggle('has-pending', S.proposals.some(p => p.expires_at_ms > Date.now()));
  $('#scope').value = S.scope;
  $('#refresh').classList.toggle('spinning',S.loading);
  for (const a of $$('[data-page]')) {
    a.hidden = !allowed(a.dataset.page);
    if (a.dataset.page === S.page) a.setAttribute('aria-current','page');
    else a.removeAttribute('aria-current');
  }
  for (const section of $$('#navigation > div')) section.hidden = !section.querySelector('a:not([hidden])');
  tenancyEntry();
  const probe = probeSummary(S.local).code;
  if (document.body.dataset.probeStatus!==probe) {
    document.body.dataset.probeStatus=probe;
    if (probe!=='current') local.expireProbes();
  }
}

function render() {
  updateHeader();
  document.title = `${pages.get(S.page) || '集群概览'} · 演示模式 · Tachy Console`;
  const localPage = isLocalPage();
  const view = views[S.page];
  if (!view || !allowed(S.page)) {
    $('#main').innerHTML = empty('该页面不在当前视角内','请从导航选择可见的页面。',link('返回概览','overview'));
  } else if (!S.lab && !localPage && !['settings','deployments'].includes(S.page)) {
    $('#main').innerHTML = S.loading ? '<p class="muted">正在读取演练快照…</p>' :
      unavailable() + (S.page==='approvals'?operations.withdrawals():'') + operations.lookup();
  } else {
    $('#main').innerHTML = view();
  }
  S.syncReadStatus();
  if (!$('#overview-metrics') && S.page === 'overview') {
    $('#main').firstElementChild?.setAttribute('id','overview-metrics');
  }
}

async function readLocal() {
  const paths = ['overview','catalog','preflight','data-layer','resources'];
  return Promise.all(paths.map(key => api('/api/' + key).catch(() => null)));
}

async function loadDashboard(showNotice = false, silent = false) {
  const seq = ++S.sequence;
  const scope = S.scope;
  const interval = pref('interval','0');
  S.loading = true;
  updateHeader();
  const requests = [
    api('/api/lab/snapshot?scope=' + encodeURIComponent(scope)).catch(e=>e.code==='invalid_envelope'?{}:null),
    platform() ? readLocal() : [],
    platform() ? api('/api/lab/proposals?scope=platform').catch(() => null) : null
  ];
  const [lab, live, pending] = await Promise.all(requests);
  if (seq !== S.sequence || scope !== S.scope) return;
  S.loading = false;
  // Editing can start while the network request is in flight.
  if (silent && (pauseAutoRead() || interval!==pref('interval','0'))) {
    updateHeader();
    return;
  }
  const complete = lab && Array.isArray(lab.runs) && Array.isArray(lab.events) &&
    release.validRelease(lab) && (platform() ? Array.isArray(lab.nodes) && Array.isArray(lab.groups)
      : !('nodes' in lab || 'groups' in lab || 'layout' in lab) &&
        lab.runs.every(r => r && r.tenant === (scope === 'beta' ? 'beta' : 'alpha') &&
          (!scope.startsWith('alpha-') || r.project === scope) && r.group === undefined));
  const previousStatus = S.readings.status();
  const code = S.readings.read((complete || lab===null) ? lab : {},showNotice);
  const valid = code==='current';
  const changed = previousStatus!=='current' || S.lab?.revision!==lab?.revision ||
    S.lab?.package?.intact!==lab?.package?.intact;
  S.lab = valid ? lab : null;
  S.loadError = valid ? '' : histories.readExplanation(code);
  [S.local,S.catalog,S.checks,S.data,S.resources] = live;
  if (S.local && (!Array.isArray(S.local.nodes) || !Array.isArray(S.local.services) ||
      !S.local.services.every(s=>s && typeof s.id==='string' && Number.isInteger(s.port)) ||
      !S.local.checks || S.local.scope!=='localhost-read-model')) S.local=null;
  const listOK = platform() && Number.isSafeInteger(pending?.revision) && pending.revision>0 &&
    Array.isArray(pending.proposals) && pending.proposals.length<=20 &&
    pending.proposals.every(p=>p?.revision===pending.revision && typeof p.id==='string' &&
      /^[a-f0-9]{32}$/.test(p.id) && Number.isSafeInteger(p.issued_at_ms) &&
      Number.isSafeInteger(p.expires_at_ms) && p.expires_at_ms>p.issued_at_ms);
  S.proposalsAvailable = valid && listOK && pending.revision===lab.revision;
  S.proposals = S.proposalsAvailable || (code==='unavailable' && listOK) ? pending.proposals : [];
  S.lastRead = Date.now();
  // Local service health, catalog and audit have their own clocks. An
  // unchanged simulation revision is not a freshness signal for them.
  const localFacts = platform() && (isLocalPage() || ['overview','gpus','audit'].includes(S.page));
  if (!silent || !valid || changed || localFacts || ['approvals','settings'].includes(S.page)) render();
  else updateHeader();
  if (showNotice) {
    const success = isLocalPage() && S.page!=='models' ? probeSummary(S.local).code==='current' : valid;
    toast(success ? '已读取当前快照' : '读取失败，请检查数据来源。', !success);
  }
}

function route() {
  const parts = location.hash.slice(1).split('?');
  const previous=S.page;
  const page = parts[0] === 'main' || !parts[0] ? 'overview' : parts[0];
  if (previous==='token') token.leave(page,new URLSearchParams(parts[1]));
  if (S.page === 'runs' && page !== 'runs') tasks.clear();
  S.page = page;
  S.query = new URLSearchParams(parts[1]);
  S.version++;
  drawer(false);
  close();
  render();
  const returning=previous==='token' && S.tokenOrigin?.hash===location.hash && S.tokenOrigin;
  const resume=returning || (page==='factories' && previous==='runs' && S.factoryOrigin);
  window.scrollTo(0,resume?resume.y:0);
  const anchor=resume && $$('#main a').find(a=>a.hash===resume.link);
  (anchor || $('#main')).focus({preventScroll:true});
  if (page!=='token') S.tokenOrigin=null;
  if (page!=='runs' && S.tokenOrigin?.page!=='runs' && !resume) S.factoryOrigin=null;
}

function switchScope(scope, persist = true) {
  if (!['platform','alpha','alpha-one','alpha-two','beta'].includes(scope)) scope = 'alpha-one';
  ++S.sequence;
  ++S.version;
  close();
  toast('');
  if (persist) save('scope',scope);
  S.scope = scope;
  S.readings.status();
  S.readings = readingWindow(scope);
  S.lab = S.local = S.catalog = S.data = S.resources = S.checks = S.receipt = S.trial = null;
  S.proposals = [];
  S.proposalsAvailable = false;
  S.loadError = '';
  S.view = 'token';
  S.factoryOrigin=null;
  S.tokenOrigin=null;
  token.clear();
  local.clear();
  cluster.clear();
  tasks.clear();
  S.loading = true;
  history.replaceState(null,'',href('overview'));
  route();
  return loadDashboard();
}

function searchRows(term = '') {
  const needle = term.trim().toLowerCase();
  const links = [...pages].filter(([key]) => allowed(key)).map(([key,label])=> [key,label,key]);
  const hits = links.filter(([,label,key]) => (label + ' ' + key).toLowerCase().includes(needle))
    .map(([page,label]) => link(label,page,{},'result','next'));
  const nodes = (S.lab?.nodes || []).filter(n => ('n'+n.node+' 节点').includes(needle))
    .map(n => action('节点 N' + n.node,'node','N'+n.node,'result','nodes'));
  const runs = rows().filter(r => [r.id, r.title, r.kind,scopeNames[r.project]].join(' ').toLowerCase().includes(needle))
    .map(r => link(r.id+'  ·  '+r.title+'  /  '+scopeNames[r.project],'runs',{id:r.id},'result','next'));
  const results = needle ? [...nodes,...runs,...hits] : [...runs.slice(0,3),...hits];
  $('#results').innerHTML = results.length ? results.slice(0,12).join('') : empty('当前范围内无匹配对象');
}
function search() {
  panel('搜索当前视角', '<input id="global-query" type="search" autocomplete="off" aria-label="关键词" placeholder="输入 R001、N1 或页面名称"><div id="results"></div>', 'search-panel', '#global-query');
  searchRows();
}
function pauseAutoRead() {
  return document.hidden || $('#panel').open || document.activeElement.matches('input,select,textarea') ||
    ['studio','models','scheduling','data-layer','settings'].includes(S.page);
}
function schedule() {
  clearInterval(autoTimer);
  const interval = Number(pref('interval','0'));
  if (![15,30,60].includes(interval)) return;
  autoTimer = setInterval(() => {
    if (S.loading || pauseAutoRead()) return;
    loadDashboard(false,true);
  },interval*1000);
}
function handleError(e, version) {
  if (!inScope(version)) return;
  if ($('#panel').open) {
    const box = $('.panel-error') || document.createElement('p');
    box.className = 'panel-error';
    box.setAttribute('role','alert');
    box.textContent = e.message;
    $('.panel-body').append(box);
    box.scrollIntoView({block:'nearest'});
  } else toast(e.message,true);
}

S.syncReadStatus = () => histories.syncReadStatus(isLocalPage() && S.page!=='models');
S.refresh = loadDashboard;
S.render = render;
S.switch = switchScope;
S.schedule = schedule;
window.loadDashboard = loadDashboard;
document.addEventListener('click',async event => {
  const button = event.target.closest('button');
  const a = event.target.closest('a');
  if (platform() && a?.closest('main') && a.hash.split('?')[0]==='#token' &&
      ['factories','analytics','runs','models','deployments','overview','nodes','scheduling'].includes(S.page) &&
      !event.metaKey && !event.ctrlKey && !event.shiftKey && !event.altKey) {
    S.tokenOrigin={y:window.scrollY,link:a.hash,page:S.page,hash:location.hash};
  }
  if (a && S.page==='factories' && a.hash.startsWith('#runs?') && a.hash.includes('origin=factories')) {
    S.factoryOrigin={y:window.scrollY,link:a.hash,project:S.query.get('project')||'',kind:S.query.get('kind')==='agent'?'agent':'token'};
  }
  if (a?.classList.contains('skip')) {
    event.preventDefault();
    $('#main').focus();
    return;
  }
  if (a && a.hash && a.hash === location.hash) { close(); drawer(false); }
  if (!button || button.disabled) return;
  const name = button.dataset.do;
  const value = button.dataset.value;
  const version = S.version;
  try {
    if (name === 'close') return close();
    if (name === 'refresh' || button.id === 'refresh') return await loadDashboard(true);
    if (button.id === 'mobile-menu') return drawer(true);
    if (button.id === 'command-center') return go('approvals');
    if (button.id === 'search') return search();
    if (button.id === 'ai-assistant') return local.assistant();
    if (!name) return;
    for (const m of modules) {
      if (Object.hasOwn(m.handlers, name)) {
        const pending = m.handlers[name](value, button);
        if (pending?.then) {
          button.disabled = true;
          try { await pending; } finally {
            button.disabled = false;
            if (S.readings.status()!=='current') S.syncReadStatus();
          }
        }
        return;
      }
    }
  } catch (e) { handleError(e,version); }
});

$('#scope').addEventListener('change',e=>switchScope(e.target.value));
$('#shade').addEventListener('click',()=>drawer(false));
$('#panel').addEventListener('cancel',e=>{ e.preventDefault(); close(); });
$('#panel').addEventListener('click',e=>{
  if (e.target !== $('#panel')) return;
  const b = e.target.getBoundingClientRect();
  if (e.clientX < b.left || e.clientX > b.right || e.clientY < b.top || e.clientY > b.bottom) close();
});
document.addEventListener('input',e=>{
  if (e.target.id === 'global-query') return searchRows(e.target.value);
  for (const m of modules) m.input?.(e.target);
});
document.addEventListener('change',e=>{
  for (const m of modules) m.change?.(e.target);
});
document.addEventListener('submit',e=>{
  e.preventDefault();
  const v = S.version;
  for (const m of modules) if (m.submit) Promise.resolve(m.submit(e.target)).catch(error=>handleError(error,v));
});
document.addEventListener('keydown',e=>{
  if (e.key === 'Escape' && $('#sidebar').classList.contains('open')) drawer(false);
  if (e.key === 'Enter' && e.target.id === 'global-query') {
    e.preventDefault();
    $('#results .result')?.click();
  }
  if (!e.metaKey && !e.ctrlKey) return;
  if (e.key.toLowerCase() === 'k') { e.preventDefault(); search(); }
  if (e.key.toLowerCase() === 'i' && platform()) { e.preventDefault(); local.assistant(); }
});
window.addEventListener('storage',e=>{
  if (e.key==='tachy.ui.interval' || e.key===null) {
    schedule();
    if ($('#interval')) $('#interval').value=pref('interval','0');
  }
  if (e.key === journalKey('scope') && S.scope !== e.newValue) switchScope(e.newValue,false);
});
window.addEventListener('hashchange',route);
window.addEventListener('pageshow',e=>{
  if (e.persisted) switchScope(pref('scope',S.scope), false);
});
window.addEventListener('pagehide',()=>{
  S.readings.status();
  token.clear();
  ++S.version; ++S.sequence; close();
  $('#main').replaceChildren();
});
document.addEventListener('visibilitychange',()=>{
  if (document.hidden) return;
  const saved = pref('scope',S.scope);
  if (saved !== S.scope) switchScope(saved,false);
  else updateHeader();
});
setInterval(()=>{
  if (S.readings.status()!==document.body.dataset.readStatus ||
      probeSummary(S.local).code!==document.body.dataset.probeStatus) updateHeader();
},1000);
setInterval(updateHeader, 10000);
// A same-port restart can replace a demonstration with the management server
// or another journal. Never carry a rendered workspace across a session.
window.addEventListener('pageshow', checkSession);
window.addEventListener('focus', checkSession);
document.addEventListener('visibilitychange', checkSession);
setInterval(checkSession, 5000);
const initial = pref('scope','platform');
S.scope = ['platform','alpha','alpha-one','alpha-two','beta'].includes(initial) ? initial : 'alpha-one';
S.readings = readingWindow(S.scope);
S.loading = true;
route();
loadDashboard();
schedule();
