// Four actual local child processes. All other clocks and device slots are
// explicitly synthetic. An exit alone must never be counted as a cleanup.
import {action,badge,card,link,number} from './common.js';
import {button,choose,form} from './token_business.js';
import {metrics} from './token_gravity.js';

export const mark='单机四进程 · 合成页 · GPU 未测';
const groups=[
  ['准备与激活',{ready:'正常路径',duplicate:'重复回执',recovered:'确认重发',lost_member:'成员早退'}],
  ['供数与临读',{stale:'旧代回执',corrupt:'内容不符',rebound:'临读换代',unused:'预取未用'}],
  ['撤销与退出',{cancelled:'取消晚到',late_reader:'读者延迟'}],
  ['参考推理',{prefix:'复用 32',full:'复用 45',unmetered:'计量缺项'}],
];
const cases=Object.assign({},...groups.map(g=>g[1]));
const difference={ready:null,prefix:'cache32',full:'cache45',duplicate:'activation_mismatch',
  stale:'stale_registration',cancelled:'cancel_90',unused:'no_consumer',late_reader:'reader_held',
  corrupt:'payload_mismatch',rebound:'registration_changed',
  recovered:'activation_replay',lost_member:'missing_exit',unmetered:'usage_gap'};
const notes={
  ready:'第 80 ms 计算槽可用，还缺第 4 片。第 100 ms 才齐，甲只启动一次。',
  prefix:'参考执行器从第 32 个位置继续，补算 13 个位置。Host 读取的字节数和冷态相同。',
  full:'参考执行器复用完整前缀，新增 Prefill 为 0。此前生成缓存仍有成本。',
  duplicate:'第 4 个位置收到成员 3 的重复回执。组内只有三份有效激活证明，甲乙都不能领取计算槽。',
  stale:'合成页已经复制，末片却带有旧注册代次。服务可用，本次请求不能启动，复制量仍须入账。',
  corrupt:'第 4 片最后一页有 1 个字节与预期不符。12 页都已复制，只有前三片通过校验。没有任何读者，甲未启动。',
  rebound:'第 100 ms 四片都已可见。读取前，末页的登记代次从 2 变为 3。旧缓冲已失效，甲未领取计算槽，12 页全部未读。',
  cancelled:'甲在第 90 ms 取消。末片仍在传输，不能提前释放。第 100 ms 的迟到回调只终止原传输，乙仍持有自己的槽。',
  unused:'四片均按期可见，但没有读者。全部复制量计为未读，参考执行器未启动。',
  late_reader:'第 110 ms 第 4 个读者仍持有本地凭据，甲的槽不能归还。第 130 ms 读者退出后才核销。',
  recovered:'丢掉成员 4 的首次确认后，组暂时无法接单。按原提交决定重发并核实后，甲只启动一次。',
  lost_member:'第 4 个子进程准备后退出。没有清理证明，它的 8 个逻辑设备位仍待核销，整组不接单。',
  unmetered:'末条缺少精确复用量和新增 Prefill 的拆分。保留已核实的输入输出，两项明细均为未知。',
};
export const defaults=()=>({sample:'ready'});
export const read=d=>({input:{token_cell:d.sample}});
export const problem=d=>Object.hasOwn(cases,d.sample)?'':'请选择有效的核对场景。';

export function controls(d){
  const sections=groups.map(([title,g])=>`<div class="tc-section ts-full"><h3>${title}</h3>
    <div class="ts-options">${Object.entries(g).map(([k,v])=>button('sample',v,k,d.sample,'ts-option')).join('')}</div>
    </div>`).join('');
  return form('四成员场景',`<div class="tc-section ts-compact">${choose('sample',cases,d.sample,'切换场景')}</div>
    ${sections}<div class="tc-section"><h3>本机演练 <span>C1 / G1 · 第 1 代</span></h3>
    <p>每次选择会重新启动四个短时进程。甲运行 T001，乙的 T002 独占一个对照槽。时间为逻辑毫秒。</p>
    <div class="ts-actions">${action('再跑一次','token-retry','','small-btn','refresh')}
    ${link('比较调度','token',{view:'gravity'},'text-link','arrow')}</div></div>`);
}

export function matches({token_cell:k},r,same){
  if (!Object.hasOwn(cases,k)) return false;
  return matchesActual(k,r,same);
}

export function matchesActual(k,r,same){
  if (!Object.hasOwn(cases,k) && !['revoked','budget'].includes(k)) return false;
  const ready=!['duplicate','lost_member'].includes(k);
  const start=ready&&!['stale','cancelled','unused','corrupt','rebound','revoked','budget'].includes(k);
  const reuse=k==='full'?45:k==='prefix'?32:0;
  const members=[30,40,60,100].map((time,i)=>{
    const last=i===3,active=ready||!last;
    const copied_bytes=ready && !(last&&k==='cancelled')?12288:0;
    return {node:i+1,prepared:true,active,
      visible_ms:!ready||last&&['cancelled','stale','corrupt'].includes(k)?null:time,
      copied_bytes,unread_bytes:start?0:copied_bytes,readers:start?3:0,released:!last||k!=='lost_member'};
  });
  const sum=key=>members.reduce((n,m)=>n+m[key],0);
  const checks={committed:true,first_open:ready&&k!=='recovered',ready,
    held_at_cancel:k==='cancelled',held_at_110:k==='late_reader',cleanup_ms:!ready?0:k==='late_reader'?130:110,
    free_with_beta:ready?1:0,egress_before_bytes:ready?49152:0,egress_after_bytes:0};
  const totals={first_active:checks.first_open?4:3,active:sum('active'),
    visible:members.filter(m=>m.visible_ms!==null).length,starts:+start,start_ms:start?100:null,
    extra_ms:start?20:null,copied_bytes:sum('copied_bytes'),unread_bytes:sum('unread_bytes'),readers:sum('readers'),
    logical_input:start?45:0,exact_reuse:k==='unmetered'?null:reuse,
    prefill:k==='unmetered'?null:start?45-reuse:0,output:start?3:0,beta_held:ready,
    pending_devices:k==='lost_member'?8:0,first_difference:k==='revoked'?'revoked':k==='budget'?'root_limit':difference[k]};
  return same(r,{schema:'tachy.token.cell.v1',source:'host-process',synthetic:true,
    execution_allowed:false,resource_lease:false,case:k,
    scope:['C1','G1',1,'alpha','alpha-one','T001',1,2,'host-window-sum-2-v1','u8-v1'],
    processes:{spawned:4,distinct:4,reaped:4},slot_ms:80,checks,totals,members,reference_output:start?[87,131,218]:[]});
}

const kb=n=>number(n/1024)+' KiB';
const known=n=>n===null?'待核':String(n);
function timeline(r){
  const t=r.totals,c=r.checks;
  const rebound=r.case==='rebound';
  const scale=n=>(100*n/130).toFixed(4)+'%';
  const rows=r.members.map(m=>{
    const v=m.visible_ms;
    const state=!m.active?'缺证明':!c.ready?'未开组':v!==null?v+' ms':
      r.case==='cancelled'?'取消晚到':r.case==='corrupt'?'校验失败':'错代拒绝';
    const line=`<span class="ts-lane ts-member-time" aria-hidden="true">
      ${v!==null?`<i class="ts-moved" style="width:${scale(v)}"></i><i class="ts-dot${rebound&&m.node===4?' ts-rebound':''}" style="left:${scale(v)}"></i>`:
        c.ready?`<i class="ts-late" style="width:${scale(100)}"></i>`:''}
      ${c.ready?`<i class="ts-slot" style="left:${scale(r.slot_ms)}"></i>`:''}
      ${t.starts?`<i class="ts-read" style="left:${scale(t.start_ms)};width:${scale(m.node===4&&c.held_at_110?30:10)}"></i>`:''}
    </span>`;
    return `<div class="ts-member">
      <strong>${m.active?'✓':'!'} N${m.node}</strong>${line}
      <span class="ts-visible">${state}</span><span class="ts-bytes">${kb(m.copied_bytes)} · ${m.readers} 读者</span>
      ${badge('',m.released?'green':'amber',m.released?'已归还':'待核销')}</div>`;
  }).join('');
  const status=t.starts?'启动一次':c.ready?'请求未启动':'未开组';
  return card('成员与分片',`<div class="ts-compare"><div class="ts-key ts-member-key">
      <span>准备至可见</span><span>读者持有</span><span>槽位 80 ms</span>${rebound?'<span>末页临读失效</span>':''}</div>
      <div class="ts-members">${rows}</div>
      <div class="ts-note">从入队起 0–130 ms。读者持有条展示进程内凭据，读者数按实际读过并归还的 Host 页统计。</div>
    </div>`,badge('',t.starts?'green':'amber',status),'ts-card');
}

function facts(title,rows){
  return card(title,`<dl class="ts-facts">${rows.map(([k,v])=>`<div><dt>${k}</dt><dd>${v}</dd></div>`).join('')}</dl>`);
}

export function report(r){
  const t=r.totals,c=r.checks,p=r.processes;
  const clean=t.pending_devices===0;
  return metrics([
    ['组内有效激活',t.active+' / 4',c.first_open?'首次完整':t.first_active+' 份首次确认',!c.ready?'tk-warn':''],
    ['甲首次开工',t.starts?t.start_ms+' ms':'未启动',t.starts?'额外等数据 '+t.extra_ms+' ms':
      t.visible+(r.case==='rebound'?' / 4 片曾可见':' / 4 片可见')],
    ['复制后未读',kb(t.unread_bytes),'已复制 '+kb(t.copied_bytes),t.unread_bytes?'tk-warn':''],
    ['待核销设备位',t.pending_devices+' / 32',p.reaped+' 个进程均已退出',clean?'tk-gain':'tk-warn']
  ])+`<div class="ts-callout ${!t.starts||!clean?'ts-caution':''}"><b>${cases[r.case]}</b><span>${notes[r.case]}</span></div>`+
    timeline(r)+`<div class="ts-pair">${facts('槽位与回收',[
      ['独立进程 · 启动 / 退出',p.spawned+' / '+p.reaped],
      ['甲释放时，乙的计算槽',t.beta_held?'仍占用':'未领取'],
      ['出口占用 · 准备 / 回收后',kb(c.egress_before_bytes)+' / '+kb(c.egress_after_bytes)],
      ['最后核销时刻',!clean?'证明缺失':c.cleanup_ms+' ms']
    ])}${facts('参考推理 · Token',[
      ['逻辑输入',t.logical_input],['实际精确复用',known(t.exact_reuse)],
      ['本次新增 Prefill',known(t.prefill)],['生成输出',t.output?number(t.output)+' · ['+r.reference_output.join(', ')+']':'0']
    ])}</div>
    <p class="ts-note">四个子进程分别核对成员状态和读者退出。只有临读复核通过，父进程才能从 12 个合成页还原 45 个输入 Token，运行一次宽度为 2 的滑动窗口参考推理，并与完整重算逐步比对。输出未向客户交付。</p>`;
}
