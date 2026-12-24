import {esc, num, ms, time, data, label, badge, jump, bar, metric, tiles, heading, section, table} from './format.js';
import {tabs, clock, measured, status, muted, countPair, panel} from './insights_ui.js';
import {scheduling, analytics} from './insights_timing.js';
import {gpus, storage} from './insights_hardware.js';

function probes(services) {
  const names = {'tachy-console':'Console', loom:'Loom', 'warp-provider':'Warp', 'tachy-infer':'Infer'};
  return section('本机控制服务',services.length?`<div class="ix-probes">${services.map(r=>
    `<div><div><b>${esc(names[r.service] || r.service)}</b>${badge(label(r.state),r.state==='responding'?'ok':'warn')}</div>
      ${muted(`控制接口 · ${r.port}`)}</div>`).join('')}</div>`:panel('尚未收到本机健康检查结果。'),
    jump('接入检查','sources'),'健康检查仅说明控制接口的响应情况。推理、卡位和缓存需要各自的观测。');
}

// Freshness and reported faults are independent. A fresh counter can still report errors.
function samples(s) {
  const rows=[];
  function add(subject,name,item,target,issue) {
    const kind=['disabled','missing',undefined].includes(item?.state)?'gap'
      :item.state==='current' && !issue?'ok':'attention';
    rows.push({kind,subject,name,item,target,issue});
  }
  const o=s.observations;
  for (const h of o.hosts) {
    const link=data(h.link);
    const problem=link && (link.up===false?'末帧链路断开'
      :link.rx_errors || link.tx_errors || link.rx_dropped || link.tx_dropped?'有错误或丢包':'');
    add(h.id,'主机与设备',h.host,'nodes/'+h.id);
    add(h.id,'KV 池',h.pool,'storage/'+h.id,measured(h.pool)?.stats.io_failures?'有 I/O 失败记录':'');
    add(h.id,'网卡',h.link,'storage/'+h.id,problem);
  }
  for (const e of o.engines) {
    const conn=data(e.connector), candidate=data(e.candidate);
    add(e.id,'vLLM 采样',e.live,'performance/'+e.id);
    add(e.id,'连接器',e.connector,'deployments/'+e.id,conn && (conn.vllm!=='verified' || conn.sdk!=='linked')?'预检未通过':'');
    const boundary=candidate && (candidate.candidate_tokens==null?'候选上限未知'
      :candidate.within_bound==null?'回调边界待核验':!candidate.within_bound?'超过上限':'');
    add(e.id,'候选上限',e.candidate,'deployments/'+e.id,boundary);
  }
  const ring=data(o.domain)?.ring;
  add(s.plan.domain,'共享域成员环',o.domain,'data-layer',ring==='mismatch'?'成员顺序不符':ring==='unverified'?'未核验':'');
  return rows;
}

function pulse(engine,history) {
  const live=data(engine.live);
  if (!live) return status(engine.live);
  const frames=(history?.get(engine.id)||[]).slice(-30).filter(r=>
    ['instance','node','model','engine','cluster','domain','generation','source'].every(k=>r[k]===live[k])
    && r.end_ms<=live.end_ms && Number.isFinite(r.metrics.output_tps));
  if (frames.at(-1)?.end_ms!==live.end_ms) frames.push(live);
  const peak=Math.max(...frames.map(r=>r.metrics.output_tps));
  // Discrete samples in receipt order. No interpolation over observation gaps.
  const bars=frames.map((r,i)=>{
    const h=34*r.metrics.output_tps/(peak || 1);
    return `<rect x="${(30-frames.length+i)*7}" y="${36-h}" width="5" height="${h}" rx="1">
      <title>${clock(r.end_ms)} · ${num(r.metrics.output_tps,3)} token/s</title></rect>`;
  }).join('');
  return `<svg class="ix-pulse" viewBox="0 0 210 38" role="img" aria-label="${frames.length} 个窗口，最高 ${num(peak,3)} token/s">
    <path d="M0 36.5H210"/><path d="M0 18.5H210" stroke-dasharray="3 3"/>${bars}</svg>`;
}

function monitor(s,id,history) {
  const rows=samples(s), services=s.services||[];
  const count=key=>rows.filter(r=>r.kind===key).length;
  const mode=['attention','gap','ok','all'].includes(id)?id:count('attention')?'attention':'all';
  const selected=rows.filter(r=>mode==='all' || r.kind===mode);
  const filter=tabs('按采集状态筛选',[['monitor/all','全部'],['monitor/attention',`需核对 ${count('attention')}`],
    ['monitor/gap',`待接入 ${count('gap')}`],['monitor/ok','其余已观测']],'monitor/'+mode);
  const items=selected.map(r=>{
    const stamp=r.item?.timestamp;
    const age=Number.isFinite(stamp)?s.now_ms-stamp:null;
    const fresh=r.item?.state!=='stale' && age!=null && age>=0 && age<=s.ttl_ms;
    const flags=r.issue?(r.item.state==='current'?'':status(r.item)+' ')+badge(r.issue,'warn'):status(r.item);
    return [jump(r.subject,r.target),esc(r.name),flags,
      stamp?clock(stamp):'—',age!=null && age>=0?`<div class="capacity">${num(age/1000,3)} s${
        fresh?bar(s.ttl_ms-age,s.ttl_ms,'距过期剩余时间'):''}</div>`:'—'];
  });
  const engines=s.observations.engines.map(e=>{
    const live=data(e.live), m=live?.metrics;
    return [jump(e.id,'performance/'+e.id),pulse(e,history),num(m?.output_tps,3),
      ms(m?.ttft_ms[1]),ms(m?.queue_ms?.[1]),num(m?.waiting),clock(live?.end_ms)];
  });
  return heading('监控中心','从控制接口、实例输出和采集异常定位需要复核的来源。',jump('采集指南','sources','btn'))+
    tiles(metric('控制接口响应',services.length?countPair(services.filter(r=>r.state==='responding').length,services.length):'—','',
        '仅限本机健康检查','services'),
      metric('已观测且无告警',countPair(count('ok'),rows.length),'','仅统计下列采集来源','clock'),
      metric('需核对',num(count('attention')),'项','异常、过期或证据不完整','sources'),
      metric('待接入',num(count('gap')),'项','缺少采样或尚未配置','config'))+
    probes(services)+
    section('实例输出轨迹',table(['实例','本次会话','输出 token/s','TTFT P95','排队 P95','等待中','窗口结束'],engines,
      `还没有登记推理实例。${jump('添加实例','config')}`),jump('查看调度分析','scheduling'),
      '只展示当前有读数的实例轨迹。每行按自己的峰值绘制最近 30 个窗口，横向为采样顺序，断点不插值。')+
    section('采集核对',table(['对象','来源','检查结果','采样时刻','样本年龄'],items,'此筛选下没有记录。'),filter,
      `按 ${time(s.now_ms)} 核对。条带表示 ${num(s.ttl_ms/1000)} 秒有效期内的剩余占比。未采集与零值分开显示。`);
}

export const insights = {monitor, scheduling, analytics, gpus, storage};
