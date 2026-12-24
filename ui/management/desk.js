import {consumption} from './cell_trace.js';
import {esc, num, ms, time, label, badge, bar, heading, section, table, jump, option, keyed, tiles, metric} from './format.js';
import {cli, command} from './setup.js';

const stateNames={queued:'排队',running:'运行中',succeeded:'成功',failed:'失败',cancelled:'取消'};
const actions={deploy:'部署实例',retire:'撤下实例',stage:'准备模型',drain:'排空节点',restore:'恢复节点',quota:'调整项目配额'};
const decisions={pending:'待审批',approved:'已批准',rejected:'已拒绝',withdrawn:'已撤回'};
const events={submit:'任务提交',start:'开始执行',first_token:'首词元',finish:'任务结束',propose:'提出变更',
  approve:'批准',reject:'拒绝',withdraw:'撤回'};
const verb=k=>['submit','start','first_token','finish'].includes(k)?'runs':'approvals';
const precise=t=>Number.isFinite(t)?time(t)+'.'+String(t%1000).padStart(3,'0'):'—';
const elapsed=(start,end)=>start && end?ms(end-start):'—';
const link=(title,path)=>jump(title,path,'btn');
const download=(id,title)=>`<button type="button" data-desk="${id}">${esc(title)}</button>`;
const empty=(text='当前窗口没有相关记录')=>`<div class="empty">${esc(text)}。${jump('接入运营记录','sources/operations')}</div>`;
const opts=(items,selected)=>items.map(x=>option(x,x,selected)).join('');
let current, form={}, filter='', kind='', project='', logType='', owner, reselect=false;
export function clearDesk() {
  current=null;
  owner=null;
  reselect=false;
  form={};
  filter=kind=project=logType='';
}

function source(s) {
  const info=s.operations;
  const d=info?.data;
  if(!d) return `<div class="strip">${badge(label(info?.reason||info?.state))}<b>运营记录尚不可用</b>
    <span>请接收已授权的任务、项目与审核记录。</span>${jump('核对来源','sources/operations')}</div>`;
  const live=info.state==='current';
  return `<div class="strip">${badge(live?'最新窗口':'历史窗口',live?'ok':'info')}<b>${d.issuer} · 修订 ${d.revision}</b>
    <span>${time(d.window_start_ms)} 至 ${time(d.observed_at_ms)}</span>
    ${jump('核对来源','sources/operations')}</div>`;
}

export function recordHelp() {
  return section('接入运营记录',`<div class="prose">
    <p>请由已授权的管理系统导出同一集群、共享域和代次内的公开代号与计数。仅交付本机操作员有权查看的范围，不要上传凭据、请求文本、模型输出或内部端点。</p>
    ${command('导出空白结构',cli+' records --cluster cluster.json --output records.json',
      '由来源填写发布方、修订号、观察窗与各类记录。每次修订必须递增。缺失的可选数值保留 null。')}
    ${command('核对记录',cli+' records --cluster cluster.json --input records.json',
      '只读检查任务归属、交付数量、审批人与时序。核对完成后再接收。')}
    ${command('接收已核实的快照',cli+' ingest --cluster cluster.json --observations obs --input records.json',
      '接收后刷新页面，过期的窗口只用于历史复核。详见 docs/CLUSTER_MANAGEMENT.md。')}
  </div>`,download('blank','下载空白结构'));
}

function runState(r,live) {
  const active=['queued','running'].includes(r.state);
  return badge((!live&&active?'当时':'')+stateNames[r.state],
    r.state==='succeeded'?'ok':r.state==='failed'?'bad':active&&live?'info':'');
}

function timeline(r,d) {
  const start=r.submitted_ms, end=r.finished_ms??d.observed_at_ms;
  const range=Math.max(1,end-start);
  const steps=[['提交',start],['启动',r.started_ms],['首词元',r.first_token_ms],
    [r.finished_ms?'结束':'采集',end]].filter(([,t])=>t!=null);
  const colors=['#9a4260','#246eac','#11796f','#455b77'];
  const x=t=>10+(t-start)/range*980;
  const graphics=steps.map(([name,t],i)=>{
    const prev=i?steps[i-1][1]:t;
    return `<rect x="${x(prev)}" y="12" width="${x(t)-x(prev)}" height="8" fill="${colors[i-1]||colors[0]}"/>
      <circle cx="${x(t)}" cy="16" r="7" fill="${colors[i]}" stroke="white" stroke-width="2">
      <title>${name} · ${precise(t)}</title></circle>`;
  }).join('');
  const chart=`<div class="run-line"><svg viewBox="0 0 1000 32" role="img" aria-label="已上报的任务时间线">
    ${graphics}</svg><div>${steps.map(([name,t])=>`<span>${name}<b>+${ms(t-start)}</b></span>`).join('')}</div></div>`;
  return section('任务时间线 · '+r.id,chart+table(['节点','时刻','距提交'],steps.map(([name,t])=>[name,precise(t),ms(t-start)])),
    r.instance?jump('查看部署','deployments/'+r.instance):badge('未绑定实例'),
    '横轴按实际时间缩放，只标出已知节点。提交至首词元包括排队，和引擎内的 TTFT 分开核对。','run-detail');
}

function chooseProject(d,id) {
  project=id;
  owner=id?[d?.issuer,keyed(d?.projects||[],id)?.tenant]:null;
  reselect=Boolean(id && !owner[1]);
}
function taskRows(d) {
  if(reselect) return [];
  return (d?.runs||[]).filter(r=>(!kind||r.kind===kind)&&(!project||r.project===project)&&
    [r.id,r.project,r.model,r.instance,stateNames[r.state]].some(t=>t?.toLowerCase().includes(filter.toLowerCase())));
}

function runList(s) {
  const d=s.operations?.data, rows=taskRows(d);
  if(reselect) return '<div class="notice">项目归属发生变化或暂不可见。请重新选择。</div>';
  if(!rows.length) return empty('当前筛选没有可见的任务');
  return table(['任务','工厂','项目','窗口状态','实例','排队','提交至首词元','输出','交付','合格'],rows.map(r=>[
    jump(r.id,'runs/'+r.id),r.kind==='token'?'Token':'Agent',jump(r.project,'tenants/'+r.project),
    runState(r,s.operations.state==='current'),r.instance?jump(r.instance,'deployments/'+r.instance):'—',
    elapsed(r.submitted_ms,r.started_ms),elapsed(r.submitted_ms,r.first_token_ms),
    num(r.output_tokens),num(r.delivered_tokens),num(r.qualified_tokens)]));
}

function runs(s,id) {
  const d=s.operations?.data;
  const r=d&&keyed(d.runs,id);
  const byProject=id.startsWith('project/')&&d&&keyed(d.projects,id.slice(8));
  if(project && (owner?.[0]!==d?.issuer || owner?.[1]!==keyed(d?.projects||[],project)?.tenant)) reselect=true;
  const counts=key=>d?d.runs.filter(t=>t.state===key).length:null;
  return heading('任务追踪','从真实任务追溯项目、实例、执行时刻和交付。',link('调度分析','scheduling'))+
    source(s)+(d?tiles(metric('提交任务',num(d.runs.length),'项','按窗口内的提交归属','runs'),
    metric('排队',num(counts('queued')),'项','采集时状态','clock'),
    metric('成功',num(counts('succeeded')),'项','交付另行核对','check'),
    metric('失败',num(counts('failed')),'项','取消 '+num(counts('cancelled'))+' 项','monitor')):'')+
    (r?timeline(r,d)+section('任务归属与产出',
      table(['项目','模型','状态','输入','输出','已交付','已合格'],[[jump(r.project,'tenants/'+r.project),
        r.model?jump(r.model,'models/'+r.model):'—',runState(r,s.operations.state==='current'),
        ...['input_tokens','output_tokens','delivered_tokens','qualified_tokens'].map(k=>num(r[k]))]]),
      jump('回看事件','audit/runs/'+r.id)):'')+
    (id&&!r&&!byProject?'<div class="notice">所选任务或项目不在本次授权窗口内。</div>':'')+
    consumption(s,r)+section('窗口任务',`<div class="desk-filters">
      <input id="task-search" autocomplete="off" placeholder="任务、状态、模型或实例" aria-label="搜索任务" value="${esc(filter)}" maxlength="64">
      <select id="task-kind" aria-label="工厂类型">${option('','全部工厂',kind)}${option('token','Token',kind)}${option('agent','Agent',kind)}</select>
      <select id="task-project" aria-label="项目">${reselect?'<option disabled selected>重新选择项目</option>':''}${option('','全部项目',reselect?null:project)}${opts(d?.projects.map(p=>p.id)||[],reselect?null:project)}</select>
      <button type="button" id="clear-task">清除筛选</button></div>
      <div id="run-list">${runList(s)}</div>`,d?(reselect?'':download('runs','导出筛选结果')):link('接入记录','sources/operations'),
      '未提供客户确认和质量结果的记录保留空值。筛选只改变本页的展示。')+(!d?recordHelp():'');
}

function field(key,title,type='text') {
  const extra=type==='number'?'min="0" max="65535" step="1"':'maxlength="64" pattern="[A-Za-z0-9][A-Za-z0-9_.\\-]{0,63}"';
  return `<label>${title}<input id="desk-${key}" name="${key}" type="${type}" required ${extra}
    autocomplete="off" value="${esc(form[key]??'')}"></label>`;
}
const select=(key,name,values)=>`<label>${name}<select id="desk-${key}" name="${key}" required>${values}</select></label>`;
function proposal(title,fields,category,button) {
  return section(title,`<form id="desk-form" data-category="${category}" class="prose">
    <div class="fields">${fields}</div>
    <div class="actions"><button class="btn primary" type="submit">${button}</button>
    <output id="desk-result" role="status"></output></div></form>`,badge('本地草稿','info'),
    '仅下载交给授权系统复核的申请。不会创建账户、代为批准、占用资源或修改集群。');
}

function tenants(s,id) {
  const d=s.operations?.data;
  const rows=(d?.projects||[]).map(p=>{
    const scoped=d.runs.filter(r=>r.project===p.id);
    const engines=new Set(scoped.filter(r=>r.instance).map(r=>r.instance));
    const pending=d.proposals.filter(a=>a.project===p.id&&a.decision==='pending'&&a.expires_ms>d.observed_at_ms).length;
    return [jump(p.id,'tenants/'+p.id),p.tenant,num(p.gpu_quota),num(engines.size),
      jump(num(scoped.length)+' 项','runs/project/'+p.id),num(pending)];
  });
  const p=d&&keyed(d.projects,id);
  const list=d?.tenants.map(t=>[t.id,num(d.projects.filter(p=>p.tenant===t.id).length)])||[];
  const detail=p?section(p.id+' · 任务与实例',table(['任务','工厂','模型','实例','状态'],
    d.runs.filter(r=>r.project===p.id).map(r=>[jump(r.id,'runs/'+r.id),r.kind,r.model||'—',
      r.instance?jump(r.instance,'deployments/'+r.instance):'—',runState(r,s.operations.state==='current')])),
    jump('查看项目任务','runs/project/'+p.id),'','project-detail'):'';
  return heading('租户与项目','核对项目归属、GPU 配额和窗口内实际出现的任务。',link('会话与权限','session'))+source(s)+
    section('项目清单',rows.length?table(['项目','租户','GPU 配额','涉及实例','窗口任务','采集时待审批'],rows):empty(),
      jump('查看用量','analytics'),'一个实例可服务多个项目，涉及实例数不能折算为项目独占卡数。')+
    detail+section('租户清单',list.length?table(['租户','项目数'],list):empty(),badge(d?num(d.tenants.length)+' 个租户':'未接入'))+
    proposal('登记项目或调整配额',field('tenant','租户代号')+field('project','项目代号')+field('quota','申请 GPU 配额','number'),
      'project','下载项目申请')+(!d?recordHelp():'');
}

function targets(plan,action) {
  const items=['drain','restore'].includes(action)?plan.nodes:action==='stage'?plan.models:plan.instances;
  return items.map(i=>i.id);
}

function approvals(s,id) {
  const d=s.operations?.data;
  const selected=d&&keyed(d.proposals,id);
  const pending=p=>p.decision==='pending' && p.expires_ms>d.observed_at_ms;
  const rows=(d?.proposals||[]).map(p=>[
    jump(p.id,'approvals/'+p.id),p.project,actions[p.action],p.target,p.requested_by,
    badge(p.decision==='pending'&&!pending(p)?'已到期':decisions[p.decision],pending(p)?'warn':''),
    precise(p.expires_ms)]);
  const action=form.action||'drain';
  const detail=selected?section('提议复核 · '+id,table(['对象','提交时刻','审批或撤回人','处理时刻'],
    [[selected.target,precise(selected.submitted_ms),selected.reviewed_by||'—',precise(selected.reviewed_ms)]]),
    jump('核对审计事件','audit/approvals/'+id),'快照中的批准结果仅供查询，不能用作本次命令凭据。','proposal-detail'):'';
  const latest=selected&&pending(selected)&&s.operations.state==='current'&&selected.expires_ms>s.now_ms;
  const actionsList=Object.entries(actions).filter(([key])=>key!=='quota'&&targets(s.plan,key).length);
  const review=latest?proposal('记录复核意见',select('opinion','复核建议',
    [['check','补充证据'],['decline','建议拒绝'],['consider','建议通过']].map(([v,n])=>option(v,n,form.opinion)).join(''))+
    field('reference','独立证据代号'),'opinion','下载复核意见'):'';
  const submit=proposal('准备变更提议',select('action','申请动作',actionsList.map(([v,n])=>option(v,n,action)).join(''))+
    select('target','对象',opts(targets(s.plan,action),form.target))+
    (d?.projects.length?select('project','项目',opts(d.projects.map(p=>p.id),form.project)):field('project','申请项目代号')),
    'proposal','下载变更提议');
  return heading('审批与提议','区分本地建议、上游决定和真实执行。审批状态以采集时刻为准。',link('审计与回放','audit'))+
    source(s)+section('变更记录',rows.length?table(['提议','项目','变更','对象','申请人','采集时状态','截至'],rows):empty(),
      jump('申请项目配额','tenants'),'选择一条仍有效的待审批记录可导出本地复核意见。')+
    (id&&!selected?'<div class="notice">当前来源没有所选提议。</div>':'')+
    detail+(review||submit)+(!d?recordHelp():'');
}

function scope(id) {
  const [type,target,event,extra]=id.split('/');
  if (!target) return {event:id};
  if (extra || !['runs','approvals'].includes(type)) return {invalid:true};
  return {type,target,event};
}
function eventRows(d,id) {
  const {type,target,invalid}=scope(id);
  if(invalid) return [];
  return (d?.events||[]).filter(e=>target ? e.target===target && verb(e.action)===type
    : !logType||verb(e.action)===logType);
}
function eventPath(id,event) {
  const {type,target}=scope(id);
  return 'audit/'+(target?type+'/'+target+'/':'')+event;
}
function audit(s,id) {
  const d=s.operations?.data;
  const {type,target,event,invalid}=scope(id);
  const rows=eventRows(d,id);
  const chosen=keyed(rows,event);
  const pos=rows.findIndex(e=>e.id===event);
  const links=(pos>0?link('上一条',eventPath(id,rows[pos-1].id)):'')+
      (pos+1<rows.length?link('下一条',eventPath(id,rows[pos+1].id)):'');
  const replay=chosen?section('回看至 '+chosen.id,`<div class="prose">
    <div class="actions"><b>第 ${num(pos+1)} / ${num(rows.length)} 条</b>${links}</div>
    <label>回放位置<input id="event-position" type="range" min="0" max="${rows.length-1}" step="1" value="${pos}"></label>
    <p>${precise(chosen.at_ms)} · ${chosen.actor} · ${events[chosen.action]} · ${jump(chosen.target,verb(chosen.action)+'/'+chosen.target)}</p>
    </div>`+table(['已记录的同对象事件','时间','主体'],rows.slice(0,pos+1)
      .filter(x=>x.target===chosen.target&&verb(x.action)===verb(chosen.action)).map(x=>[events[x.action],precise(x.at_ms),x.actor])),
    badge('只读回看','info'),'按当前范围内的事件顺序展示。未上报的过程不补写，回看不会重发指令。','event-detail'):'';
  const selected=target?`${type==='runs'?'任务':'变更'} ${esc(target)}`:invalid?'对象未指定类别':'全部对象';
  return heading('审计与回放','按事件序列复核任务与变更。仅列出发布方实际提供的事件。',link('查看提议','approvals'))+
    source(s)+replay+section('审计事件',`<div class="desk-filters">
      <select id="event-kind" aria-label="事件类别">${option('','全部类型',type||logType)}${option('runs','任务',type||logType)}${option('approvals','变更',type||logType)}</select>
      ${badge(selected)} ${target?jump('取消对象筛选','audit'):''}</div>`+
    (rows.length?table(['事件','时间','活动','对象','主体'],rows.map(x=>[jump(x.id,eventPath(id,x.id)),
      precise(x.at_ms),events[x.action],jump(x.target,verb(x.action)+'/'+x.target),x.actor])):empty()),
    rows.length?download('events','导出事件'):link('接入记录','sources/operations'),
    '单击事件逐条回放。文件来源和角色核验由授权系统完成，此处不作签名或持久日志证明。')+
    (!d?recordHelp():'');
}

function remember(view) {
  return (s,id)=>{
    const doc=s.operations?.data;
    const changed=current?.view!==view || current?.id!==id;
    if(changed || current?.revision!==doc?.revision || current?.issuer!==doc?.issuer
        || current?.s.operations?.state!==s.operations?.state) {
      form={};
      if (current?.view!==view) {
        logType=filter=kind=project='';
        owner=null;
        reselect=false;
      }
      if(view===runs && changed && id.startsWith('project/')) chooseProject(doc,id.slice(8));
    }
    current={s,id,view,issuer:doc?.issuer,revision:doc?.revision};
    return view(s,id);
  };
}

export const desk={runs:remember(runs),approvals:remember(approvals),audit:remember(audit),tenants:remember(tenants)};

function envelope(s,type) {
  const {cluster,domain,generation}=s.plan;
  const d=s.operations?.data;
  return {schema:'tachy.console.'+type+'.v1',cluster,domain,generation,issuer:d?.issuer??null,
    revision:d?.revision??null,observed_at_ms:d?.observed_at_ms??null,execution_allowed:false};
}

export function initDesk(get,save) {
  const page=document.querySelector('#page');
  const list=()=>{document.querySelector('#run-list').innerHTML=runList(get());};
  const idOk=x=>/^[A-Za-z0-9][A-Za-z0-9_.-]{0,63}$/.test(x)&&!/^\d+\.\d+\.\d+\.\d+$/.test(x);
  page.addEventListener('input',event=>{
    const field=event.target;
    if(field.id==='task-search') { filter=field.value; list(); }
    if(field.closest('#desk-form')) {
      form[field.name]=field.value;
      document.querySelector('#desk-result').textContent='';
    }
  });
  page.addEventListener('change',event=>{
    const el=event.target,s=get();
    if (!s?.plan) return;
    if(el.id==='task-kind') {kind=el.value; list();}
    if(el.id==='task-project') {
      chooseProject(s.operations?.data,el.value);
      if(current.id.startsWith('project/')) location.hash=project?'runs/project/'+project:'runs';
      else page.innerHTML=desk.runs(s,current.id);
    }
    if(el.id==='desk-action') {
      document.querySelector('#desk-target').innerHTML=opts(targets(s.plan,el.value));
      delete form.target;
    }
    if(el.id==='event-kind') {
      logType=el.value;
      if(location.hash!=='#audit') location.hash='audit';
      else page.innerHTML=desk.audit(s,'');
    }
    if(el.id==='event-position') {
      const row=eventRows(s.operations?.data,current.id)[Number(el.value)];
      if(row) location.hash=eventPath(current.id,row.id);
    }
  });
  page.addEventListener('click',event=>{
    if(event.target.closest('#clear-task')) {
      filter=kind='';
      chooseProject(get()?.operations?.data,'');
      if(current.id.startsWith('project/')) location.hash='runs';
      else page.innerHTML=desk.runs(get(),current.id);
      return;
    }
    const btn=event.target.closest('[data-desk]'),s=get();
    if(!btn||!s?.plan) return;
    const type=btn.dataset.desk;
    const d=s.operations?.data;
    if(type==='blank') {
      const {cluster,domain,generation}=s.plan;
      save('records.json',{schema:'tachy.console.operations.v1',cluster,domain,generation,
        issuer:null,revision:null,window_start_ms:null,observed_at_ms:null,tenants:[],projects:[],runs:[],proposals:[],events:[]});
    } else if (d && (type==='events'||type==='runs')) {
      if(type==='runs' && reselect) return;
      const rows=type==='events'?eventRows(d,current.id):taskRows(d);
      save(type+'.json',{...envelope(s,'excerpt'),window_start_ms:d.window_start_ms,kind:type,rows});
    }
  });
  page.addEventListener('submit',e=>{
    if(e.target.id!=='desk-form') return;
    e.preventDefault();
    const s=get(),out=document.querySelector('#desk-result'),type=e.target.dataset.category;
    const data=Object.fromEntries(new FormData(e.target));
    const d=s?.operations?.data;
    if(!s?.plan||current?.revision!==d?.revision||!Object.values(data).every(idOk)) {
      out.textContent='请核对公开代号和当前修订。'; return;
    }
    if(type==='project') {
      data.quota=Number(data.quota);
      const prev=d?.projects.find(p=>p.id.toLowerCase()===data.project.toLowerCase());
      const known=d?.tenants.find(t=>t.id.toLowerCase()===data.tenant.toLowerCase());
      if((prev&&(prev.tenant!==data.tenant||prev.id!==data.project)) || (known&&known.id!==data.tenant)) {
        out.textContent='该项目已绑定其他租户或代号大小写不符。'; return;
      }
    }
    if(type==='opinion') {
      const p=d&&keyed(d.proposals,current.id);
      if(!p||p.decision!=='pending'||p.expires_ms<=Date.now()||s.operations.state!=='current'||Date.now()>d.observed_at_ms+s.ttl_ms) {
        out.textContent='记录已失效，请刷新复核。';return;
      }
      data.proposal=p.id;
    }
    save(type+'-request.json',{...envelope(s,'draft'),approved:false,kind:type,request:data});
    out.textContent='已下载本地草稿，尚未提交。';
  });
}
