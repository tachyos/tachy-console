import { $, S, active, action, at, badge, card, command, download, empty, esc,
  facts, go, head, href, icon, link, message, metric, ms, names, number, opts, pad, platform,
  ratio, reasons, rows, run, scopeNames, table, timeBin } from './common.js';

let term = '';

const states = ['running','queued','blocked','recovering','tool_wait','cancelled','completed'];
const labelFor = list => Object.fromEntries(list.map(key=>[key,names[key]]));
const scopes = () => Object.fromEntries([...new Set(rows().map(r=>r.project))].map(id=>[id,scopeNames[id]]));
const lastAttempt = r => r.attempt_log?.at(-1);
const groupOptions = () => {
  const groups = Object.fromEntries((S.lab?.groups||[]).map(g=>[g.id,g.id]));
  if (!platform()) return {};
  for (const r of rows()) {
    const id = lastAttempt(r)?.group;
    if (id && !groups[id]) groups[id]=id+' · 仅历史';
  }
  return groups;
};
function selection() {
  const values = {
    state:['attention','active','open','linked',...states],
    kind:['token','agent'],project:Object.keys(scopes()),
    group:platform() ? ['G1','G2','G3','G4'] : [],
    node:platform() ? Array.from({length:16},(_,i)=>'N'+(i+1)) : [],
    period:['10','30'],sort:['recent','time','cost'],
    quality:['passed','pending','failed','unrated'],
  };
  const filters = Object.fromEntries(Object.entries(values)
    .filter(([k,list])=>list.includes(S.query.get(k))).map(([k])=>[k,S.query.get(k)]));
  const bin=S.query.get('slice');
  if (bin && /^(0|[1-9][0-9]{0,2})$/.test(bin)) filters.slice=bin;
  if (S.query.get('origin')==='factories' || S.page==='factories') {
    filters.origin='factories';
    if (S.page==='factories') filters.kind ||= 'token';
    const originKind=S.query.get('factoryKind');
    filters.factoryKind=originKind==='agent'||originKind==='token' ? originKind : filters.kind;
    filters.map=platform() && S.query.get('map')!=='flow'?'groups':'flow';
    const slot = S.query.get('slot');
    if (slot && /^(0|[1-9][0-9]{0,2})$/.test(slot)) filters.slot=slot;
  }
  return filters;
}
function factoryBack() {
  const {origin,kind,factoryKind,project,map,slot}=selection();
  return origin==='factories'?link('返回工厂视图','factories',{kind:S.factoryOrigin?.kind||factoryKind||kind,project:S.factoryOrigin?.project??project,map,slot},'text-link'):'';
}
const matchesState = (r,s) => {
  if (s==='attention') return ['blocked','recovering','tool_wait'].includes(r.state);
  if (s==='active') return active(r);
  if (s==='linked') return active(r)||r.state==='recovering';
  if (s==='open') return !['completed','cancelled'].includes(r.state);
  return !s || s===r.state;
};
export function clear() { term = ''; }
function visible() {
  const {kind,state,project,group,node,period,sort,quality,slice} = selection();
  const until = Math.max(60000,...rows().map(r=>r.submitted_ms+r.duration_ms));
  const list = rows().filter(r=>{
    if (kind && kind!==r.kind || project && project!==r.project || quality && quality!==r.quality) return false;
    if (period && r.submitted_ms < until-Number(period)*1000) return false;
    if (slice && timeBin(r) !== Number(slice)) return false;
    if (group && (r.group || lastAttempt(r)?.group) !== group) return false;
    if (node && !lastAttempt(r)?.members?.includes(Number(node.slice(1)))) return false;
    if (!matchesState(r,state)) return false;
    return [r.title,r.id,scopeNames[r.project],r.kind].join(' ').toLowerCase().includes(term.trim().toLowerCase());
  });
  if (sort === 'recent') list.sort((a,b)=>b.submitted_ms-a.submitted_ms);
  if (sort === 'time') list.sort((a,b)=>b.duration_ms-a.duration_ms);
  if (sort === 'cost') list.sort((a,b)=>b.device_ms-a.device_ms);
  return list;
}
function drill(id) {
  if (S.page==='factories') {
    const basis=selection();
    return href('runs',{...basis,slice:basis.slot,id});
  }
  return S.page === 'runs' ? href('runs',{...selection(),p:S.query.get('p'),id}) : href('runs',{id});
}
export function runTable(list, detailed=false) {
  if (!list.length) return empty('没有符合条件的任务','可调整筛选条件后重试。');
  return table(['任务','类型','项目','状态',...(platform()?['执行组']:[]),
    ...(detailed?['尝试','设备秒','质量']:[]),'已记录历时',''],
    list.map(r=>`<tr data-run="${r.id}"><td><a class="entity" href="${esc(drill(r.id))}">
        <b>${esc(r.id)}</b>${esc(r.title)}</a></td>
      <td><span class="kind ${r.kind}">${names[r.kind]}</span></td><td>${esc(scopeNames[r.project])}</td>
      <td>${badge(r.state)}</td>
      ${platform()?`<td>${r.group ? esc(r.group) : lastAttempt(r) ? esc(lastAttempt(r).group)+'<small>原绑定 · 修订 '+lastAttempt(r).revision+'</small>' : '—'}</td>`:''}
      ${detailed?`<td>${r.attempts}</td><td>${number(r.device_ms/1000,3)}</td><td>${names[r.quality]}</td>`:''}
      <td>${ms(r.duration_ms)}</td><td><a class="icon-button" aria-label="查看 ${esc(r.id)}" href="${esc(drill(r.id))}">${icon('next')}</a></td></tr>`)
      .join(''),'任务列表');
}
function listBody(requested = S.query.get('p')) {
  const data = visible();
  const pages = Math.max(1,Math.ceil(data.length/12));
  const p = Math.min(pages,Math.max(1,parseInt(requested,10)||1));
  const nav = (label, n, disabled) => `<button class="btn small-btn" data-do="turn" data-value="${n}" ${disabled?'disabled':''}>${label}</button>`;
  return runTable(data.slice((p-1)*12,p*12),true) +
    `<div class="pagination"><span>共 ${data.length} 项</span><div class="row">
    ${nav('上一页',p-1,p===1)}<span>${p} / ${pages}</span>${nav('下一页',p+1,p===pages)}</div></div>`;
}
function filter(key,title,options) {
  return `<select data-filter="${key}" aria-label="${title}">${opts(options,selection()[key])}</select>`;
}
function tracking() {
  if (S.query.has('id')) return detail(S.query.get('id'));
  const groups=groupOptions();
  const {group,node}=selection();
  if (group && !groups[group]) groups[group]=group+' · 当前无记录';
  return factoryBack()+head('任务追踪','按任务查看 Loom 的候选、数据准备与 Warp 执行记录。',
    (platform()?link('调度推演','token',{view:'prepare'},'btn','scheduling'):'')+action('导出筛选结果','export-runs','','','download')+
    (platform()?action('提交任务','submit','','primary','plus'):''))+
    `<section class="card"><div class="filters">
    <input type="search" id="run-search" aria-label="搜索任务" placeholder="任务编号或名称" value="${esc(term)}">
    ${filter('kind','工厂类型',{'':'全部工厂',token:'Token',agent:'Agent'})}
    ${filter('state','任务状态',{'':'全部状态',attention:'待处理',active:'执行与排队',linked:'执行、排队与重试',open:'全部未结束',...labelFor(states)})}
    ${filter('project','项目',{'':'全部项目',...scopes()})}
    ${platform()?filter('group','执行组',{'':'全部实例',...groups}):''}
    ${filter('period','入队时间',{'':'全部时间',10:'最近 10 秒',30:'最近 30 秒'})}
    ${filter('quality','质量',{'':'全部质量',...labelFor(['passed','pending','failed','unrated'])})}
    ${filter('sort','排序',{'':'按编号',recent:'最新入队',time:'历时最长',cost:'消耗最多'})}
    ${action('清除','clear-filters','','as-link')}</div>
    ${node ? message('按最近一次尝试的成员清单查找 '+node+'，缺少成员记录时不归入。') : ''}
    ${group ? message('按最近一次尝试的组号筛选，含历史绑定。各代成员以当时的修订为准。') : ''}
    ${selection().slice ? message('筛选窗口为相对时钟的第 '+(Number(S.query.get('slice'))+1)+' 个 10 秒区间，按最后记录时刻选取。'):''}
    <div id="run-body">${listBody()}</div></section>`;
}

function timeline(r) {
  const attempts = r.attempt_log || [];
  const last = attempts.at(-1);
  const offset = r.attempt_offset_ms ?? last?.offset_ms ?? 0;
  const total = Math.max(1,r.duration_ms,offset + (r.start_ms ?? r.queue_ms),offset + (r.visible_ms?Math.max(...r.visible_ms):0));
  function lane(label,barList,note) {
    return `<div class="lane"><span>${esc(label)}</span><div class="track">${barList.map(([start,len,color,legend])=>
      len>0 ? `<div class="bar ${color}" style="left:${ratio(start,total)}%;width:${ratio(len,total)}%" title="${esc(legend)} · ${ms(len)}"></div>` : '').join('')}</div><b>${esc(note)}</b></div>`;
  }
  const grid = `<div class="lane axis"><span>相对入队</span><div>${[0,.25,.5,.75,1].map(t=>`<span>${number(t*total)}</span>`).join('')}</div><b>毫秒</b></div>`;
  const planned = lane('计算槽等待',[[offset,r.queue_ms,'queue','排队']],ms(r.queue_ms))+
    lane('数据准备',[[offset,r.data_ready_ms||0,'data','准备']],r.data_ready_ms==null?'未齐备':ms(r.data_ready_ms))+
    lane('额外阻塞',[[offset+r.queue_ms,r.blocked_ms||0,'blocked','额外等待']],ms(r.blocked_ms));
  const gap = r.compute_start_ms==null || r.start_ms==null ? 0 : r.compute_start_ms-offset-r.start_ms;
  const permit = gap>0 ? lane('等待领槽',[[offset+r.start_ms,gap,'permit','达到下界后等待领槽']],ms(gap)) : '';
  const shown = attempts.length ? attempts : [{attempt:r.attempts,offset_ms:offset,
    dispatch_ms:r.compute_start_ms==null?null:r.compute_start_ms-offset,
    compute_ms:r.compute_ms,tool_ms:r.tool_ms,outcome:r.state}];
  const executed = shown.map(a=>{
    const start = a.offset_ms + (a.dispatch_ms ?? r.start_ms ?? 0);
    const lost=['interrupted','cancelled','recovering'].includes(a.outcome);
    const heading='尝试 '+a.attempt+(a.group?' · '+a.group:'');
    const compute=lane(heading,[[start,a.compute_ms,lost?'lost':'compute','计算']],a.compute_ms?ms(a.compute_ms):names[a.outcome]);
    const tool=a.tool_ms ? lane('工具等待',[[start+a.compute_ms,a.tool_ms,'tool','工具等待']],ms(a.tool_ms)) : '';
    const accounted=(a.dispatch_ms||0)+a.compute_ms+a.tool_ms;
    const extra=(a.elapsed_ms ?? r.duration_ms-offset)-accounted;
    const settlement=extra>0 ? lane('回执间隔',[[a.offset_ms+accounted,extra,'permit','未计入计算的间隔']],ms(extra)) : '';
    return compute+tool+settlement;
  }).join('');
  return `<div class="timeline">${grid}<h3>本次启动条件</h3>${planned}${permit}<h3>已记录执行</h3>${executed}
    <div class="timeline-key"><span class="compute">记录计算</span><span class="lost">中断或取消消耗</span><span class="tool">工具等待</span></div>
    <p>${r.start_ms == null ? esc(reasons[r.reason]) : `排队与数据准备并行。${offset ? '本次尝试在 '+ms(offset)+' 进入队列，':''}最早启动下界为 ${ms(offset+r.start_ms)}，其中数据额外阻塞 ${ms(r.blocked_ms)}。`}
      ${r.compute_start_ms!=null?'记录的计算开始时刻为 '+ms(r.compute_start_ms)+'。':'尚未记录本次计算开始。'}从根任务入队起算，重叠不重复计时。</p></div>`;
}

export function candidateTable(r,groups=S.lab.groups,compare=false) {
  const candidates=r.candidates || [];
  const limit=Math.max(1,...candidates.flatMap(c=>[c.queue_ms,c.data_ready_ms]));
  const lane=(label,kind,n)=>`<div class="wait-lane">${label}<span aria-hidden="true"><i class="${kind}"
    style="width:${ratio(n,limit)}%"></i></span><b>${ms(n)}</b></div>`;
  const times=compare?['并行等待估计 · 同一时间尺度']:['排队估计','数据估计'];
  return table(['候选','服务资格','空闲执行槽',...times,'最早启动估计','选择依据'], candidates.map(c=>{
    const g = groups.find(group => group.id === c.group);
    const status = c.reason === 'drained'?'已排空':c.reason === 'fenced'?'成员未就绪':
      c.reason === 'inactive'?'本任务不可派发':c.selected?'本次已绑定':c.recommended?'当前建议':'预计启动较晚';
    const timing=compare?`<td class="wait-comparison ${c.eligible?'':'excluded'}">
      ${lane('排队','queue',c.queue_ms)}${lane('数据','data',c.data_ready_ms)}</td>`:
      `<td>${ms(c.queue_ms)}</td><td>${ms(c.data_ready_ms)}</td>`;
    const bottleneck=c.queue_ms===c.data_ready_ms?'同时就绪':c.queue_ms>c.data_ready_ms?
      '等计算槽':'额外等数据 '+ms(c.data_ready_ms-c.queue_ms);
    return `<tr><td><b>${esc(c.cell)} / ${esc(c.group)}</b></td><td>${badge(c.eligible?'ready':'blocked','',c.eligible?'可选':'排除')}</td>
      <td class="free-slots">${g?.ready?g.free_slots+' / '+g.slot_limit:'停发'}</td>${timing}<td class="start-estimate">${c.eligible?ms(c.estimate_ms):'—'}
      ${compare && c.eligible?`<small class="wait-reason">${bottleneck}</small>`:''}</td>
      <td class="selection-reason">${esc(status)}</td></tr>`;
  }).join(''),'',compare?'wait-table':'');
}

function decisions(r) {
  const a = r.attempt_log;
  return card('尝试与交付',table(['尝试','所属实例','绑定修订','状态','领取时刻','计算','设备秒','结果','依据'],a.map(x=>
    `<tr><td>#${x.attempt}</td><td>${esc(x.group)} · 第 ${x.generation} 代</td><td>${x.revision}</td>
      <td>${badge(x.outcome)}</td><td>${ms(x.dispatch_ms==null?null:x.offset_ms+x.dispatch_ms)}</td><td>${ms(x.compute_ms)}</td><td>${number(x.device_ms/1000,3)}</td>
      <td>${x.published?'已交付':'未交付'}</td><td>${action('当时的选择','decision',r.id+'/'+x.attempt,'as-link')}</td></tr>`).join('')),
    `<span class="small muted">交付 ${a.filter(x=>x.published).length} 次</span>`) +
    card('当前候选',candidateTable(r)+`<p class="footnote">先过滤不可接单的实例，再比较排队与数据准备中较晚的时刻。可排队的实例也可能暂无空槽，开始执行时再次核对。已有绑定以尝试记录为准。</p>`,
      link('进入调度分析','scheduling',{id:r.id},'text-link','arrow'));
}

function detail(id) {
  const r = run(id);
  const back = link('返回任务列表','runs',{...selection(),p:S.query.get('p')},'text-link');
  if (!r) return empty('当前范围内无此任务','请核对所选视角与任务编号。',back);
  let tools = '';
  if (platform()) {
    if (r.kind==='token') tools+=link('T001 计算样例','token',{view:'prepare',focus:'graph'},'btn','scheduling');
    if (r.id==='R001' && r.kind==='token')
      tools+=link('固定样例复盘','token',{view:'loss'},'btn','token');
    if (active(r) || ['recovering','blocked'].includes(r.state)) tools+=command('取消任务','cancel',id,'danger');
    if (r.state==='queued') tools+=command('开始执行','start',id,'primary');
    if (r.state==='running') tools+=command('模拟交付','finish',id,'primary','check');
    if (r.state==='recovering') tools+=command('预览重试','retry',id,'primary','refresh');
  }
  const group = r.group && S.lab.groups?.find(g=>g.id===r.group);
  const latest = S.lab.events?.find(e=>e.affected_run_ids.includes(r.id));
  const progress = r.state === 'recovering' ? message('旧尝试已停止发布。重试会创建新尝试，原实例的待核销占用不会因此清零。','warn') :
    r.state==='queued' && group && !group.free_slots ? message('实例 '+group.id+' 的执行槽已满。可以预览阻断原因，或等运行中的任务交付后再开始。','warn') :
    r.state==='tool_wait'?message('外部工具的结果尚未查明。为防止重复执行，无法自动重试或直接取消。','warn'):'';
  return `<div class="between"><div class="actions">${back}${factoryBack()}</div>${badge(r.state)}</div>`+
    head(r.id+' · '+r.title,scopeNames[r.project]+'  /  '+names[r.kind]+' 工厂  /  '+reasons[r.reason],tools)+progress+
    `<div class="metrics">${metric('已记录历时',ms(r.duration_ms),at(r.submitted_ms)+' 入队','clock')}
    ${metric('累计设备秒',number(r.device_ms/1000,3),r.attempts+' 次尝试，含中断消耗','gpus')}
    ${metric('连续前缀',number(r.prefix_tokens)+'<small> / 45</small>',r.complete_shards+' / 4 目标齐备','data-layer',platform()?href('data-layer',{id}):'')}
    ${metric(r.kind==='token'?'交付词元':'交付任务',r.kind==='token'?r.tokens:Number(r.state==='completed'),names[r.quality],'factories')}</div>
    <div class="grid timeline-grid">${card('任务时间线',timeline(r),badge(r.state))}
    ${card('任务凭据',`<div class="pad">${facts([
      ['任务编号',r.id],['项目',scopeNames[r.project]],['入队时刻',at(r.submitted_ms)],
      ...(platform()?[['原始实例',r.original_group],['执行组',r.group||'无活动绑定']]:[]),
      ...(group ? [['空闲执行槽',group.free_slots+' / '+group.slot_limit]]:[]),
      ['任务结果',r.state==='completed'?'已交付':'未交付'],['质量',names[r.quality]]
    ])}${group?`<div class="actions">${group.members.map(n=>action('N'+n,'node','N'+n,'small-btn')).join('')}</div>`:''}
    ${platform()?`<div class="actions">${action('命令轨迹','journal',id,'as-link','audit')}${latest?action('核对最近回执','receipt',latest.idempotency_key,'as-link'):''}</div>`:''}</div>`)}</div>
    ${platform()?decisions(r):''}`;
}

export const views = {runs:tracking};
export const handlers = {
  turn:page=>go('runs',{...selection(),p:page}),
  'clear-filters':()=>{term='';go('runs');},
  'export-runs':()=>download('runs',{synthetic:true,scope:S.scope,revision:S.lab.revision,runs:visible()}),
};
export function change(el) {
  if (el.dataset.filter) go('runs',{...selection(),[el.dataset.filter]:el.value});
}
export function input(el) {
  if (el.id==='run-search') {
    term=el.value;
    S.query.delete('p');
    history.replaceState(null,'',href('runs',selection()));
    $('#run-body').innerHTML=listBody(1);
  }
}
