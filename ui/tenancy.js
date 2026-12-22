'use strict';
const el = id => document.getElementById(id);
const text = (id, value) => { el(id).textContent = value; };
const state = {token: null, generation: 0, seq: 0, controller: null, timer: null,
  expiresAt: 0, qualityExpiry: null, sessionExpiry: null, selected: null, active: null, query: 'overview'};
const tabs = [...document.querySelectorAll('[data-query]')];

function invalidate() {
  state.controller?.abort();
  state.controller = new AbortController();
  return ++state.seq;
}
function clearQuality() {
  clearTimeout(state.qualityExpiry);
  state.qualityExpiry = null;
  el('quality-cards').replaceChildren();
  el('quality').hidden = true;
  el('data-table').hidden = false;
}
function clearDetails() {
  clearQuality();
  state.active = null;
  state.selected = null;
  state.query = 'overview';
  el('detail').hidden = true;
  el('studio').open = false;
  el('draft').value = '';
  el('rows').replaceChildren();
  for (const id of ['scope', 'scope-meta', 'summary', 'result']) text(id, '');
  for (const button of el('choices').children) button.setAttribute('aria-pressed', 'false');
}
function disconnect(message) {
  invalidate();
  clearInterval(state.timer);
  clearTimeout(state.sessionExpiry);
  state.token = null;
  state.expiresAt = 0;
  state.generation = 0;
  clearDetails();
  el('choices').replaceChildren();
  el('file').value = '';
  el('workspace').hidden = el('disconnect').hidden = true;
  el('connect').hidden = false;
  text('identity', '尚未连接');
  text('notice', message);
}

const digest = value => typeof value === 'string' && /^[0-9a-f]{64}$/.test(value);
const countable = value => Number.isSafeInteger(value) && value >= 0;
const identifier = value => typeof value === 'string' && /^[^\s\p{Cc}]{1,256}$/u.test(value);
const scopeKeys = ['tenant_id', 'project_id', 'isolation_domain', 'policy_revision'];
function sameScope(a, b) {
  return !!a && !!b && Object.keys(a).length === scopeKeys.length && Object.keys(b).length === scopeKeys.length
      && scopeKeys.every(k => identifier(a[k]) && a[k] === b[k]);
}
function validSession(info) {
  if (info.subject !== 'human:operator' || !Array.isArray(info.scopes)
      || !info.scopes.length || info.scopes.length > 32) return false;
  const unique = new Set(), scopes = new Set();
  let active = false;
  for (const {scope, scope_digest} of info.scopes) {
    if (!sameScope(scope, scope) || !digest(scope_digest) || unique.has(scope_digest)) return false;
    const key = JSON.stringify(scopeKeys.map(k => scope[k]));
    if (scopes.has(key)) return false;
    scopes.add(key);
    unique.add(scope_digest);
    if (sameScope(scope, info.active)) active = true;
  }
  return info.generation === 0 ? info.active === null : active;
}

async function call(path, body, seq) {
  const generation = state.generation;
  const headers = {Authorization: 'Bearer ' + state.token};
  if (body) headers['Content-Type'] = 'application/json';
  const response = await fetch('/v1/scoped/' + path, {
    method: body ? 'POST' : 'GET', headers, body,
    credentials: 'omit', cache: 'no-store', redirect: 'error', signal: state.controller.signal,
  });
  const value = await response.json();
  if (seq !== state.seq) throw new DOMException('stale', 'AbortError');
  if (!response.ok) {
    const error = new Error('preview unavailable');
    if (value?.ok === false && typeof value.error === 'string' && value.error.length
        && Object.keys(value).length === 2 && state.expiresAt > Date.now()) error.status = response.status;
    throw error;
  }
  if (value.ok !== true || 'error' in value || value.mode !== 'synthetic-preview'
      || value.authority !== 'reference-only' || value.execution_allowed !== false || value.resource_lease !== false
      || !countable(value.generation) || !countable(value.session_expires_at_ms)
      || value.session_expires_at_ms <= Date.now()
      || (state.expiresAt && value.session_expires_at_ms !== state.expiresAt)
      || (path !== 'session' && value.generation !== generation + Number(path === 'select'))
      || (path === 'session' && !validSession(value))) throw new Error('preview mismatch');
  return value;
}
function reject(seq) {
  if (seq === state.seq) disconnect('范围已变更、会话失效或请求被拒绝。请重新载入会话文件。');
}
async function checkSession() {
  if (!state.token) return;
  const seq = state.seq;
  try {
    const info = await call('session', undefined, seq);
    if (seq === state.seq && (info.generation !== state.generation
        || info.session_expires_at_ms !== state.expiresAt || state.expiresAt <= Date.now()
        || (state.active && (!matchesScope(info.active)
          || !info.scopes.some(x => x.scope_digest === state.selected && matchesScope(x.scope)))))) reject(seq);
  } catch { reject(seq); }
}
async function connect(file) {
  disconnect('正在核对本机会话…');
  const seq = state.seq;
  try {
    if (!file || file.size > 512) throw new Error();
    const key = JSON.parse(await file.text());
    if (seq !== state.seq) return;
    if (key.url !== location.origin || !/^[0-9a-f]{64}$/.test(key.session_token)) throw new Error();
    state.token = key.session_token;
    const info = await call('session', undefined, seq);
    if (seq !== state.seq) return;
    if (!Number.isSafeInteger(info.session_expires_at_ms) || info.session_expires_at_ms <= Date.now()) throw new Error();
    state.expiresAt = info.session_expires_at_ms;
    state.sessionExpiry = setTimeout(() => disconnect('本机会话已到期，请重新连接。'), state.expiresAt - Date.now());
    state.generation = info.generation;
    text('identity', info.subject + ' · 到期 ' + new Date(info.session_expires_at_ms).toLocaleTimeString());
    el('workspace').hidden = el('disconnect').hidden = false;
    el('connect').hidden = true;
    for (const {scope, scope_digest} of info.scopes) {
      const button = document.createElement('button');
      const title = document.createElement('strong');
      title.textContent = scope.tenant_id + ' / ' + scope.project_id;
      const subtitle = document.createElement('span');
      subtitle.textContent = scope.isolation_domain + ' · ' + scope.policy_revision;
      button.append(title, subtitle);
      button.setAttribute('aria-pressed', 'false');
      button.onclick = () => select(button, scope_digest, scope);
      el('choices').append(button);
    }
    text('notice', '请选择本次预览使用的租户和项目。切换范围会清除草稿与旧结果。');
    state.timer = setInterval(checkSession, 5000);
  } catch { reject(seq); }
}
async function select(button, scope_digest, requested) {
  const seq = invalidate();
  clearDetails();
  text('notice', '正在重新核验授权…');
  try {
    const result = await call('select', JSON.stringify({generation: state.generation, scope_digest}), seq);
    if (seq !== state.seq) return;
    if (!sameScope(requested, result.active)) return reject(seq);
    state.generation = result.generation;
    state.active = requested;
    state.selected = scope_digest;
    const s = state.active;
    button.setAttribute('aria-pressed', 'true');
    text('scope', s.tenant_id + ' / ' + s.project_id);
    text('scope-meta', s.isolation_domain + ' · ' + s.policy_revision + ' · 视图代次 ' + state.generation);
    el('detail').hidden = false;
    text('notice', '当前仅显示所选项目的合成样例，无生产执行权限。');
    await show('overview');
  } catch { reject(seq); }
}
const verdicts = new Map([
  ['pending', '待评'], ['qualified', '合格'], ['withdrawn', '已撤回'],
  ['awaiting_completion', '等待任务完成'], ['unqualified', '未计入产出'],
  ['failed', '评价失败'], ['disabled', '已停用'], ['out_of_bounds', '超出评价范围']
]);
function matchesScope(scope) {
  return sameScope(state.active, scope);
}
function qualityCards(result) {
  if (result.source !== 'loom-quality-ledger-synthetic' || result.generation !== state.generation
      || result.session_expires_at_ms !== state.expiresAt || result.authority !== 'reference-only'
      || result.resource_lease !== false
      || !Array.isArray(result.rows) || result.rows.length !== 2) throw new Error();
  const cards = document.createDocumentFragment();
  const element = (tag, value) => {
    const node = document.createElement(tag);
    node.textContent = value;
    return node;
  };
  const count = value => {
    if (!Number.isSafeInteger(value) || value < 0) throw new Error();
    return value.toLocaleString('zh-CN');
  };
  let expiry = state.expiresAt;
  for (const [index, row] of result.rows.entries()) {
    if (!matchesScope(row.scope) || row.generation !== state.generation || row.execution_allowed !== false
        || row.factory !== ['token', 'agent'][index] || !verdicts.has(row.status)
        || !Number.isSafeInteger(row.observed_at_ms) || !Number.isSafeInteger(row.valid_until_ms)
        || row.observed_at_ms !== result.rows[0].observed_at_ms || row.observed_at_ms <= 0
        || row.observed_at_ms > Date.now() || row.valid_until_ms <= Date.now()
        || row.valid_until_ms > result.session_expires_at_ms) throw new Error();
    expiry = Math.min(expiry, row.valid_until_ms);
    const token = row.factory === 'token';
    // Each late settlement and non-published outcome consumes one attempt.
    const other = [row.late_attempts, row.data_only, row.canceled, row.failed, row.uncertain, row.rejected];
    if (!other.every(countable) || !countable(row.attempts)) throw new Error();
    const publication = row.attempts - other.reduce((a, b) => a + b, 0);
    if (!countable(row.run_epoch) || ![0, 1].includes(publication)
        || (row.status !== 'unqualified' && publication !== 1)
        || (row.status === 'pending' && row.quality_revision !== 0)
        || (!['pending', 'unqualified'].includes(row.status) && row.quality_revision === 0)
        || row.resource_usage_partial !== (row.late_attempts > 0)
        || row.attempts === 0 || row.pending !== Number(row.status === 'pending')
        || (token && row.status === 'awaiting_completion')
        || row.qualified_tasks !== Number(!token && row.status === 'qualified')
        || (token ? row.qualified_tasks : row.qualified_output_units) !== 0
        || row.qualified_tasks > 1
        || (row.status !== 'qualified' && (row.qualified_output_units !== 0 || row.qualified_tasks !== 0))) throw new Error();
    const card = element('article', '');
    const header = element('div', '');
    header.className = 'headline';
    const badge = element('span', verdicts.get(row.status));
    badge.className = row.status;
    header.append(element('h3', token ? 'Token 工厂' : 'Agent 工厂'), badge);
    const good = element('p', '');
    good.append(element('strong', count(token ? row.qualified_output_units : row.qualified_tasks)),
                token ? '合格 Token' : '合格任务');
    const details = ['评价修订 ' + count(row.quality_revision), '尝试 ' + count(row.attempts), '待评 ' + count(row.pending)];
    if (row.resource_usage_partial) details.push('迟到尝试 ' + count(row.late_attempts) + '，仅 GPU 时间完整');
    for (const [key, value] of [['拒绝', row.rejected], ['取消', row.canceled], ['失败', row.failed],
      ['仅数据完成', row.data_only], ['回执不确定', row.uncertain]]) {
      if (value !== 0) details.push(key + ' ' + count(value));
    }
    const detail = element('p', details.join(' · '));
    const usage = row.resource_usage;
    const grid = element('dl', '');
    for (const [label, metric, unit] of [
      ['GPU 时间', usage.gpu_millis, 'ms'], ['CPU 时间', usage.cpu_millis, 'ms'],
      ['网络传输', usage.network_bytes, 'B'], ['HBM', usage.hbm_bytes, 'B'],
      ['DRAM', usage.dram_bytes, 'B'], ['NVMe', usage.nvme_bytes, 'B']
    ]) {
      const item = element('div', '');
      const formatted = count(metric) + ' ' + unit;
      const incomplete = row.resource_usage_partial && label !== 'GPU 时间';
      item.append(element('dt', label), element('dd', incomplete ? '未知' : formatted));
      grid.append(item);
    }
    card.append(header, good, detail, grid);
    cards.append(card);
  }
  if (expiry <= Date.now()) throw new Error();
  state.qualityExpiry = setTimeout(() => disconnect('质量视图授权已到期，请重新载入会话文件。'), expiry - Date.now());
  el('quality-cards').replaceChildren(cards);
  el('quality').hidden = false;
  text('summary', '两类工厂合成样例 · 查询时间 ' + new Date(result.rows[0].observed_at_ms).toLocaleTimeString());
}
async function show(query) {
  if (!state.active) return;
  const seq = invalidate();
  state.query = query;
  clearQuality();
  el('rows').replaceChildren();
  text('summary', '查询中…');
  for (const button of tabs) button.setAttribute('aria-pressed', String(button.dataset.query === query));
  try {
    if (query === 'quality') {
      el('data-table').hidden = true;
      const data = await call('quality', JSON.stringify({generation: state.generation}), seq);
      if (seq === state.seq) qualityCards(data);
      return;
    }
    const result = await call('query', JSON.stringify({generation: state.generation, query, limit: 32}), seq);
    if (seq !== state.seq) return;
    const page = result.page;
    if (page.generation !== state.generation || !matchesScope(page.scope) || page.query !== query
        || !countable(page.observed_at_ms) || !page.observed_at_ms || page.observed_at_ms > Date.now()
        || !Array.isArray(page.rows) || !page.rows.length || page.rows.length > 32 || page.total !== page.rows.length
        || page.next_cursor !== null
        || !page.rows.every(row => matchesScope(row.scope)
            && [row.object_id, row.cell, row.status].every(identifier))) return reject(seq);
    for (const row of result.page.rows) {
      const tr = document.createElement('tr');
      for (const content of [row.object_id, row.cell, row.status]) {
        const td = document.createElement('td');
        td.textContent = content;
        tr.append(td);
      }
      el('rows').append(tr);
    }
    text('summary', result.page.total + ' 条项目记录 · 快照时间 ' + new Date(result.page.observed_at_ms).toLocaleTimeString());
  } catch { reject(seq); }
}
async function preview() {
  if (!state.active) return;
  const seq = invalidate();
  text('result', '正在核验计划…');
  try {
    // Preserve duplicate fields so the typed Rust decoder rejects them.
    const raw = el('draft').value;
    const value = await call('plan/preview', '{"generation":' + state.generation + ',"draft":' + raw + '}', seq);
    if (seq !== state.seq) return;
    const plan = value.plan;
    const draft = JSON.parse(raw);
    if (!matchesScope(plan.scope) || plan.scope_digest !== state.selected
        || draft.author !== 'human:operator' || draft.tenant_id !== state.active.tenant_id
        || draft.policy_revision !== state.active.policy_revision
        || ![plan.authorization_digest, plan.intent_digest, plan.plan_revision].every(digest)
        || plan.plan_id !== 'preview:v1:' + plan.intent_digest
        || !countable(draft.expires_at_ms) || plan.expires_at_ms !== Math.min(draft.expires_at_ms, state.expiresAt)
        || plan.expires_at_ms <= Date.now() || plan.inference_plan_ref !== null
        || plan.backend_variant_ref !== null) return reject(seq);
    text('result', '计划仅供预览 · ' + plan.plan_id);
  } catch (error) {
    if (seq !== state.seq) return;
    if (error.status === 409) text('result', '同一幂等键已有其他计划，请核对草稿。');
    else if (error.status === 400) text('result', '草稿格式、版本或有效期有误。');
    else reject(seq);
  }
}
el('home').onclick = () => disconnect('已清除预览会话，正在返回集群概览。');
el('file').onchange = event => connect(event.target.files[0]);
el('disconnect').onclick = () => disconnect('已清除本页面的会话和草稿。');
el('refresh').onclick = () => show(state.query);
el('preview').onclick = preview;
el('draft').oninput = () => { invalidate(); text('result', ''); };
for (const button of tabs) button.onclick = () => show(button.dataset.query);
window.addEventListener('pagehide', () => disconnect('请重新载入会话文件。'));
document.addEventListener('visibilitychange', () => { if (document.hidden && state.token) disconnect('页面离开前已清空会话和草稿。'); });
