import { $, $$, S, checkedServices, probeSummary, action, api, badge, card, clock, close, download, empty, esc, facts, go, head,
  icon, inScope, link, message, metric, ms, number, opts, panel, platform, rows, toast } from './common.js';
import {gates,localHistory} from './operations.js';
import {packageCard,packageNotice} from './packages.js';
import {deploymentNav,exercise,hasLocalPlan} from './release.js';
import {table} from './common.js';

const localDraft=()=>({
  draft_id:'draft-small-model-001',tenant_id:'tenant-a',author:'human:operator',
  instruction_refs:['doc:deployment-runbook:v1'], data_spec_refs:['spec:token-input:v1'],
  model_artifact_ref:'catalog:model-small:v3',target_nodes:['m6-local'],
  requested_profile:'profile:small-model:bf16',policy_revision:'policy-17',
  idempotency_key:'idem:draft-small-model-001',expires_at_ms:4102444800000,
});
const profiles = {
  local:{name:'本机小模型',node:'m6-local',model:'qwen2.5:0.5b',backend:'Ollama',profile:'profile:small-model:bf16'},
  spark:{name:'Spark 推理预览',node:'spark',model:'Agent Small',backend:'TensorRT-LLM',profile:'profile:spark-tensorrt:bf16'},
};
const stringify = x => JSON.stringify(x,null,2);
const defaultPrompt='用两句话说明，为什么一台机器失联会让整个模型副本暂停接单？';
let prompt=defaultPrompt;
let pull=null;
let selected='local';
let submitting=null;
let draftVersion=0;
let serviceFilter='';

export function clear() {
  S.draft=S.placement=S.generated=S.validation=null;
  serviceFilter='';
  prompt=defaultPrompt;
  selected='local';
  pull=null;
  submitting=null;
  ++draftVersion;
}
// Invalidate visible probe results without re-rendering a focused filter or form.
export function expireProbes() {
  for (const el of $$('.service-line small,[data-service-state]')) el.textContent='未核实';
  for (const el of $$('.service-line .status-dot')) el.classList.replace('good','bad');
  for (const el of $$('#services-table [data-service=console] .badge,[data-probe-model] .badge')) {
    el.className='badge amber';
    el.textContent='未核实';
  }
  if ($('#probe-count')) $('#probe-count').textContent='—';
}
function demoServices() {
  return checkedServices(S.local).map(service => {
    if (service.id!=='console') return {...service,state:'not_probed'};
    return S.local.checks?.console?.mode==='demo' ? service : {...service,state:'unknown'};
  });
}
const serviceStatus = s => s.state==='not_probed'?'未探测':s.state==='ready'?'可达':'未核实';
function localMetrics() {
  const live=S.local;
  const api=demoServices().find(s=>s.id==='console');
  const status=api && probeSummary(live).code==='current' ? serviceStatus(api) : '—';
  const host=live.host_memory_bytes;
  const logs=live.history || [];
  return `<div class="metrics">
    ${metric('Console 演示 API',`<span id="probe-count">${status}</span>`,'本机 7311 · 只读核对','monitor')}
    ${metric('本机内存',host?number(host/2**30,1)+'<small> GiB</small>':'—','系统容量，不代表可用显存','gpus')}
    ${metric('模型回执',logs.length,'本进程最近 100 次成功调用','models','#studio')}
    ${metric('最近调用耗时',ms(logs[0]?.elapsed_ms),'请求完整耗时，不代表首词延迟','clock','#studio')}</div>`;
}
function serviceRows(term='') {
  const list=demoServices().filter(s=>(s.name+' '+s.role+' '+s.port).toLowerCase().includes(term.toLowerCase()));
  return list.length ? table(['服务','职责','标准端口','状态','演示范围',''], list.map(s=>`<tr data-service="${esc(s.id)}">
    <td><b>${esc(s.name)}</b></td><td>${esc(s.role)}</td><td>${s.port}</td>
    <td>${s.state==='ready'?badge('online','green','可达'):badge('unknown',s.id==='console'?'amber':'slate',serviceStatus(s))}</td>
    <td>${s.id==='console'?'只读核对':'接口说明'}</td><td>${action('查看详情','service',s.id,'as-link')}</td></tr>`).join('')):empty('没有匹配的控制服务');
}
function service(id) {
  const s=demoServices().find(x=>x.id===id);
  const record=S.local.checks?.[id] || {};
  const local=id==='console';
  const extra=local?[['读取时间',clock(S.local.as_of,true)]]:[];
  panel(s.name,facts([['服务标识',record.service],['端口',s.port],['职责',s.role],
    ['状态',serviceStatus(s)],...extra])+
    message(local?'仅核对本机 Console 演示 API。设备授权和生产执行保持关闭。':
      '演示模式仅列出职责和标准端口。请切换到集群管理查看本机控制服务状态。'));
  if (local) $('#panel .facts>div:nth-child(4) dd').setAttribute('data-service-state','');
}
function hostProbes() {
  const reports=S.local.process_reports;
  const title='独立节点进程演练';
  if (!reports || reports.status==='absent') return card(title,
    empty('当前未加载本机进程报告','可以通过独立的 Host 演练工具生成记录。页面的逻辑节点数量不代表正在运行的进程。'));
  if (reports.status!=='recorded' || !reports.items?.length)
    return card(title,message('节点进程报告不完整，未展示任何可用性结论。','warn'));
  return card(title,table(['节点','观测窗口','请求 / 成员应答','最慢心跳','进程 RSS 峰值','交换增长','进程回收','最终积压','核对'],
    reports.items.map(r=>`<tr><td><b>${r.nodes} 节点</b></td><td>${r.steady_seconds?r.steady_seconds+' 秒':'短测'}</td>
      <td>${r.completed} / ${r.request_replies}</td><td>${ms(r.heartbeat_max_ms)}</td>
      <td>${r.peak_node_rss_kib?number(r.peak_node_rss_kib/1024,2)+' MiB':'—'}</td>
      <td>${number(r.swap_growth_mib,2)} MiB</td><td>${r.reaped} / ${r.started}</td><td>${number(r.backlog)}</td>
      <td>${action(r.status==='pass'?'查看记录':r.status==='fail'?'未通过':'未测','probe',r.nodes,'as-link')}</td></tr>`).join(''))+
    '<p class="footnote">本机实测的进程通信，负载为合成请求。各档按顺序运行并回收，未运行 Docker、跨机网络、设备推理或性能对比。</p>',
    '<span class="muted small">只读报告 · 独立于集群演练</span>');
}
function probe(n) {
  const r=S.local.process_reports?.items.find(item=>String(item.nodes)===n);
  if (!r) return;
  panel(n+' 节点 · 进程报告',facts([['观测结束',clock(Date.parse(r.ended_utc),true)],['持续时间',r.steady_seconds?r.steady_seconds+' 秒':'短测'],
    ['请求 / 成员应答',r.completed+' / '+r.request_replies],['心跳样本',number(r.heartbeat_samples)],
    ['最慢应答',ms(r.heartbeat_max_ms)],['发送时刻最大偏差',ms(r.max_tick_lag_ms)],
    ['内存压力',r.memory_pressure==='normal'?'正常':r.memory_pressure||'未知'],
    ['单进程 RSS 采样峰值',number(r.peak_node_rss_kib)+' KiB'],['交换增长',number(r.swap_growth_mib,2)+' MiB'],
    ['子进程 CPU 合计',number(r.worker_cpu_pct_one_core,2)+'% · 以单核计'],['最终积压',number(r.backlog)],
    ['进程回收',r.reaped+' / '+r.started]])+
    message('本机子进程使用管道通信，首组执行中途有序退出并换代恢复。没有分配真实加速卡，报告不决定调度资格。'));
}
function monitor() {
  if (!S.local) return head('监控中心','','',false) + empty('无法读取本机演示投影','请核对演示服务。',action('重新读取','refresh'));
  return head('监控中心','本机演示投影。仅核对演示 API、本机 Ollama 和主机内存。Loom、Warp 和 Infer 仅列出接口信息。',
    action('导出服务摘要','export-health','','','download'),false) + localMetrics() +
    '<div class="grid monitor-sources">'+
    card('控制服务',`<div id="services-table">${serviceRows(serviceFilter)}</div>`,
      `<input id="service-filter" type="search" value="${esc(serviceFilter)}" placeholder="搜索服务或端口" aria-label="筛选服务">`)+
    card('节点与登记快照',`<div class="local-nodes">${S.local.nodes.map(n=>`<div><div class="between">
      <h3>${esc(n.display_name)}</h3>${n.node_id==='spark'?badge(n.state):`<span data-probe-model>${probeSummary(S.local).code==='current' && S.local.checks?.ollama?.ok ?
        badge('online','green','模型可读'):badge('unknown','amber','未核实')}</span>`}</div>
      ${facts([['设备',n.device],['节点纪元',n.epoch],['内存',n.node_id==='spark'?n.memory:'主机共享内存 · 设备实时占用未测'],
        ['观测',n.node_id==='spark'?n.observed_at:clock(S.local.as_of,true)],['执行条件',n.node_id==='spark'?n.occupancy:'仅可调用本机 Ollama']])}
      ${n.node_id==='spark'?action('预览放置限制','use-template','spark','as-link','arrow'):link('测试本机模型','studio',{},'text-link','arrow')}</div>`).join('')}</div>`,
      action('刷新快照','refresh','','as-link','refresh'))+
    '</div><div class="grid monitor-reports">'+
    card('模型调用记录',localHistory(),link('本机小模型','studio',{},'text-link','arrow'))+
    hostProbes()+'</div>'+
    card('生产预检',gates(),'<span class="muted small">演示 API · 生产执行关闭</span>');
}
function models() {
  const catalog=S.catalog;
  return head('模型仓库','签名样例在本机分段接收。Ollama 提供已安装模型摘要，外部来源只生成拉取预览。',
    (platform()?link('预览计算依赖','token',{view:'prepare',focus:'graph'},'btn','arrow'):'')+action('刷新目录','refresh','','','refresh'),false)+
    packageCard()+
    card('模型与权重',catalog?table(['模型','版本','可见性','摘要','目标','操作'],
      catalog.models.map((m,i)=>`<tr><td><b>${esc(m.name)}</b></td><td>${esc(m.revision)}</td>
      <td>${m.state==='observed'?badge('online','green','本机已观测'):badge('unknown','slate',i?'草稿':'未观测')}</td>
      <td><code class="short-digest" title="${esc(m.digest)}">${esc(m.digest||'未知')}</code></td>
      <td>${esc(m.targets.join(' · '))}</td><td>${action('查看详情','model',String(i),'as-link')}</td></tr>`).join('')):
      empty('模型目录未连接'),badge('unknown','slate','本机目录 · 只读'))+
    card('从受控仓库拉取模型',`<div class="grid two trial"><form id="pull-form">
      <label>受控来源<select id="model-source" name="source_id">${opts({huggingface:'Hugging Face Hub',modelscope:'ModelScope',custom:'已登记的自定义仓库'},pull?.request.source_id)}</select></label>
      <label>仓库标识<input id="model-repo" name="repo_id" maxlength="240" required value="${esc(pull?.request.repo_id||'Qwen/Qwen2.5-0.5B-Instruct')}"></label>
      <div class="form-row"><label>版本或分支<input name="revision" id="model-revision" required value="${esc(pull?.request.revision||'main')}"></label>
      <label>目标<select name="target" id="model-target">${opts({'m6-local':'M6 本机',spark:'Spark'},pull?.request.target_nodes[0])}</select></label></div>
      <button type="submit" class="btn primary" id="model-pull-preview">预览拉取计划</button></form>
      <div class="trial-result" id="model-pull-result" aria-live="polite">${pullResult()}</div></div>`,
      badge('pending','slate','不下载文件'))+
    card('运行镜像与本机包',catalog?table(['运行时','类型','登记状态'],catalog.images.map(x=>`<tr><td>${esc(x.id)}</td><td>${esc(x.kind)}</td><td>${x.state==='reference-only'?'参考定义':'未激活'}</td></tr>`).join('')):empty('暂无镜像目录'));
}
function model(index) {
  const m=S.catalog.models[Number(index)];
  panel(m.name,facts([['制品引用',m.id],['版本',m.revision],['观测摘要',m.digest||'未知'],['签名与许可证','未核验'],
    ['SBOM 与撤回状态','未核验'],['目标',m.targets.join(' · ')]])+message('摘要来自本机目录。没有获得生产部署许可。')+
    action('打开对应模板','use-template',index==='0'?'local':'spark','primary'));
}
function pullResult() {
  if (!pull) return '<h3>拉取前检查</h3><p>预览来源、版本和目标，检查是否进入允许的流程。此处外部仓库仅预览，不会下载或激活权重。</p>';
  return `<h3>${esc(pull.request.repo_id)} · ${esc(pull.request.revision)}</h3>
    <ol><li>固定不可变版本</li><li>获取签名清单</li><li>下载到租户隔离区</li>
    <li>校验摘要、签名、软件清单和许可证</li><li>核对后端与内存</li><li>提交制品引用待审批</li></ol>
    <p>以上为 ${pull.steps.length} 个计划步骤，未执行下载。</p>`;
}
function templates() {
  return head('推理模板','模板描述目标和约束。实际精度、上下文上限与后端状态需要独立证据。','',false)+
    `<div class="grid two">${Object.entries(profiles).map(([key,p])=>card(p.name,`<div class="pad">
      ${facts([['配置',p.profile],['模型',p.model],['后端',p.backend],['目标',p.node],['精度与上下文','配置意向，未实测'],
        ['状态复用','未提供兼容证明'],['回退条件','不自动降低隔离等级']])}
      ${action('在计划工作台打开','use-template',key,'primary','studio')}</div>`,
      badge('unknown','slate',key==='local'?'本机演示':'仅预览'))).join('')}</div>`+
    card('对照两种运行配置',`<div class="pad"><p>在合成集群中用相同的滑动窗口样例，比较全前缀计算与逐项增量计算的输出，验证回退。</p>${packageNotice()}</div>`,
      link('查看发布步骤','deployments',{},'text-link','arrow'))+
    card('Infer 后端目录',empty('演示模式不读取实际后端','模板仅描述部署意向。'));
}
function deployments() {
  if (!hasLocalPlan()) return exercise();
  return head('部署与 Warp Profile','本机计划只预览放置。当前草稿不会在集群演练中使用。',deploymentNav()+(platform()?link('推理实例布局','token',{view:'prepare',focus:'layout'},'btn','arrow'):''),false)+
    card('当前草稿进度',`<div class="flow steps">${[['计划校验',S.validation?'已核对':'未校验'],
      ['放置',S.placement?.decision==='candidate'?'候选':S.placement?'阻断':'未预览'],['制品','未暂存'],['灰度','未执行'],['审批','未授权'],['激活','关闭']]
      .map(([k,v])=>`<div><b>${k}</b><span>${v}</span></div>`).join('')}</div>`,link('打开工作台','studio',{},'text-link','arrow'))+
    card('运行配置',S.catalog?table(['Profile','版本','节点','Provider','操作'],S.catalog.profiles.map((p,i)=>
      `<tr><td>${esc(p.id)}</td><td>${esc(p.revision)}</td><td>${esc(p.node)}</td><td>${esc(p.provider)}</td>
        <td>${action('预览放置','use-template',i?'spark':'local','as-link')}</td></tr>`).join('')):empty('无法读取配置'))+
    card('激活前检查',gates());
}

function draftText(key) {
  const d=localDraft();
  if (key==='spark') Object.assign(d,{target_nodes:['spark'],requested_profile:profiles.spark.profile,
    model_artifact_ref:'catalog:model-agent-small:v1',draft_id:'draft-spark-preview',idempotency_key:'idem:spark-preview'});
  return stringify(d);
}
function useTemplate(key) {
  if (S.draft && S.draft!==draftText(selected)) {
    panel('替换当前草稿',message('新模板会替换尚未保存的本机草稿。','warn')+
      `<div class="actions">${action('保留原稿','close')+action('使用新模板','replace',key,'primary')}</div>`);
  } else replace(key);
}
function replace(key) {
  close();selected=key;S.draft=draftText(key);invalidate();go('studio');
}
function invalidate() {
  S.validation=S.placement=S.generated=null;draftVersion++;
}
function parse() {
  try { return JSON.parse(S.draft); }
  catch { throw new Error('JSON 格式错误，请检查引号、逗号与括号。'); }
}
function studioFeedback() {
  const p=S.placement,v=S.validation;
  return (v ? facts([['计划编号',v.plan_id],['目标',v.nodes.join('、')],['策略',v.policy_revision],
    ['资源租约','未签发']]) : '<p class="muted">等待计划校验。编辑后，旧的校验和放置结果自动失效。</p>')+
    (p?message(p.reason,p.decision==='candidate'?'success':'warn')+
      `<div class="tags">${p.evidence.map(x=>`<code>${esc(x)}</code>`).join('')}</div>`:'');
}
function generation() {
  const r=S.generated;
  if (!r) return '<p class="muted">回复仅在本页展示。调用不会创建 Loom 租约或部署模型。</p>';
  return `<div class="answer">${esc(r.response)}</div>
    ${facts([['模型',r.audit.model],['输出词元',r.audit.output_tokens],['整次耗时',ms(r.audit.elapsed_ms)],
      ['计划编号',r.audit.plan_id],['输出摘要',r.audit.output_digest],['审计编号',r.audit.audit_id]])}`;
}
function studio() {
  S.draft ??= draftText(selected);
  return head('计划工作台','编辑 PlanDraft，校验后可以预览放置。本机运行只调用白名单 Ollama 模型。',
    action('使用说明','manual','','','guide')+action('导出草稿','export-draft','','','download'),false)+
    `<div class="grid studio">
      <section class="card"><div class="card-head"><h2>PlanDraft</h2><div class="actions">
        ${action('本机模板','use-template','local','small-btn')+action('Spark 模板','use-template','spark','small-btn')}</div></div>
        <div class="pad"><textarea id="draft" aria-label="PlanDraft 文本" spellcheck="false" autocapitalize="off" autocomplete="off">${esc(S.draft)}</textarea>
        <div class="actions">${action('格式化','format','','as-link')}<div class="grow"></div>
          ${action('验证计划','validate')+action('预览放置','placement','','primary')}</div>
        <p id="validation" role="status" class="muted">${S.validation?'已通过只读校验。':''}</p></div></section>
      <div class="stack">${card('校验与放置',`<div class="pad" id="placement-result">${studioFeedback()}</div>`,
        link('查看部署阶段','deployments',{view:'local'},'text-link','arrow'))}
      ${card('运行本机小模型',`<div class="pad"><label>输入内容<textarea id="prompt" rows="3" maxlength="4000">${esc(prompt)}</textarea></label>
        <button class="btn primary" id="generate" data-do="generate" ${submitting?'disabled':''}>${icon('spark')}${submitting?'正在生成…':'验证并运行'}</button>
        <div id="generation" aria-live="polite">${generation()}</div></div>`,badge('unknown','slate','qwen2.5:0.5b'))}</div>
    </div>`;
}
async function validate(placement=false) {
  const id=draftVersion;
  const version=S.version;
  const label=$('#validation');
  label.textContent='正在核对 Console API…';
  try {
    const draft=parse();
    const answer=await api('/api/plan/validate',{draft});
    if (id!==draftVersion || !inScope(version) || !label.isConnected) return;
    S.validation=answer.plan;
    if (placement) {
      const decision=await api('/api/placement/preview',{draft});
      if (id!==draftVersion || !inScope(version) || !label.isConnected) return;
      S.placement=decision;
    }
    label.textContent='已通过只读计划校验。';
    $('#placement-result').innerHTML=studioFeedback();
    return draft;
  } catch (e) {
    if (id===draftVersion && inScope(version)) {
      S.validation=S.placement=null;
      label.textContent=e.message;
      $('#placement-result').innerHTML=message(e.message,'warn');
    }
  }
}
async function generate() {
  if (submitting) return;
  if (!prompt.trim()) throw new Error('请输入本机模型的提示内容。');
  const id=draftVersion;
  const original=prompt;
  const draft=await validate(true);
  if (!draft || id!==draftVersion || original!==prompt) return;
  if (S.placement.decision!=='candidate') throw new Error('此草稿没有本机候选，无法运行。');
  const request=Symbol();
  submitting=request;
  S.generated=null;
  $('#generation').textContent='正在等待本机 Ollama 返回…';
  try {
    const result=await api('/api/generate',{draft,prompt:original},125000);
    if (submitting!==request || id!==draftVersion || original!==prompt) return;
    if (result.audit?.plan_id!==S.validation?.plan_id || result.audit?.resource_lease!==false) throw new Error('收到的回执与当前计划不匹配。');
    S.generated=result;
    if ($('#generation')) $('#generation').innerHTML=generation();
    // A completed local call updates its own receipts. Avoid replacing an
    // editor or extending the lifetime of an unrelated simulation snapshot.
    const origin=S.local;
    if (S.page==='studio' && origin) {
      const receipt=await api('/api/runs').catch(()=>null);
      if (submitting===request && origin===S.local && receipt?.scope==='local-ollama-since-start' &&
          Array.isArray(receipt.runs) && receipt.runs.some(r=>r?.id===result.audit.id))
        origin.history=receipt.runs;
    }
    if (submitting===request && S.page!=='studio') await S.refresh(false,true);
  } catch (e) {
    if (submitting===request && id===draftVersion && original===prompt && $('#generation'))
      $('#generation').textContent=e.message;
  } finally {
    if (submitting===request) {
      submitting=null;
      const button=$('#generate');
      if (button) {button.disabled=false;button.innerHTML=icon('spark')+'验证并运行';}
    }
  }
}

export function assistant() {
  if (!platform()) return;
  panel('AI 助手',`<p>只向本机 qwen2.5:0.5b 发送下方问题和当前页面名称。回复仅供参考，不执行操作。</p>
    <form id="ask"><label>问题<textarea name="question" rows="4" maxlength="3000" required>如何理解这个页面的主要指标？</textarea></label>
    <button type="submit" class="btn primary">${icon('spark')}询问本机模型</button></form>
    <div id="reply" aria-live="polite"></div>`,'drawer');
}
export async function submit(form) {
  if (!['pull-form','ask'].includes(form.id)) return;
  const version=S.version;
  const data=new FormData(form);
  const button=$('[type=submit]',form);
  button.disabled=true;
  try {
    if (form.id==='ask') {
      const question=data.get('question').trim();
      if (!question) throw new Error('请输入问题。');
      $('#reply').textContent='等待本机模型…';
      const answer=await api('/api/generate',{draft:localDraft(),prompt:'页面为 '+$('#main h1')?.textContent+'。问题为 '+question},125000);
      if (inScope(version) && form.isConnected) $('#reply').innerHTML=`<div class="answer">${esc(answer.response)}</div>
        <p>${ms(answer.audit.elapsed_ms)} · ${number(answer.audit.output_tokens)} 个词元</p>`;
    } else {
      const result=await api('/api/model-pulls/preview',{source_id:data.get('source_id'),repo_id:data.get('repo_id'),
        revision:data.get('revision'),target_nodes:[data.get('target')]});
      if (!inScope(version) || !form.isConnected || stringify([...data])!==stringify([...new FormData(form)])) return;
      pull=result;$('#model-pull-result').innerHTML=pullResult();
    }
  } catch(e) {
    if (form.isConnected) $(form.id==='ask'?'#reply':'#model-pull-result').innerHTML=message(e.message,'warn');
  } finally {button.disabled=false;}
}
export const views={monitor,models,templates,studio,deployments};
export const handlers={
  'export-health':()=>download('local-health',{mode:'demo',as_of:S.local.as_of,services:demoServices(),probe_status:probeSummary(S.local).code,
    host_memory_bytes:S.local.host_memory_bytes,production_gates:S.checks?.gates,process_reports:S.local.process_reports}),
  service,model,probe,'use-template':useTemplate,replace,
  format:()=>{S.draft=stringify(parse());$('#draft').value=S.draft;},
  'export-draft':()=>download('draft',parse()),validate:()=>validate(),placement:()=>validate(true),generate,
  manual:()=>panel('计划工作台说明',`<ol><li>选择本机或 Spark 模板，编辑部署意向。目标为单个已知节点。</li>
    <li>验证草稿，取得 Console 只读计划编号。策略与资源字段必须完整，过期草稿会被拒绝。</li>
    <li>预览放置。外部占用未知或多个目标都不会进入候选。</li>
    <li>本机模板可以调用已安装的小模型。审批、租约和生产激活保持关闭。</li></ol>`),
};
export function input(el) {
  if (el.id==='service-filter') { serviceFilter=el.value; $('#services-table').innerHTML=serviceRows(serviceFilter); }
  if (el.id==='draft') {
    S.draft=el.value;invalidate();
    $('#validation').textContent='草稿已修改，等待重新验证。';
    $('#placement-result').innerHTML=studioFeedback();
    $('#generation').innerHTML=generation();
  }
  if (el.id==='prompt') {prompt=el.value;S.generated=null;$('#generation').innerHTML=generation();}
  if (el.form?.id==='pull-form') {pull=null;$('#model-pull-result').innerHTML=pullResult();}
}
