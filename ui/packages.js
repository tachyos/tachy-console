// Display metadata only. A content address is never a command or a permission.
import {S, action, badge, card, command, esc, facts, icon, link, message, pad} from './common.js';

const subject='a32f80f1091deaf482ea1c87da0b896c2a567a87226b2549141347acb0a0cf96';
const prefix='3ce3967d1dc1ef0b46ea0a89cddbd2aa83e49a5e52c30863ae690946fc1541dd';
const damaged='740795f87f6899e3a8548cf64574aacb015d045bdb4cc6e8da9baad7eea0c9a4';
const blank='e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855';
const model='sha256:ec60cda5305c3c975fca0266faa85c1a329f72c6c3a2fab0f61c7814839b09cf';
const summary={
  idle:['待接收',0,'从本机签名源分两段接收 410 字节，第一段结束后会停下，便于验证断点恢复。'],
  paused:['传输中断',1,'已保留前 192 字节。可正常续传，或仅改动最后一个字节，再检查能否发现差异。'],
  quarantine:['待核验',2,'两段已收齐，仍在隔离区。核对包摘要、测试签名、组件清单、许可和后端。'],
  invalid:['摘要不符',2,'隔离区中的包与预期不同，未签出引用。重新接收将从零开始。'],
  verified:['验包通过',3,'核验通过，暂未发布。人工确认时将重新读取并核验实际缓存。'],
  published:['引用已发布',4,'仅限本机演练的 v2 配置使用。可在部署页选择目标组、排空并逐步核对灰度。'],
  cancelled:['暂存已取消',0,'暂存已移除，操作记录仍可查询。重新接收将从零开始。'],
  revoked:['许可已撤回',0,'已阻断新使用。数据保留至确认清理，本轮不能再次启用 v2。'],
  purged:['缓存已清理',0,'已移除本机缓存记录，保留撤回和审计记录。需要重新演练时请另开独立库。']
};
const entry={paused:'start',quarantine:'resume',invalid:'verify',verified:'verify',published:'publish',
  cancelled:'cancel',revoked:'revoke',purged:'purge'};
const isEvent=e=>typeof e?.action==='string' && e.action.startsWith('pkg_');
const revoked=p=>['revoked','purged'].includes(p?.status);
const usable=p=>p?.status==='published' && p.intact===true;
const short=x=>x.slice(0,10)+'…'+x.slice(-6);
const tone=p=>p?.intact===false||p?.status==='invalid'?'red':revoked(p)?'amber':
  ['published','verified'].includes(p?.status)?'green':'blue';
const status=p=>p?.intact===false?'缓存异常':summary[p?.status??'idle'][0];

export function validPackage(lab,historical=false) {
  if (!Array.isArray(lab.events)) return false;
  const anchor=lab.events.find(isEvent);
  if (!Object.hasOwn(lab,'package')) return !anchor;
  const p=lab.package;
  if (!p || lab.scope!=='platform' || Object.keys(p).length!==(historical?10:11) ||
      (historical ? 'intact' in p : typeof p.intact!=='boolean') ||
      !Object.hasOwn(entry,p.status) || typeof p.status!=='string' ||
      !Number.isSafeInteger(p.since) || !Number.isSafeInteger(p.attempt) ||
      p.since>lab.revision || p.attempt>p.since || p.attempt<2 ||
      (p.attempt===p.since)!==(p.status==='paused') ||
      p.total!==410 || p.model_digest!==model || p.expected!==subject ||
      p.grant_epoch!==(revoked(p)?2:1) ||
      p.reference!==(p.status==='published'?'factory-lab/window-1@sha256:'+subject:'')) return false;
  const hash=p.observed;
  const observed=(p.received===0 && hash===blank && ['cancelled','purged'].includes(p.status)) ||
    (p.received===192 && hash===prefix && ['paused','revoked'].includes(p.status)) ||
    (p.received===410 && ((hash===subject && ['quarantine','verified','published','revoked'].includes(p.status)) ||
      (hash===damaged && ['quarantine','invalid','revoked'].includes(p.status))));
  if (!observed) return false;
  const phase=lab.rollout?.phase;
  if (phase && !['probed','restored'].includes(phase) && p.status!=='published' &&
      !(phase==='interrupted' && p.status==='revoked')) return false;
  if (lab.revision-p.attempt<50) {
    const e=lab.events[lab.revision-p.attempt];
    if (!e || e.revision!==p.attempt || e.action!=='pkg_start' || e.target!=='window-1') return false;
  }
  const op=p.status==='quarantine' && hash===damaged?'fault':entry[p.status];
  return anchor ? anchor.action==='pkg_'+op && anchor.revision===p.since && anchor.target==='window-1'
    : lab.revision-p.since>=50;
}

const cmd=(label,name,cls='')=>command(label,'pkg_'+name,'window-1',cls);
const release=label=>link(label,'deployments',{},'btn primary','arrow');
export function packageNotice() {
  const p=S.lab?.package;
  if (!p) return '';
  return `<div class="package-source">${badge('unknown',tone(p),status(p))}
    <span>本机受控包 · window-1 · 修订 ${p.since}</span>
    ${link('核对来源','models',{},'text-link','arrow')}</div>`;
}
export function packageHistory(p) {
  return p?`<div class="pad package-history"><b>受控包 · ${status(p)}</b><small>${p.received} / 410 字节 · 第 ${p.attempt} 版开始接收</small>
    <small>当时的缓存摘要　${p.received?short(p.observed):'无缓存'}</small></div>`:'';
}
export function packageBlocked() {
  return !!S.lab?.package && !usable(S.lab.package);
}
function next(p,stage) {
  const active=!!S.lab.rollout && S.lab.rollout.phase!=='restored';
  const blocked=active && ['idle','invalid','cancelled','revoked'].includes(stage);
  if (blocked) return ['先处理原发布','先中止候选，或在原组核销完成后回退到 v1。',release('核对原发布')];
  const cancel=cmd('取消暂存','cancel');
  const withdraw=cmd('撤回许可','revoke','danger');
  const begin=cmd('开始分段接收','start','primary');
  const text=summary[stage][2];
  if (p?.intact===false && !['revoked','purged','cancelled'].includes(stage)) {
    return ['本机缓存与记录不符','已阻断新使用。请先核对审计记录，再取消或撤回。',stage==='published'?withdraw:cancel];
  }
  switch (stage) {
    case 'idle': return ['验证一次中断恢复',text,begin];
    case 'paused': return ['从断点继续',text,cmd('续传 218 字节','resume','primary')+cmd('注入单字节差异','fault')+cancel];
    case 'quarantine': return ['校验本次收到的字节',text,cmd('核验制品','verify','primary')+cancel];
    case 'invalid': return ['未通过完整性检查',text,cmd('重新接收','start','primary')+cancel];
    case 'verified': return ['发布不可变引用',text,cmd('发布演练引用','publish','primary')+cancel];
    case 'published': return ['可进入灰度',text,release('前往部署')+link('查看模板','templates',{},'btn')+withdraw];
    case 'cancelled': return ['可重新接收',text,begin];
    case 'revoked': return ['核对后移除缓存',text,cmd('清理已撤回缓存','purge','danger')];
    default: return ['本轮完成',text,link('审计与回放','audit',{},'btn')];
  }
}

export function packageCard() {
  if (!S.lab) return card('受控样例包',message('当前未连接本机演练程序，无法核对传输和发布状态。','warn'));
  const p=S.lab.package, stage=p?.status??'idle';
  const [title,detail,buttons]=next(p,stage);
  const received=p?.received||0;
  const bad=p?.intact===false || stage==='invalid';
  const count=summary[stage][1];
  const segments=[['分段接收','192 字节'],['断点续传','218 字节'],['签名核验','本机测试凭据'],['发布引用','人工确认']];
  const rail=revoked(p)?'':`<ol class="release-steps package-rail" aria-label="接收与发布进度">${segments.map(([name,description],i)=>{
    const fault=stage==='invalid' && i===2;
    const state=fault?'fault':i<count?'done':i===count?'now':'later';
    return `<li class="${state}" ${i===count?'aria-current="step"':''}>
      <span>${i<count?icon('check',15):fault?'×':i+1}</span><b>${name}</b>
      <small>${i<count?'已完成':fault?'摘要不符':description}</small></li>`;
  }).join('')}</ol>`;
  const extra=p && !revoked(p) && !['published','cancelled'].includes(stage)?cmd('撤回许可','revoke','as-link'):'';
  return card('滑动窗口模型 · window-1',`<div class="pad package-body">
      <div class="package-meter"><div class="between"><b>隔离缓存</b><span>${received} / 410 字节</span></div>
      <progress aria-label="已接收字节" max="410" value="${received}"></progress>
      <div class="between"><small>作用域 · factory-lab / rollout</small><small>${received?'已接收 '+short(p.observed):'尚无缓存'}</small></div></div>
      ${rail}
      <div class="release-next ${bad||revoked(p)?'warn':usable(p)||stage==='verified'?'good':''}">
        <div><h3>${title}</h3><p>${detail}</p></div><div class="actions">${buttons}</div>
      </div>
      ${stage==='invalid'?`<div class="package-mismatch"><b>预期　${short(subject)}</b><b>收到　${short(p.observed)}</b></div>`:''}
      <div class="release-tools">${!p?link('开始发布演练','deployments',{},'text-link','arrow'):action('对照变更','compare',p.since,'as-link','link')}
        ${extra}${link('审计与回放','audit',{},'text-link','arrow')}</div>
      <details class="package-info"><summary>核对来源、签名和完整摘要</summary>
      ${facts([['受控来源','本机样例 · factory-lab/window'],['作用域','factory-lab / rollout / host-fixture'],
        ['测试签名','Ed25519 · factory-lab-test-only-1'],['适用后端','factory-reference-host'],
        ['组件清单','window-model-v1 · 三字节参数'],['使用范围','仅本机合成演练'],
        ['包 SHA-256',subject],['缓存记录',received?p.observed:'无缓存'],['模型摘要',model],
        ['已核验引用',usable(p)?p.reference:'无可用引用']])}
        <p>每次续传、验包、发布和部署会复核相应证据。测试签名无生产效力。外部仓库仅预览。</p></details>
    </div>`,`<div class="row wrap"><span class="revision">本机演练 · 修订 ${pad(S.lab.revision)}</span>${badge('unknown',tone(p),status(p))}</div>`,'package-card');
}
