// Read-only snapshots never replace S.lab or become a basis for a command.
import { $, $$, S, probeSummary, readingText, scopeNames, close, action, actions, api, badge, clock, empty, esc, facts, inScope, layouts, link,
  message, ms, names, number, pad, panel, platform, run, sum, table } from './common.js';
import {candidateTable} from './tasks.js';
import {packageHistory} from './packages.js';
import {releaseHistory,validRelease} from './release.js';

const revisionLabel=n=>'修订 '+pad(n);
const nameOf=e=>actions[e.action]+' · '+(layouts[e.target]||names[e.target]||(e.target==='previous'?'上一版':e.target));
const arrow=(from,to)=>from===to?String(to):from+' → '+to;
const valid = o=>o.scope==='platform' && o.source==='tachy.factory.lab.v1' && o.synthetic===true &&
  o.execution_allowed===false && o.resource_lease===false && Number.isSafeInteger(o.latest_revision);

async function inspect(title,load) {
  if (!platform()) return;
  const version=S.version;
  panel(title,'<p role="status" data-reading>正在读取已核验的演练记录…</p>','history-panel');
  const loading=$('[data-reading]');
  try {
    const content=await load();
    if (inScope(version) && loading.isConnected) panel(title,content,'history-panel');
  } catch(e) {
    if (inScope(version) && loading.isConnected) panel(title,message(e.message,'warn')+
      '<p>没有更改当前快照或重发命令。请检查记录是否完整，再重新读取。</p>');
  }
}
async function snapshot(n) {
  if (!Number.isSafeInteger(n) || n<1) throw new Error('请核对修订号。');
  const frame=await api('/api/lab/history?scope=platform&revision='+n);
  if (!valid(frame) || !validRelease(frame,true) || !frame.historical || frame.revision!==n || frame.latest_revision<n ||
      !Array.isArray(frame.runs) || !Array.isArray(frame.groups) || !Array.isArray(frame.events) ||
      frame.events.some((e,i)=>e.revision!==n-i) || (n>1 && !frame.events[0]))
    throw new Error('历史快照与请求的修订不符。');
  return frame;
}
function groupRows(g) {
  return `<div class="hist-group ${g.state}"><div class="between"><b>${esc(g.cell)} / ${esc(g.id)} · 第 ${g.generation} 代</b>${badge(g.state)}</div>
    <small>${g.members.map(n=>'N'+n).join(' · ')}</small>
    <span>${g.ready?'空闲执行槽 '+g.free_slots+' / '+g.slot_limit:'待核销 '+g.pending_gpus+' 卡'}</span></div>`;
}
function snapshotCard(frame) {
  return `<section class="hist-snapshot"><div class="between"><h3>${revisionLabel(frame.revision)}</h3>
    <span>${esc(layouts[frame.layout])}</span></div>
    ${facts([['物理在线',frame.online_gpus+' 卡'],['完整副本',frame.ready_groups+' 组'],['空闲执行槽',sum(frame.groups,'free_slots')],
      ['待核销',frame.pending_gpus+' 卡']])}${packageHistory(frame.package)}${releaseHistory(frame.rollout)}${frame.groups.map(groupRows).join('')}</section>`;
}
function compare(value) {
  const n=Number(value);
  return inspect('对照历史快照',async()=>{
    const [after,before]=await Promise.all([snapshot(n),n>1?snapshot(n-1):null]);
    const e=after.events[0];
    const title=e?esc(nameOf(e)):'起始快照';
    const body=`<div class="between"><h3>${title}</h3>
      <span class="muted small">${e?clock(e.at_ms,true):'初始演练数据'}</span></div>
      <div class="history-grid">${before?snapshotCard(before):''}${snapshotCard(after)}</div>`;
    let changes='';
    if (e) {
      const rows=e.affected_run_ids.map(id=>{
        const a=before.runs.find(r=>r.id===id), b=after.runs.find(r=>r.id===id);
        return `<tr><td><b>${esc(id)}</b></td><td>${a?badge(a.state):'新建'}</td>
          <td>${badge(b.state)}</td><td>${esc(arrow(a?.group||'—',b.group||'—'))}</td>
          <td>${arrow(a?.attempts||0,b.attempts)}</td>
          <td>${number((b.device_ms-(a?.device_ms||0))/1000,3)}</td>
          <td>${action('查轨迹','journal',id,'as-link')}</td></tr>`;
      }).join('');
      changes=`<h3>受影响任务 · ${e.affected_runs}</h3>`+
        (rows?table(['编号','变更前','变更后','执行绑定','尝试次数','新增设备秒','历史'],rows):
        '<p class="muted">本次操作没有改变任务状态或执行绑定。</p>');
    }
    return body + changes + `<p class="muted small">只读回放 · 历史记录不会替换当前集群，也不会再次执行。最新修订 ${after.latest_revision}。</p>
      <div class="panel-actions">${n>1?action('上一修订','compare',n-1):''}${n<after.latest_revision?action('下一修订','compare',n+1):''}
      <div class="grow"></div>${e?action('查原回执','receipt',e.idempotency_key,'primary') : action('关闭','close')}</div>`;
  });
}

function journal(value='') {
  const [id,cursor]=value.split('/');
  const before=Number(cursor);
  return inspect(id?id+' · 命令轨迹':'全部命令轨迹',async()=>{
    const query=new URLSearchParams({scope:'platform'});
    if (id) query.set('run',id);
    if (before) query.set('before',String(before));
    const data=await api('/api/lab/events?'+query);
    if (!valid(data) || !Array.isArray(data.events) || data.events.some((e,i)=>
      e.revision >= (i?data.events[i-1].revision:(before || data.latest_revision+1)) ||
      e.revision!==e.before_revision+1 || id && !e.affected_run_ids.includes(id)))
      throw new Error('记录的对象或修订顺序与请求不符。');
    return `<p class="muted">按修订倒序，每页最多 20 条。时间来自本机操作账本，当前最新修订 ${data.latest_revision}。</p>`+
      (!data.events.length?empty('尚无相关命令','起始演练状态不计为操作。'):
      table(['修订','记录时间','操作','受影响任务','回放','凭据'],data.events.map(e=>
        `<tr><td>${e.revision}</td><td>${clock(e.at_ms,true)}</td><td>${esc(nameOf(e))}</td>
        <td>${e.affected_runs}</td><td>${S.lab?action('对照变更','compare',e.revision,'as-link'):'快照不可用'}</td>
        <td>${action('查原回执','receipt',e.idempotency_key,'as-link')}</td></tr>`).join('')))+
      `<div class="panel-actions">${cursor?action('最近记录','journal',id):''}
        ${data.next_before?action('更早记录','journal',id+'/'+data.next_before):''}
        <div class="grow"></div>${id?link('当前任务','runs',{id},'btn'):''}</div>`;
  });
}

function decision(value) {
  const [id,seq]=value.split('/');
  const current=run(id);
  const attempt=current?.attempt_log?.find(a=>a.attempt===Number(seq));
  if (!attempt) return;
  return inspect(id+' · 尝试 '+seq+' 的绑定依据',async()=>{
    const frame=await snapshot(attempt.revision);
    const r=frame.runs.find(x=>x.id===id);
    const a=r?.attempt_log.at(-1);
    if (!a || a.attempt!==attempt.attempt || a.group!==attempt.group || a.generation!==attempt.generation)
      throw new Error('尝试与历史成员代次不符。');
    const group=frame.groups.find(g=>g.id===a.group);
    if (!group || group.generation!==a.generation ||
        attempt.members && JSON.stringify(attempt.members)!==JSON.stringify(group.members))
      throw new Error('该修订的成员和原尝试不一致。');
    const selected=r.candidates.find(c=>c.selected);
    const estimate=selected?.estimate_ms;
    const diff=Number.isFinite(estimate) && attempt.dispatch_ms!=null ? attempt.dispatch_ms-estimate : null;
    return `<div class="between"><h3>${esc(layouts[frame.layout])}</h3><span class="revision">${revisionLabel(frame.revision)}</span></div>
      ${facts([['绑定副本',a.group+' · 第 '+a.generation+' 代'],
        ['当时的成员',group.members.map(n=>'N'+n).join(' · ')],['本次入队',ms(a.offset_ms)],
        ['预计启动间隔',ms(estimate)],['准备与排队下界',ms(r.start_ms)],
        ['实际领取间隔',ms(attempt.dispatch_ms)],['实际减预计',diff==null?'—':(diff>0?'+':'')+ms(diff)],
        ['累计本次设备秒',number(attempt.device_ms/1000,3)],['当前结果',names[attempt.outcome]]])}
      <h3>绑定修订下的候选</h3>
      ${selected?candidateTable(r,frame.groups):message('这条起始样本没有保留可核对的派发候选。仅展示已记录事实。')}
      <p class="muted">入队以根任务为零点，其余间隔从本次入队算起。槽位余额取该修订的确认后快照。未开始的尝试没有实际领取时间。</p>
      <div class="actions">${action('查看绑定修订','compare',frame.revision)}${action('查看命令轨迹','journal',id)}</div>`;
  });
}

// These observations live only in the tab and are discarded on a scope change.
// They never advance the event journal or claim to be a production Control stream.
export function readExplanation(code) {
  const hint={
    unavailable:'无法读取演练快照。请检查本机服务后重试。',
    expired:'距演练投影已满 60 秒。请刷新后重新预览。',
    clock:'读取时间异常。请核对本机时间后刷新。',
    invalid:'演练数据的来源或范围无法核对，请重新读取。',
    incomplete:'最近的操作回执不完整或顺序不符，请重新读取。',
    regressed:'收到更早的修订、时间或不一致的回执。请核对演练库后刷新。',
    gap:'新修订已超出最近 50 条回执的核对范围。请再次读取，建立新的起点。'
  }[code];
  const last=S.readings.last;
  return (hint || '') + (last?` 上次核对 ${clock(last.time)} · ${revisionLabel(last.revision)}`:'');
}

function probeDetails() {
  const {code,rows}=probeSummary(S.local);
  const ready=rows.filter(r=>r.state==='ready').length;
  const labels={ready:'可达',offline:'未就绪',unknown:'未核实'};
  return `<section class="read-probes"><div class="between"><h3>本机参考服务</h3>
    <span>${code==='current'?clock(S.local.as_of)+' · '+ready+' / 4 可达':readingText[code]}</span></div>
    <div class="read-services">${rows.map(r=>`<div><b>${r.name}</b>
      <span class="read-state ${r.state}">${labels[r.state]}</span></div>`).join('')}</div>
    <p>只检查本机服务入口。设备心跳和生产 Control 事件流尚未接入。</p></section>`;
}

function readings() {
  const stream=S.readings, code=stream.status(), last=stream.last;
  const latest=stream.log.at(-1), event=S.lab?.events[0];
  const tone=code==='current'?'current':code==='waiting'?'waiting':'attention';
  const row=entry=>clock(entry.at)+' · '+readingText[entry.code]+(entry.revision?' · '+revisionLabel(entry.revision):'');
  const failed=stream.log.filter(e=>!['current','relisted'].includes(e.code)).length;
  const bars=stream.log.map(e=>`<i class="${e.code}" title="${esc(row(e))}"></i>`).join('');
  const pairs=[['最近读取',clock(latest?.at,true)],['上次核对的投影',clock(last?.time,true)],
    ['已核对修订',last?revisionLabel(last.revision):'暂无'],['有效至',last?clock(last.time+60000,true):'暂无']];
  if (platform()) pairs.push(['最近操作',event?clock(event.at_ms,true):S.lab?'暂无操作':'暂不可用'],
    ['本次可见回执',S.lab?S.lab.events.length+' 条':'暂不可用']);
  return `<div class="read-lead ${tone}"><div class="between">
    <h3>集群演练</h3><b>${readingText[code]}</b></div><p>${esc(scopeNames[S.scope])} · 本机合成快照</p>
    <div class="read-strip" aria-hidden="true">${bars}${'<i></i>'.repeat(12-stream.log.length)}</div>
    <div class="between read-legend"><span>最近 ${stream.log.length} 次读取 · ${failed} 次异常</span><span>旧 → 新</span></div></div>
    ${tone==='attention'?message(readExplanation(code),'warn'):''}
    ${facts(pairs)}
    <p class="read-description">${platform()?'每次最多核对 50 条操作回执。':'项目与租户视角只核对各自快照。'}
    读取投影不会改变修订，也不能证明设备在线。</p>
    ${platform()?probeDetails():''}
    <details class="read-log"><summary>本次打开期间的读取记录</summary>
      <ol>${stream.log.slice().reverse().map(e=>`<li>${esc(row(e))}</li>`).join('')}</ol></details>`;
}
function sources() {
  panel('数据来源与时效',`<div id="read-details">${readings()}</div><div class="panel-actions">
    ${platform()?link('本机监控','monitor',{},'text-link','arrow'):''}<div class="grow"></div>
    ${action('重新核对','reread','','primary','refresh')}</div>`,'drawer read-drawer');
}

export function syncReadStatus(localOnly) {
  const code=S.readings.status(), blocked=code!=='current' && code!=='waiting';
  document.body.dataset.readStatus=code;
  const bar=$('#source-warning');
  bar.hidden=!blocked || localOnly || (!S.lab && !['models','settings','deployments'].includes(S.page));
  if (bar.hidden && bar.dataset.reason) {
    delete bar.dataset.reason;
    bar.replaceChildren();
  }
  if (!bar.hidden && bar.dataset.reason!==code) {
    bar.dataset.reason=code;
    bar.innerHTML=`<span><b>${readingText[code]}</b>　${esc(readExplanation(code))}</span>
      ${action('重新读取','refresh','','small-btn','refresh')}`;
  }
  if ($('#read-details')) {
    const expanded=$('.read-log').open;
    const focused=document.activeElement===$('.read-log summary');
    const content=readings();
    if ($('#read-details').innerHTML!==content) $('#read-details').innerHTML=content;
    $('.read-log').open=expanded;
    if (focused) $('.read-log summary').focus({preventScroll:true});
  }
  if (!blocked) return;
  const targets=['apply','preview','submit','layout'].map(n=>'[data-do="'+n+'"]').join(',');
  for (const button of $$(targets)) button.disabled=true;
  const body=$('#panel[open] .panel-body');
  if (body && $(targets,body) && !$('.read-stop',body)) {
    if ($('[data-do="apply"]',body)) {
      $('#panel-title').textContent='演练操作已暂停';
      const state=$('.preview-state',body);
      if (state) state.innerHTML=badge('blocked',undefined,'需重新预览');
      const expiry=$('[data-expiry]',body);
      if (expiry) {
        expiry.removeAttribute('data-expiry');
        expiry.textContent='快照已失效';
      }
    }
    body.insertAdjacentHTML('afterbegin',`<div class="read-stop" role="alert">
      ${message(readExplanation(code),'warn')}${action('关闭并重新读取','resync','','small-btn')}</div>`);
  }
}

export const handlers={compare,journal,decision,sources,reread:()=>S.refresh(true),
  resync:()=>{close();return S.refresh(true);}};
export function submit(form) {
  if (form.id==='history-lookup') return compare(new FormData(form).get('revision'));
}
