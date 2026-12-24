import {badge,esc,jump,ms,num,table} from './format.js';
import {box,chip,chips,count,detail,facts,group,note,present,short,why} from './cell_common.js';

const pathName={local:'本地计算',optional:'可选前缀',handoff:'必要 P/D 交接'};
const go = id => id?jump(id,'deployments/'+id):'—';
const attempts = s => s.cell?.traces?.attempts||[];
const find = s => s.cell?.traces?.state==='scope_unknown'?'运营记录和追踪窗口尚未对齐。':
  '等待框架、目标接收端和客户端在同一笔尝试下提交记录。';
const msFrom = (stamp,origin) => stamp!=null?'+'+ms(stamp-origin):'—';

function flow(items) {
  return `<ol class="ce-flow">${items.map(([name,value,label],i)=>
    `<li><span><i>${i+1}</i>${name}</span><b>${value}</b><small>${label}</small></li>`).join('')}</ol>`;
}

function traceFlow(t) {
  const x=t?.prefix, v=t?.transfers;
  const extra=x?x.candidate_end-x.local_end:null;
  return flow([['外部候选',num(extra),'本地 APC 之后'],
    ['已预留',num(v?.reserved),'目标区间'],
    ['已收齐',num(v?.received),'目标区间'],
    ['设备可见',num(v?.visible),'目标区间'],
    ['框架消费',num(t?.usage?.external_consumed),'词元'],
    ['实际少算',num(t?.usage?.external_skipped),'预填充词元']]);
}

function rankLink(t,rank) {
  return jump('rank '+rank,'deployments/'+t.to+'/rank/'+rank);
}

function lookup(t) {
  if(t.path==='local')return '';
  const proof=t.lookup,v=proof?.summary;
  if(!v)return note(chip(proof?.error||'lookup_unknown')+'　无法核实必要组是否都有可用状态。');
  const rows=v.constraints.map(f=>[rankLink(t,f.rank),group(f.group),
    f.first_uncovered_block==null?'缺少对应恢复点':'首缺块 '+num(f.first_uncovered_block),
    num(f.end)]);
  const label=`<b>共享前缀核对</b> ${badge('可恢复到 '+num(v.end),rows.length?'warn':'info')}
    <span>${num(proof.targets)} 个目标 · ${short(proof.at)}</span>`;
  return detail('prefix-'+t.run+'-'+t.attempt,label,
    facts([['页长 · 词元',num(t.prefix.block)],['对齐后上限',num(v.aligned_limit)],
      ['连续组共同终点',num(v.stream_end)],['共同恢复点',num(v.end)]])+
    (rows.length?table(['目标','必要状态','限制','该组可证明到'],rows):'')+
    note('块号从 0 开始。先保留私有边界和末次前向计算，再求全部必要组都能恢复的终点。查询结果只解释候选范围。'),
    rows.length>0);
}

function rankUse(t) {
  const rows=t.ranks.map(r=>[rankLink(t,r.rank),chip(r.error,'回调已对齐'),
    msFrom(r.last_read,t.opened_ms),msFrom(r.at,t.opened_ms),num(r.observed?.external_consumed),
    num(r.observed?.external_skipped),num(r.observed?.prefill),
    r.forward?`[${num(r.forward.first)}, ${num(r.forward.end)}) · ${num(r.forward.chunks)} 段`:'—',
    num(r.forward?.overlap)]);
  const ok=t.ranks.filter(r=>r.observed).length;
  return detail('use-'+t.run+'-'+t.attempt,
    `<b>逐 rank 框架回调</b> ${badge(count(ok,rows.length)+' 已对齐',ok===rows.length?'info':'warn')}`,
    table(['工作进程','时序与身份','最后读取','框架回调','外部消费','实际少算','预填充','实际前向区间','覆盖后仍计算'],rows)+
    note('每行按同一笔请求的逻辑词元计，不跨卡累加。只有逐段前向记录能核对哪些词元已被外部状态覆盖，仍参与了计算。整笔少算还需全部 rank、前缀与读取证据一致。'));
}

function transfers(t) {
  const v=t.transfers;
  if (!v.rows.length) return note(t.path==='local'?'本次仅走本地路径。':'尚无目标接收记录。');
  const problems=v.rows.filter(r=>r.error||r.assessment?.hold||!r.assessment?.released);
  const label=`<b>目标接收与释放</b> ${badge(count(v.released,v.reserved)+' 已释放',
    v.released===v.reserved?'ok':'warn')}<span>已核实读取 ${num(v.read)} 段</span>
    ${problems.length?badge(num(problems.length)+' 段待核对','warn'):''}`;
  function row(r) {
    const st=r.error||r.assessment?.hold;
    const range=r.start===r.end?'恢复点 '+num(r.end):`[${num(r.start)}, ${num(r.end)})`;
    const line=`<span class="ce-receipt" data-receipt="${r.id}">
      <span><b>#${num(r.id)} · rank ${r.rank}</b><small>${group(r.group)}</small></span>
      <span>${esc(r.node)}<small>端口 ${num(r.port)} · 分片 ${num(r.shard)}</small></span>
      <span>${range}<small>分配 ${num(r.binding.allocation)} · 注册 ${num(r.binding.registration)}</small></span>
      <span>${count(r.bytes,r.expected)} B<small>实收 / 预计</small></span>
      ${chip(st,'已读')}${r.assessment?.released?badge('已释放','ok'):badge('待核销','warn')}</span>`;
    return detail('receipt-'+t.run+'-'+t.attempt+'-'+r.id,line,'');
  }
  const normal=v.rows.filter(r=>!r.error&&!r.assessment?.hold&&r.assessment?.released);
  return detail('tx-'+t.run+'-'+t.attempt,label,
    note('先列待核对项。展开回执可核对同一目标的登记代次、容量和时序。已释放只说明可以结束这笔占用。')+
    [...problems,...normal].map(row).join(''));
}

function receiptBody(t,r) {
  const binding=v=>v?[v.environment,v.process,v.allocation,v.registration].map(n=>num(n)).join(' / '):'—';
  const warn=r.excess?note(badge('容量冲突','warn')+'　'+msFrom(r.excess.at_ms,t.opened_ms)+
    ' 时，同一登记下的预留合计 '+num(r.excess.reserved_bytes)+' B，超过容量 '+num(r.capacity)+
    ' B。时间精度为毫秒，同刻释放不能证明已先腾出空间。本次不确认外部少算。'):'';
  const times=[['预留','reserved'],['到达','received'],['设备可见','visible'],['读取','read'],
    ['传输终态','terminal'],['停止新增读取','stopped'],['末位读者退出','last'],['确认释放','release']];
  return warn+facts([['目标进程',rankLink(t,r.rank)],['成员 / 端口 / 分片',goMember(r)],
    ['成员纪元 / 环版本',num(r.epoch)+' / '+num(r.ring)],['当前目标容量 · B',num(r.capacity)],
    ['接收时绑定',binding(r.binding)],['当前登记',binding(r.current_binding)],
    ['预留有效期至',short(r.expires)],['回执编号',num(r.id)]])+
    note('绑定按环境、进程、分配、注册的顺序显示。以下时刻从本次尝试开始计。')+
    facts(times.map(([label,key])=>[label,msFrom(key==='release'&&!r.assessment?.released?null:r[key],t.opened_ms)]));
}

// Build timelines only when requested. Each DOM tree owns just its own authorized window.
export function bindReceipts(page,s) {
  const pending=page.querySelectorAll('.ce-receipt[data-receipt]');
  if(!pending.length) return;
  const byId=new Map();
  for(const t of attempts(s)) for(const r of t.transfers?.rows||[])byId.set(r.id,[t,r]);
  for(const line of pending) {
    const pair=byId.get(Number(line.dataset.receipt));
    if(!pair)continue;
    const fold=line.closest('details');
    const show=()=>{
      if(!fold.open || !fold.isConnected)return;
      fold.lastElementChild.innerHTML=receiptBody(...pair);
      fold.removeEventListener('toggle',show);
    };
    fold.addEventListener('toggle',show);
    show();
  }
}
function goMember(r) {
  return jump(r.node,'nodes/'+r.node)+' / '+r.port+' / '+r.shard;
}

function comparison(t) {
  const d=t.dispatch;
  const current=comparisonTable(t.comparison);
  if (!d || d.error) return note((d?.error?
    '派发回执与原始候选或记录目标不符，无法确认派发时的选择。':
    '尚未采集派发前的完整记录。')+'下表根据当前余量与接入条件复核，不代表当时的选择。')+current;
  const delta=d.delta_ms>0?'+'+ms(d.delta_ms):ms(d.delta_ms);
  const times=facts([['已记录派发',go(d.by_start)],['旁路最早首词元',go(d.by_first)],
    ['两者预计首词元差距',ms(d.shadow_gap_ms)],['客户端全程 TTFT',ms(t.client?.ttft_ms)],
    ['客户端发出 → 派发',ms(d.before_ms)],['派发 → 首词元 · 预计',ms(d.predicted_ms)],
    ['派发 → 首词元 · 实际',ms(d.after_ms)],['接单实例 · 实际减预计',delta]]);
  return times+note('下表保留派发前的候选和槽位。派发后的实测时长只属于接单实例，旁路候选没有实测值。')+
    comparisonTable(d)+detail('current-'+t.run+'-'+t.attempt,'按当前余量复核',
      note('沿用原始时间估计，按当前接入条件和剩余槽位重新核对。接单实例可能已用尽槽位。')+current);
}

function comparisonTable(v) {
  if(!v) return '';
  const max=Math.max(1,...v.rows.map(r=>r.first_ms||0));
  const rows=v.rows.map(r=>{
    const e=r.estimate;
    const key=r.instance;
    const bar=r.first_ms==null?'—':`<div class="ce-meter"><svg viewBox="0 0 100 8" preserveAspectRatio="none" aria-hidden="true">
      <rect width="100" height="8" rx="2" fill="#edf1f5"/>
      <rect width="${100*r.first_ms/max}" height="8" rx="2" fill="${key===v.by_first?'#087563':'#aab8ca'}"/>
      <rect width="${100*r.start_ms/max}" height="8" rx="2" fill="#733451"/></svg>${ms(r.first_ms)}</div>`;
    const result=r.excluded?chip(r.excluded):chips([r.fallback?badge('重算'):'',
      key===v.by_start?badge('最早开工','info'):'',key===v.by_first?badge('最早首词元','ok'):'']);
    return [go(key),...['prefill_ms','visible_ms'].map(k=>ms(e?.[k])),
      ...['work_ms','decode_ms','tail_ms'].map(k=>ms(e?.decode?.[k])),ms(r.start_ms),bar,result];
  });
  return table(['候选','预填充槽','可见','剩余计算','解码槽','交付尾段','预计开工','预计首词元','旁路核对'],rows)+
    note('深红段表示开工前的等待。按既有策略最早开工 '+go(v.by_start)+'，旁路预估最早首词元 '+go(v.by_first)+
         '。只比较具备独立接收槽、由解码产生首词元的对应依赖图。缺估计时留空。');
}

function attempt(t) {
  if(!t.prefix) return note('尝试 '+num(t.attempt)+'　'+chip(t.error));
  const client=t.client,v=t.transfers;
  const capture=chips([badge(pathName[t.path],'info'),t.error?chip(t.error):'',t.cancelled_ms?badge('已取消','warn'):'',
    t.from?go(t.from)+' → ':'',go(t.to)]);
  const summary=`<b>尝试 ${num(t.attempt)}</b> · 部署 ${num(t.deployment)} · ${short(t.opened_ms)}`;
  return `<article class="ce-attempt"><div class="ce-pair"><div>${summary}</div>${capture}</div>
    ${traceFlow(t)}
    ${facts([['逻辑输入',num(t.prefix.input)],['本地 APC 终点',num(t.prefix.local_end)],
      ['共同可读终点',num(v.contiguous_end)],['实际预填充',num(t.usage?.prefill)],
      ['实收 · B',num(v.bytes)],['未读废弃 · B',num(v.discarded)],
      ['已读未用 · B',num(t.read_unused_bytes)],['已释放',count(v.released,v.reserved)],
      ['客户端 TTFT',ms(client?.ttft_ms)],['单流解码 · token/s',num(client?.decode_tps,3)],
      ['客户端 TPOT',ms(client?.tpot_ms)],['合格 / 交付',num(client?.qualified)+' / '+num(client?.delivered)]])}
    ${lookup(t)}
    ${rankUse(t)}
    ${transfers(t)}
    ${t.comparison||t.dispatch?detail('compare-'+t.run+'-'+t.attempt,'查看 Loom 旁路对照',comparison(t)):''}
  </article>`;
}

export function consumption(s,run) {
  if(!present(s) || (run && run.kind!=='token'))return '';
  const rows=run?attempts(s).filter(t=>t.run===run.id).sort((a,b)=>a.attempt-b.attempt):[];
  const ref=run?jump('调度分析','scheduling'+(run.instance?'/'+run.instance:'')):jump('接入尝试窗口','sources/cell');
  const view=rows.length?rows.map(attempt).join(''):traceFlow(null)+
    note(!run && attempts(s).length?'选择下方任务，查看该任务的尝试、实际少算和客户端交付。':find(s));
  return box('外部状态与预填充',view,ref,
    '传输开销按尝试统计，交付按业务任务核对一次。未收到框架证据时，实际少算保持未知。');
}

export function traceList(s,instance) {
  if(!present(s))return '';
  const rows=attempts(s).filter(t=>t.to===instance.id);
  if(!rows.length) return box('客户交付与实际少算',note(find(s)),jump('接入说明','sources/cell'));
  return box('客户交付与实际少算',
    table(['任务 / 尝试','来源','消费','实际少算','实际预填充','客户端 TTFT','单流解码 · token/s','合格交付','核对'],
      rows.map(t=>[jump(t.run,'runs/'+t.run)+' / '+t.attempt,go(t.from),num(t.usage?.external_consumed),
        num(t.usage?.external_skipped),num(t.usage?.prefill),ms(t.client?.ttft_ms),num(t.client?.decode_tps,3),
        num(t.client?.qualified),t.error?chip(t.error):t.cancelled_ms?badge('已取消','warn'):badge('有回调','info')])),
    jump('查看任务','runs'),'首词元从客户端发出开始计时。单流解码按首末词元之间的间隔计算，不能代替集群持续 TPS。');
}

export function shadow(s,model) {
  if (!present(s)) return '';
  const rows=attempts(s).filter(t=>t.model===model && (t.comparison||t.dispatch));
  const body=rows.length?rows.map((t,i)=>detail('shadow-'+t.run+'-'+t.attempt,
    `<b>${esc(t.run)} · 尝试 ${t.attempt}</b> <span>记录目标 ${esc(t.to)}</span>
      <span>客户端首词元 ${ms(t.client?.ttft_ms)}</span>`,
    comparison(t)+note(jump('追踪消费与交付','runs/'+t.run)),i===0)).join(''):
    note('等待已授权的候选和时间估计。可以比较最早开工与最早首词元，两者并不总是同一实例。');
  return box('Loom · 预计首词元对照',body,chips([badge('仅旁路','info'),jump('查看任务','runs')]),
    '先检查整组部署、许可、时效和可用槽。可选状态缺失时须有本地重算估计，必要交接缺失时撤下该候选。对照结果不改变派发。');
}
