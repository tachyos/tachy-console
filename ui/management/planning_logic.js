// All decisions here are about a public manifest. The management validator
// checks the complete next generation again before enabling its download.
import {keyed} from './format.js';

export const precisions = ['FP16','BF16','FP8','INT8','INT4','FP4','mixed'];
export const features = {
  compressed_kv:'压缩 KV', shared_kv:'层间共享 KV', sliding_window:'滑动窗口',
  latent_kv:'潜变量 KV', sparse_index:'稀疏索引', linear_attention:'线性注意力', multimodal:'多模态',
};

function requireValue(test, message) {
  if (!test) throw Error(message);
}

function number(text, max, min=1) {
  const n=Number(text);
  return /^(0|[1-9][0-9]*)$/.test(text) && Number.isSafeInteger(n) && n>=min && n<=max ? n : null;
}

function newId(rows, id) {
  requireValue(typeof id==='string','请填写公开代号。');
  const ip=id.split('.');
  requireValue(/^[a-zA-Z0-9][a-zA-Z0-9_.-]{0,63}$/.test(id)
    && !(ip.length===4 && ip.every(n=>number(n,255,0)!==null)),
    '请用公开代号，首位为字母或数字，可含短横线、下划线和点，最多 64 位，不可用 IP 地址。');
  requireValue(!rows.some(r=>r.id.toLowerCase()===id.toLowerCase()), '代号已登记，请换一个代号。');
}

function next(plan, changes) {
  requireValue(Number.isSafeInteger(plan.generation+1),'当前代次已达上限，无法继续递增。');
  const draft={...plan,generation:plan.generation+1,...changes};
  requireValue(JSON.stringify(draft).length<=131072, '草稿超过 128 KiB，请先整理清单。');
  return draft;
}

export function registerModel(plan, prior, {id,precision,bytes}) {
  const weights=bytes==='' ? null : number(bytes, Number.MAX_SAFE_INTEGER);
  requireValue(bytes==='' || weights!==null, '权重请填正整数字节数，未知时留空。');
  requireValue(precision==='' || precisions.includes(precision),'目标精度无效。');
  const model={id,precision:precision||null,weights_bytes:weights};
  if (!prior) {
    newId(plan.models, id);
    requireValue(plan.models.length<64,'模型清单上限为 64 项。');
    return next(plan,{models:[...plan.models,model]});
  }
  requireValue(prior.id===id && keyed(plan.models,id)===prior,'请重新选择已登记模型。');
  requireValue(prior.precision!==model.precision || prior.weights_bytes!==weights,'登记信息未改变。');
  return next(plan,{models:plan.models.map(m=>m===prior?model:m)});
}

// Project only the documented public fields, never a file, path or observation object.
export function config(s, model) {
  const row=keyed(s.observations.models,model.id)?.config;
  if (row?.state!=='static') return null;
  const {config_dtype,quantized,layers,features,weights_bytes}=row.data;
  return {observed_at_ms:row.timestamp,config_dtype,quantized,layers,features,weights_bytes};
}

export function checks(model, cfg, tp, pp) {
  const flags=[];
  if (!model.precision) flags.push('目标精度待定');
  if (!cfg) flags.push('缺少本代模型配置');
  else {
    if (!cfg.config_dtype) flags.push('缺少配置 dtype');
    if (cfg.config_dtype && ['FP16','BF16'].includes(model.precision)
        && cfg.config_dtype!==model.precision) flags.push('目标精度与配置 dtype 不同');
    if (cfg.quantized===true) flags.push('有量化配置，须另核权重精度');
    if (cfg.quantized==null) flags.push('量化状态未知');
    if (cfg.quantized===false && ['FP8','INT8','FP4','INT4','mixed'].includes(model.precision))
      flags.push('配置未声明目标量化方案');
    if (!cfg.layers) flags.push('缺少文本层数');
    if (cfg.features.length) flags.push('特殊布局须单独验证');
    if (cfg.weights_bytes && model.weights_bytes && cfg.weights_bytes!==model.weights_bytes)
      flags.push('索引字节数与登记不符');
  }
  if (!cfg?.weights_bytes) flags.push('未提供有效索引字节数');
  if (tp>32 || pp>1) flags.push('超出单组核验范围（TP ≤ 32、PP = 1）');
  return flags;
}

export function inventory(plan) {
  const taken=new Map();
  for (const item of plan.instances) for (const row of item.allocations) {
    for (const card of row.cards) taken.set(row.node+'/'+card,item.id);
  }
  return plan.nodes.filter(node=>node.role==='nodev').map(node=>{
    const slots=Array.from({length:node.gpu_count},(_,index)=>{
      const id=node.id+'/'+index;
      return {id,index,owner:taken.get(id)};
    });
    return {node,slots,unused:slots.filter(c=>!c.owner)};
  });
}

export function shape(input) {
  const tp=number(input.tp,256), pp=number(input.pp,64);
  requireValue(tp && pp,'TP 须为 1 到 256 的整数，PP 须为 1 到 64 的整数。');
  return {tp,pp,count:tp*pp};
}

export const fits=(host,input)=>!input.gpu || host.node.gpu_model===input.gpu;

export function template(s, input) {
  const {cluster,domain,generation,models,nodes}=s.plan;
  const m=keyed(models,input.model);
  requireValue(m,'请先登记模型。');
  const {tp,pp,count}=shape(input);
  const capacity=nodes.filter(n=>n.role==='nodev' && (!input.gpu || n.gpu_model===input.gpu))
    .reduce((sum,n)=>sum+n.gpu_count,0);
  requireValue(count<=capacity,'所需卡数超过符合型号的登记卡数。');
  return {schema:'tachy.console.template.v1',cluster,domain,generation,model:m.id,
    precision:m.precision,weights_bytes:m.weights_bytes,config:config(s,m),
    gpu:input.gpu||null,tp,pp,external_reuse:false};
}

export function usable(s, record) {
  try {
    return JSON.stringify(record)===JSON.stringify(template(s,record));
  } catch { return false; }
}

// Accept only the public, unedited format emitted below. This rejects duplicate
// keys, unsupported fields and lossy number conversion before using any value.
export const serializeTemplate=t=>JSON.stringify(t,null,2);
export function parseTemplate(s, source) {
  const record=JSON.parse(source);
  requireValue(source.trim()===serializeTemplate(record) && usable(s,record),'模板与本代登记不符。');
  return template(s,record);
}

export function allocations(hosts,input) {
  return hosts.map(h=>({node:h.node.id,cards:h.unused
    .filter(c=>fits(h,input) && input.cards.has(c.id)).map(c=>c.index)})).filter(r=>r.cards.length);
}

// Prefer intact groups, then hosts with the most inventory slots. A selection
// is a suggestion only. Visibility and measured free memory are checked separately.
export function suggest(hosts,input) {
  const {count,tp}=shape(input);
  const order=hosts.filter(h=>fits(h,input) && h.unused.length)
    .sort((a,b)=>Number(b.node.id===input.node)-Number(a.node.id===input.node)
      || b.unused.length-a.unused.length);
  const primary=[],other=[];
  for (const h of order) {
    const end=Math.floor(h.unused.length/tp)*tp;
    primary.push(...h.unused.slice(0,end));
    other.push(...h.unused.slice(end));
  }
  return new Set(primary.concat(other).slice(0,count).map(c=>c.id));
}

export function assign(s, input) {
  const p=s.plan;
  if (input.ref) {
    requireValue(usable(s,input.ref) && usable(s,{...input.ref,model:input.model,
      tp:Number(input.tp),pp:Number(input.pp),gpu:input.gpu||null}),'模板依据已变化，请重新制作或解除引用。');
  }
  newId(p.instances,input.instance);
  requireValue(p.instances.length<128,'实例清单上限为 128 项。');
  requireValue(number(input.engine,65535,0)!==null,'引擎序号须为 0 至 65535，不能有前导零。');
  const row=template(s,input);
  const selected=allocations(inventory(p),input);
  const count=selected.reduce((sum,r)=>sum+r.cards.length,0);
  requireValue(input.cards.size===count && count===row.tp*row.pp,'请核对未分配卡号，卡数必须等于 TP × PP。');
  requireValue(selected.some(r=>r.node===input.node),'观测入口必须在本次选卡主机中。');
  requireValue(!p.instances.some(r=>r.node===input.node && r.engine===input.engine),
    '该入口的引擎序号已登记，请核对实例归属。');
  const item={id:input.instance,model:row.model,node:input.node,engine:input.engine,
    tp:row.tp,pp:row.pp,allocations:selected};
  return next(p,{instances:[...p.instances,item]});
}
