import {badge,esc,jump,ms,num,pct,state,table,time} from './format.js';
import {box,chips,detail,facts,note} from './cell_common.js';

const objectives=[['latency','最低 TTFT','ttft'],['throughput','最高持续 TPS','tps']];
const issues={incomplete:'缺少实例',unaligned:'采集错窗',counter_invalid:'计数不可用',native_conflict:'路径与命中冲突',
  clients_missing:'客户记录不全',quality_unknown:'质量未核验',slo_miss:'未达服务目标',delivery_mismatch:'交付超过生成量'};
const variants={A0:'冷算',A1:'原生 APC',B0:'接入无命中',B1:'双 KVBox',B2:'四 nodev',B3:'统一域',
  C1:'固定计划',C2:'排队预取',C3:'联合选路',D1:'P/D 分离'};

function history(item) {
  if (!item) return '待测量';
  if (!item.data) return state(item);
  const paths=new Set(item.data.rounds.map(r=>r.path));
  const controls=['A0','A1'].filter(k=>!paths.has(k));
  return controls.length?badge('缺 '+controls.join(' / '),'warn'):badge(item.data.rounds.length+' 轮 · 历史','info');
}

function change(v,unit) {
  if(!Number.isFinite(v)) return '—';
  return (v>0?'+':'')+num(v,3)+' '+unit;
}

function report(sample,objective) {
  if (!sample?.data) return note('请将已批准的完整档案放入观测目录。缺测不按零处理。');
  const {rounds,control:c,instances}=sample.data;
  const latency=objective==='ttft';
  const headline=latency?'客户 TTFT · P95':'生成 TPS';
  const rows=rounds.map(r=>{
    const client=r.client;
    const focus=latency?ms(client.ttft_ms?.[1]):num(r.output_tps,3);
    const delta=latency?change(r.a1_delta_ms,'ms'):change(r.a1_delta_tps,'token/s');
    const errors=r.errors.map(e=>badge(issues[e]||'待核对','warn'));
    return [r.pair,`<b>${r.path}</b> · ${variants[r.path]}`,`<b>${focus}</b>`,delta,
      pct(client.qualified,c.requests),num(client.failed)+' / '+num(client.cancelled),num(r.slo_tps,3),
      errors.length?chips(errors):badge('已核对','ok')];
  });
  const tails=rounds.map(r=>[
    r.pair+' · '+r.path,time(r.end_ms),num((r.end_ms-r.start_ms)/1000,3),
    ...[0,1,2].map(j=>ms(r.client.ttft_ms?.[j])),ms(r.client.tpot_ms?.[1]),
    num(r.output_tps,3),num(r.per_gpu,3),num(r.client.delivered),num(r.client.slo_tokens)]);
  return facts([['负载 / 预热',esc(c.workload)+' / '+num(c.warmup)],['实例 / 并发',num(instances)+' / '+num(c.concurrency)],
    ['每轮请求 / 到达率',num(c.requests)+' / '+num(c.rate_milli/1000,3)+' QPS'],
    ['权重 / 计算 / KV',esc([c.weights,c.compute,c.kv].join(' / '))]])+
    note(`要求 TTFT ≤ ${ms(c.ttft_us/1000)}，TPOT ≤ ${ms(c.tpot_us/1000)}，至少 ${num(c.minimum_basis_points/100,2)}% 请求同时达标。缺少同组原生对照或质量核验时，不显示变化量。`)+
    table(['配对','路径',headline,'相对 A1 差值','达标率','失败 / 取消','达标交付 TPS','核对'],rows)+
    detail('tails-'+sample.data.model+'-'+objective,'每轮原值与客户端时延分布',
      table(['轮次','窗口末端','时长 · s','TTFT P50','TTFT P95','TTFT P99','TPOT P95','输出 TPS','每卡 TPS','交付','达标交付'],tails));
}

function caption(title,h) {
  return `<strong>${esc(title)}</strong> ${history(h)} ${h?`<span>${time(h.timestamp)}</span>`:''}`;
}

export function profiles(s) {
  const list=s.cell?.profiles;
  if(!list?.length)return '';
  const summary=list.map(m=>[jump(m.model,'models/'+m.model),...objectives.map(([key])=>history(m[key])),
    chips(objectives.map(([,title,objective])=>`<button class="link" data-sheet="${objective}" data-model="${esc(m.model)}"
      type="button" aria-label="下载 ${esc(m.model)} ${title} 采集表">${objective.toUpperCase()} 采集表</button>`))]);
  const items=list.map(m=>objectives.map(([key,title,objective])=>
    m[key]?detail('history-'+key+'-'+m.model,caption(m.model+' · '+title,m[key]),report(m[key],objective)):'').join('')).join('');
  return box('模型测量档案',table(['目标模型','最低 TTFT','最高持续 TPS','下载空白表'],summary)+
    note('每个目标单独测量。A0 关闭原生前缀缓存与外部共享，A1 保留调优后的原生前缀缓存。随后按相同条件加测外部路径。')+
    items,jump('归档步骤','sources/profiles'),
    '档案只保留历史对照。首词元从客户端发出请求到收到第一个实际生成词元。持续 TPS 使用同模型、同窗口的生成增量。差值为本轮减 A1，不直接说明原因。');
}

export function blankProfile(plan,model,objective) {
  const control={};
  for(const key of ['revision','tokenizer','hardware','layout','backend','weights','compute','kv','workload',
    'seed','warmup','requests','concurrency','rate_milli','ttft_us','tpot_us','minimum_basis_points'])control[key]=null;
  const cycle=path=>({pair:1,path,apc:path==='A1',external:false,quality_checked:false,
    control:{...control},start_ms:null,end_ms:null,
    engines:plan.instances.filter(i=>i.model===model).map(()=>null),clients:[]});
  return {schema:'tachy.console.profile.v1',source:null,observed_at_ms:null,
    cluster:plan.cluster,domain:plan.domain,generation:plan.generation,model,objective,rounds:['A0','A1'].map(cycle)};
}

export function initSheets(page,save,get) {
  page.addEventListener('click',event=>{
    const btn=event.target.closest('[data-sheet]');
    const plan=get()?.plan;
    if(!btn || !plan)return;
    const {sheet:key,model}=btn.dataset;
    const objective=objectives.find(o=>o[2]===key);
    if(!objective || !plan.models.some(m=>m.id===model))return;
    save(objective[0]+'.'+model+'.draft.json',blankProfile(plan,model,key));
  });
}
