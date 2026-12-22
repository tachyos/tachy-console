const $ = (selector) => document.querySelector(selector);
const $$ = (selector) => [...document.querySelectorAll(selector)];
const draft = $('#draft');
const esc = (value) => String(value ?? '').replace(/[&<>"']/g, (c) => ({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]));
const json = async (url, options) => { const response = await fetch(url, options); const body = await response.json(); if (!response.ok || body.ok === false) throw new Error(body.error || `请求失败 ${response.status}`); return body; };
const toast = (text, kind = 'info') => { const node = $('#toast'); node.textContent = text; node.className = `toast show ${kind}`; window.setTimeout(() => node.className = 'toast', 3300); };
const pill = (state) => { const tone = /ready|healthy|verified|accepted|enforced|candidate|available/.test(String(state)) ? 'success' : /blocked|unknown|draft|planned|awaiting|pending|unavailable|external|degraded/.test(String(state)) ? 'warning' : 'neutral'; return `<span class="pill ${tone}">${esc(state)}</span>`; };
const fmt = (value) => value == null ? '—' : value;
function valueDraft() { try { return JSON.parse(draft.value); } catch (_) { throw new Error('JSON 格式错误'); } }
function validateDraft() {
  try {
    const value = valueDraft();
    const required = ['draft_id','tenant_id','author','instruction_refs','data_spec_refs','model_artifact_ref','target_nodes','requested_profile','policy_revision','idempotency_key','expires_at_ms'];
    const missing = required.filter((key) => !(key in value));
    if (missing.length) throw new Error(`缺少字段 ${missing.join(', ')}`);
    const unknown = Object.keys(value).filter((key) => !required.includes(key));
    if (unknown.length) throw new Error(`未知字段 ${unknown.join(', ')}`);
    if (!value.instruction_refs.length || !value.data_spec_refs.length || !value.target_nodes.length) throw new Error('说明、数据规范和目标节点不能为空');
    if (!Number.isInteger(value.expires_at_ms) || value.expires_at_ms <= Date.now()) throw new Error('expires_at_ms 必须晚于当前时间');
    $('#validation').textContent = '校验通过 · 等待人工审批'; $('#validation').className = 'message ok';
    $('#nodes').textContent = value.target_nodes.join(' · '); $('#policy').textContent = value.policy_revision; $('#author').textContent = value.author;
    return value;
  } catch (error) { $('#validation').textContent = error.message; $('#validation').className = 'message bad'; return null; }
}
function showPage(page) {
  const available = ['overview','monitor','nodes','gpus','models','deployments','factories','runs','data-layer','audit','studio'];
  const target = available.includes(page) ? page : 'generic';
  $$('.page').forEach((node) => node.classList.toggle('active', node.id === `${target}-page`));
  $$('.side-link').forEach((node) => node.classList.toggle('active', node.dataset.page === page));
  if (target === 'generic') { $('#generic-title').textContent = page === 'scheduling' ? '调度分析' : page === 'analytics' ? '用量分析' : page === 'storage' ? '存储与网络' : page === 'templates' ? '推理模板' : page === 'approvals' ? '审批与提议' : '设置'; $('#generic-copy').textContent = '该页面的对象模型已纳入 Console 设计，真实数据源和安全命令接口正在开发。'; }
  $('#sidebar').classList.remove('open'); window.scrollTo({top:0, behavior:'smooth'});
}
const signal = value => Number.isFinite(value) && value >= 0 ? value : '—';
function renderOverview(m, auditData, overviewData) {
  const fleet = overviewData?.nodes ?? [];
  const onlineNodes = fleet.filter((n) => n.state === 'ready').length;
  const registeredNodes = fleet.filter((n) => n.state === 'registered').length;
  const pendingNodes = fleet.filter((n) => !['ready', 'registered'].includes(n.state)).length;
  const computeText = [`${onlineNodes} 在线`, registeredNodes ? `${registeredNodes} 已注册` : '', pendingNodes ? `${pendingNodes} 待接入` : ''].filter(Boolean).join(' · ');
  const computeTone = pendingNodes ? 'degraded' : 'healthy';
  const sparkNode = fleet.find((n) => n.node_id === 'spark');
  const sparkRegistered = sparkNode?.state === 'registered';
  const gpuText = sparkRegistered ? `M6 sampled · Spark ${String(sparkNode.device).split('/').pop().trim()}` : 'M6 sampled · Spark unknown';
  $('#overview-metrics').innerHTML = `<div class="metric"><span>节点</span><strong>${onlineNodes + registeredNodes}<small> / ${fleet.length || 2} 已接入</small></strong><em>Fleet health</em></div><div class="metric"><span>部署</span><strong>1<small> 运行中</small></strong><em>Deployment state</em></div><div class="metric"><span>Goodput</span><strong>${signal(m.signals?.goodput_tokens_per_second)}<small> tokens / sec</small></strong><em>同一运行窗口</em></div><div class="metric"><span>未决风险</span><strong>2<small> 需要关注</small></strong><em>Conservative gate</em></div>`;
  $('#platform-status').innerHTML = [['compute','计算节点',computeText,computeTone],['gpu','GPU / 统一内存',gpuText,sparkRegistered ? 'healthy' : 'degraded'],['deploy','模型部署','1 active · 1 draft','healthy'],['agent','Agent Session','0 active · 1 proposal','pending']].map((x) => `<div class="status-row"><span class="status-symbol ${x[0]}">${x[0] === 'compute' ? '⌂' : x[0] === 'gpu' ? '▣' : x[0] === 'deploy' ? '△' : '◇'}</span><div><strong>${x[1]}</strong><small>${x[2]}</small></div>${pill(x[3])}</div>`).join('');
  $('#throughput-value').textContent = signal(m.signals?.goodput_tokens_per_second); $('#ttft-value').textContent = `${signal(m.signals?.ttft_p95_ms)} ms`; $('#tpot-value').textContent = `${signal(m.signals?.tpot_p95_ms)} ms`;
  const attention = $('#spark-attention');
  if (attention) attention.innerHTML = sparkRegistered ? '<span class="warning-dot"></span>Spark 节点已注册，等待心跳与占用观测 <b>→</b>' : '<span class="warning-dot"></span>Spark 节点尚未连接 NodeAgent <b>→</b>';
  const attachedCount = $('#attached-node-count');
  const attachedNote = $('#attached-node-note');
  if (attachedCount) attachedCount.textContent = String(onlineNodes + registeredNodes);
  if (attachedNote) attachedNote.textContent = registeredNodes ? `${onlineNodes} 在线 · ${registeredNodes} 已注册` : `${fleet.length || 2} 个登记节点`;
  $('#recent-activity').innerHTML = auditData.events.slice(0, 4).map((e) => `<div class="activity-row"><span class="activity-dot ${e.result.includes('blocked') ? 'warning' : 'ok'}"></span><div><strong>${esc(e.type)}</strong><small>${esc(e.subject)} · ${esc(e.actor)}</small></div><time>${esc(e.time)}</time></div>`).join('');
}
function renderMonitor(data) {
  const s = data.signals ?? {};
  $('#monitor-signals').innerHTML = [['Goodput',`${signal(s.goodput_tokens_per_second)} tok/s`,'样例',''],['TTFT p95',`${signal(s.ttft_p95_ms)} ms`,'同轨迹',''],['TPOT p95',`${signal(s.tpot_p95_ms)} ms`,'同轨迹',''],['读模型延迟',`${signal(s.read_model_lag_ms)} ms`,'样例',''],['错误率',`${signal(s.error_rate)}%`,'样例','']].map((x) => `<div class="metric"><span>${x[0]}</span><strong>${x[1]}</strong><em class="${x[3]}">${x[2]}</em></div>`).join('');
  $('#monitor-chart').innerHTML = data.series.map((v, i) => `<span style="height:${Math.max(12, v * 2)}px" title="${v} tok/s"></span>`).join('');
  $('#memory-list').innerHTML = data.node_memory.map((x) => `<div class="memory-row"><div class="memory-head"><strong>${esc(x.node)}</strong>${pill(x.health)}</div><small>${esc(x.device)} · ${esc(x.used)} / ${esc(x.capacity)}</small><div class="memory-bar"><i style="width:${x.used_percent ?? 3}%"></i></div></div>`).join('');
  renderServiceTable(data.services);
}
function renderServiceTable(services) { $('#services-table').innerHTML = services.map((x) => `<tr><td><strong>${esc(x.name)}</strong></td><td>${esc(x.factory)}</td><td>${pill(x.state)}</td><td>${esc(x.replicas)}</td><td>${esc(x.ttft)}</td><td>${esc(x.throughput)}</td><td>${esc(x.node)}</td></tr>`).join(''); }
function renderNodes(data) {
  const nodeKind = (n) => n.state === 'ready' ? 'Agent / local' : n.state === 'registered' ? 'Node-initiated enrollment' : 'External registration';
  const nodeStatus = (n) => n.state === 'ready' ? pill('ready') : n.state === 'registered' ? pill('registered') : pill('awaiting');
  $('#nodes-table').innerHTML = data.nodes.map((n) => `<tr data-row="${esc(n.node_id)}"><td><div class="object-cell"><span class="object-icon">${n.device.includes('NVIDIA') ? 'N' : 'M'}</span><div><strong>${esc(n.display_name)}</strong><small>${esc(n.node_id)} · ${esc(n.site)}</small></div></div></td><td>${nodeKind(n)}</td><td><strong>${esc(n.device)}</strong><small>${esc(n.provider)}</small><br><small>${esc(n.observed_at)}</small></td><td>${pill(n.occupancy.includes('未知') ? 'unknown-occupancy' : n.state)}</td><td>${nodeStatus(n)}</td><td><code>${esc(n.epoch)}</code></td><td><button class="table-action" data-node-action="reprobe" data-node="${esc(n.node_id)}">重探测</button><button class="table-action" data-node-action="maintain" data-node="${esc(n.node_id)}">更多⌄</button></td></tr>`).join('');
}
function renderResources(data) { $('#gpu-summary').innerHTML = `<div class="metric"><span>物理设备</span><strong>${data.devices.length}</strong><em>1 sampled · 1 unknown</em></div><div class="metric"><span>可调度</span><strong>1<small> 个候选</small></strong><em>硬门优先</em></div><div class="metric"><span>已分配</span><strong>0<small> 个 Lease</small></strong><em>Preview only</em></div><div class="metric"><span>未知占用</span><strong>1</strong><em>禁止新激活</em></div>`; $('#gpu-table').innerHTML = data.devices.map((x) => `<tr><td><div class="object-cell"><span class="object-icon">▣</span><div><strong>${esc(x.model)}</strong><small>${esc(x.id)}</small></div></div></td><td>${esc(x.node)}</td><td>${esc(x.kind)}</td><td>${esc(x.allocation)}</td><td>${esc(x.memory)}</td><td>${esc(x.utilization)}</td><td>${pill(x.status)}</td></tr>`).join(''); }
function renderCatalog(data) { $('#models-grid').innerHTML = data.models.map((x, i) => `<article class="model-card"><div class="model-card-head"><span class="model-logo">${i ? 'A' : 'Q'}</span>${pill(x.state)}</div><h2>${esc(x.name)}</h2><p>${esc(x.id)}</p><div class="model-meta"><span>目标设备</span><strong>${esc(x.targets.join(' / '))}</strong></div><div class="model-meta"><span>摘要</span><code>${esc(x.digest)}</code></div><div class="model-actions"><button>查看详情</button><button class="primary" data-page="studio">创建计划</button></div></article>`).join(''); }
function renderProfiles(data) { $('#profiles-cards').innerHTML = data.profiles.map((x) => `<article class="profile-card"><div class="profile-top"><span class="profile-icon">⌁</span>${pill(x.state)}</div><h2>${esc(x.id)}</h2><p>${esc(x.revision)} · ${esc(x.provider)}</p><div class="profile-facts"><span>节点<strong>${esc(x.node)}</strong></span><span>类型<strong>Inference</strong></span><span>版本<strong>不可变</strong></span></div><button class="full-button ${x.state.includes('awaiting') ? 'disabled-action' : ''}">${x.state.includes('awaiting') ? (x.state === 'awaiting-heartbeat' ? '已注册 · 等待心跳' : '等待 NodeAgent') : '查看 Profile 证据'}</button></article>`).join(''); }
function renderFactories(data) { $('#factories-grid').innerHTML = data.factories.map((x) => `<article class="factory-card"><div class="factory-card-top"><span class="factory-type">${esc(x.type)}</span>${pill(x.state)}</div><h2>${esc(x.name)}</h2><p>${esc(x.id)}</p><div class="factory-stats"><div><strong>${x.services}</strong><span>服务</span></div><div><strong>${x.runs}</strong><span>运行</span></div><div><strong>${esc(x.goodput)}</strong><span>Goodput</span></div></div><div class="factory-foot"><span>SLO</span><strong>${esc(x.slo)}</strong><small>${esc(x.node_scope)}</small></div></article>`).join(''); }
function renderRuns(data) { $('#runs-grid').innerHTML = data.runs.map((x) => `<article class="run-card"><div class="run-card-head"><span class="run-status">${x.state === 'verified' ? '✓' : '○'}</span>${pill(x.state)}</div><h2>${esc(x.id)}</h2><p>${esc(x.factory)} · ${esc(x.node)}</p><div class="run-line"><span>Warp Profile</span><strong>${esc(x.profile)}</strong></div><div class="run-line"><span>Run Epoch</span><code>${esc(x.epoch)}</code></div><div class="run-line"><span>性能</span><strong>${esc(x.latency)}</strong></div></article>`).join(''); }
function renderData(data) { const s = data.summary; $('#data-summary').innerHTML = [['DataDemand',s.demands,'业务需求'],['LogicalPlan',s.plans,'逻辑访问计划'],['PlanBundle',s.bundles,'签名计划包'],['TransferRequest',s.transfers,'传输请求'],['Completion',s.completions,'权威完成事实'],['承诺',s.commitments,'可选性能信号']].map((x) => `<div class="metric"><span>${x[0]}</span><strong>${x[1]}</strong><em>${x[2]}</em></div>`).join(''); $('#data-flow').innerHTML = data.flow.map((x, i) => `<div class="data-flow-node"><span class="flow-number">${i + 1}</span><strong>${esc(x.label)}</strong><small>${esc(x.description)}</small><b>${esc(x.count)}</b></div>${i < data.flow.length - 1 ? '<div class="data-flow-arrow">→</div>' : ''}`).join(''); $('#demand-table').innerHTML = data.demands.map((x) => `<tr><td><code>${esc(x.id)}</code></td><td>${esc(x.tenant)}</td><td>${esc(x.layout)}</td><td><code>${esc(x.environment_epoch)}</code></td><td>${pill(x.commitment)}</td><td>${pill(x.state)}</td></tr>`).join(''); $('#completion-table').innerHTML = data.completions.map((x) => `<tr><td><code>${esc(x.id)}</code></td><td><code>${esc(x.demand_id)}</code></td><td>${esc(x.latency_ms)} ms</td><td>${esc(x.bytes)}</td><td>${pill(x.fencing)}</td><td>${pill(x.correctness)}</td></tr>`).join(''); $('#storage-adapters').innerHTML = data.stores.map((x) => `<article class="storage-card"><div class="storage-card-head"><span class="storage-mark">◫</span>${pill(x.state)}</div><h3>${esc(x.name)}</h3><p>${esc(x.class)}</p><dl><div><dt>角色</dt><dd>${esc(x.role)}</dd></div><div><dt>层级</dt><dd>${esc(x.tier)}</dd></div><div><dt>协议</dt><dd>${esc(x.protocol)}</dd></div><div><dt>权威</dt><dd>${esc(x.authority)}</dd></div></dl></article>`).join(''); $('#adapter-contract-list').innerHTML = `<div class="contract-group"><span class="contract-group-title">必须提供</span>${data.adapter_contract.required.map((x) => `<div class="contract-row"><span class="contract-check">✓</span><code>${esc(x)}</code></div>`).join('')}</div><div class="contract-group forbidden"><span class="contract-group-title">禁止泄漏或越权</span>${data.adapter_contract.forbidden.map((x) => `<div class="contract-row"><span class="contract-check">×</span><code>${esc(x)}</code></div>`).join('')}</div>`; }
function renderAudit(data) { $('#policy-cards').innerHTML = data.policies.map((x) => `<div class="policy-card"><span class="policy-check">${x.state === 'enforced' ? '✓' : '!'}</span><div><strong>${esc(x.name)}</strong><small>${esc(x.revision)}</small></div>${pill(x.state)}</div>`).join(''); $('#audit-table').innerHTML = data.events.map((x) => `<tr><td>${esc(x.time)}</td><td><strong>${esc(x.type)}</strong></td><td>${esc(x.subject)}</td><td>${pill(x.result)}</td><td>${esc(x.actor)}</td><td><code>${esc(x.trace)}</code></td></tr>`).join(''); }
function tenancyEntry(overview) {
  const link = $('#tenancy-entry');
  const control = overview?.checks?.console;
  const enabled = ['127.0.0.1', 'localhost'].includes(location.hostname)
    && control?.ok === true && control.service === 'tachy-console'
    && control.tenant_preview === true && control.port === 7311;
  link.hidden = !enabled;
  // No caller-supplied destination, identity, query or session data.
  if (enabled) link.href = 'http://127.0.0.1:7311/tenancy';
  else link.removeAttribute('href');
}

let dashboardRequest = 0;
async function loadDashboard() {
  const request = ++dashboardRequest;
  tenancyEntry(null);
  try {
    const [o, m, r, a, res, cat, fac, dl] = await Promise.all([
      json('/api/overview'), json('/api/monitor'), json('/api/runs'), json('/api/audit'),
      json('/api/resources'), json('/api/catalog'), json('/api/factories'), json('/api/data-layer')
    ]);
    if (request !== dashboardRequest) return;
    tenancyEntry(o);
    renderOverview(m, a, o); renderMonitor(m); renderNodes(o); renderResources(res);
    renderCatalog(cat); renderProfiles(cat); renderFactories(fac); renderRuns(r); renderData(dl); renderAudit(a);
  } catch (error) {
    if (request === dashboardRequest) toast('读模型加载失败，' + error.message, 'bad');
  }
}
window.addEventListener('pageshow', event => { if (event.persisted) loadDashboard(); });
document.addEventListener('click', (event) => { const pageButton = event.target.closest('[data-page]'); if (pageButton) showPage(pageButton.dataset.page); });
$$('.side-link[data-page]').forEach((button) => button.addEventListener('click', () => showPage(button.dataset.page)));
$('#refresh').addEventListener('click', () => { loadDashboard(); toast('读模型已刷新'); });
$('#mobile-menu').addEventListener('click', () => $('#sidebar').classList.toggle('open'));
$('#ai-assistant').addEventListener('click', () => $('#assistant-drawer').classList.add('open'));
$('#close-assistant').addEventListener('click', () => $('#assistant-drawer').classList.remove('open'));
$('#command-center').addEventListener('click', () => { showPage('approvals'); toast('命令中心当前为只读审阅入口'); });
$('#format').addEventListener('click', () => { try { draft.value = JSON.stringify(valueDraft(), null, 2); } catch (_) { validateDraft(); } });
$('#validate').addEventListener('click', validateDraft);
$('#placement').addEventListener('click', async () => { const result = $('#placement-result'); const value = validateDraft(); if (!value) return; result.classList.remove('hidden'); result.textContent = '正在计算只读 Placement Preview…'; try { const body = await json('/api/placement/preview', {method:'POST', headers:{'Content-Type':'application/json'}, body:JSON.stringify({draft:value})}); result.innerHTML = `<strong>${body.decision === 'candidate' ? '候选节点可用于预览' : '激活被安全阻断'}</strong><span>${esc(body.reason)}</span><small>环境纪元 ${esc(body.environment_epoch)} · 估算 ${esc(body.resource.memory_estimate_mb)} MB · reservation=${esc(body.resource.reservation)}</small>`; result.className = `preview-result ${body.decision === 'candidate' ? 'candidate' : 'blocked'}`; } catch (error) { result.textContent = error.message; result.className = 'preview-result blocked'; } });
$('#generate').addEventListener('click', async () => { const value = validateDraft(); if (!value) return; try { const body = await json('/api/generate', {method:'POST', headers:{'Content-Type':'application/json'}, body:JSON.stringify({draft:value, prompt:'请用两句话说明本次演示中 Console、Loom、TachyInfer 和 Warp 的职责。'})}); $('#assistant-content').innerHTML = `<div class="model-answer">${esc(body.response)}</div><small>审计：${esc(body.audit.audit_id)} · ${esc(body.audit.execution_scope)}</small>`; $('#assistant-drawer').classList.add('open'); } catch (error) { toast(error.message, 'bad'); } });
$('#model-pull-preview').addEventListener('click', async () => { const result = $('#model-pull-result'); const payload = {source_id: $('#model-source').value, repo_id: $('#model-repo').value.trim(), revision: $('#model-revision').value.trim(), target_nodes: [$('#model-target').value]}; result.classList.remove('hidden'); result.textContent = '正在生成受控拉取计划…'; try { const body = await json('/api/model-pulls/preview', {method:'POST', headers:{'Content-Type':'application/json'}, body:JSON.stringify(payload)}); result.innerHTML = `<strong>计划已生成，当前没有下载或激活动作</strong><span>${esc(body.request.source_id)} · ${esc(body.request.repo_id)} · ${esc(body.request.revision)} → ${esc(body.request.target_nodes.join(', '))}</span><small>${body.steps.map((step) => `✓ ${esc(step)}`).join('　')}</small>`; result.className = 'preview-result candidate'; } catch (error) { result.textContent = error.message; result.className = 'preview-result blocked'; } });
$('#service-filter').addEventListener('input', (event) => { const query = event.target.value.toLowerCase(); $$('#services-table tr').forEach((row) => row.hidden = !row.textContent.toLowerCase().includes(query)); });
$('#node-filter').addEventListener('input', (event) => { const query = event.target.value.toLowerCase(); $$('#nodes-table tr').forEach((row) => row.hidden = !row.textContent.toLowerCase().includes(query)); });
$('#nodes-table').addEventListener('click', (event) => { const action = event.target.closest('[data-node-action]'); if (!action) return; toast(`${action.dataset.node} 的操作需要 NodeAgent、权限、幂等键和审计链，当前未产生副作用`, 'warn'); });
document.addEventListener('keydown', (event) => { if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 'i') { event.preventDefault(); $('#assistant-drawer').classList.toggle('open'); } });
validateDraft(); loadDashboard();
