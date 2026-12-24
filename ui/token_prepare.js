// All five views refer to one immutable, platform-only rehearsal. Navigating
// the local views never submits another projection or changes the binding.
import { S, action, card, esc, link } from './common.js';
import { button, choose, fields, picker, validate, values } from './token_business.js';
import { comparison, economics, choiceText, economyText } from './token_decision.js';
export { matches } from './token_prepare_check.js';

export const mark='本机推演 · 未接入设备';
const cases={
  normal:'正常交接', gap:'第 2 块缺失', private:'私有改写从 15 开始', future:'删除下步状态',
  omitted_required:'免生成项仍被读取', fallback_missing:'回退漏掉末项', wrong_domain:'来源跨隔离域',
  duplicate_member:'重复成员回执',no_slot:'目标没有接收位',misbound:'目标缓冲错位',
  missing:'末片未到', old_generation:'末片注册过期', unsynced:'写完未同步',
  materialize:'先物化再同步', revoked:'临读撤权', cancelled:'90 ms 取消',
  reader:'最后读者晚退',slot_changed:'计算槽换代', late_grant:'许可晚于首写',corrupt:'末片内容不符',
};
const proofs={fixed:'时长已知',estimated:'只有估计',filtered:'G1 已隔离',no_candidate:'全部隔离',no_supply:'供给过期',prefill:'预填充端出首词元'};
const spec={decode_ms:['G1 解码可用','ms',300],hourly_yuan:['整机基础成本','元/时',10000]};
const panes={graph:'计算依赖',layout:'推理实例',receive:'目标接收',choice:'调度选择',cost:'合格交付成本'};
export const defaults=()=>({case:'normal',storage:'staging',proof:'fixed',decode_ms:'150',hourly_yuan:'360',
  pane:'graph',position:'0',reference:'variant',layout:'full',loss:'healthy',member:'4',objective:'shadow',rate:'10'});
export const localKeys=['pane','position','reference','layout','loss','member','objective','rate'];
let seen=-1;
export function enter(d){
  if(seen===S.version)return;
  seen=S.version;
  const pane=S.query.get('focus');
  if(Object.hasOwn(panes,pane))d.pane=pane;
}
export function preset(k,d){
  if(k==='restore')return {...d,case:'normal',storage:'staging',proof:'fixed'};
  if(k==='tie')return {...d,case:'normal',storage:'staging',proof:'fixed',decode_ms:'80',pane:'choice'};
  if(k==='zero')return {...d,hourly_yuan:'0',pane:'cost'};
  return null;
}
export function read(d){
  const {result,errors}=values(spec,d);
  return {input:{token_prepare:{case:d.case,storage:d.storage,proof:d.proof,...result}},errors};
}
export const problem=d=>validate(spec,read(d).errors);
export function controls(d){
  return `<section class="card pp-controls" aria-label="调度推演条件">
    ${choose('case',cases,d.case,'交接场景')}
    ${choose('storage',{staging:'独立暂存',shared:'与计算共槽'},d.storage,'接收空间')}
    ${choose('proof',proofs,d.proof,'旁路前提')}
    ${fields(spec,d,['decode_ms','hourly_yuan'])}
    ${action('重置','business-reset','','as-link','refresh')}</section>`;
}
const reasons={
  future:'第 60 项仍要供下一步解码使用。当前输出相同也不能删除。',
  omitted_required:'第 80 项同时列为免生成和必读。退回原始依赖清单。',
  fallback_missing:'回退缺少第 79 项恢复状态。主备都核对完整后才能使用。',
  duplicate_member:'成员 3 重复确认，不能替代成员 4。等同代四个成员全部激活。',
  no_slot:'成员 4 没有合格接收位。本次没有发起任何定向写入。',
  wrong_domain:'成员 4 的来源不在本次许可域内。拒绝读取，需重新取得同域证据。',
  misbound:'目标 4 指向目标 3 的缓冲。先重新绑定，不能用相同字节数代替身份核验。',
  missing:'发送已经完成，目标 4 未收到。须取得末片或重新准备。',
  old_generation:'末片属于旧注册。保留当前缓冲并等待本代传输终止。',
  unsynced:'成员 4 已写入，缺少同步事件。四个目标都不能开始读取。',
  cancelled:'90 ms 已取消。晚到只用于清理本次尝试，不能重启执行。',
  revoked:'临读许可已撤回。已到的数据不能再用，重新授权后须开启新尝试。',
  slot_changed:'成员 4 计算槽已换代。重新取得本次绑定后才可使用。',
  late_grant:'成员 4 的新许可起点晚于原始写入。重新核验写入与消费时窗。',
  corrupt:'四份数据均已打开核对，成员 4 内容不符。停止模型计算，交付保持为零。',
  reader:'成员 4 仍有读者，归还延后 30 ms。读者退出后只归还一次。',
  private:'成员 4 从第 15 项起改写私有状态。整块回退到位置 10，后段重新计算。',
  gap:'成员 4 在位置 10 首次缺块。即使第 3 块存在，也不能跨过缺口复用。',
  materialize:'本例先将数据整理到本地页，再同步。每个目标额外占用一份物化空间。',
};
const num=v=>v==null?'—':v+' ms';
const jump=(pane,label)=>button('pane',label,pane,null,'as-link pp-jump');
const positions=[
  ['不可改写的原始状态','预填充与解码','四个目标均有精确命中、有效的读权限和相同布局时，可以读取已准备的状态。'],
  ['本地中间量','当前输出','参与求和，只在本地使用。省去跨目标交接仍然需要计算。'],
  ['下一步状态','后续解码','当前输出不再读取这段值。下一步仍要读取，必须保留到读者退出。'],
  ['质检记录','质量检查','质检读取这四项。只有输出和检查证据同时一致才能继续。'],
  ['副作用记录','副作用核对','保留顺序和每一个值，防止重复记账。本机仅比较记录。'],
  ['可恢复状态','失败恢复','主路径与回退都需要这四项。回退缺一项就拒绝原方案。'],
  ['没有消费者','无','输出、下步、质检、副作用和恢复都不读取。验证通过后才允许免生成。'],
];
function graph(r,d){
  const a=r.analysis, s=r.attempt, w=s.verified?.work, base=d.reference==='base';
  const selected=Number(d.position), seg=a.segments[selected];
  const [title,consumer,detail]=positions[selected], n=s.plan?.prefix;
  const pieces=base?[[100,'compute','完整路径 · 100 项']]:
    n==null?[[80,'compute','保留 80 项'],[20,'omit','候选 20 项']]:
    [[n,'reuse','复用 '+n],[80-n,'compute','计算 '+(80-n)],[20,'omit','免生成 20']];
  const caption=base?'完整参考':w?'实际采用':'候选计划';
  const state=base?'逐项生成':seg.storage==='omit'?'允许免生成':seg.shareable?
    (n==null?'最多可共享 30 项':`可用前缀 [0, ${n})`):seg.storage==='local'?'本地计算':'私有保留';
  const facts=s.verified;
  const records=[['output','输出'],['next','下步'],['audit','质检'],['effect','副作用'],['recovery','恢复']];
  return card('从消费者反查每一段计算',`<div class="pp-body pp-duo">
    <div class="pp-diagram">
      <div class="pp-eyebrow"><span>${caption} · 等权工作项</span><b>${base?'100 项计算':w?`100 − 20 − ${w.reused} = ${w.executed} 项计算`:'未核实节省'}</b></div>
      <div class="pp-strip" role="img" aria-label="${pieces.map(x=>x[2]).join('，')}">
        ${pieces.map(([n,cls,t])=>`<span class="${cls}" style="flex:${n}"><b>${n}</b><small>${t}</small></span>`).join('')}
      </div>
      <div class="pp-key"><span>已准备可复用</span><span>仍需计算</span><span>无须生成</span></div>
      <div class="pp-map" role="group" aria-label="选择工作区间">
        ${a.segments.map((x,i)=>button('position',
          `<span>[${x.start}, ${x.end})</span><i aria-hidden="true"></i><b>${positions[i][1]}</b>`,i,d.position,'pp-edge '+(base?'local':x.storage))).join('')}
      </div>
    </div>
    <aside class="pp-note"><div class="pp-eyebrow"><span>[${seg.start}, ${seg.end})</span><b>${state}</b></div>
      <h3>${title}</h3><p>${detail}</p>
      <dl><dt>消费位置</dt><dd>${consumer}</dd><dt>适用变体</dt><dd>Host · u32 · 精确</dd>
       <dt>回退路径</dt><dd>${s.plan?'本地重算 80 项，零传输':'停用该提案，核对原路径'}</dd></dl>
      ${jump('receive','沿目标检查实际读取 →')}</aside>
    </div>
    <div class="pp-foot">工作项等权才能这样计数。另一个算例中，省略 20 项与复用 30 项重叠 10 项，剩余 60 项。用时与字节数另计。</div>`,
    picker('reference','对照路径',{base:'完整参考',variant:'可选变体'},d.reference),'pp-card')+
    card('输出与后续状态',facts?`<div class="pp-roots">${records.map(([key,label])=>`<div><span>${label} · 一致</span>
      <b>${[facts[base?'reference':'actual'][key]].flat().join(' · ')}</b></div>`).join('')}</div>`:
      `<p class="pp-foot">本次没有完整验证结果。保留未知，交付为零。</p>`,
    `<span class="muted small">按值和顺序核对</span>`,'pp-card');
}

function layout(r,d){
  const loss=d.loss==='lost',kind=d.layout;
  const x=r.layouts.find(l=>l.layout===kind)[d.loss];
  const stage=kind==='split', inside=kind==='internal';
  const names={full:'两份完整模型',internal:'实例内 4P + 4D',split:'预填充与解码独立部署'};
  const note=stage?'G1 和 G2 分别提供预填充与解码。只有这两个阶段兼容且都健康，才有一条完整路径。':
    inside?'同一实例内部按四卡预填充、四卡解码分工。任一必要成员缺失都会暂停接单。':
    'G1 和 G2 分别有完整权重和四个必要成员。任一实例都能独立接单。';
  return card('计算 Cell C1 · 八张逻辑卡',`<div class="pp-body">
    ${picker('layout','部署布局',names,kind)}
    <div class="pp-machines ${inside?'single':''}">
    ${x.instances.map((g,i)=>`<section class="${g.ready?'':'stopped'}">
      <div class="pp-eyebrow"><b>${g.group} · ${stage?['预填充','解码'][i]:'模型实例'}</b><span>${g.active}/${g.members.length} 成员 · ${g.ready?'就绪':'停接'}</span></div>
      <div class="pp-slots">${g.members.map(n=>`<div class="${n===8&&loss?'down':(stage||inside)&&n>4?'decode':''}">
        <i></i><b>卡 ${n}</b><span>${n===8&&loss?'失联':stage||inside?n>4?'解码':'预填充':'完整模型'}</span></div>`).join('')}</div></section>`).join('')}
    </div>
    <div class="pp-summary"><b>${x.ready} 个${stage?'阶段':'模型'}实例就绪 · ${x.paths} 条接单路径</b><p>${note}</p></div>
    </div><p class="pp-foot">这里对照同一组八张卡的三种部署方式。实例沿用 G1、G2 标识，历史名称为“副本组”。Cell 管准入和核算，Warp Bubble 管执行环境。此图不会更改演练集群。</p>`,
    picker('loss','第八卡状态',{healthy:'全部在线',lost:'断开第 8 卡'},d.loss),'pp-card');
}
function receiving(r,d){
  const a=r.attempt, t=a.receipt, plan=a.plan;
  if(!t)return card('交接前已停止',`<div class="pp-body"><p>${reasons[d.case]}</p>${jump('graph','回看计算依赖 →')}</div>`);
  const i=Number(d.member)-1, rec=t.rows[i], bound=plan.bounds[i];
  const scale=t.released_ms;
  const pct=x=>100*x/scale+'%';
  const lanes=t.rows.map((x,n)=>{
    const bars=[[x.open_ms,x.written_ms??x.sent_ms,'send'],[x.written_ms,x.visible_ms,'sync'],
      [x.visible_ms,x.read_ms,'wait'],[x.read_ms,x.release_ms,'use']];
    return button('member',`<b>目标 ${n+1}</b><span class="pp-lane" aria-hidden="true">
      ${bars.map(([l,h,c])=>l!=null&&h>l?`<i class="${c}" style="left:${pct(l)};width:${pct(h-l)}"></i>`:'').join('')}
      <em style="left:${pct(t.slot_ms)}"></em>
      ${x.visible_ms!=null?`<u style="left:${pct(x.visible_ms)}"></u>`:''}
      </span><span>${num(x.visible_ms)}</span>`,n+1,d.member,'pp-row');
  }).join('');
  const times=[['开放接收',rec.open_ms],['发送端完成',rec.sent_ms],['目标写入',rec.written_ms],
    ['本地物化',rec.materialized_ms],['同步事件',rec.sync_ms],['可见',rec.visible_ms],['临读核对',rec.read_ms],
    ['停止接收新读者',rec.stop_ms],['归还目标',rec.release_ms]];
  return card('四个目标的接收顺序',`<div class="pp-body pp-duo">
    <div class="pp-diagram"><div class="pp-eyebrow"><b>相对入队 · ms</b><span>虚线为计算槽开放 · 80 ms</span></div>
      <div class="pp-row pp-axis"><span>成员</span><span><i>0</i><i>${scale/2}</i><i>${scale}</i></span><span>可见时刻</span></div>
      ${lanes}
      <div class="pp-key receivers"><span>发送与写入</span><span>等待同步</span><span>等待临读</span><span>核对与清理</span></div>
      <div class="pp-summary"><b>领槽 ${num(t.claim_ms)}　开工 ${num(t.start_ms)}　额外等待 ${num(t.extra_ms)}</b>
        <p>实收 ${t.received_bytes} B，其中 ${t.unused_bytes} B 未采用。最晚 ${t.released_ms} ms 归还，其他租户的占用不变。</p></div>
      <p>此例按四个目标的共同安全前缀执行。每个目标 ${plan.prefix*4} B，同一份 ${plan.prefix} 项计算只扣一次。</p>
    </div>
    <aside class="pp-note"><div class="pp-eyebrow"><b>目标 ${rec.member} · 第 1 代</b><span>实收 ${rec.bytes} B</span></div>
      <p>连续命中 ${bound.matched} 项，私有边界 ${bound.private_from}，完整安全块共 ${bound.safe} 项。新增占用 ${rec.extra_bytes} B。</p>
      <dl class="pp-times">${times.map(([name,v])=>`<dt>${name}</dt><dd>${num(v)}</dd>`).join('')}</dl></aside>
    </div><p class="pp-foot">横线代表尚无证据或无须这一步。临读包含内容核对，核对不通过就不执行。时刻来自合成事件，字节复制和读者退出由本机程序核验。</p>`,
    jump('choice','查看调度对照 →'),'pp-card');
}

export function report(r,d){
  const a=r.attempt,t=a.receipt,l=r.layouts.find(x=>x.layout===d.layout)[d.loss];
  const active={graph,layout,receive:receiving,choice:comparison,cost:economics};
  const summary={graph:a.verified?a.verified.work.executed+' / 100 项计算':a.plan?'仅有计划':'提案停用',
    layout:l.ready+' 实例 · '+l.paths+' 路径',receive:t?.start_ms!=null?t.start_ms+' ms 开工':'没有开工',
    choice:choiceText(r),cost:d.rate+' QPS · '+economyText(r,d)};
  const hint=reasons[d.case];
  return `<div class="pp-top" role="group" aria-label="同一请求的查看角度">
      ${Object.keys(panes).map((key,i)=>button('pane',`<span>0${i+1}　${panes[key]}</span><b>${summary[key]}</b>`,key,d.pane,'pp-switch')).join('')}
    </div>`+(hint?`<div class="pp-alert ${a.verified?'info':''}" role="status">
      <b>${a.verified?'已核对':'已拦截'} · ${cases[d.case]}</b><span>${hint}</span>
      ${button('preset','恢复正常条件','restore',null,'as-link')}</div>`:'')+
    active[d.pane](r,d)+
    `<details class="pp-source"><summary>来源与边界　C1 / G1 · T001 · 第 1 次尝试 · ${esc(r.analysis.model)}</summary>
     <p>本机合成样例。计算结果和收到的内容逐项核对。八卡布局、候选时刻与工厂成本分别推演。没有新租约、真实收费或生产交付。</p>
     <p>真实设备吞吐、能耗、净收益均未测。停用推演不会改变当前开工策略。</p>
     <code>${esc(r.analysis.inference_plan_ref)}</code><code>${esc(r.analysis.backend_variant_ref)}</code>
     <div class="actions">${link('同量对照','token',{view:'batch'})}${link('成本试算','token',{})}${link('计算节点','nodes')}</div></details>`;
}
