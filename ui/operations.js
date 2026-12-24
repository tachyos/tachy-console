// Synthetic commands are scoped to the local journal. No browser-side scheduler.
import {releaseAction} from './release.js';
import { $, S, action, actions, api, badge, card, clock, close, command, download,
  empty, esc, facts, go, head, href, icon, inScope, journalKey, layouts, link, message, names,
  number, opts, panel, platform, pref, rows, save, scopeNames, sum, table, toast } from './common.js';

const platformOnly = () => {
  if (!platform()) throw new Error('本操作仅限平台演练视角。');
  if (S.readings.status()!=='current' || !S.lab) throw new Error('请重新读取当前快照，再预览演练操作。');
};
function pending() {
  if (!platform()) return null;
  try {
    const text = sessionStorage.getItem(journalKey('unconfirmed'));
    if (!text) return null;
    const {key,id}=JSON.parse(text);
    return /^lab-[a-f0-9-]{36}$/.test(key) && /^[a-f0-9]{32}$/.test(id) ? {key,id} : null;
  } catch { return null; }
}
function clearPending(key) {
  if (pending()?.key===key) {
    sessionStorage.removeItem(journalKey('unconfirmed'));
    if (!S.lab || ['audit','approvals'].includes(S.page)) S.render();
  }
}
const label = e => (actions[e.action] || '演练') + ' · ' + (layouts[e.target] || names[e.target] || (e.target==='previous'?'上一版':e.target));
const remaining = p => Math.max(0, Math.ceil((p.expires_at_ms-Date.now())/1000));
function affected(e) {
  const proposed=e.action==='submit' && !e.idempotency_key;
  const chips=e.affected_run_ids.map(id=>S.lab && !proposed ?
    link(id,'runs',{id},'chip-link') : `<span class="chip-link">${esc(id)}${proposed?' · 待创建':''}</span>`);
  return `<div class="affected">${chips.join('')||'<span>没有关联任务</span>'}</div>`;
}
function impact(e) {
  return `<div class="impact"><div><span>可接单副本</span><b>${e.before_groups} → ${e.after_groups}</b></div>
    <div><span>受影响任务</span><b>${e.affected_runs}</b></div><div><span>待核销卡</span><b>${e.pending_gpus}</b></div></div>
    ${e.before_layout!==e.after_layout ? facts([['布局变更',layouts[e.before_layout]+' → '+layouts[e.after_layout]]]) : ''}
    ${affected(e)}`;
}
function layout() {
  platformOnly();
  panel('选择集群布局', `<p>有失联时请先恢复并核销原组。变更时保留相同编号节点的状态，全部成员启用新代次，原尝试停止发布。</p>
    <div class="choices">${Object.entries(layouts).map(([key,text])=>
      `<button data-do="preview" data-value="layout/${key}" ${S.lab.layout===key?'disabled':''}>
        <span class="tile">${icon('deployments',20)}</span><div><b>${text}</b>
        <small>${key==='fleet16'?'16':'8'} 个逻辑节点 · ${key==='single8'?1:key==='fleet16'?4:2} 个模型副本</small></div>
        ${key===S.lab.layout?'当前布局':icon('next')}</button>`).join('')}</div>
    <p class="small muted">所有布局都在本机进程内演练。没有启动容器、使用 GPU 或访问远端。</p>`);
}
function submitTask(preferred) {
  platformOnly();
  const kinds = preferred==='agent'?['agent','token']:['token','agent'];
  panel('提交演练任务', `<p>将一条新任务加入甲租户的项目一。提交后先排队，在任务详情开始执行，再模拟交付。</p>
    <div class="choices">${kinds.map(kind=>`<button data-do="preview" data-value="submit/${kind}">
      <span class="tile">${icon(kind==='token'?'runs':'factories',20)}</span>
      <div><b>${names[kind]} 任务</b><small>${kind==='token'?'统计唯一交付的合格词元':'统计已完成并通过核验的根任务'}</small></div>${icon('next')}</button>`).join('')}</div>
      <p class="muted">本轮还可追加 ${Math.max(132-rows().length,0)} 条。需要真实文本输出时，请使用计划工作台的本机小模型。</p>
      ${link('打开计划工作台','studio',{},'text-link','arrow')}`);
}
function review(p) {
  platformOnly();
  toast();
  if (!p) throw new Error('当前预览已经失效，请重新读取。');
  const usable = S.readings.permits(p);
  const allowed = p.allowed && remaining(p)>0 && usable;
  const heading = allowed?'确认演练操作':'当前操作已阻断';
  S.current=p;
  panel(heading, `<div class="between"><h3>${esc(label(p))}</h3>
      <span class="preview-state">${badge(allowed?'pending':'blocked',undefined,allowed?'待确认':'已阻断')}</span></div>
    ${p.allowed && p.before_groups>0 && p.after_groups===0?
      message(p.reason,'warn'):`<p>${esc(p.reason)}</p>`}${impact(p)}
    ${p.code==='pending_cleanup' ? '<div class="actions">'+S.lab.nodes.filter(n=>n.state==='offline')
      .map(n=>action('核对 N'+n.node,'node','N'+n.node,'small-btn')).join('')+'</div>' : ''}
    ${message(usable?p.confirmation:'读取已中断或快照曾过期，请撤回并重新预览。',allowed?'info':'warn')}
    <div class="between small muted"><span>基于修订 ${p.revision}</span>
      <span data-expiry="${p.expires_at_ms}">${remaining(p)} 秒后过期</span></div>
    <div class="panel-actions">
      ${action('撤回预览','dismiss',p.id,'as-link')}<div class="grow"></div>
      ${action('稍后处理','close')}
      ${allowed?action('确认演练','apply',p.id,'primary','check'):''}
    </div>`);
}

let requestNumber=0;
async function preview(value) {
  platformOnly();
  const current = pending();
  if (current) return unknown(current.key);
  const [actionName,target] = value.split('/');
  const revision=S.lab.revision;
  if (!Object.hasOwn(actions,actionName)) throw new Error('未知演练操作。');
  const version=S.version;
  const serial=++requestNumber;
  const {preview:p}=await api('/api/lab/preview',{scope:S.scope,revision,action:actionName,target});
  if (!inScope(version) || serial!==requestNumber) return;
  if (p.revision!==revision || p.action!==actionName || p.target!==target) throw new Error('预览内容发生变化，请刷新。');
  S.proposals=[p,...S.proposals.filter(x=>x.revision===revision && remaining(x)>0)].slice(0,20);
  S.proposalsAvailable=true;
  if (S.page==='approvals') S.render();
  $('#command-center').classList.add('has-pending');
  review(p);
}

async function dismiss(id) {
  if (!platform()) throw new Error('本操作仅限平台演练视角。');
  const version=S.version;
  await api('/api/lab/dismiss',{scope:S.scope,preview_id:id});
  if (!inScope(version)) return;
  close();
  await S.refresh();
  if (inScope(version)) toast('预览已撤回，未改变集群状态。');
}
// A missing receipt is not proof that a request was never committed.
async function withdraw(key) {
  const original=pending();
  if (!original || original.key!==key) return;
  const version=S.version;
  try {
    const result=await api('/api/lab/dismiss',{scope:S.scope,preview_id:original.id});
    if (!inScope(version)) return;
    if (!result.dismissed || result.preview_id!==original.id) return unknown(key);
    clearPending(key);
    close();
    await S.refresh();
    if (inScope(version)) toast('已确认原预览未执行并作废。');
  } catch (error) {
    if (inScope(version) && error.code==='already_applied') return resolvePreview(original,version);
    throw error;
  }
}
async function resolvePreview(original,version) {
  const data=await api('/api/lab/receipt?scope=platform&preview_id='+encodeURIComponent(original.id));
  if (!inScope(version)) return;
  const r=verifyReceipt(data,data.receipt?.idempotency_key);
  if (r.preview_id!==original.id || !r.idempotency_key) return unknown(original.key);
  clearPending(original.key);
  received(r,true,r.idempotency_key!==original.key);
  await S.refresh();
}
function unknown(key,missing=false) {
  panel('操作结果待核对',message('请保留原幂等键，系统不会自动重发。重启后请打开原演示库，在“核对原命令”中输入该键查询回执。','warn')+
    facts([['幂等键',key]])+`<div class="actions">${action('核对原回执','receipt',key,'primary','refresh')}
    ${link('打开命令记录','approvals',{},'btn')}</div>`+
    (missing ? message('暂未查到回执。作废时会再次核对原预览，已生效则保留记录。')+
      action('作废未生效预览','withdraw',key,'danger') : ''));
}
function received(r, replayed, other=false) {
  const first = r.affected_run_ids[0];
  const pkg=r.action.startsWith('pkg_');
  const publication=releaseAction(r.action);
  const stay=publication || S.page==='deployments';
  const controls = S.lab ?
    action('对照变更','compare',r.revision)+'<div class="grow"></div>'+link('审计与回放','audit',{},'btn')+
      (pkg?(S.page==='models'?action('继续核对制品','close','','primary','arrow'):link('查看制品','models',{},'btn primary','arrow')):
        stay?(S.page==='deployments' && S.query.get('view')!=='local'?action('继续部署演练','close','','primary','arrow'):
        link('查看部署','deployments',publication?{group:r.target}:{},'btn primary','arrow')):first?link('查看 '+first,'runs',{id:first},'btn primary','arrow'):link('查看拓扑','overview',{},'btn primary')) :
    '<span class="muted">快照不可用，仍可查询已记录的命令。</span>'+action('仅查命令轨迹','journal');
  panel('操作回执', `<div class="between"><h3>${esc(label(r))}</h3>${badge('completed','green',replayed?'原回执已核对':'已写入演练记录')}</div>
    ${(publication||pkg)?message(r.reason,r.action==='bad_canary'||r.action==='pkg_revoke'||r.action==='pkg_fault'||r.reason.includes('摘要不符')?'warn':'info'):''}
    ${other?message('同一预览已由另一条命令确认。下方是实际生效的回执，当前命令未重复执行。','warn'):''}${impact(r)}
    ${facts([['修订',r.before_revision+' → '+r.revision],['记录时间',clock(r.at_ms,true)],['幂等键',r.idempotency_key]])}
    <p class="muted">仅确认已写入本机演练记录。生产指令、真实资源租约与设备回执均未生成。</p>
    <div class="panel-actions">${controls}</div>`);
}
function verifyReceipt(data,key,p) {
  const r=data.receipt;
  if (!r || data.scope!=='platform' || data.source!=='tachy.factory.lab.v1' || data.execution_allowed!==false || data.resource_lease!==false || data.synthetic!==true ||
      r.idempotency_key!==key || data.revision!==r.revision || r.before_revision+1!==r.revision ||
      p && (r.preview_id!==p.id || r.action!==p.action || r.target!==p.target || r.before_revision!==p.revision)) {
    throw new Error('回执与原命令不符，结果待核对。');
  }
  return r;
}
async function apply(id) {
  platformOnly();
  const p = S.current, version = S.version;
  if (!p || p.id!==id || !p.allowed || remaining(p)===0 || !S.readings.permits(p) || S.lab.revision!==p.revision) {
    throw new Error('预览已过期或发生变化，请重新预览。');
  }
  if (pending()) return unknown(pending().key);
  const key = 'lab-'+crypto.randomUUID();
  try { sessionStorage.setItem(journalKey('unconfirmed'),JSON.stringify({key,id})); }
  catch { throw new Error('无法保存原命令，尚未提交。请允许使用当前标签页的会话存储。'); }
  let response;
  try {
    const data = await api('/api/lab/apply',{scope:'platform',preview_id:id,idempotency_key:key});
    response=verifyReceipt(data,key,p);
  } catch (error) {
    if (!inScope(version)) return;
    if (error.code==='already_applied') return resolvePreview({key,id},version);
    if (error.status && error.status>=400 && error.status<500) {
      clearPending(key);
      panel('操作没有生效',message(error.message,'warn')+action('刷新快照','reload','','primary','refresh'));
    } else unknown(key);
    return;
  }
  if (!inScope(version)) return;
  clearPending(key);
  received(response,false);
  await S.refresh();
}
async function receipt(key) {
  // A verified journal can outlive the projection. Never depend on a fresh
  // snapshot to determine whether an earlier confirmation took effect.
  if (!platform()) return;
  const version=S.version;
  let data;
  try {
    data = await api('/api/lab/receipt?scope=platform&idempotency_key='+encodeURIComponent(key));
  } catch (e) {
    if (inScope(version) && e.status===404 && e.code==='receipt_unknown' && key===pending()?.key)
      return unknown(key,true);
    throw e;
  }
  if (!inScope(version)) return;
  const record=verifyReceipt(data,key);
  const original=pending();
  if (key===original?.key && record.preview_id!==original.id) return unknown(key);
  clearPending(key);
  received(record,true);
  if (S.lab && S.lab.revision < data.revision) await S.refresh();
}
export function lookup() {
  if (!platform()) return '';
  const key = pending()?.key || '';
  return card('核对原命令',`<div class="pad">${key?message('有一条操作结果未确认。查询只读取原回执，不重复发送操作。','warn'):
    '<p class="muted">重启后请在原演示库中输入保存的幂等键，或从审计记录查找已完成的操作。</p>'}
    <form id="lookup" class="row"><input type="text" required name="key" aria-label="原幂等键" maxlength="128" value="${esc(key)}" placeholder="输入幂等键">
    <button type="submit" class="btn">核对回执</button></form></div>`);
}

// The preview list comes from the journal even when the Rust projection is
// unavailable. Only an explicit withdrawal is offered without a valid snapshot.
export function withdrawals() {
  const pending=platform()?S.proposals.filter(p=>remaining(p)>0):[];
  if (!pending.length) return '';
  return card('未执行预览',message('演练投影暂不可用。这里只能撤回预览，不会执行命令。','warn') +
    table(['操作','原修订','到期时间','处理'],pending.map(p=>`<tr>
      <td>${esc(label(p))}</td><td>${p.revision}</td><td>${clock(p.expires_at_ms)}</td>
      <td>${action('撤回','dismiss',p.id,'as-link')}</td></tr>`).join('')));
}
function approvals() {
  const items = S.proposals.filter(p=>remaining(p)>0);
  return head('审批与提议','查看本修订下的演练预览，可人工确认或撤回。生产独立身份审批未开放。', action('刷新列表','refresh','','','refresh')) +
    card('待处理预览', !S.proposalsAvailable ? message('预览列表暂不可用，请刷新后核对。','warn') :
      !items.length ? empty('没有未过期的预览','可从计算节点或任务详情创建预览。',link('查看节点','nodes',{},'btn')) :
      table(['操作','当前版本','可接单副本','受影响任务','失效时间','状态','处理'],items.map(p=>`<tr>
        <td><b>${esc(label(p))}</b></td><td>${p.revision}</td><td>${p.before_groups} → ${p.after_groups}</td>
        <td>${p.affected_runs}</td><td>${clock(p.expires_at_ms)}</td><td>${badge(p.allowed && S.readings.permits(p)?'pending':'blocked',undefined,!S.readings.permits(p)?'需重新预览':p.allowed?'待确认':'已阻断')}</td>
        <td>${action('审阅','review',p.id,'as-link')}&emsp;${action('撤回','dismiss',p.id,'as-link')}</td></tr>`).join('')),
      '<span class="muted small">最多显示 20 条 · 有效期 120 秒</span>') + lookup() +
      card('生产操作条件',gates(),link('本机监控','monitor',{},'text-link','arrow'));
}

const gateNames={data_safety:'数据安全',permissions:'权限',tenant_isolation:'租户隔离',calculation_correctness:'计算正确性',
  versions:'版本',idempotency_store:'幂等存储',ports:'端口',epochs:'代次',fencing:'围栏',
  completion:'完成回执',rollback:'回滚',identity_and_mtls:'身份与双向 TLS'};
export function gates() {
  const g=S.checks?.gates;
  if (!g) return empty('生产预检来源不可用','控制面未连接，保持生产操作关闭。');
  return `<div class="gates">${Object.entries(gateNames).map(([key,value])=>
    `<div>${esc(value)}${g[key]==='blocked'?badge('blocked'):badge('unknown','slate',g[key]||'未测')}</div>`).join('')}</div>
    <p class="footnote">来源为 Console API /v1/preflight，读取于 ${clock(S.checks.as_of)}。此入口不执行生产命令，不开放性能对比。</p>`;
}
function events(filter='') {
  const list = S.lab.events.filter(e=>!filter || filter===e.action);
  return !list.length ? empty('当前没有对应的操作回执','确认一次演练后，可在这里核对前后版本。') :
    table(['修订','记录时间','操作','副本变化','待核销','受影响任务','核对'],list.map(e=>`<tr><td>${e.revision}</td>
      <td>${clock(e.at_ms,true)}</td><td>${esc(label(e))}</td><td>${e.before_groups} → ${e.after_groups}</td>
      <td>${e.pending_gpus} 张</td><td>${e.affected_runs}</td><td>${action('对照变更','compare',e.revision,'as-link')}&emsp;${action('查看回执','receipt',e.idempotency_key,'as-link','audit')}</td></tr>`).join(''));
}
function audit() {
  const filter=S.query.get('action')||'';
  return head('审计与回放','按原命令核对任务、资源和修订，最近 50 条按时间倒序显示。',
    action('导出当前记录','export-events',filter,'','download')+command('预览回滚','rollback','previous'))+
    card('演练操作记录',events(filter),`<select id="event-filter" aria-label="操作类型">${opts({'':'全部操作',...actions},filter)}</select>`)+
    card('历史快照',`<div class="pad"><form id="history-lookup" class="actions">
      <label>修订号<input type="number" name="revision" value="${S.lab.revision}" min="1" max="${S.lab.revision}" required></label>
      <button class="btn" type="submit">对照相邻修订</button>${action('全部命令轨迹','journal')}</form>
      <p class="muted">读取已经核验的旧快照，可以逐次前后查看任务、槽位和节点变化。回放不会更改当前修订。</p></div>`)+
    lookup()+card('本机模型调用',localHistory(),link('计划工作台','studio',{},'text-link','arrow'));
}
function localEvidence(id) {
  if (!platform()) return;
  const r=S.local?.history.find(item=>item.id===id);
  if (!r) return;
  panel('本机模型回执',facts([['完成时间',clock(r.at_ms,true)],['审计编号',id],['计划编号',r.plan_id],['模型',r.model],
    ['调用前后摘要',r.model_digest],['输入词元',number(r.input_tokens)],['输出词元',number(r.output_tokens)],
    ['请求耗时',number(r.elapsed_ms,2)+' ms'],['输出摘要',r.output_digest],
    ['结束原因',r.done_reason||'未提供'],['质量','未评估'],['生产资源租约','未签发']])+
    message('本机 Ollama 返回的完成记录，只保留计数和摘要。不计入合成工厂的产出。'));
}
export function localHistory() {
  const h=S.local?.history;
  if (!h?.length) return empty('本进程暂无小模型调用','运行本机模型后会在这里列出计时与输出摘要。');
  return table(['时间','模型','输入词元','输出词元','本机耗时','输出摘要','核对'],
    h.slice(0,20).map(r=>`<tr><td>${clock(r.at_ms,true)}</td><td>${esc(r.model)}</td>
    <td>${number(r.input_tokens)}</td><td>${number(r.output_tokens)}</td><td>${number(r.elapsed_ms,1)} ms</td>
    <td><code title="${esc(r.output_digest)}">${esc(r.output_digest.slice(0,20))}…</code></td><td>${action('查看回执','localEvidence',r.id,'as-link')}</td></tr>`).join(''))+
    '<p class="footnote">进程内保留最近 100 条成功调用的计数、耗时与摘要，表格展示最近 20 条。未保存提示和输出原文。</p>';
}

function tenants() {
  const groups=[...new Set(rows().map(r=>r.project))];
  return head('租户与项目','本机合成视角用于核对范围。切换后会清除上一视角的筛选、详情和未提交输入。')+
    card('当前可见范围', table(['项目','Token 任务','Agent 任务','归因设备秒','范围'],groups.map(id=>{
      const list=rows().filter(r=>r.project===id);
      return `<tr><td>${link(scopeNames[id],'runs',{project:id})}</td><td>${list.filter(r=>r.kind==='token').length}</td>
        <td>${list.filter(r=>r.kind==='agent').length}</td><td>${number(sum(list,'device_ms')/1000,3)}</td>
        <td>${platform()?action('以此视角查看','switch',id==='beta-one'?'beta':id,'as-link'):'只读'}</td></tr>`;
    }).join('')))+
    card('范围与身份',`<div class="pad">${facts([['当前演练视角',scopeNames[S.scope]],['对象可见性',platform()?'合成任务及物理布局':'范围内的任务摘要'],
      ['可用操作',platform()?'仅本地演练允许人工确认':'只读'],['生产身份','未在演练中建立']])}
      <p class="muted">演练选择器不发放身份。独立租户会话需使用启用预览的 Console API 和单独签发的临时会话。</p></div>`);
}
function settings() {
  return head('设置','浏览器偏好保存在本机。修改布局前请核对预览。')+
    card('显示偏好',`<div class="pad form-row"><label>内容密度<select id="density">${opts({standard:'标准',compact:'紧凑'},pref('density','standard'))}</select></label>
      <label>读取间隔<select id="interval">${opts({0:'手动刷新',15:'15 秒',30:'30 秒',60:'60 秒'},pref('interval','0'))}</select></label></div>
      <p class="footnote">后台标签、弹窗、编辑及试算页面暂停自动刷新。投影满 60 秒后暂停演练操作。点击顶栏查看来源与时效。</p>`)+
    (platform() && S.lab ? card('集群演练',`<div class="pad">${facts([['布局',layouts[S.lab.layout]],['当前修订',S.lab.revision],
      ['演练数据','合成任务 · SQLite 回执'],['生产执行','关闭']])}
      <p class="muted">恢复布局和回滚都会生成新代次。已取消或已交付的任务、已记录的尝试不会被清除。</p>
      <div class="actions">${action('切换布局','layout')+command('预览回滚','rollback','previous')+command('恢复初始布局','reset','dual4')}</div></div>`) : '')+
    card('演练范围',`<div class="pad">${link('查看租户与项目','tenants',{},'text-link','arrow')}</div>`);
}

function guideLinks(steps, label) {
  return `<nav class="choices" aria-label="${esc(label)}">${steps.map(([title,copy,page,fields],i)=>
    `<a href="${esc(href(page,fields))}"><span class="tile">${i+1}</span>
    <div><b>${esc(title)}</b><small>${esc(copy)}</small></div>${icon('next')}</a>`).join('')}</nav>`;
}

function guide() {
  if (!platform()) {
    const scoped=[['查看范围','当前只读视角看不到物理布局与平台操作。','tenants'],
      ['查任务','在当前范围内搜索、筛选和查看时间线。','runs']];
    return panel('操作指南',`<div class="stack"><p>可从顶部选择演练视角。</p>
      ${guideLinks(scoped,'当前范围')}</div>`,'drawer');
  }
  const token = [
    ['生产成本','租用 4 台各 8 卡，默认每小时 400 元。切换方案 A 和 B，比较销售差额和保本吞吐。','token'],
    ['调度推演','从 T001 出发，选择下一步依赖、断开第 8 卡、核对末片，再调 G1 解码时刻和整机成本。','token',{view:'prepare'}],
    ['交付追踪','选 T001，查看 20 ms 额外等待。将完整供数改为预取后未使用，对照搬运和实际消费。','token',{view:'delivery'}],
    ['提前供数','比较六种调度做法。选择“出口紧张”，观察预取如何让出前台余量，再让数据提示过期。','token',{view:'gravity'}],
    ['就绪选组','先点 60 和 100 ms，看建议如何随最后一片到达改变。再试断档重列、临读换代、撤权和降额。','token',{view:'ready'}],
    ['连续供数','一次申请 48 KiB。选“在途满”，点第 4 笔，核对速率够用时为什么还要推迟。','token',{view:'window'}],
    ['连续调度','点第 2 笔切换两条路径，再看第 6 笔为何转按需。选“根额度归零”复核未读开销。','token',{view:'stream'}],
    ['同量对照','点第 6 笔核对按需发送。勾选“只展开中选组”，逐笔查看在线明细。“晚退反例”中重试多一笔达标却晚 8 ms 归还。','token',{view:'batch'}],
    ['实例核对','在本机用四个进程核对内容不符、临读换代和读者延迟，查看数据何时可用、何时可以归还。','token',{view:'cell'}],
    ['故障复盘','沿修订回看 R001 的两次尝试和一次交付，再切到单八机，查 64 卡待核销。','token',{view:'loss'}],
    ['成本分摊','单卡租金 12 元。勾选缺乙权重后有 6 元待分摊。重放首段费用，整窗金额不变。','token',{view:'allocation'}],
    ['价格核账','逐次查看修订。结算 18.48 元，退款后 16.48 元。重放同一笔退款，再回看第 1 次。','token',{view:'billing'}],
    ['独立节点进程演练','在监控中心查看已加载的进程报告。没有报告时保留未测，逻辑布局不能代替本机观测。','monitor'],
  ];
  const steps = [
    ['从拓扑开始','选择 N1，预览失联。双四机布局中会剩一个完整副本，32 张卡待核销。','overview'],
    ['追踪 R001','确认失联后，查看旧尝试的消耗，重试到幸存组，占用执行槽，再模拟交付。','runs',{id:'R001'}],
    ['比较数据准备','将计算槽从 80 ms 改为 120 ms，观察未覆盖等待由 20 ms 降到 0，再尝试缺洞或错代。','scheduling'],
    ['核对工厂产出','切换 Token 与 Agent，从时间柱追到原始任务。','factories'],
    ['接收本机制品','从签名测试源分段接收，试一次错误字节，核验后再发布引用。最后演练撤回。','models'],
    ['演练发布','排空一个节点组，核验制品和运行配置。试一次灰度偏差，再核对四条实际输出和回退。','deployments'],
    ['查证与回滚','按原幂等键查回执，或预览上一版布局。回滚保留已交付与取消记录。','audit'],
    ['运行本机小模型','选择本机模板、验证草稿，检查放置后运行 Ollama。','studio'],
  ];
  panel('操作指南', `<div class="stack">
    <div><h3>Token 运营演练</h3>
      <p class="muted">按默认演示参数核对。各页样例独立，金额为税前人民币。只读回看不写入集群，也不会结算。</p></div>
    ${guideLinks(token,'Token 运营演练')}
    <div><h3>集群演练与本机模型</h3>
      <p class="muted">演练使用合成数据，本机模型调用使用真实 Ollama。两者分开计量。</p></div>
    ${guideLinks(steps,'集群演练与本机模型')}
    </div>`,'drawer');
}
export const views = {approvals,audit,settings,tenants};
export const handlers = {localEvidence,layout,submit:submitTask,guide,preview,apply,dismiss,receipt,withdraw,
  reload:()=>{close();return S.refresh();},
  switch:scope=>S.switch(scope),
  review:id=>review(S.proposals.find(p=>p.id===id)),
  'export-events':filter=>download('receipts',{scope:S.scope,synthetic:true,
    revision:S.lab.revision,events:S.lab.events.filter(e=>!filter||e.action===filter)})};
export function change(el) {
  if (el.id==='event-filter') go('audit',{action:el.value});
  if (el.id==='interval') { save('interval',el.value);S.schedule();toast('已更新读取间隔'); }
  if (el.id==='density') { save('density',el.value);document.body.dataset.density=el.value;toast('已更新内容密度'); }
}
export async function submit(form) {
  if (form.id==='lookup') await receipt(new FormData(form).get('key').trim());
}
setInterval(()=>{
  const el=$('[data-expiry]');
  if (!el) return;
  const seconds=Math.ceil((Number(el.dataset.expiry)-Date.now())/1000);
  el.textContent=seconds>0 ? seconds+' 秒后过期':'已过期，请重新预览';
  if (seconds<=0 && $('[data-do="apply"]')) $('[data-do="apply"]').disabled=true;
},1000);
