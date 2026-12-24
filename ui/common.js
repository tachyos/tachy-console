// Shared presentation primitives. Only text explicitly escaped here enters templates.
export const $ = (q, root = document) => root.querySelector(q);
export const $$ = (q, root = document) => [...root.querySelectorAll(q)];
export const esc = v => String(v ?? '').replace(/[&<>"']/g,
  c => ({'&':'&amp;', '<':'&lt;', '>':'&gt;', '"':'&quot;', "'":'&#39;'}[c]));
export const number = (v, digits = 0) => Number.isFinite(v)
  ? v.toLocaleString('zh-CN', {maximumFractionDigits: digits}) : '—';
export const ms = v => Number.isFinite(v) ? number(v, 1) + ' ms' : '—';
export const clock = (t, date = false) => Number.isFinite(t)
  ? new Date(t).toLocaleString('zh-CN', {hour12: false, ...(date && {month:'2-digit', day:'2-digit'}),
    hour:'2-digit', minute:'2-digit', second:'2-digit'}) : '—';
export const sum = (rows, key) => rows.reduce((s, r) => s + r[key], 0);
export const ratio = (x,y) => y ? Math.min(100, Math.max(0, 100*x/y)) : 0;
export const percent = (x,y) => y ? number(100*x/y, 1) + '%' : '—';
export const pad = v => String(v).padStart(2,'0');
export const at = t => Number.isFinite(t) ? '+' + pad(Math.floor(t/60000)) + '∶' +
  pad(Math.floor(t/1000)%60) + '.' + String(t%1000).padStart(3,'0') : '—';

export const scopeNames = {platform:'平台全局', alpha:'甲租户', 'alpha-one':'甲 · 项目一',
  'alpha-two':'甲 · 项目二', beta:'乙租户', 'beta-one':'乙 · 项目一'};
export const layouts = {dual4:'单 Cell · 两组四机', single8:'单 Cell · 一组八机',
  split4:'双 Cell · 各一组四机', fleet16:'双 Cell · 各两组四机'};
export const actions = {drain:'排空节点', fail:'模拟失联', recover:'恢复节点', cancel:'取消任务',
  layout:'切换布局', reset:'恢复初始布局', rollback:'回滚上一版', retry:'重试任务',
  submit:'提交任务', start:'开始执行', finish:'模拟交付',
  reprobe:'重探测成员', stage:'准备制品', publish:'发布 Profile', canary:'验证灰度',
  pkg_start:'分段接收',pkg_resume:'断点续传',pkg_fault:'注入单字节差异',pkg_verify:'核验制品',
  pkg_publish:'发布演练引用',pkg_cancel:'取消暂存',pkg_revoke:'撤回许可',pkg_purge:'清理已撤回缓存',
  bad_canary:'注入灰度偏差', activate:'启用配置 v2', abort:'中止发布', revert:'回退至 v1'};
export const names = {running:'运行中', queued:'排队中', recovering:'等待重试', blocked:'已阻断',
  completed:'已完成', tool_wait:'工具待核', cancelled:'已取消', interrupted:'已中断',
  passed:'合格', pending:'待评', failed:'未通过', unrated:'未评估', online:'在线',
  ready:'可接单', drained:'已排空', fenced:'已隔离', offline:'失联', registered:'已登记',
  unknown:'未知', external:'未接入', token:'Token', agent:'Agent'};
export const reasons = {computing:'推理执行中，尚无对外交付', waiting_slot:'等待可用计算槽',
  committed:'本次结果已唯一交付', tool_unconfirmed:'工具回执未定，先核查外部结果',
  cancelled:'已停止新派发，保留原消耗', fenced:'旧尝试已停发，需重新选择完整副本',
  hole:'块 1 缺失，连续前缀止于 16', missing:'缺少末片完成证明', stale:'末片注册代次过旧',
  duplicate:'重复回执不能补齐目标', unauthorized:'来源授权已撤回', ready:'四份目标均已就绪'};
export const colors = {running:'#3465c7',queued:'#8899b6',completed:'#168474',recovering:'#ad550b',
  blocked:'#c24649',tool_wait:'#8150b6',cancelled:'#989eaa',interrupted:'#c24649',
  passed:'#168474',pending:'#d69b3f',failed:'#c24649',unrated:'#a4adbc'};
const tones = {running:'blue',ready:'green',completed:'green',online:'green',registered:'blue',
  passed:'green',blocked:'red',recovering:'amber',tool_wait:'purple',fenced:'red',offline:'red',
  pending:'amber',interrupted:'red',failed:'red',drained:'amber'};

const paths = {
  overview:'M3 3h7v7H3zM14 3h7v7h-7zM3 14h7v7H3zM14 14h7v7h-7z',
  monitor:'M2 12h5l3-8 4 16 3-8h5',
  scheduling:'M3 5h6v5H3zM15 14h6v5h-6zM9 7.5h6a3 3 0 0 1 0 6H9a3 3 0 0 0 0 6h2',
  analytics:'M3 3v18h18M7 16v-5m5 5V6m5 10V9',
  nodes:'M3 4h18v6H3zM3 14h18v6H3zM7 7h1m-1 10h1',
  gpus:'M5 5h14v14H5zM9 9h6v6H9zM9 2v3m6-3v3M9 19v3m6-3v3M2 9h3m-3 6h3m14-6h3m-3 6h3',
  storage:'M4 6c0-4 16-4 16 0s-16 4-16 0v12c0 4 16 4 16 0V6M4 12c0 4 16 4 16 0',
  models:'M12 2 3 7v10l9 5 9-5V7zM3 7l9 5 9-5M12 12v10M8 4.5l9 5',
  templates:'M4 4h16v16H4zM4 9h16M10 9v11',
  deployments:'m3 12 9-5 9 5-9 5zM3 16l9 5 9-5M3 8l9-5 9 5',
  factories:'M3 21V5h4v8l7-5v5l7-5v13zM7 17h1m4 0h1m4 0h1',
  runs:'M4 5h16v14H4zM8 9l3 3-3 3m5 0h3',
  'data-layer':'M3 3h6v6H3zM15 15h6v6h-6zM7 14v4h5m5-8V6h-5',
  studio:'m4 16 12-12 4 4L8 20H4zM13 7l4 4M12 20h9',
  tenants:'M14 20v-2a5 5 0 0 0-5-5H7a5 5 0 0 0-5 5v2M8 10a3.5 3.5 0 1 0 0-7 3.5 3.5 0 1 0 0 7M16 4a3 3 0 0 1 0 6m1 4c3 0 5 2 5 5',
  approvals:'M9 4H5v17h14V4h-4M9 2h6v5H9zM8 14l3 3 5-6',
  audit:'M3 11a9 9 0 1 1 2 7M3 5v6h5M12 7v5l3 2',
  settings:'M4 7h5m5 0h6M4 17h9m5 0h2M14 7a2.5 2.5 0 1 1-5 0 2.5 2.5 0 1 1 5 0M18 17a2.5 2.5 0 1 1-5 0 2.5 2.5 0 1 1 5 0',
  search:'M18 10a7 7 0 1 1-14 0 7 7 0 1 1 14 0m-2 5 5 6',
  next:'m9 6 6 6-6 6', back:'m15 6-6 6 6 6', down:'m6 9 6 6 6-6',
  arrow:'M4 12h16m-6-6 6 6-6 6', plus:'M12 5v14M5 12h14', close:'M6 6l12 12M18 6 6 18',
  refresh:'M20 10A8.1 8.1 0 0 0 5 8M4 4v5h5M4 14a8.1 8.1 0 0 0 15 2m1 4v-5h-5',
  menu:'M3 6h18M3 12h18M3 18h18', check:'m5 12 5 5L20 7',
  token:'M4 18V9M9 18V4M14 18v-5M19 18v-8M2 21h20M13 7l3 1 5-5',
  spark:'M11 4c.8 5.6 3.1 8 8 9-4.9 1-7.2 3.4-8 9-1-5.6-3.1-8-8-9 4.9-1 7-3.4 8-9zM19 2v6m-3-3h6',
  guide:'M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0M9 9c0-4 7-4 6 0-.3 2-3 2-3 5m0 3h.01',
  download:'M12 3v12M7 10l5 5 5-5M4 16v5h16v-5',
  warning:'M12 3 2 20h20zM12 9v5m0 3h.01', clock:'M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0M12 7v5l4 2',
  pause:'M8 5v14m8-14v14',link:'M10 14l4-4M9 7l2-2a5 5 0 1 1 7 7l-2 2M15 17l-2 2a5 5 0 1 1-7-7l2-2',
};
export function icon(key, size = 17) {
  return `<svg class="ico" aria-hidden="true" width="${size}" height="${size}" viewBox="0 0 24 24" fill="none"
    stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round"><path d="${paths[key] || paths.next}"/></svg>`;
}

const attachedSession = typeof document === 'undefined' ? null : document.querySelector('meta[name=tachy-session]')?.content;
const demoSession = /^[a-f0-9]{16}$/.test(attachedSession || '') ? attachedSession : null;
// The URL survives a restart or database switch. Only display preferences may
// outlive this launch. A copy of a journal must never inherit a tab's commands.
export function journalKey(name) {
  if (!demoSession) throw new Error('请刷新本机演示页面。');
  return 'tachy.lab.' + demoSession + '.' + name;
}
function preferenceKey(key) {
  return key==='scope' ? journalKey(key) : 'tachy.ui.' + key;
}
export function pref(key, fallback) {
  try { return localStorage.getItem(preferenceKey(key)) ?? fallback; } catch { return fallback; }
}
export function save(key, value) {
  try { localStorage.setItem(preferenceKey(key), value); } catch { toast('此浏览器无法保存本机偏好。'); }
}
// The local UI has a 60 s reading window. A receipt proves an operation,
// not the recency of a device signal. A fresh projection can have no new operations.
const readingLimit = 60000;
export const readingText = {
  waiting:'尚未读取', current:'已核对', unavailable:'读取中断', expired:'快照已过期',
  clock:'时间异常', invalid:'来源或范围不符', incomplete:'回执不完整',
  regressed:'修订或时间回退', gap:'超出回执窗口', relisted:'已重新同步'
};
function checkTime(time,wall) {
  if (!Number.isSafeInteger(time) || time<=0) return 'invalid';
  if (time>wall) return 'clock';
  return wall-time>=readingLimit ? 'expired' : 'current';
}
export const labEnvelope = value => value?.ok===true && value.source==='tachy.factory.lab.v1' &&
  value.synthetic===true && value.execution_allowed===false && value.resource_lease===false;

function receiptsMatch(lab) {
  const {revision,events}=lab;
  if (!Array.isArray(events)) return false;
  if (lab.scope!=='platform') return events.length===0;
  if (events.length!==Math.min(revision-1,50)) return false;
  const ids=new Set(),keys=new Set();
  for (const [i,e] of events.entries()) {
    if (!e || e.synthetic!==true || e.revision!==revision-i || e.before_revision!==revision-i-1 ||
        !Number.isSafeInteger(e.at_ms) || e.at_ms<=0 || e.at_ms>lab.projected_at_ms ||
        typeof e.preview_id!=='string' || !/^[a-f0-9]{32}$/.test(e.preview_id) ||
        ids.has(e.preview_id) || typeof e.idempotency_key!=='string' ||
        !/^[A-Za-z0-9][A-Za-z0-9._:-]{0,127}$/.test(e.idempotency_key) ||
        keys.has(e.idempotency_key)) return false;
    ids.add(e.preview_id);
    keys.add(e.idempotency_key);
  }
  return true;
}

export class ReadingWindow {
  constructor(scope,discardThrough=0,remember=()=>{}) {
    this.scope=scope;
    this.code='waiting';
    this.log=[];
    this.last=null;
    this.gap=null;
    this.discardThrough=discardThrough;
    this.remember=remember;
    this.wall=0;
    this.tick=0;
    this.expiredThrough=0;
  }
  invalidate(wall) {
    if (wall>this.discardThrough) {
      this.discardThrough=wall;
      // Do not create browser state on an initial, unverified response.
      if (this.last) this.remember(wall);
    }
  }
  status(wall=Date.now(),tick=performance.now()) {
    const backwards=wall<this.wall || tick<this.tick;
    this.wall=Math.max(this.wall,wall);
    this.tick=Math.max(this.tick,tick);
    if (backwards) this.code='clock';
    else if (this.code==='current') {
      const {time,received,started}=this.last;
      if (wall-time>=readingLimit || tick-started+received-time>=readingLimit) this.code='expired';
    } else return this.code;
    if (this.code!=='current') {
      this.expiredThrough=Math.max(this.expiredThrough,this.last?.time || 0);
      this.invalidate(this.wall);
    }
    return this.code;
  }
  permits(preview) {
    return this.code==='current' && preview?.revision===this.last.revision &&
      Number.isSafeInteger(preview.issued_at_ms) && preview.issued_at_ms>this.discardThrough;
  }
  read(lab,manual=false,wall=Date.now(),tick=performance.now()) {
    // Notice a deadline missed while the tab was asleep, even on a successful refresh.
    this.status(wall,tick);
    const note=(code,relisted=false)=>{
      this.code=code;
      if (code!=='current') this.invalidate(this.wall);
      this.log.push({at:wall,code:relisted?'relisted':code,
        revision:code==='current'?this.last.revision:null});
      if (this.log.length>12) this.log.shift();
      return code;
    };
    if (lab==null) return note('unavailable');
    const {revision,projected_at_ms:time}=lab;
    if (!labEnvelope(lab) || lab.scope!==this.scope ||
        !Number.isSafeInteger(revision) || revision<1) return note('invalid');
    if (wall<this.wall || tick<this.tick) return note('clock');
    const code=checkTime(time,wall);
    if (code!=='current') return note(code);
    if (time<=this.expiredThrough) return note('expired');
    if (!receiptsMatch(lab)) return note('incomplete');
    const prev=this.gap || this.last;
    const distance=prev ? revision-prev.revision : 0;
    // Compare each overlapping immutable receipt. Markers stay in memory and
    // never appear in the visual log, browser storage or another scope.
    const markers=lab.events.map(e=>JSON.stringify(Object.keys(e).sort().map(k=>[k,e[k]])));
    if (prev && (distance<0 || time<prev.time ||
        markers.slice(distance).some((value,i)=>value!==prev.markers[i]))) return note('regressed');
    // Repeated delivery of a cached frame must not restart its clock.
    const next={revision,time,received:wall,started:tick,markers};
    if (prev?.time===time) {
      next.received=prev.received;
      next.started=prev.started;
      if (tick-next.started+next.received-time>=readingLimit) return note('expired');
    }
    // Re-list explicitly after missing more receipts than the bounded platform
    // window holds. A project view receives no platform receipts or gap counts.
    if (this.scope==='platform' && (distance>lab.events.length || (this.gap && !manual))) {
      this.gap=next;
      return note('gap');
    }
    const relisted=!!this.gap;
    this.last=next;
    this.gap=null;
    return note('current',relisted);
  }
}

// Probe time is independent of the synthetic revision. Never re-age a
// single in-memory response when a tab wakes up or the wall clock moves.
const probeClocks=new WeakMap();
export function probeSummary(local,wall=Date.now(),tick=performance.now()) {
  let code=!local ? 'unavailable' : local.ok===true && local.scope==='localhost-read-model'
    ? checkTime(local.as_of,wall) : 'invalid';
  if (local && typeof local==='object') {
    let c=probeClocks.get(local);
    if (!c) {
      c={wall,tick,until:tick+readingLimit-(wall-local.as_of)};
      probeClocks.set(local,c);
    }
    if (wall<c.wall || tick<c.tick) c.rejected='clock';
    if (code!=='current' || tick>=c.until) c.rejected ||= code==='current'?'expired':code;
    code=c.rejected || code;
    c.wall=wall;
    c.tick=tick;
  }
  const sources=[['Console','console','tachy-console',7311],['Loom','loom','loom',7312],
    ['Warp','warp','warp-provider',7313],['Infer','infer','tachy-infer',7315]];
  const rows=sources.map(([name,key,service,port])=>{
    const s=local?.checks?.[key];
    let state='unknown';
    if (code==='current' && s?.ok===false && !s.service && !s.port) state='offline';
    else if (code==='current' && s?.port===port && s.service===service && s.control_only===true)
      state=s.ok===true?'ready':s.ok===false?'offline':'unknown';
    if (state==='ready' && Array.isArray(local?.services)) {
      const matching=local.services.filter(s=>s?.id===key);
      if (matching.length!==1 || matching[0].port!==port || matching[0].state!=='ready') state='unknown';
    }
    return {name,id:key,port,state};
  });
  return {code,rows};
}

export function checkedServices(local) {
  const {rows}=probeSummary(local);
  return (local?.services || []).map(service=>{
    const probe=rows.find(p=>p.id===service.id && p.port===service.port);
    const ready=probe?.state==='ready' && service.state==='ready';
    return {...service,state:ready?'ready':'unknown'};
  });
}

export const S = {
  scope:'platform', page:'overview', query:new URLSearchParams(), version:0, sequence:0,
  lab:null, local:null, catalog:null, checks:null, data:null, proposals:[], lastRead:0,
  loadError:'', trial:null, receipt:null, current:null, loading:false, online:false,
  view:'token', draft:null, generated:null, validation:null, placement:null,
};
export const platform = () => S.scope === 'platform';
export const rows = () => S.lab?.runs || [];
export const run = id => rows().find(r => r.id === id);
export const active = r => ['queued','running'].includes(r.state);
// Keep a point on the right boundary in the interval just completed.
export const timeBin = r => Math.floor(Math.max(0,r.submitted_ms+r.duration_ms-1)/10000);
export const inScope = v => v === S.version;
export function href(page, fields = {}) {
  const q = new URLSearchParams(Object.entries(fields).filter(([,v]) => v != null && v !== ''));
  return '#' + page + (q.size ? '?' + q : '');
}
export function go(page, fields = {}) {
  const hash = href(page, fields);
  if (hash !== location.hash) history.pushState(null, '', hash);
  window.dispatchEvent(new Event('hashchange'));
}
let verifying;
function leaveSession() {
  document.body.hidden=true;
  location.replace('/');
}
export function checkSession() {
  if (document.hidden && demoSession) return Promise.resolve(demoSession);
  if (!verifying) verifying = fetch('/api/mode', {
    redirect:'error', cache:'no-store', signal:AbortSignal.timeout(3000),
  }).then(async response => {
    const mode = await response.json();
    const id = response.headers.get('X-Console-Session');
    if (response.ok && (mode.mode !== 'demo' || id !== demoSession)) {
      leaveSession();
      return null;
    }
    if (!response.ok || !/^[a-f0-9]{16}$/.test(id || '')) return null;
    return id;
  }).catch(() => null).finally(() => { verifying = null; });
  return verifying;
}
export async function api(url, body, timeout = 12000) {
  const ctl = new AbortController();
  const timer = setTimeout(() => ctl.abort(), timeout);
  try {
    const id = demoSession || await checkSession();
    if (!id) throw new Error();
    const headers = {'X-Console-Session':id};
    if (body !== undefined) headers['Content-Type'] = 'application/json';
    const res = await fetch(url, {cache:'no-store', signal:ctl.signal, redirect:'error', headers,
      ...(body !== undefined && {method:'POST', body:JSON.stringify(body)})});
    const data = await res.json();
    if (res.status === 409 && data.error === 'session_changed') leaveSession();
    if (res.status === 404) checkSession();
    if (!res.ok || data.ok !== true) {
      throw Object.assign(new Error(data.message || data.error || '服务未返回有效结果。'),
        {status:res.status, code:data.error});
    }
    if (url.startsWith('/api/lab/') && (!labEnvelope(data) ||
        (data.scope!==undefined && data.scope!==S.scope))) {
      throw Object.assign(new Error('演练响应的来源、范围或执行标记不符。'),
        {status:502,code:'invalid_envelope'});
    }
    return data;
  } catch (e) {
    if (!e.status) throw new Error('本机服务未返回可核对的结果。请检查连接后刷新。');
    throw e;
  } finally { clearTimeout(timer); }
}

export function badge(value, tone = tones[value] || 'slate', label = names[value] || value) {
  return `<span class="badge ${tone}">${esc(label)}</span>`;
}
export function action(label, name, value = '', cls = '', symbol = '') {
  return `<button class="btn ${cls}" data-do="${esc(name)}" data-value="${esc(value)}">${symbol ? icon(symbol) : ''}${esc(label)}</button>`;
}
export function command(label, name, target, cls = '', symbol = '') {
  return action(label, 'preview', name + '/' + target, cls, symbol);
}
export function link(label, page, fields = {}, cls = 'text-link', symbol = '') {
  return `<a class="${cls}" href="${esc(href(page,fields))}">${esc(label)}${symbol ? icon(symbol,15) : ''}</a>`;
}
export function opts(items, value) {
  if (!Object.hasOwn(items, value) && Object.hasOwn(items, '')) value='';
  const ordered=Object.entries(items).sort(([a],[b])=>Number(b==='')-Number(a===''));
  return ordered.map(([k,v]) => `<option value="${esc(k)}"${String(value) === k ? ' selected' : ''}>${esc(v)}</option>`).join('');
}
export function empty(title, detail = '', extra = '') {
  return `<div class="empty">${icon('overview',22)}<strong>${esc(title)}</strong>${detail ? `<p>${esc(detail)}</p>` : ''}${extra}</div>`;
}
export function head(title, description = '', controls = '', lab = true) {
  const source = lab && S.lab ? `<span class="revision">修订 ${pad(S.lab.revision)}</span>` : '';
  return `<div class="page-head"><div><div class="row"><h1>${esc(title)}</h1>${source}</div>
    ${description ? `<p>${esc(description)}</p>` : ''}</div><div class="actions">${controls}</div></div>`;
}
export function card(title, content, extra = '', cls = '') {
  return `<section class="card ${cls}"><div class="card-head"><h2>${esc(title)}</h2>${extra}</div>${content}</section>`;
}
export function metric(label, value, note, glyph, url = '') {
  const tag = url ? 'a' : 'div';
  return `<${tag} class="metric" ${url ? `href="${esc(url)}"` : ''}><span>${esc(label)}${icon(glyph, 18)}</span>
    <strong>${value}</strong><small>${esc(note)}</small></${tag}>`;
}
export function facts(entries) {
  return `<dl class="facts">${entries.map(([k,v]) => `<div><dt>${esc(k)}</dt><dd>${esc(v ?? '—')}</dd></div>`).join('')}</dl>`;
}
export function table(headings, body, label = '', cls = '') {
  return `<div class="table-wrap" tabindex="0"><table class="${cls}" aria-label="${esc(label || headings.join(' '))}">
    <thead><tr>${headings.map(v => `<th scope="col">${esc(v)}</th>`).join('')}</tr></thead>
    <tbody>${body}</tbody></table></div>`;
}
export function message(text, tone = 'info') {
  return `<div class="notice ${tone}">${icon(tone === 'success' ? 'check' : 'warning')}<span>${esc(text)}</span></div>`;
}
export function download(label, value) {
  const blob = new Blob([JSON.stringify(value,null,2) + '\n'], {type:'application/json'});
  const url = URL.createObjectURL(blob);
  const anchor = document.createElement('a');
  anchor.href = url;
  anchor.download = `tachy-${label}-${S.scope}-${S.lab?.revision || 'local'}.json`;
  anchor.click();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}
let timer;
export function toast(text = '', bad = false) {
  const node = $('#toast');
  node.textContent = text;
  node.className = bad ? 'bad' : '';
  clearTimeout(timer);
  timer = setTimeout(() => { node.textContent = ''; }, 3900);
}
export function close() {
  const dlg = $('#panel');
  if (dlg.open) dlg.close();
  dlg.replaceChildren();
  S.current = null;
}
export function panel(title, content, mode = '', focus = '') {
  const dlg = $('#panel');
  dlg.className = mode;
  dlg.innerHTML = `<div class="panel-head"><h2 id="panel-title">${esc(title)}</h2>
    <button class="icon-button" data-do="close" aria-label="关闭">${icon('close',20)}</button></div>
    <div class="panel-body">${content}</div>`;
  if (!dlg.open) dlg.showModal();
  dlg.scrollTop = 0;
  if (S.readings?.status()!=='current') S.syncReadStatus?.();
  (focus && $(focus,dlg) || $('[data-do="close"]',dlg)).focus();
}
export const unavailable = () => head('演练暂不可用', '', '', false) +
  empty('未取得当前演练快照', S.loadError || '请检查本机演练程序。', action('重新读取','refresh') +
    (platform()?action('仅查命令轨迹','journal'):'')+
    (platform() ? link('查看本机服务','monitor',{},'btn') : ''));
