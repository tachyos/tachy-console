// An operations view of the synthetic Host journal. The browser proposes
// actions only. The gateway and the pinned Rust replay own verification.
import {S, action, badge, card, command, download, esc, facts, head, href, icon,
  link, message, names, panel, platform, table} from './common.js';

import {packageBlocked,packageNotice,validPackage} from './packages.js';

const steps=['排空','重探测','制品核验','发布配置','灰度验证','启用'];
const phases={
  probed:['成员已核对',2],staged:['制品已核验',3],published:['配置已发布',4],
  canary:['灰度已通过',5],failed:['灰度未通过',4],active:['候选已启用',6],
  interrupted:['发布已中断',0],restored:['已回到基线',6],
};
const scheduled={
  ready:['预览排空','drain','先暂停目标组接单，查看受影响的任务。保留另一份完整副本提供服务。'],
  drained:['重新探测','reprobe','整组已排空。逐台核对成员、设备代次和所在 Cell，再准备制品。'],
  probed:['准备制品','stage','只读取内置的三字节测试模型，按来源、许可、撤回状态和摘要核验。'],
  staged:['发布 Profile','publish','绑定当前成员清单，核对推理计划、后端和运行配置。发布配置后仍暂停接单。'],
  published:['运行灰度','canary','在隔离算例上验证逐项计算。也可以故意改变一个输出，观察启用怎样被阻断。'],
  canary:['预览启用 v2','activate','已通过四条独立预期。确认时重新验证候选并为全组分配新代次。'],
  failed:['中止本次发布','abort','有一条输出与预期不同，不能启用。中止后目标仍排空，可从重新探测再做一次。'],
  active:['回退至 v1','revert','新任务可以使用该组。回退前核对受影响的任务，恢复基线也会重新验证并换代。'],
  interrupted:['核验并回退','revert','原组已经核销。重新检查基线后整组换代恢复，原尝试不会再次交付。'],
};
const vectors=[
  [[0],[1]], [[1,2,3],[4,11,17]], [[3,0,4,1],[10,11,14,17]], [[9,9,2,0,5],[28,56,35,8,17]]
];
const artifact='sha256:ec60cda5305c3c975fca0266faa85c1a329f72c6c3a2fab0f61c7814839b09cf';
const entryAction={probed:'reprobe',staged:'stage',published:'publish',failed:'bad_canary',
  canary:'canary',active:'activate',restored:'revert'};
const targets=['reprobe','stage','publish','canary','bad_canary','activate','abort','revert'];
export const releaseAction=a=>targets.includes(a);
export const stageName=r=>phases[r?.phase]?.[0] || '尚未开始';
export const hasLocalPlan=()=>S.page==='deployments' && S.query.get('view')==='local';
export function deploymentNav() {
  const tab=(label,local)=>`<a href="${href('deployments',local?{view:'local'}:{})}"
    ${hasLocalPlan()===local?'aria-current="page"':''}>${label}</a>`;
  return `<nav class="release-nav" aria-label="部署来源">${tab('集群演练',false)}${tab('本机计划',true)}</nav>`;
}
const checkDigest=(d,exists)=>exists?typeof d==='string' && /^sha256:[0-9a-f]{64}$/.test(d):d==='';
const completed=r=>['canary','active','failed','restored'].includes(r?.phase);
const canAbort=r=>['probed','staged','published','canary','failed'].includes(r?.phase);
const digestLabel=d=>d?'…'+d.slice(-12):'尚无记录';
const matches=(a,b)=>Array.isArray(a) && a.length===b.length && a.every((x,i)=>x===b[i]);

// Do not render any actions from a partial, cross-scope or inconsistent
// deployment. Expected vectors are independent of the running calculator.
export function validRelease(lab,historical=false) {
  if (!validPackage(lab,historical)) return false;
  if (!('rollout' in lab)) return true;
  const r=lab.rollout;
  if (!r || lab.scope!=='platform' || typeof r.phase!=='string' || !Object.hasOwn(phases,r.phase) ||
      Object.keys(r).length!==13 || !Array.isArray(lab.events) ||
      !Number.isSafeInteger(r.since) || r.since<2 || r.since>lab.revision ||
      !Array.isArray(r.outputs) || !Array.isArray(lab.groups) || !Array.isArray(lab.nodes)) return false;
  const g=lab.groups.find(x=>x.id===r.group);
  const serving=['active','restored'].includes(r.phase);
  const proof=!['probed','interrupted'].includes(r.phase);
  if (!g || !Array.isArray(g.members) || !matches(r.members,g.members) || !g.members.length ||
      !/^G[1-4]$/.test(g.id) || r.cell!==g.cell || r.generation!==g.generation ||
      !Number.isSafeInteger(g.generation) || g.generation<1 || g.generation>lab.revision ||
      g.ready!==serving || (serving && (r.since!==g.generation || g.state!=='ready')) ||
      (canAbort(r) && (g.state!=='drained' || g.generation>=r.since)) ||
      (r.phase==='restored' && r.since!==lab.revision) ||
      (r.phase==='interrupted' && !['fenced','drained'].includes(g.state)) ||
      !/^[0-9a-f]{64}$/.test(r.manifest) || r.artifact_digest!==(proof?artifact:'') ||
      !checkDigest(r.profile_digest,proof && r.phase!=='staged') ||
      r.variant!==(r.phase==='restored'?'v1':'v2')) return false;
  const list=g.members.map(n=>lab.nodes.find(m=>m.node===n));
  if (new Set(g.members).size!==list.length || list.some(n=>!n || !Number.isSafeInteger(n.generation) ||
      (serving && (n.state!=='ready' || n.generation!==r.since))) ||
      Math.max(...list.map(n=>n.generation))!==g.generation) return false;
  if (lab.revision-r.since<50) {
    const e=lab.events[lab.revision-r.since];
    if (!e || e.revision!==r.since || e.after_layout!==lab.layout) return false;
    if (r.phase==='interrupted') {
      if (e.action==='pkg_revoke') {
        if (lab.package?.status!=='revoked' || lab.package.since!==r.since || e.target!=='window-1') return false;
      } else if (!['drain','fail'].includes(e.action) || !g.members.some(n=>e.target==='N'+n)) return false;
    } else if (e.action!==entryAction[r.phase] || e.target!==r.group) return false;
  }
  if (!completed(r)) return r.canary_cases===0 && r.canary_passed===0 && !r.outputs.length;
  return r.canary_cases===vectors.length && r.outputs.length===vectors.length &&
    r.canary_passed===(r.phase==='failed'?3:4) &&
    r.outputs.every((row,i)=>matches(row,i===2 && r.phase==='failed'?[10,11,14,18]:vectors[i][1]));
}

export function releaseHistory(r) {
  if (!r) return '';
  return `<div class="release-summary"><b>${esc(r.group)} · ${esc(stageName(r))}</b>
    <span>${r.variant} · ${completed(r)?'灰度 '+r.canary_passed+' / '+r.canary_cases:'暂无灰度结果'}</span>
    <span>成员清单 ${digestLabel(r.manifest)}</span>
    ${r.profile_digest?`<span>配置 ${digestLabel(r.profile_digest)}</span>`:''}</div>`;
}

export function releaseLink(g,short=false) {
  const r=S.lab?.rollout;
  if (!platform() || !r || r.group!==g.id) return '';
  return link(short ? (r.phase==='active'?'配置 v2':stageName(r)) : '查看发布 · '+stageName(r),
    'deployments',{group:g.id},'release-link','arrow');
}

function groups(selected,r) {
  return `<div class="release-groups">${S.lab.groups.map(g=>{
    const current=g.id===selected.id;
    const serving=g.ready? (r?.phase==='active' && r.group===g.id?'v2':'v1') : '';
    const info=serving?serving+' · '+g.free_slots+' / '+g.slot_limit+' 槽空闲':
      g.pending_gpus?g.pending_gpus+' 卡待核销':'暂停接单';
    const locked=r && r.phase!=='restored' && !current;
    const target=locked?href('runs',{group:g.id,state:'active'}):href('deployments',{group:g.id});
    const title=locked?'查看关联任务':'选择发布目标';
    return `<a class="release-group ${current?'chosen':''}" href="${target}" title="${title}" ${current?'aria-current="true"':''}>
      <div class="between"><b>${esc(g.cell)} / ${esc(g.id)}</b>${badge(g.state)}</div>
      <div class="release-members">${g.members.map(n=>{
        const state=S.lab.nodes.find(m=>m.node===n)?.state;
        return `<span class="${esc(state)}" title="${esc(names[state]||'未知')}"><i></i>N${n}</span>`;
      }).join('')}</div>
      <div class="between"><span>第 ${g.generation} 代 · ${info}</span><span>${current?'目标组':locked?'看任务':'选择'}${icon('next',12)}</span></div></a>`;
  }).join('')}</div>`;
}

function rail(g,r) {
  if (r?.phase==='interrupted' || r?.phase==='restored') return '';
  const done=r?phases[r.phase][1]:(g.state==='drained'?1:0);
  return `<ol class="release-steps" aria-label="发布进度">${steps.map((name,i)=>{
    const failed=i===4 && r?.phase==='failed';
    const state=failed?'fault':i<done?'done':i===done?'now':'later';
    const label=failed?'未通过':i<done?'已完成':i===done?'当前步骤':'待执行';
    return `<li class="${state}" ${i===done?'aria-current="step"':''}><span>${i<done?icon('check',15):failed?'×':i+1}</span>
      <b>${name}</b><small>${label}</small></li>`;
  }).join('')}</ol>`;
}

function next(g,r) {
  const lab=S.lab;
  const missing=lab.nodes.filter(n=>n.state==='offline');
  const protection=lab.groups.filter(x=>x.id!==g.id && x.ready);
  const state=r?.phase==='restored'||!r?g.state:r.phase;
  const abort=canAbort(r)&&state!=='failed' ?command('中止发布','abort',g.id,'danger'):'';
  const wrap=(title,reason,buttons,tone='')=>`<div class="release-next ${tone}"><div><h3>${esc(title)}</h3>
    <p>${esc(reason)}</p></div><div class="actions">${buttons}</div></div>`;
  if (missing.length && state!=='failed') {
    return wrap(g.pending_gpus?'先核销目标组':'先恢复失联成员',
      `${lab.pending_gpus} 张卡仍在原账上。逐一确认失联节点的清理，核对组状态后继续。`,
      missing.map(n=>command('恢复 N'+n.node,'recover','N'+n.node)).join('')+abort,'warn');
  }
  if (packageBlocked() && !['interrupted','active','failed'].includes(state)) {
    const source=lab.package, gone=['revoked','purged'].includes(source.status);
    return wrap(gone?'本轮许可已撤回':'先核对制品来源',gone?
      '该演练库不能重新启用 v2。基线配置和历史记录保留。':
      '当前没有可用的已核验引用。请先完成接收、核验和发布，或处理缓存异常。',
      link('前往模型仓库','models',{},'btn primary','arrow')+abort,'warn');
  }
  if (!protection.length && !['interrupted','failed'].includes(state)) {
    const parked=lab.nodes.filter(n=>n.state==='drained' && (!g.members.includes(n.node) || !r));
    return wrap('需要另一个可接单副本',g.ready?'不能排空唯一在服务的组。先恢复其他组或选用有多份副本的布局。':
      '当前没有完整服务可接单。请先恢复已排空的节点，或选择有多份副本的布局。',
      parked.map(n=>command('恢复 N'+n.node,'recover','N'+n.node)).join('')+
      (lab.groups.length===1?action('切换布局','layout','','primary'):'')+abort,'warn');
  }
  if (!Object.hasOwn(scheduled,state)) return message('目标组状态不完整。请查看节点或重新读取快照。','warn');
  const [title,op,hint]=scheduled[state];
  const first='N'+g.members[0];
  const start=op==='drain';
  const inject=state==='published'?command('注入一次偏差','bad_canary',g.id):'';
  const label=start?title+' · '+first:title;
  const caution=state==='failed'||state==='interrupted';
  const heading=r?.phase==='restored'?'基线 v1 已恢复':r?.phase?stageName(r):'下一步 · '+title;
  return wrap(heading,hint,command(label,op,start?first:g.id,'primary','arrow')+inject+abort,
    caution?'warn':state==='active'||state==='canary'||r?.phase==='restored'?'good':'');
}

function trials(r) {
  if (!completed(r)) return '';
  const bad=r.phase==='failed';
  return card('灰度结果',`<div class="pad"><p>每项输入先乘 3 再加 1，输出最近两项之和。v1 重算前缀，v2 按增量计算。两版共用四条预期。</p>
    ${bad?message('第 3 条的最后一个值应为 17，故障注入后观测到 18。目标组仍然停发。','warn'):''}</div>`+
    table(['序列','输入','独立预期','实际输出','核对'],vectors.map(([input,expected],i)=>{
      const observed=r.outputs[i],ok=matches(observed,expected);
      return `<tr><td>${i+1}</td><td>${input.join(' · ')}</td><td>${expected.join(' · ')}</td>
        <td>${observed.map((value,j)=>value===expected[j]?value:`<mark>${value}</mark>`).join(' · ')}</td>
        <td>${badge(ok?'passed':'failed',undefined,ok?'一致':'有偏差')}</td></tr>`;
    }).join(''),'四条测试序列的预期与实算输出','release-vectors'),
    badge(bad?'failed':'passed',undefined,`${r.canary_passed} / ${r.canary_cases} 通过`),'release-results');
}

function evidence(r) {
  return card('本次发布凭据',`<div class="pad release-evidence">${facts([
    ['阶段',stageName(r)+' · 修订 '+r.since],['目标组',r.cell+' / '+r.group+' · 第 '+r.generation+' 代'],
    ['必需成员',r.members.map(x=>'N'+x).join('、')],['成员清单',r.manifest],
    ['制品摘要',r.artifact_digest||'无当前核验结果'],['配置摘要',r.profile_digest||'无当前核验结果']])}
    <p class="small muted">仅用于核对本机演练。内置样例、模拟签名引用和回执不授予外部访问权。</p></div>`,
    action('导出本次凭据','export-release','','as-link','download'));
}
function timeline() {
  const rows=S.lab.events.filter(e=>releaseAction(e.action)||['drain','fail','recover'].includes(e.action)).slice(0,6);
  if (!rows.length) return '';
  return card('近期变更',`<div class="release-log">${rows.map(e=>`<div><b>${esc(e.target)}</b>
      <span>${esc(e.reason)}</span>${action('修订 '+e.revision,'compare',e.revision,'as-link','history')}</div>`).join('')}</div>`,
      link('全部记录','audit',{},'text-link','arrow'));
}
export function exercise() {
  const r=S.lab?.rollout;
  const lab=S.lab;
  const header=head('部署与 Warp Profile','用一组逻辑节点验证运行配置。所有操作只修改本机演练记录。',deploymentNav()+link('推理实例布局','token',{view:'prepare',focus:'layout'},'btn','arrow'));
  if (!lab) return header+message('当前没有可核对的演练快照。可以另查本机计划。','warn');
  const fixed=r && r.phase!=='restored';
  const selected=lab.groups.find(x=>x.id===(fixed?r.group:S.query.get('group'))) ||
    lab.groups.find(x=>x.id===r?.group) || lab.groups.find(x=>x.state==='drained') || lab.groups[0];
  if (!selected) return header+message('当前没有可核对的节点组。','warn');
  const current=selected.id===r?.group?r:null;
  const title=current?.phase==='restored'?'基线配置 · v1':'滚动发布 · v1 → v2';
  return header+
    card('选择目标组',groups(selected,r),fixed?badge('pending','blue','本次目标已固定'):link('查看集群拓扑','overview',{},'text-link','arrow'))+
    card(title,`<div class="pad release-body"><p>${selected.id} · 滑动窗口样例 · ${selected.members.length} 台逻辑节点 · ${selected.members.length*8} 张逻辑卡</p>
      ${packageNotice()}${rail(selected,current)}${next(selected,current)}
      <div class="release-tools">${link('关联任务','runs',{group:selected.id},'text-link','runs')}
      ${link('查看工厂','factories',{},'text-link','factories')}
      ${action('样例说明','release-help','','as-link','link')}</div></div>`,
    badge('unknown','slate','无设备写入'))+
    trials(current)+(current?evidence(current):'')+timeline();
}
export const handlers={
  'release-help':()=>panel('发布演练说明',message('本机三字节算例。选择受控包后，只从获准缓存启用 v2。操作不向 Ollama 或 Spark 派发。')+
    facts([['模型参数','窗口 2 · 缩放 3 · 偏置 1'],['基线 v1','每一步重新计算整个前缀。'],
      ['候选 v2','使用相同参数，只增量处理新输入。'],['灰度','对照四组固定序列。注入偏差只改一处计算结果，保留原始预期。'],
      ['恢复','遇到失联先核销原组。重做和回退都不能恢复旧尝试的发布权。']])+
    link('查看命令与回执','audit',{},'text-link','arrow')),
  'export-release':()=>{
    if (!platform() || !S.lab?.rollout || !validRelease(S.lab)) return;
    download('release-'+S.lab.revision,{source:S.lab.source,synthetic:true,scope:'platform',
      execution_allowed:false,resource_lease:false,revision:S.lab.revision,rollout:S.lab.rollout});
  }
};
