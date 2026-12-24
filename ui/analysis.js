import { $, S, action, api, badge, card, colors, download, empty, esc, facts, go, head, href, icon,
  inScope, link, message, metric, ms, names, number, opts, percent, platform, ratio, reasons, rows,
  run, scopeNames, sum, table, timeBin } from './common.js';
import {candidateTable,runTable} from './tasks.js';

// Each v1 node has eight dedicated logical devices. Two slots may share
// the same node at the same time. Charge every attempt to its task, but
// count each node interval only once when describing recorded busy time.
export function accounting(list) {
  const attributed_ms=sum(list,'device_ms');
  const unavailable={attributed_ms,busy_ms:null,overlap_ms:null};
  const intervals=new Map();
  const tick=n=>Number.isSafeInteger(n) && n>=0;
  for (const r of list) {
    if (!tick(r.submitted_ms) || !Array.isArray(r.attempt_log) ||
        !r.attempt_log.length || r.attempt_log.length!==r.attempts ||
        r.device_ms!==sum(r.attempt_log,'device_ms')) return unavailable;
    for (const a of r.attempt_log) {
      if (!tick(a.device_ms) || !tick(a.compute_ms) || !tick(a.offset_ms) ||
          a.device_ms!==a.compute_ms*a.cards) return unavailable;
      if (!a.compute_ms) continue;
      if (!tick(a.dispatch_ms) || !Array.isArray(a.members) || ![4,8].includes(a.members.length) ||
          a.cards!==8*a.members.length || new Set(a.members).size!==a.members.length) return unavailable;
      const start=r.submitted_ms+a.offset_ms+a.dispatch_ms;
      const end=start+a.compute_ms;
      if (!tick(end)) return unavailable;
      for (const node of a.members) {
        if (!Number.isInteger(node) || node<1 || node>16) return unavailable;
        if (!intervals.has(node)) intervals.set(node,[]);
        intervals.get(node).push([start,end]);
      }
    }
  }
  let busy_ms=0;
  for (const ranges of intervals.values()) {
    let right=0;
    for (const [start,end] of ranges.sort((a,b)=>a[0]-b[0])) {
      busy_ms+=8*Math.max(0,end-Math.max(start,right));
      right=Math.max(right,end);
    }
  }
  return {attributed_ms,busy_ms,overlap_ms:attributed_ms-busy_ms};
}
export const busyCaption = x => x.busy_ms==null?'去重卡时未测':'去重后 '+number(x.busy_ms/1000,3)+' 设备秒';
function accountingCard(source) {
  if (!platform()) return message('此范围仅显示各任务归因值，含共享重叠。跨任务去重须核对成员清单。');
  const data=[['两类合并',source],['Token',typed(source,'token')],['Agent',typed(source,'agent')]];
  const seconds=x=>x==null?'未测':number(x/1000,3);
  const bars=data.map(([label,items])=>{
    const a=accounting(items);
    const width=ratio(a.busy_ms,a.attributed_ms);
    return `<tr><td>${label}</td><td>${seconds(a.attributed_ms)}</td><td>${seconds(a.busy_ms)}</td>
      <td>${seconds(a.overlap_ms)}</td><td>${a.busy_ms==null || !a.attributed_ms?'—':`<div class="time-share" title="去重后占任务归因的 ${number(width,2)}%"><i style="width:${width}%"></i></div>`}</td></tr>`;
  }).join('');
  return card('共享卡时核对',table(['范围','任务归因','去重忙时','重复计入','忙时 / 重叠'],bars,'逻辑设备秒与共享重叠','usage-ledger')+
    '<p class="footnote">单位为逻辑设备秒。蓝色为去重忙时，橙色为重复计入。按每台节点合并重叠计算区间，再乘 8 张逻辑卡。两类合并时也扣除跨工厂重叠。实际获配 GPU 小时未测。</p>');
}

export function totals(list) {
  const completed = list.filter(r=>r.state==='completed');
  const passed = completed.filter(r=>r.quality==='passed');
  return {tokens:sum(passed.filter(r=>r.kind==='token'),'tokens'),
    agents:passed.filter(r=>r.kind==='agent').length, cost:sum(list,'device_ms'),
    done:completed.length,passed:passed.length, pending:completed.filter(r=>r.quality==='pending').length};
}
export const kindTabs = (value,mode='plot') => `<div class="segments" role="group" aria-label="工厂类型">${
  ['token','agent'].map(k=>`<button data-do="${mode}" data-value="${k}" aria-pressed="${value===k}">${names[k]}</button>`).join('')}</div>`;
const getKind = () => S.query.get('kind')==='agent'?'agent':'token';
const output = (r,kind) => kind==='token'?r.tokens:Number(r.state==='completed');
const typed = (list,kind)=>list.filter(r=>r.kind===kind);
export const unit = kind => kind==='token'?'词元':'个任务';

export function bucket(list,kind) {
  const n = Math.max(6,...list.map(r=>timeBin(r)+1));
  return Array.from({length:n},(_,i)=>{
    const data = list.filter(r=>timeBin(r)===i);
    const amounts = ['passed','pending','failed'].map(key=>data.filter(r=>r.quality===key)
      .reduce((sum,r)=>sum+output(r,kind),0));
    return {i,data,amounts,all:amounts.reduce((x,y)=>x+y,0),cost:sum(data,'device_ms')/1000};
  });
}
export function outputPlot(all,kind,toggle=false,context={}) {
  const list = typed(all,kind);
  const bins = bucket(list,kind);
  const rawMax = Math.max(...bins.map(b=>b.all),1);
  const scale = 10**Math.max(0,Math.floor(Math.log10(rawMax))-1);
  const step = Math.max(1,Math.ceil(rawMax/(4*scale))*scale);
  const max = step*4;
  const passed = bins.reduce((s,b)=>s+b.amounts[0],0);
  const levels = [4,3,2,1,0].map(x=>`<span style="bottom:${x*25}%">${number(x*step)}</span>`).join('');
  const bars = bins.map(b=>{
    const tip = `${10*b.i}–${10*b.i+10} 秒 · 合格 ${b.amounts[0]}，待评 ${b.amounts[1]}，未通过 ${b.amounts[2]}，任务归因 ${number(b.cost,2)} 设备秒`;
    return `<a href="${esc(href('runs',{...context,kind,slice:String(b.i)}))}" class="${context.slice===String(b.i)?'selected-bin':''}" aria-label="${tip}" title="${tip}">
      <div class="column">${b.amounts.map((value,j)=>`<i class="${['passed','pending','failed'][j]}" style="height:${ratio(value,max)}%"></i>`).join('')}</div>
      <span>${b.i*10}–${b.i*10+10}s</span></a>`;
  }).join('');
  return card(names[kind]+' 工厂产出',`<div class="plot-header"><strong>${number(passed)}</strong>
    <span>合格${unit(kind)}</span><div class="plot-key"><span class="passed">合格</span>
    <span class="pending">待评</span><span class="failed">未通过</span></div></div>
    <div class="plot-frame"><div class="plot"><div class="gridlines">${levels}</div>${bars}</div></div>
    <div class="card-foot"><span>全部时段 · 每 10 秒一组</span>
    ${toggle || S.page==='analytics'?link('工厂运营','factories',{kind},'text-link','arrow'):link('查看用量','analytics',{kind,project:context.project},'text-link','arrow')}</div>`,
    toggle?kindTabs(kind):link('追踪任务','runs',{...context,kind},'text-link','arrow'),'plot-card');
}

const usageProject=()=>rows().some(r=>r.project===S.query.get('project')) ? S.query.get('project') : '';
const usageRows=()=>rows().filter(r=>!usageProject()||r.project===usageProject());
function analytics() {
  const kind = getKind();
  const project=usageProject();
  const source=usageRows();
  const list = typed(source,kind);
  const report = totals(list);
  const projects = [...new Set(list.map(r=>r.project))];
  const byProject = projects.map(p=>{
    const group = list.filter(r=>r.project===p);
    const q = totals(group);
    return `<tr><td>${link(scopeNames[p],'runs',{project:p,kind})}</td><td>${group.length}</td><td>${sum(group,'attempts')}</td>
      <td>${q.done}</td><td>${q.pending}</td><td>${q.done-q.passed-q.pending}</td>
      <td>${number(kind==='token'?q.tokens:q.agents)}</td><td>${number(q.cost/1000,3)}</td></tr>`;
  });
  const costs = ['completed','running','tool_wait','recovering','cancelled','blocked','queued'].map(k=>{
    const group = list.filter(r=>r.state===k);
    return {k,n:group.length,cost:sum(group,'device_ms')};
  }).filter(x=>x.n);
  return head('用量分析','合格词元和成功任务分别统计。各任务保留全部尝试，跨任务共享的卡时单独核对。',
    (platform() && kind==='token'?link('生产成本','token',{},'btn','token'):'')+
    (project ? link(scopeNames[project]+' · 返回全部项目','analytics',{kind},'btn'):'')+kindTabs(kind,'usage')+action('导出明细','export-usage',kind,'','download'))+
    `<div class="metrics">${metric('任务归因合计',number(totals(source).cost/1000,3),'设备秒 · 含共享重叠','gpus',href('runs',{project,sort:'cost'}))}
      ${['token','agent'].map(k=>metric(names[k]+' 工厂',number(totals(typed(source,k)).cost/1000,3),'归因设备秒 · '+typed(source,k).length+' 个任务','factories',href('runs',{project,kind:k,sort:'cost'}))).join('')}
      ${metric('当前明细',names[kind],list.length+' 项 · '+sum(list,'attempts')+' 次尝试','runs',href('runs',{kind,project}))}</div>
    <div class="grid two">${outputPlot(list,kind,false,{project})}
    ${card(names[kind]+' 任务归因分布',`<div class="plot-header"><strong>${number(report.cost/1000,3)}</strong>
      <span>设备秒 · ${number(report.cost/3600000,4)} 设备小时</span></div>
      <div class="bar-list">${costs.map(x=>`<a href="${esc(href('runs',{kind,project,state:x.k}))}"><span>${names[x.k]}</span><div>
        <i style="background:${colors[x.k]};width:${ratio(x.cost,report.cost)}%"></i></div>
        <strong>${number(x.cost/1000,3)} s</strong></a>`).join('')}</div>`)}</div>
    ${accountingCard(source)}
    ${card('按项目核账',table(['项目','任务','尝试','已交付','待评','未通过','合格'+unit(kind),'归因设备秒'],byProject.join(''))+
      '<p class="footnote">归因设备秒为每次尝试记录的逻辑卡数乘以计算时长，含共享重叠，未计模型常驻、空闲、网络与能耗。演练数据不作为实际计费或性能结论。</p>')}
    ${card('消耗最高的任务',runTable([...list].sort((a,b)=>b.device_ms-a.device_ms).slice(0,5),true),
        link('展开明细','runs',{kind,project,sort:'cost'},'text-link','arrow'))}`;
}

function scheduling() {
  const r = run(S.query.get('id') || 'R001');
  if (!r) return empty('当前范围内无此任务','',link('返回调度分析','scheduling'));
  const current = r.candidates.find(c=>c.selected);
  const proposal = r.candidates.find(c=>c.recommended);
  const chosen = current || proposal;
  const details = (!chosen ? '当前没有符合条件的实例，或任务不再需要派发。' :
    `${current?'本次绑定':'当前建议'} ${chosen.group}。预计排队 ${chosen.queue_ms} ms，数据准备 ${chosen.data_ready_ms} ms，最早启动取两者的较大值。`) +
    (current && proposal && proposal.group!==current.group?' 现有绑定保持不变，另一组的估计仅作下一次选择参考。':'');
  return head('调度分析','先核对完整成员与数据，再由规则在可行实例中比较预计启动时间。',
    `<select id="decision-run" aria-label="分析任务">${opts(Object.fromEntries(rows().map(x=>[x.id,x.id+' · '+x.title])),r.id)}</select>`+
    (platform()?link('首词元对照','token',{view:'prepare',focus:'choice'},'btn','scheduling'):'')+
    (platform()?link('查看连续调度','token',{view:'stream'},'btn','scheduling'):'')+
    (platform()?link('同量对照','token',{view:'batch'},'btn','scheduling'):'')+
    (platform()?link('核对就绪选组','token',{view:'ready'},'btn','factories'):'')+
    (platform()?link('对照提前供数','token',{view:'gravity'},'btn','scheduling'):'')+
    link('任务详情','runs',{id:r.id},'btn','arrow')) +
    `<div class="metrics">
      ${metric('本次执行组',esc(r.group||'—'),names[r.state],'nodes')}
      ${metric('建议实例',esc(proposal?.group||'—'),'按当前快照重算','scheduling')}
      ${metric('预计最早启动',ms(chosen?.estimate_ms),'排队与准备重叠','clock')}
      ${metric('本次启动下界',ms(r.start_ms),r.blocked_ms==null?'数据未齐备':'额外阻塞 '+ms(r.blocked_ms),'data-layer',href('data-layer',{id:r.id}))}</div>
    ${card('候选比较',candidateTable(r,S.lab.groups,true)+`<p class="footnote">${esc(details)}</p>`, badge(r.state))}
    ${trialPanel(r)}`;
}

const samples = {ready:'四片齐备', missing:'末片缺失', stale:'末片旧代', duplicate:'重复第三片',
  hole:'前缀缺洞', unauthorized:'授权撤回', cancelled:'90 ms 时取消'};
function resultBlock(t) {
  const r = t.result;
  const q = t.input.queue_ms;
  const visible = t.input.visible_ms;
  const max = Math.max(q, ...visible, 1);
  const summary = r.allowed ? `四片在 ${r.data_ready_ms} ms 齐备，计算槽在 ${q} ms 可用。额外阻塞 ${r.blocked_ms} ms。` :
    ((t.input.case==='cancelled'?'末片到达前已取消':reasons[t.input.case]) + '。本次禁止启动，不记作零等待。');
  return `<div class="between"><h3>${r.allowed?'最早启动 '+ms(r.start_ms):'不允许启动'}</h3>${badge(r.allowed?'ready':'blocked','',r.allowed?'数据条件满足':'已拒绝')}</div>
    <div class="bar-list small-bars">${[q,...visible].map((v,i)=>`<div class="bar-entry">
      <span>${i?'目标 '+i:'计算槽'}</span><div><i style="width:${ratio(v,max)}%;background:${i?'#158778':'#4867af'}"></i></div><strong>${ms(v)}</strong></div>`).join('')}</div>
    <p>${esc(summary)}</p><p class="muted">就绪目标 ${r.complete_shards} / 4 · 连续前缀 ${r.prefix_tokens} / ${r.required_tokens} 词元</p>`;
}

function trialPanel(r) {
  const t = S.trial?.id === r.id ? S.trial : {id:r.id,input:{case:r.data_case,queue_ms:r.queue_ms,visible_ms:r.visible_ms},
    result:{allowed:r.data_case==='ready',...r}};
  const field = (label,key,value) => `<label>${label}<input type="number" name="${key}" min="0" max="60000" step="1" value="${value}" required></label>`;
  return card('数据准备试算',`<div class="grid two trial"><form id="simulate" data-id="${r.id}">
      <p>修改相对入队时间，观察排队能覆盖多少数据准备。单位为毫秒。</p>
      <div class="form-row"><label>交接场景<select name="sample">${opts(samples,t.input.case)}</select></label>
        ${field('计算槽可用','queue',t.input.queue_ms)}</div>
      <div class="form-row four">${t.input.visible_ms.map((v,i)=>field('目标 '+(i+1),'part'+i,v)).join('')}</div>
      <div class="actions"><button class="btn primary" type="submit">重新试算</button>
      <button type="button" class="btn" data-do="baseline" data-value="${r.id}">恢复本任务样例</button></div>
      <small id="trial-note" role="status"></small></form>
      <div class="trial-result" id="result" aria-live="polite">${resultBlock(t)}</div></div>`,
      '<span class="muted small">Exec + Connector · 独立试算</span>');
}

function dataLayer() {
  const r = run(S.query.get('id') || 'R001');
  if (!r) return empty('没有该任务的交接记录','',link('返回数据层','data-layer'));
  const hole = r.data_case==='hole';
  const fixture = r.data_case==='ready';
  return head('数据层控制台','一次交接需要四个目标完成。连续前缀在首个缺块处停止。',
      `<select id="data-run" aria-label="交接任务">${opts(Object.fromEntries(rows().map(x=>[x.id,x.id+' · '+x.title])),r.id)}</select>`+
      link('任务详情','runs',{id:r.id},'btn','arrow'))+
    card('精确前缀',`<div class="pad"><div class="prefix">${[16,16,13].map((n,i)=>{
      const state = fixture?'可消费前缀':hole&&i===0?'连续可见，整段未交付':hole&&i===1?'缺失':hole?'洞后命中':'未获完整证明';
      return `<div class="${state==='可消费前缀'?'green':state==='缺失'?'red':'slate'}" style="flex:${n}">
        <b>块 ${i} · ${n} 词元</b><span>${state}</span></div>`;
    }).join('')}</div><p class="muted">${esc(reasons[r.data_case])}。45 个词元按每块 16 个分段，连续可见 ${r.prefix_tokens} 个。${fixture?'':'本次要求整段齐备，未开放部分交付。'}</p>
    <div class="actions">${link('核对缺洞样例','data-layer',{id:'R005'},'btn')+link('核对旧代样例','data-layer',{id:'R006'},'btn')}</div></div>`,badge(fixture?'ready':'blocked','',fixture?'四片齐备':'整段不可用'))+
    trialPanel(r)+card('数据对象与职责',`<div class="flow">${(S.data?.standards||[]).map(s=>`<div>
      <b>${esc(s.label)}</b><span>${esc(s.id)}</span><p>${esc(s.description)}</p></div>`).join('')||empty('本机参考目录不可用')}</div>`,
      '<span class="muted small">参考契约</span>');
}

function storage() {
  const l = S.lab;
  const dat = S.data;
  return head('存储与网络','从逻辑副本追到同一条共享上行。每个目标用三个独立 Host 页描述一次交接。',
    link('检查数据交接','data-layer',{},'btn','arrow'))+
    card('共享数据路径', `<div class="network"><div class="stack">
      ${l.groups.map(g=>`<a href="#runs?group=${g.id}">${icon('nodes')}${esc(g.cell)} / ${g.id}${badge(g.state)}</a>`).join('')}</div>
      <div class="bus"></div><div class="network-hop">${icon('link',24)}<b>共享上行 × 1</b><span>按物理路径合账</span></div>
      <div class="bus"></div><div class="network-hop">${icon('storage',24)}<b>KV 适配器</b><span>4 目标 × 3 页</span></div></div>
      <p class="footnote">演练中的单请求交接使用 4 KiB 页，共 48 KiB 逻辑载荷。没有实测链路吞吐、流量或存储占用，未将多个请求的额度相加。</p>`)+
    card('存储适配目录',dat?table(['后端','类型','职责','接入形式'],dat.stores.map(s=>
      `<tr><td><b>${esc(s.name)}</b></td><td>${esc(s.class)}</td><td>${esc(s.role)}</td><td>${esc(s.protocol)}</td></tr>`).join('')):
      empty('无法读取参考目录'),'<span class="muted small">参考类型 · 未探测挂载</span>');
}

export const views = {analytics,scheduling,storage,'data-layer':dataLayer};
export const handlers = {
  plot:kind=>{S.view=kind;S.render();},usage:kind=>go('analytics',{kind,project:usageProject()}),
  'export-usage':kind=>download('usage',{scope:S.scope,synthetic:true,revision:S.lab.revision,
    kind,project:usageProject(),summary:totals(typed(usageRows(),kind)),items:typed(usageRows(),kind),
    cost_basis:'attempt_device_ms_including_overlap',
    ...(platform()?{logical_devices:accounting(typed(usageRows(),kind)),allocated_gpu_hours:null}:{})}),
  baseline:id=>{S.trial=null;go(S.page,{id});},
};
export function change(el) {
  if (['data-run','decision-run'].includes(el.id)) {S.trial=null;go(S.page,{id:el.value});}
}
export function input(el) {
  if (el.form?.id==='simulate') $('#trial-note').textContent='参数已修改。右侧保留上次结果，点击重新试算后更新。';
}
export async function submit(form) {
  if (form.id!=='simulate') return;
  const version=S.version;
  const value = new FormData(form);
  const body={scope:S.scope,case:value.get('sample'),queue_ms:Number(value.get('queue')),
    visible_ms:[0,1,2,3].map(i=>Number(value.get('part'+i)))};
  const btn=$('[type=submit]',form);
  btn.disabled=true;
  const before=new URLSearchParams(value).toString();
  try {
    const data=await api('/api/lab/simulate',body);
    if (!inScope(version) || !form.isConnected || new URLSearchParams(new FormData(form)).toString()!==before) return;
    S.trial={id:form.dataset.id,...data};
    $('#result').innerHTML=resultBlock(S.trial);
    $('#trial-note').textContent='本机 Host 回放完成，未修改任务。';
  } finally {btn.disabled=false;}
}
