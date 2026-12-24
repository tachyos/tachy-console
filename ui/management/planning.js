import {requirements} from './cell_instance.js';
import {esc, num, time, gib, option, badge, state, label, keyed, data, heading, table, section, jump, icon, bar} from './format.js';
import {precisions, features, config, checks, inventory, shape, fits, registerModel, template,
  parseTemplate, serializeTemplate, usable, allocations, suggest, assign} from './planning_logic.js';
import {openDraft} from './workspace.js';

let session;
export function clearPlanning() { session=null; }

const actions=html=>`<div class="actions">${html}</div>`;
const button=(action,text,attrs='',cls='btn')=>
  `<button type="button" class="${cls}" data-p-action="${action}" ${attrs}>${text}</button>`;
const submit=text=>`<button class="btn primary" type="submit">${text}</button>`;
const feedback='<p id="plan-message" role="status"></p>';
const bytes=n=>n ? `${num(n)} B · ${gib(n)}` : '待补充';
const quant=c=>c?.quantized==null?'量化未知':c.quantized?'有量化声明':'明确无量化';
const flags=c=>c?.features.map(k=>features[k]).join(' · ')||'';
const changedIndex=(f,c)=>f.adopted && (!f.bytes || f.adopted.bytes!==c?.weights_bytes ||
  f.adopted.timestamp!==c?.observed_at_ms);
const values=rows=>`<dl>${rows.map(([a,b])=>`<dt>${a}</dt><dd>${b}</dd>`).join('')}</dl>`;
const select=(name,title,opts,locked=false)=>`<label>${title}<select id="plan-${name}" name="${name}"
  ${locked?'disabled':''}>${opts}</select></label>`;
const field=(key,title,value,attrs='')=>`<label>${title}<input id="plan-${key}" name="${key}"
  value="${esc(value)}" autocomplete="off" ${attrs}></label>`;
const details=(model,c,tp,pp)=>{
  const list=checks(model,c,tp,pp);
  return `<p class="plan-issues">${list.map(t=>`<span>${esc(t)}</span>`).join('')}</p>`+
    `<p>${flags(c)?esc(flags(c))+'。':''}当前只支持单组、未量化的 FullAttention 核对。还需检查实机张量、逐层注册与账号隔离。外部 KV 复用未放行。</p>`;
};

function modelForm(s, edit) {
  const prior=keyed(s.plan.models,edit.editing);
  const cfg=prior && config(s,prior);
  const index=cfg?.weights_bytes;
  if (changedIndex(edit,cfg)) edit.bytes='';
  return section(prior?'更新登记 · '+prior.id:'登记新模型',
    `<form id="plan-register" class="prose" autocomplete="off" novalidate>
      <div class="fields plan-register">
        ${field('id','模型代号',edit.id,prior?'readonly':'maxlength="64" required placeholder="公开代号"')}
        ${select('precision','目标精度',option('','待核对',edit.precision)+
          precisions.map(v=>option(v,v==='mixed'?'混合精度':v,edit.precision)).join(''))}
        ${field('bytes','登记的权重字节数',edit.bytes,'inputmode="numeric" maxlength="16" placeholder="未知时留空"')}
      </div>
      ${actions(submit('生成模型清单草稿')+(index?button('adopt','采用索引字节数'):'')+
        (!prior && s.plan.models.length?button('reset','返回已登记模型'):''))}
      ${feedback}
    </form>`,badge('本地草稿','info'),
    '只填已获准公开的代号和核实值。更改清单会进入下一代，原观测需重新采集。');
}

function evidence(s,m) {
  const c=config(s,m);
  const source=keyed(s.observations.models,m.id)?.config;
  const items=s.plan.instances.filter(i=>i.model===m.id);
  const probes=items.map(i=>{
    const obs=keyed(s.observations.engines,i.id), result=data(obs.connector);
    const candidate=data(obs.candidate);
    return [jump(i.id,'deployments/'+i.id),`${i.tp} × ${i.pp}`,
      result?(result.vllm==='missing'?'未安装':label(result.vllm)):state(obs.connector),
      result?label(result.sdk):'—',candidate?.within_bound==null?'未核实':
        candidate.within_bound?badge('单次在界内','info'):badge('超出边界','bad'),
      state(obs.live,'有窗口'),jump('核对性能','performance/'+i.id)];
  });
  const command=`python3 -B tachy-connector/adapters/vllm/check_model.py --cluster ${s.plan.cluster} --domain ${s.plan.domain} --generation ${s.plan.generation} --model ${m.id} --config "$CONFIG" --index "$INDEX" --output "obs/model.${m.id}.json"`;
  return section(m.id+' · 配置与索引',`<div class="pair plan-evidence"><div>
    <h3>${c?badge('本代配置','info'):state(source)} <small>${time(c?.observed_at_ms)}</small></h3>
    ${values([['目标精度',esc(m.precision||'待定')],['配置声明',esc(c?.config_dtype||'—')+' · '+quant(c)],
      ['文本层数',num(c?.layers)],['清单权重',bytes(m.weights_bytes)],['索引声明',bytes(c?.weights_bytes)],
      ['规划实例',num(items.length)+' 个']])}</div>
    <div><h3>布局核对</h3>${details(m,c)}
      ${actions(jump('制作模板','templates/'+m.id,'btn primary')+jump('数据来源','sources/m/'+m.id,'btn'))}</div></div>
    ${probes.length?table(['关联实例','TP × PP','vLLM V1 预检','SDK','候选上界','引擎窗口','观测'],probes):''}
    <div class="prose plan-source">
      <h3>在模型所在主机核对本地文件</h3>
      <p>CONFIG 指向 config.json，INDEX 指向同目录的 safetensors 权重索引。无索引时删去 --index "$INDEX"。只接收脱敏结果，原始文件留在受控主机。</p>
      <div class="snippet"><code>${esc(command)}</code><button type="button" data-copy aria-label="复制模型核对命令">${icon('copy',16)}</button></div>
    </div>`,badge('代次 '+s.plan.generation),
    '索引声明取自 metadata.total_size。模型张量精度、运行显存和可加载性需分别核验。');
}

function models(s, id) {
  const edit=begin(s,'models',id);
  const current=keyed(s.plan.models,edit.model);
  const rows=s.plan.models.map(m=>{
    const cfg=config(s,m);
    const target=m.precision||'待定';
    const configTag=cfg?esc(cfg.config_dtype||'—')+' · '+quant(cfg):state(keyed(s.observations.models,m.id)?.config);
    const links=s.plan.instances.filter(i=>i.model===m.id);
    return [jump(m.id,'models/'+m.id)+(m===current && edit.editing?' '+badge('当前','info'):''),
      esc(target),configTag,gib(cfg?.weights_bytes),cfg?cfg.features.length?badge('特殊布局','warn'):'待注册':'—',
      num(links.length),jump('制作模板','templates/'+m.id)];
  });
  return wrap(heading('模型仓库','按清单与本代配置核对模型。登记和推理实例数量都不能证明模型已加载。',
      jump('推理模板',current?'templates/'+current.id:'templates','btn'))+
    section('模型清单',table(['模型','目标精度','配置声明','索引体积','布局','规划实例','下一步'],rows,
      '尚无登记模型。填写下方表单后可导出下一代清单。'),actions(badge(num(rows.length)+' 项')+
        (edit.editing?button('new','登记新模型'):'')),'点击模型代号核对来源、目标与缺项。')+
    (edit.editing && current ? evidence(s,current):'')+requirements(s,current?.id)+modelForm(s,edit));
}

function begin(s,page,id) {
  const key=JSON.stringify(s.plan);
  if (session?.identity!==key) session={identity:key,forms:{},saved:[],hosts:inventory(s.plan)};
  const m=keyed(s.plan.models,id);
  const route=m?.id||'';
  session.s=s;
  session.page=page;
  let input=session.forms[page];
  if (!input || input.route!==route) {
    const model=m||s.plan.models[0];
    const base={route,model:model?.id};
    input=page==='models'?{...base,editing:model?.id,id:model?.id||'',precision:model?.precision||'',
      bytes:String(model?.weights_bytes??'')}:{...base,tp:String(session.hosts[0]?.node.gpu_count||1),
      pp:'1',gpu:'',cards:new Set(),node:'',engine:'',instance:'',ref:null};
    session.forms[page]=input;
  }
  return input;
}

const wrap=html=>`<div id="planning">${html}</div>`;
const title=(name,sub,model)=>heading(name,sub,jump('模型仓库',model?'models/'+model:'models','btn'));
const unavailable=()=>section('补充清单',`<div class="prose">${session.s.plan.models.length?'请登记有 GPU 的计算节点。':'请先登记模型和目标精度。'}
  ${actions(jump('登记模型','models')+jump('集群清单','config'))}</div>`);

function fields(input,studio=false) {
  const {s,hosts}=session;
  const lock=!!input.ref;
  const gpuTypes=[...new Set(hosts.map(h=>h.node.gpu_model))];
  const shapeFields=select('model','模型',s.plan.models.map(m=>option(m.id,m.id,input.model)).join(''),lock)+
    select('gpu','GPU 型号',option('','全部登记型号',input.gpu)+gpuTypes.map(g=>option(g,g,input.gpu)).join(''),lock)+
    field('tp','张量并行 · TP',input.tp,'inputmode="numeric" maxlength="3" '+(lock?'readonly':''))+
    field('pp','流水线并行 · PP',input.pp,'inputmode="numeric" maxlength="2" '+(lock?'readonly':''));
  const serviceFields=studio ? `<div class="fields plan-register">
    ${field('instance','新实例代号',input.instance,'maxlength="64" placeholder="填写公开代号"')}
    ${select('node','观测入口',option('','请选择选卡主机',input.node)+hosts.filter(h=>fits(h,input))
      .map(h=>option(h.node.id,h.node.id,input.node)).join(''))}
    ${field('engine','引擎序号',input.engine,'inputmode="numeric" maxlength="5" placeholder="0 至 65535"')}
  </div>`:'';
  return `<div class="fields plan-shape">${shapeFields}</div>${serviceFields}`;
}

function presets(input) {
  const {hosts,s}=session;
  const available=hosts.filter(h=>fits(h,input));
  const sample=available[0]?.node;
  const preset=(tp,pp,name)=>button('shape',esc(name)+` · TP${tp} × PP${pp}`,`data-tp="${tp}" data-pp="${pp}"`);
  const sizes=[...new Set(available.map(h=>h.node.gpu_count))];
  const devices=sizes.map(n=>preset(n,1,'单机')).join('')+
    (sizes.length===1 && available.length>1 ? preset(sample.gpu_count,available.length,num(available.length)+' 台'):'');
  const instances=s.plan.instances.filter(i=>i.model===input.model);
  return actions(devices)+(!instances.length?'':`<label class="pick">沿用登记的并行度
    <select id="plan-origin">${option('','选择来源实例')+instances
      .map(i=>option(i.id,`${i.id} · TP${i.tp} × PP${i.pp}`)).join('')}</select></label>`);
}

function preview(input,studio) {
  const {s,hosts}=session;
  const model=keyed(s.plan.models,input.model), c=config(s,model);
  const chosen=allocations(hosts,input);
  const n=chosen.reduce((sum,row)=>sum+row.cards.length,0);
  const free=hosts.reduce((sum,h)=>sum+(fits(h,input)?h.unused.length:0),0);
  let required=0,issues='';
  try { required=shape(input).count; } catch(e) {issues=esc(e.message);}
  const label=studio?'已选':'清单未分配';
  const status=studio?n:free;
  const rows=[['模型',jump(model.id,'models/'+model.id)],['目标 · 配置 dtype',
    esc(model.precision||'待定')+' · '+esc(c?.config_dtype||'未知')],
    ['登记 · 索引权重',gib(model.weights_bytes)+' · '+gib(c?.weights_bytes)],['清单未分配',num(free)+' 张']];
  if (studio) {
    let nominal=0,measured=0,seen=0;
    for (const row of chosen) {
      nominal+=keyed(s.plan.nodes,row.node).gpu_gb*row.cards.length;
      const gpus=data(keyed(s.observations.hosts,row.node)?.host)?.gpus;
      for (const id of row.cards) {
        const gpu=gpus?.find(g=>g.index===id);
        if (gpu) {seen++; measured+=gpu.total_mib-gpu.used_mib;}
      }
    }
    rows.push(['规划主机',num(chosen.length)+' 台'],['标称显存',num(nominal)+' GB'],
      ['已有观测的卡位',seen?`${num(seen)} / ${num(n)} 张`:'—'],
      ['观测未用显存',seen && seen===n?num(measured)+' MiB':'—']);
    if (required && n!==required) issues=n<required?`还需选择 ${required-n} 张卡`:`请减少 ${n-required} 张卡`;
    if (n && input.node && !chosen.some(r=>r.node===input.node)) issues+=' 请从选卡主机中指定入口。';
    if (input.node && s.plan.instances.some(i=>i.node===input.node && i.engine===input.engine))
      issues+=' 入口与引擎序号已被其他实例登记。';
    if (n===required && n) {
      const oversize=[['清单登记',model.weights_bytes],['索引声明',c?.weights_bytes]]
        .filter(([,bytes])=>bytes>nominal*1e9).map(([source])=>source);
      if (oversize.length)
        issues+=` ${oversize.join('与')}的体积超过标称显存总量，请核实权重分片和存放方式。`;
    }
    if (required && n && chosen.some(r=>r.cards.length%Number(input.tp)))
      issues+=' 跨机 TP 需核对高速互联与分片分布。';
    if (input.ref && !usable(s,input.ref)) issues='模板依据已变化，请重新制作或解除引用。';
  }
  if (required>free) issues+=' 清单内可选卡位不足。';
  if (s.connector_budget) rows.push(['每卡中转估算',gib(s.connector_budget.per_worker_gpu_bytes)],
    ['每调度进程主存估算',gib(s.connector_budget.per_scheduler_host_bytes)]);
  return `<div class="plan-count"><span>${label} <strong>${num(status)}</strong> 张</span>
    <span>需要 ${required?num(required):'—'} 张</span></div>
    ${bar(Math.min(status,required),required,'按并行度核对卡位')}<p class="amber">${issues}</p>${values(rows)}
    ${details(model,c,Number(input.tp),Number(input.pp))}
    ${jump('核对分配与共享域预算','data-layer')}`;
}

const summary=(input,studio)=>section('核对清单',
  `<div id="plan-preview" class="prose" aria-live="polite">${preview(input,studio)}</div>`,
  badge('规划','info'),session.s.connector_budget?
    '卡位按清单统计。主存与显存估算只计六成员环的连接缓冲，需另核权重、KV、工作区和系统余量。':
    '卡位按清单统计。当前未匹配四个 nodev 和两个 KVBox 的六成员预算。');


const refLabel=t=>`${t.model} · TP${t.tp} × PP${t.pp} · ${t.gpu||'任意型号'}`;
const fileControl=`<label class="btn upload">导入本代模板<input id="plan-file" type="file" accept=".json,application/json"></label>`;

function templates(s,id) {
  const input=begin(s,'templates',id);
  const top=title('推理模板','从本代模型和机器规格选择并行度。模板只保留公开参数，可带到计划工作台。',input.model);
  if (!input.model || !session.hosts.length) return wrap(top+unavailable());
  const builder=section('制作模板',`<form class="prose" id="plan-template" novalidate>
    ${fields(input)}
    <h3>按登记库存起草</h3>${presets(input)}
    <p>单机使用该机型的登记卡数。多机示意按每台一个流水线阶段起草。请结合模型分片要求调整 TP 和 PP。</p>
    ${actions(submit('保存到本页')+button('export',icon('export',16)+'下载模板')+button('use','带到工作台'))}
    ${feedback}
  </form>`,badge('代次 '+s.plan.generation),
    '仅保留在当前管理会话，刷新浏览器、切换清单或断线后清除。建议下载留存。');
  const rows=session.saved.map((t,index)=>{
    const valid=usable(s,t);
    return [jump(t.model,'models/'+t.model),esc(t.precision||'待定'),esc(t.gpu||'任意型号'),`${t.tp} × ${t.pp}`,
      t.config?time(t.config.observed_at_ms):'未采集',valid?badge('本代草稿','info'):badge('依据已变','warn'),
      actions((valid?button('use','复用',`data-index="${index}"`,'link')+
        button('export','下载',`data-index="${index}"`,'link'):'')+button('remove','移除',`data-index="${index}"`,'link'))];
  });
  return wrap(top+`<div class="plan-columns">${builder}${summary(input,false)}</div>`+
    section('本页模板',table(['模型','目标精度','GPU 型号','TP × PP','配置采集','状态','操作'],rows,
      '保存后可反复引用，或导入此前下载的本代模板。'),fileControl,
      '导入仅接受此页导出的公开 JSON 模板。模型配置、集群、共享域或代次变化时，请重新核对。'));
}

function cardRows(s,input) {
  return `<fieldset class="plan-cards"><legend>物理卡号 · 按主机选择</legend>${session.hosts.map((h,i)=>{
    const scope=fits(h,input);
    const name=h.node.id;
    const observed=keyed(s.observations.hosts,name)?.host;
    const chips=h.slots.map(({id,index,owner})=>{
      const info=owner?'已分配给 '+owner:!scope?'型号未选中':'清单未分配';
      const label=esc(`${name} GPU ${index} · ${info}`);
      return `<label title="${label}"><input id="plan-card-${i}-${index}" type="checkbox" name="card"
        aria-label="${label}" value="${esc(id)}" ${owner||!scope?'disabled':''} ${input.cards.has(id)?'checked':''}>
        <span>${num(index)}</span></label>`;
    }).join('');
    return `<div class="plan-host">
      <div class="plan-host-info">${jump(name,'nodes/'+name)}${state(observed)}
        <small>${esc(h.node.gpu_model)} · ${h.node.gpu_gb} GB / 卡</small></div>
      <div class="gpu-list">${chips}</div>
      ${button('host','切换整机',`data-index="${i}" aria-label="切换 ${esc(name)} 的可选卡" ${scope&&h.unused.length?'':'disabled'}`,'link')}
    </div>`;
  }).join('')}</fieldset>`;
}

function studio(s,id) {
  const input=begin(s,'studio',id);
  const top=title('计划工作台','为一个新实例选择物理卡。生成的下一代草稿将送至集群清单核验。',input.model);
  if (!input.model || !session.hosts.length) return wrap(top+unavailable());
  const reference=input.ref?actions(badge('已引用模板','info')+`<span>${esc(refLabel(input.ref))}</span>`+button('detach','解除引用','','link')):
    actions(`<label class="pick">引用模板<select id="plan-choice">
      ${option('','手动填写')+session.saved.map((t,i)=>usable(s,t)?option(i,refLabel(t)):'').join('')}</select></label>`+
      jump('制作模板','templates/'+input.model)+fileControl);
  const form=section('实例与卡位',`<form class="prose" id="plan-allocation" novalidate>
    ${reference}${fields(input,true)}
    ${actions(button('suggest','按库存预选')+button('clear','清空选卡')+'<span class="muted">划线卡位已分配或型号不符</span>')}
    ${cardRows(s,input)}
    ${actions(submit('核验实例分配草稿')+jump('审批与提议','approvals'))}
    ${feedback}
  </form>`,badge('代次 '+s.plan.generation),
  '预选优先保留同机 TP 分组。核对真实卡号、入口与引擎序号后再生成。此操作不写入清单，不授予租约或执行部署。');
  return wrap(top+`<div class="plan-columns">${form}${summary(input,true)}</div>`);
}

export const planning={models,templates,studio};

function draw(focusId) {
  const {page,s,forms}=session;
  const current=document.getElementById('planning');
  if (!current) return;
  current.outerHTML=planning[page](s,forms[page].route);
  if (focusId) document.getElementById(focusId)?.focus({preventScroll:true});
}

function message(text,error=false) {
  const box=document.getElementById('plan-message');
  if (!box) return;
  box.textContent=text;
  box.className=error?'error':'valid';
}

function cacheTemplate(record) {
  const same=session.saved.find(t=>serializeTemplate(t)===serializeTemplate(record));
  if (same) return same;
  if (session.saved.length>=64) throw Error('本页已保存 64 个模板，请先移除不再需要的模板。');
  session.saved.push(record);
  return record;
}

function selectTemplate(t) {
  if (!usable(session.s,t)) throw Error('模板依据已变化，请重新制作。');
  const current=session.forms.studio;
  session.forms.studio={route:t.model,
    model:t.model,tp:String(t.tp),pp:String(t.pp),gpu:t.gpu||'',ref:t,
    cards:new Set(),node:'',engine:current?.engine||'',instance:current?.instance||''};
  if (location.hash!=='#studio/'+t.model) location.hash='studio/'+t.model;
  else draw();
}

function download(t) {
  const url=URL.createObjectURL(new Blob([serializeTemplate(t)],{type:'application/json'}));
  const a=document.createElement('a');
  a.download=`template.${t.model}.tp${t.tp}.pp${t.pp}.json`;
  a.href=url;
  a.click();
  setTimeout(()=>URL.revokeObjectURL(url),1000);
}

function propose(selected) {
  const {page,forms,hosts}=session;
  const f=forms[page];
  f.cards=selected;
  if (!f.node) f.node=allocations(hosts,f)[0]?.node||'';
}

function eventInput(event) {
  if (!session || !event.target.closest('#planning')) return;
  session.importing=null;
  const el=event.target;
  const f=session.forms[session.page];
  message('');
  if (el.name==='card') {
    if (el.checked) f.cards.add(el.value);
    else f.cards.delete(el.value);
    if (!f.node && el.checked) document.getElementById('plan-node').value=f.node=el.value.split('/')[0];
  } else if (['tp','pp','node','instance','engine','id','precision','bytes'].includes(el.name)) {
    f[el.name]=el.value;
    if (el.name==='bytes') f.adopted=null;
  }
  const right=document.getElementById('plan-preview');
  if (right) right.innerHTML=preview(f,session.page==='studio');
}

async function change(event) {
  if (!session || !event.target.closest('#planning')) return;
  session.importing=null;
  const el=event.target, {forms,page,s,saved}=session;
  const f=forms[page];
  if (el.id==='plan-file') {
    const file=el.files[0];
    if (!file) return;
    el.value='';
    // A later selection, a manual edit or a repaint supersedes this read.
    const ticket=Symbol(), route=location.hash;
    session.importing=ticket;
    const pending=()=>session?.importing===ticket && session.page===page && location.hash===route && el.isConnected;
    try {
      if (file.size>8192) throw Error();
      const text=new TextDecoder('utf-8',{fatal:true}).decode(await file.arrayBuffer());
      if (!pending()) return;
      const t=cacheTemplate(parseTemplate(session.s,text));
      if (page==='studio') selectTemplate(t);
      else draw();
      message('已导入本代模板。');
    } catch {
      if (pending()) message('无法导入。请选择与本代模型配置相符的公开模板文件（8 KiB 以内）。',true);
    } finally {
      if (session?.importing===ticket) session.importing=null;
    }
  } else if (el.id==='plan-choice' && el.value!=='') {
    selectTemplate(saved[Number(el.value)]);
  } else if (el.id==='plan-origin') {
    const i=keyed(s.plan.instances,el.value);
    if (i) { f.tp=String(i.tp); f.pp=String(i.pp); draw('plan-tp'); }
  } else if (el.name==='model' || el.name==='gpu') {
    f[el.name]=el.value;
    if (page==='studio') { f.node=''; f.cards.clear(); }
    if (el.name==='model') {
      f.route=el.value;
      location.hash=page+'/'+el.value;
    }
    draw(el.id);
  }
}

function click(event) {
  const el=event.target.closest('#planning [data-p-action]');
  if (!session || !el) return;
  session.importing=null;
  const {forms,page,s,saved,hosts}=session;
  const f=forms[page], {pAction,index}=el.dataset;
  try {
    if (pAction==='new') {
      Object.assign(f,{editing:null,id:'',precision:'',bytes:'',adopted:null});
      draw();
      document.getElementById('plan-id').focus();
    } else if (pAction==='reset') {
      const route=f.route;
      delete forms.models;
      document.getElementById('planning').outerHTML=models(s,route);
    } else if (pAction==='adopt') {
      const cfg=config(s,keyed(s.plan.models,f.editing));
      f.bytes=String(cfg.weights_bytes);
      f.adopted={bytes:cfg.weights_bytes,timestamp:cfg.observed_at_ms};
      draw('plan-bytes');
    } else if (pAction==='shape') {
      f.tp=el.dataset.tp; f.pp=el.dataset.pp;
      draw('plan-tp');
    } else if (pAction==='remove') {
      const [deleted]=saved.splice(Number(index),1);
      if (forms.studio?.ref===deleted) forms.studio.ref=null;
      draw();
    } else if (pAction==='use' || pAction==='export') {
      const t=index===undefined?template(s,f):saved[Number(index)];
      if (!usable(s,t)) throw Error('模板依据已变化，请重新制作。');
      if (pAction==='export') download(t);
      else selectTemplate(cacheTemplate(t));
    } else if (pAction==='detach') {
      f.ref=null;
      draw('plan-model');
    } else if (pAction==='host') {
      const h=hosts[Number(index)];
      const add=h.unused.some(c=>!f.cards.has(c.id));
      for (const c of h.unused) add?f.cards.add(c.id):f.cards.delete(c.id);
      propose(f.cards);
      draw();
    } else if (pAction==='suggest' || pAction==='clear') {
      if (pAction==='clear') f.node='';
      propose(pAction==='suggest'?suggest(hosts,f):new Set());
      draw();
    }
  } catch(e) { message(e.message,true); }
}

function submitForm(event) {
  if (!session || !event.target.closest('#planning')) return;
  session.importing=null;
  event.preventDefault();
  const {s,forms,page}=session;
  const f=forms[page];
  try {
    if (page==='models') {
      const prev=keyed(s.plan.models,f.editing);
      if (f.adopted && changedIndex(f,config(s,prev))) throw Error('索引已变化，请重新核对登记值。');
      openDraft(registerModel(s.plan,prev,f));
    } else if (page==='templates') {
      cacheTemplate(template(s,f));
      draw();
      message('已保存，可在计划工作台引用。');
    } else openDraft(assign(s,f));
  } catch(e) { message(e.message,true); }
}

if (typeof document!=='undefined') {
  document.addEventListener('input',eventInput);
  document.addEventListener('change',change);
  document.addEventListener('click',click);
  document.addEventListener('submit',submitForm);
}
