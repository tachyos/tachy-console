// Read only. Changing the checkpoint selects evidence from the same report.
// A new scenario executes one local G1 load. All alternative groups are synthetic.
import {action,badge,card,link} from './common.js';
import {button,choose,fields,form,validate,values} from './token_business.js';
import {matchesActual} from './token_cell.js';
import {metrics} from './token_gravity.js';

export const mark='本机四进程 · 旁路建议 · 逻辑毫秒';
const sections=[
  ['就绪来源',{ready:'正常备数',expired:'提示过期',gap:'事件断档',relist:'断档后重列'}],
  ['观察与目标',{project:'项目不符',revision:'修订不符',destination:'目的组不符',registration:'登记不符'}],
  ['实际交接',{stale:'旧代回执',corrupt:'内容不符',rebound:'临读换代'}],
  ['启动条件',{revoked:'启动前撤权',budget:'启动前降额'}],
];
const cases=Object.assign({},...sections.map(([,g])=>g));
const stops={stale:'stale_registration',corrupt:'payload_mismatch',revoked:'revoked',budget:'root_limit',rebound:'registration_changed'};
const times=[30,40,60,100];
const spec={
  groups:['候选推理实例','组',8,false,2],
  backup_ms:['备用组开槽','ms',300],
  headroom_kib:['预取余量','KiB',48],
};
const stateNames={live:'观察有效',expired:'已过期',gap:'序号断档',relisted:'已重新列取',
  mismatch:'绑定不符',blocked:'交接失败',revoked:'已撤权'};
const methods={cold:'G1 全冷 · F',full:'全量比较 · E',adaptive:'按需比较 · F',indexed:'索引查询 · F'};
const count=arr=>arr.filter(Boolean).length;
const ms=n=>n==null?'待核':n+' ms';

export const defaults=()=>({sample:'ready',groups:'8',backup_ms:'120',headroom_kib:'48',tick:'3',queries:'1'});
export function read(d){
  const {result,errors}=values(spec,d);
  return {input:{token_ready:{case:d.sample,...result}},errors};
}
export const problem=d=>!Object.hasOwn(cases,d.sample)?'请选择演练场景。':validate(spec,read(d).errors);
export function controls(d){
  const buttons=sections.map(([label,entries])=>`<div class="tc-section ts-full"><h3>${label}</h3>
    <div class="ts-options tr-choices">${Object.entries(entries).map(([key,title])=>
      button('sample',title,key,d.sample,'ts-option')).join('')}</div></div>`).join('');
  return form('演练条件',`<div class="tc-section ts-compact">${choose('sample',cases,d.sample,'选择场景')}</div>
    ${buttons}<div class="tc-section"><h3>旁路参数 <span>每组 4 个成员</span></h3>
    ${fields(spec,d,['groups','backup_ms'])}${fields(spec,d,['headroom_kib'],true)}
    <p>G1 在 80 ms 开槽。备用组同时开槽，末组假定已驻留，其余全冷。参数只改变旁路比较。</p>
    <div class="ts-actions">${action('再跑一次','token-retry','','small-btn','refresh')}
    ${link('实例核对','token',{view:'cell'},'text-link','arrow')}</div></div>`);
}

// Independent fixture check. Serialize missing ranks on one path and take
// the latest of all synchronization tails. Never accept a partial report.
function candidates(p,at,visible,cold=false){
  return Array.from({length:p.groups},(_,j)=>{
    const group='G'+(j+1),slot_ms=Math.max(at,j?p.backup_ms:80);
    const hot=visible.map(v=>j===p.groups-1||(!j&&!cold&&v));
    const copy_kib=12*(4-count(hot));
    const reason=!copy_kib?'local':slot_ms===at?'no_overlap':copy_kib>p.headroom_kib?'protected':'overlap';
    let sent=0;
    const start_ms=Math.max(slot_ms,...[18,16,24,52].map((delay,i)=>{
      if(hot[i]) return at;
      sent+=12;
      return (reason==='overlap'?at:slot_ms)+sent+delay;
    }));
    return {group,slot_ms,start_ms,extra_ms:start_ms-slot_ms,copy_kib,reason};
  }).sort((a,b)=>a.slot_ms-b.slot_ms||a.group.localeCompare(b.group));
}
function choice(p,row,method){
  if(['blocked','revoked'].includes(row.state)) return null;
  const sorted=candidates(p,row.at_ms,row.visible,method==='cold');
  if(!['live','relisted'].includes(row.state)){
    const {slot_ms,group}=sorted[0];
    return {slot_ms,group,start_ms:null,extra_ms:null,copy_kib:null,reason:'stale',evaluated:1,online_shards:0};
  }
  let best=sorted[0],evaluated=0;
  for(const t of sorted){
    evaluated++;
    if(t.start_ms<best.start_ms) best=t;
    if(method!=='full'&&!t.extra_ms) break;
  }
  return {...best,evaluated,online_shards:method==='indexed'?0:evaluated*4};
}
function observation(p,at,i){
  const k=i===3?p.case:'ready',seq=i+1;
  const end=at+(i===2&&p.case==='expired'?40:80);
  const event=(state,sequence,kind)=>({state,sequence,kind,observed_ms:at,expires_ms:end});
  const row={at_ms:at,host:times.map((_,j)=>j<=i&&!(j===3&&k==='corrupt')),
    visible:times.map((_,j)=>j<=i&&!(j===3&&['corrupt','stale'].includes(k))),
    state:'live',sequence:seq,events:[event('live',seq,i?'next':'full')]};
  if(['expired','corrupt','stale'].includes(k)) {
    row.state=k==='expired'?'expired':'blocked';row.sequence=3;row.events=[];
  } else if(['gap','relist'].includes(k)){
    row.state='gap';row.sequence=5;row.events=[event('gap',5,'next')];
    if(k==='relist'){row.state='relisted';row.sequence=6;row.events.push(event('relisted',6,'full'));}
  } else if(Object.hasOwn(sections[1][1],k)){
    row.state='mismatch';row.events=[event('mismatch',4,'next')];
  } else if(k==='revoked') row.state='revoked';
  row.prepared_shards=['live','relisted','revoked'].includes(row.state)?p.groups*4:0;
  row.barrier={remaining:4-count(row.visible),ready_ms:row.visible.every(Boolean)?100:null};
  for(const method of Object.keys(methods)) row[method]=choice(p,row,method);
  return row;
}
export function matches({token_ready:p},r,same){
  if(!Object.hasOwn(cases,p.case)) return false;
  const actual=Object.hasOwn(stops,p.case)?p.case:'ready';
  const first=stops[p.case]??(p.case==='ready'?null:p.case==='relist'?'gap':p.case);
  return matchesActual(actual,r.actual,same)&&same(r,{
    schema:'tachy.token.ready.v1',source:'host-shadow',synthetic:true,resource_lease:false,execution_allowed:false,
    inputs:p,actual:r.actual,first_difference:first,
    ...(p.case==='budget'?{limit:{at_ms:100,admitted_bytes:49152,current_bytes:49151,
      debited_bytes:49152,guard_calls:0}}:{}),
    initial:{visible_ms:times,start_ms:100,extra_ms:20,copy_bytes:49152},
    rows:times.map((at,i)=>observation(p,at,i))});
}

const reasons={
  expired:'第 3 次观察仅有效到 100 ms。新帧未到，旧估时已经失效。',
  gap:'应收到序号 4，却先收到 5。等待来源重新列取全部候选。',
  relist:'序号 5 暴露断档，已停用旧估时。完整重列 6 通过后才恢复建议。',
  project:'观察属于其他项目，整批弃用。',revision:'观察中的对象修订已变，整批弃用。',
  registration:'观察中的登记代次不符，整批弃用。',destination:'观察指向另一个目的组，整批弃用。',
  revoked:'到齐后授权被撤回，停止建议和实际读取。',
  budget:'到齐后，根请求预取上限下调 1 B，已预扣量超出新上限。首次派发在临读检查前停止。',
  corrupt:'末页字节校验失败，末片无法交接。',stale:'主机校验通过，但 Exec 拒绝了旧代回执。',
  rebound:'观察时四片有效。临读时最后一页已换代，G1 未启动。',
};
function why(r,row){
  const {inputs:p}=r;
  if(row.at_ms===100&&p.case!=='ready'){
    return reasons[p.case]+(row.indexed?.reason==='stale'?' 仅保留授权队列顺序，开工时刻与缺量待核。':'');
  }
  const local=candidates(p,row.at_ms,row.visible).find(v=>v.group==='G1');
  const other=Math.max(row.at_ms,p.backup_ms);
  const explain=local.reason==='protected'?'余量不足，从开槽时补。':local.reason==='overlap'?'可在排队时提前搬运。':'';
  return `G1 ${local.copy_kib?'还差 '+local.copy_kib+' KiB':'四片已齐'}，预计 ${ms(local.start_ms)} 可开工。${explain}`+
    `G${p.groups} 预计 ${ms(other)} 可开工。${other===local.start_ms?'同时可开工时，保留队列中排在前面的组。':''}`;
}

function timeline(r,d,row){
  const tiles=r.rows.map((v,i)=>{
    const selected=String(i)===d.tick;
    const parts=v.visible.map((ok,j)=>`<i class="${ok?'done':v.host[j]?'refused':''}"></i>`).join('');
    const action=!v.indexed?'停止建议':v.indexed.reason==='stale'?'按队列':v.indexed.group;
    return `<button type="button" class="tr-tick" data-do="business-option" data-value="tick/${i}"
      aria-pressed="${selected}" aria-label="${v.at_ms} 毫秒，完成 ${count(v.visible)} 片，${action}">
      <strong>${v.at_ms} ms</strong><span class="tr-stripes" aria-hidden="true">${parts}</span>
      <span class="tr-tick-label">${count(v.visible)}/4 片 <b>${action}</b></span></button>`;
  }).join('');
  const issued=row.events.map(e=>`${e.kind==='full'?'全量':'更新'} ${e.sequence} · ${stateNames[e.state]}`).join(' → ');
  const event=row.events.at(-1);
  const info=event?`${issued}　有效区间 [${event.observed_ms}, ${event.expires_ms}) ms`:
    row.state==='expired'?'上次为序号 3 · [60, 100) ms · 新观察未到':'未发布本次观察，上一序号为 3';
  const known=['live','relisted'].includes(row.state);
  return card('数据就绪与选组',`<div class="tr-body">
    <div class="tr-ticks" role="group" aria-label="查看同次运行的四个时点">${tiles}</div>
    <div class="tr-explain ${known&&!(row.at_ms===100&&!r.actual.totals.starts)?'':'alert'}"><b>${row.at_ms} ms</b><span>${why(r,row)}</span></div>
    <div class="tr-meta"><span>${info}</span><span>预处理 ${row.prepared_shards} 片</span></div>
    </div>`,badge('hint',known?'green':'amber',stateNames[row.state]),'tr-card');
}

function bars(n,total,label){
  return `<span class="tr-measure"><span>${label}</span><span class="tr-bar" aria-hidden="true"><i style="width:${n*100/total}%"></i></span></span>`;
}
function compare(r,row){
  const body=Object.entries(methods).map(([key,name])=>{
    const a=row[key],n=r.inputs.groups;
    return `<div class="tr-method ${key==='indexed'?'emphasis':''}" data-policy="${key}">
      <b>${name}</b><span>${a?.group||'拦截'}</span><span>${a?ms(a.start_ms):'—'}</span>
      ${a?bars(a.evaluated,n,a.evaluated+' 组'):'<span>—</span>'}
      ${a?bars(a.online_shards,n*4,a.online_shards+' 片'):'<span>—</span>'}</div>`;
  }).join('');
  return card('在线决策工作量',`<div class="tr-body">
    <div class="tr-method tr-heading"><span>策略</span><span>建议</span><span>预计开工</span>
    <span>评估组数</span><span>在线估时</span></div>${body}
    <p class="tr-foot">全冷对照仅清空 G1 驻留。E 比较所有候选，F 碰到能按时开工的组就停止扩查。
    索引把逐片估时移到观察发布时，在线仍验权并核对组状态与根预算。片数不代表 CPU 时间。</p>
    </div>`,`<span class="tr-small">同一时点 · ${row.at_ms} ms</span>`,'tr-card');
}

function actual(r,row){
  const a=r.actual,t=a.totals,final=r.rows.at(-1),b=row.barrier;
  const tracks=a.members.map((m,i)=>{
    const seen=row.visible[i],ok=row.host[i],at=r.initial.visible_ms[i];
    const fill=seen?'done':ok?'refused':row.at_ms>=at?'failed':'';
    const end=Math.min(at,row.at_ms);
    return `<div class="tr-member"><b>成员 ${i+1}</b>
      <span class="tr-lane"><i class="${fill}" style="width:${end/1.1}%"></i>
      <em style="left:${at/1.1}%"></em></span>
      <span>${ms(at)}</span><span class="${ok?'tk-gain':''}">${ok?'通过':row.at_ms>=at?'拒绝':'待查'}</span>
      <span class="${seen?'tk-gain':''}">${seen?ms(m.visible_ms):row.at_ms>=at?'拦截':'未到'}</span></div>`;
  }).join('');
  const result=t.starts?`原计划 ${ms(r.initial.start_ms)} 开工。实际 ${ms(t.start_ms)} 启动一次，开槽后等了 ${ms(t.extra_ms)}。`:
    `G1 未启动。${reasons[r.inputs.case]}`;
  return card('G1 原任务 · 成员交接',`<div class="tr-body">
    <div class="tr-member tr-heading"><span>分片</span><span>○ 初始预计　│ 80 ms 开槽</span>
      <span>预计</span><span>主机</span><span>可见</span></div>
    ${tracks}<div class="tr-meta"><span>${row.at_ms} ms · 主机通过 ${count(row.host)} 片 · 可见 ${count(row.visible)} 片</span>
      <span>${b.remaining?'仍缺 '+b.remaining+' 片':ms(b.ready_ms)+' 已到齐'}</span></div>
    <div class="tr-final${t.starts?'':' alert'}"><b>最终执行</b><span>${result}</span></div>
    ${r.limit?`<p class="tr-limit">${r.limit.at_ms} ms · 根请求预取上限
      <b>${r.limit.admitted_bytes.toLocaleString('zh-CN')} → ${r.limit.current_bytes.toLocaleString('zh-CN')} B</b>。
      已预扣 ${r.limit.debited_bytes.toLocaleString('zh-CN')} B，临读检查 ${r.limit.guard_calls} 次。
      出口释放后，已发生的流量仍计入根请求。</p>`:''}
    <div class="tr-facts">${[['已复制',t.copied_bytes/1024+' KiB'],['未读',t.unread_bytes/1024+' KiB'],
      ['读者',t.readers+' 个'],['参考输出',t.output+' 词元'],['回收进程',a.processes.reaped+' / 4'],
      ['在途余额',a.checks.egress_after_bytes+' B']].map(([k,v])=>`<div><span>${k}</span><b>${v}</b></div>`).join('')}</div>
    <p class="tr-foot">按到达回执更新剩余成员位图。实际读取前复核原页。${final.barrier.ready_ms!==null&&!t.starts?'已到齐仍可能无法读取。':''}
    四个子进程核对成员，父进程复制合成页，获准后才做 CPU 参考计算。旁路建议不改变 G1，未分配 GPU。</p>
    </div>`,badge('actual',t.starts?'green':'red',t.starts?'已消费':'未消费'),'tr-card');
}

// This is arithmetic on the selected evidence, never multiple requests or
// a claim about measured latency. Every new frame has its own build cost.
function reuse(r,d,row){
  const valid=row.indexed?.start_ms!=null;
  const choices=['1','4','8','16','32'];
  const n=choices.includes(d.queries)?Number(d.queries):1;
  const build=row.prepared_shards,per=row.adaptive?.online_shards;
  const queries=valid?`<div class="tr-inputs" role="group" aria-label="同帧查询次数">
    ${choices.map(c=>button('queries',c+' 次',c,d.queries,'ts-option')).join('')}</div>`:'';
  const before=n*per,after=build;
  const meter=(label,value,high)=>`<div class="tr-volume"><span>${label}</span><b>${value} 片</b>
    <div class="tr-bar"><i style="width:${value*100/high}%"></i></div></div>`;
  const outcome=!valid?'本次观察无法参与估时，不计算复用收益。':
    before===after?'两条路径涉及的分片数相同。':
    `索引合计${after>before?'多处理':'少处理'} ${Math.abs(after-before)} 片。`;
  const calc=valid?`${meter('F · 每次在线估时',before,Math.max(before,after))}
    ${meter('索引 · 发布一次',after,Math.max(before,after))}
    <p class="tr-break">第 <strong>${Math.floor(build/per)+1}</strong> 次起，索引处理的片数更少。</p>`:
    `<p class="tr-break">${stateNames[row.state]} · ${ms(row.at_ms)}</p>
    <p class="tr-foot">已完成的前序观察不会自动转为本次判断依据。更换输入、来源或权限后，需要重新核对。</p>`;
  const work=r.rows.slice(0,r.rows.indexOf(row)+1).reduce((sum,v)=>sum+v.prepared_shards,0);
  return card('同帧复用试算',`<div class="tr-body tr-reuse">
    <p>假设同一观察在有效期内查询多次，授权、预算和组状态均不变。</p>
    ${queries}${calc}<p class="tr-outcome">${outcome}</p>
    <p class="tr-foot">截至 ${ms(row.at_ms)}，历次发布共预处理 ${work} 片。新观察会重新计入开销。</p>
    <p class="tr-foot">只比较估时片数。实际 CPU 开销、吞吐和经济收益待测。切换次数仅在本页试算。</p>
    </div>`,'','tr-card tr-cost');
}

export function report(r,d){
  const row=r.rows[Number(d.tick)]||r.rows[3],a=row.indexed;
  const unknown=a?.reason==='stale';
  const stats=metrics([
    ['G1 端到端可见',count(row.visible)+' / 4','当前观察 · '+ms(row.at_ms)],
    ['旁路建议',a?(unknown?'按队列':a.group):'已拦截',a?unknown?'首组 '+a.group:'预计开工 '+ms(a.start_ms):'无可用建议'],
    ['评估组数 · E → F',a?row.full.evaluated+' → '+a.evaluated:'—',unknown?'不比较未知耗时':'同一批候选组'],
    ['在线估时片数 · F → 索引',a?row.adaptive.online_shards+' → '+a.online_shards:'—',
      '发布时预处理 '+row.prepared_shards+' 片',a&&!unknown?'tk-gain':''],
  ]);
  return stats+timeline(r,d,row)+compare(r,row)+actual(r,row)+reuse(r,d,row);
}
