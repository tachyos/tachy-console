// Operator-supplied configuration only. All changes round-trip through the plan validator.
import {esc,num,gib,section,table,badge,state,keyed,jump,choose} from './format.js';
import {openDraft} from './workspace.js';
const formValues=new Map();
export function resetPools() {
  formValues.clear();
}

export function budgets(s) {
  const costs=s.connector_budget;
  const rows=s.plan.nodes.map((node,i)=>{
    const host=keyed(s.observations.hosts,node.id).host;
    const total=host.data?.ram?.total_bytes;
    const count=s.plan.instances.filter(x=>x.node===node.id).length;
    const estimate=costs?costs.per_scheduler_host_bytes*count:null;
    const input=(key,initial,min,max,label)=>`<input type="number" step="1" min="${min}" max="${max}"
      name="${key}" id="budget-${key}" aria-label="${node.id} ${label}" value="${esc(formValues.get(key)??initial)}"
      ${min===0?'required':'placeholder="未填写"'}>`;
    return [jump(node.id,'nodes/'+node.id),input('w'+i,node.weight,0,16,'权重'),
      input('p'+i,node.pool_gib,1,1048576,'主机池预算 GiB'),gib(total),
      count?gib(estimate):'—',`<span id="pool-state-${i}">${summary(total,estimate,Number(formValues.get('p'+i)??node.pool_gib))}</span>`];
  });
  return section('调整 KV 共享域规划',`<form id="pools">
    ${table(['成员','权重','主机池 · GiB','主机总内存','调度端缓冲估算','总量核对'],rows)}
    <div class="pool-actions"><button type="submit" class="btn primary">核验下一代草稿</button>
      <button type="reset" class="btn">恢复清单值</button><output id="pool-result" role="status"></output></div></form>`,
    badge('本地草稿','info'),
    '权重范围 0 到 16，设为 0 表示排水，至少保留一台正权重成员。主机池留空表示预算未知。假设调度进程在实例观测入口所在主机，按上表估算锁页主缓冲。合计未含操作系统、模型与其他开销。实际位置和余量仍须现场核对。流量切换和旧数据处理需单独审批。');
}

function summary(total,estimate,pool) {
  if(!pool || !Number.isInteger(pool) || pool<1 || pool>1048576) return badge('待填池预算');
  if(total==null) return badge('内存未上报');
  if(estimate==null) return badge('待核锁页开销');
  const diff=total-estimate-pool*2**30;
  return diff<=0?badge('无余量','warn'):'差额 '+gib(diff);
}

export function profile(s,item) {
  const m=keyed(s.plan.models,item.model);
  const obs=keyed(s.observations.engines,item.id);
  const config=keyed(s.observations.models,m.id).config;
  const plan=s.plan;
  return section(item.id+' · 部署 Profile',`<div class="pair">
      <div><h3>${jump(m.id,'models/'+m.id)}</h3>
      <dl><dt>目标精度</dt><dd>${m.precision||'未指定'}</dd>
      <dt>清单权重</dt><dd>${gib(m.weights_bytes)}</dd><dt>索引权重</dt><dd>${gib(config.data?.weights_bytes)}</dd>
      <dt>并行配置</dt><dd>TP ${item.tp} × PP ${item.pp} · ${num(item.tp*item.pp)} 卡</dd></dl></div>
      <div><h3>${jump(item.node,'nodes/'+item.node)} · 引擎 ${item.engine}</h3>
      <dl><dt>清单</dt><dd>${plan.cluster} · 代次 ${plan.generation}</dd>
      <dt>共享域</dt><dd>${jump(plan.domain,'data-layer')}</dd>
      <dt>引擎窗口</dt><dd>${state(obs.live)}</dd>
      <dt>客户端压测</dt><dd>${state(obs.bench)}</dd></dl></div></div>
      <div class="pool-actions">
        <button type="button" data-profile="${item.id}">下载 Profile</button>
        ${jump('查看时延与吞吐','performance/'+item.id,'btn')}
        <button type="button" data-retire="${item.id}">准备移除登记的草稿</button></div>`,
    choose('deployment-choice','实例',plan.instances,item.id),
    'Profile 记录可公开的部署目标。移除登记仅生成下一代清单草稿。实例停流、卸载、卡位释放与代次切换由现场运维完成。','deployment-profile');
}

export function initProfiles(get,save) {
  const page=document.querySelector('#page');
  function checkPool(i,s) {
    const n=s.plan.nodes[i];
    const total=keyed(s.observations.hosts,n.id).host.data?.ram?.total_bytes;
    const count=s.plan.instances.filter(x=>x.node===n.id).length;
    const cost=s.connector_budget?.per_scheduler_host_bytes;
    document.getElementById('pool-state-'+i).innerHTML=summary(total,cost==null?null:cost*count,
      Number(document.getElementById('budget-p'+i).value));
  }
  page.addEventListener('input',event=>{
    const el=event.target,s=get();
    if(!s?.plan || !el.closest('#pools')||!el.name) return;
    formValues.set(el.name,el.value);
    document.getElementById('pool-result').textContent='';
    if(el.name.startsWith('p')) checkPool(Number(el.name.slice(1)),s);
  });
  page.addEventListener('reset',event=>{
    const form=event.target,s=get();
    if(form.id!=='pools'||!s?.plan) return;
    event.preventDefault();
    resetPools();
    s.plan.nodes.forEach((n,i)=>{
      form.elements['w'+i].value=n.weight;
      form.elements['p'+i].value=n.pool_gib??'';
      checkPool(i,s);
    });
    document.getElementById('pool-result').textContent='';
  });
  page.addEventListener('submit',event=>{
    const form=event.target,s=get();
    if(form.id!=='pools') return;
    event.preventDefault();
    if(!s?.plan)return;
    const p=structuredClone(s.plan);
    const output=document.getElementById('pool-result');
    p.nodes.forEach((n,i)=>{
      n.weight=form.elements['w'+i].valueAsNumber;
      n.pool_gib=form.elements['p'+i].valueAsNumber||null;
    });
    if(!p.nodes.some(n=>n.weight)) {output.textContent='请至少保留一个正权重成员。';return;}
    if(JSON.stringify(p.nodes)===JSON.stringify(s.plan.nodes)) {output.textContent='尚未修改清单。';return;}
    p.generation++;
    openDraft(p);
  });
  page.addEventListener('click',event=>{
    const el=event.target.closest('[data-profile],[data-retire]'),s=get();
    if(!el||!s?.plan)return;
    const {cluster,domain,generation,instances,models}=s.plan;
    const i=keyed(instances,el.dataset.profile||el.dataset.retire);
    if(!i)return;
    if(el.dataset.profile) save('profile-'+i.id+'.json',{schema:'tachy.console.profile.v1',
      cluster,domain,generation,instance:i,model:keyed(models,i.model),execution_allowed:false});
    else openDraft({...s.plan,generation:generation+1,instances:instances.filter(row=>row!==i)});
  });
}
