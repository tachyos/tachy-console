// Review a single paired workload. No endpoint, prompt, measurement, or execution path.
import {badge,esc,jump,num,option,section} from './format.js';
import {command} from './setup.js';

const fields=[
  ['workload','负载版本代号','公开标识','text'],
  ['requests','每轮请求数','次','numeric'],
  ['rate','目标到达率','请求 / 秒','decimal'],
  ['concurrency','并发上限','个','numeric'],
  ['ttft','首词元上限','ms','decimal'],
  ['tpot','后续词元上限','ms','decimal'],
  ['percent','最低达标率','%','decimal'],
];
const positive=(v,digits,limit)=>{
  const re=digits?new RegExp('^(?:0|[1-9][0-9]{0,8})(?:\\.[0-9]{1,'+digits+'})?$'):/^[1-9][0-9]{0,8}$/;
  return re.test(v)&&Number(v)>0&&Number(v)<=limit;
};
const publicCode=v=>/^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$/.test(v)&&!/^(\d+\.){3}\d+$/.test(v);
const invalid=(field,message)=>({field,message});

function compute(p,instance,d) {
  if (!p.models.some(m=>m.id===d.model) || (instance && instance.model!==d.model))
    return invalid('model','请选择本代的模型。');
  for(const [key,title] of fields) {
    if(!d[key]) return invalid(key,'请填写'+title+'。');
    if (key==='workload') {
      if(!publicCode(d[key])) return invalid(key,'仅填公开的版本代号，以字母或数字开头，可含点、短横线和下划线，最长 64 字符。');
    } else if (key==='percent') {
      if(!positive(d[key],2,100)) return invalid(key,'达标率应大于 0 且不超过 100，最多两位小数。');
    } else {
      const digits=['rate','ttft','tpot'].includes(key)?6:0;
      if(!positive(d[key],digits,999999999))
        return invalid(key,title+'须为正'+(digits?'数，最多六位小数':'整数')+'，上限 999999999。');
    }
  }
  const [whole,frac='']=d.percent.split('.');
  const bp=100*Number(whole)+Number(frac.padEnd(2,'0'));
  // The product and rounding adjustment stay below 10^13.
  const required=Math.floor((Number(d.requests)*bp+9999)/10000);
  const args=['--num-prompts',d.requests,'--request-rate',d.rate,'--max-concurrency',d.concurrency,
    '--percentile-metrics','ttft,tpot','--metric-percentiles','50,95,99','--goodput',
    'ttft:'+d.ttft,'tpot:'+d.tpot,'--save-result'];
  const {cluster,domain,generation}=p;
  return {plan:{schema:'tachy.console.bench-plan.v1',execution_allowed:false,cluster,domain,generation,
    model:d.model,instance:instance?.id??null,workload:d.workload,
    runs:['baseline','bench'],requests:Number(d.requests),request_rate:Number(d.rate),
    max_concurrency:Number(d.concurrency),ttft_ms:Number(d.ttft),tpot_ms:Number(d.tpot),
    minimum_basis_points:bp,minimum_qualified_requests:required,arguments:args}};
}

let current;
export function clearMeasurement(){ current=null; }

function result() {
  const {plan,message,field}=compute(current.p,current.instance,current.d);
  if(!plan) return '<div class="measure-check"><h3>两轮保持一致</h3>'+
    '<ol><li>固定模型修订、精度、卡位与引擎版本</li>'+
    '<li>复用输入顺序、长度分布、随机种子和预热条件</li>'+
    '<li>分别保存基线和对照，保留失败请求</li></ol></div>'+
    `<p class="measure-tip" data-check="${field}">${esc(message)}</p>`;
  return `<div class="measure-total"><span>每轮至少达标</span><strong>${num(plan.minimum_qualified_requests)}</strong> / ${num(plan.requests)} 次
      <p>失败和超时合计最多 ${num(plan.requests-plan.minimum_qualified_requests)} 次。逐请求同时核对 TTFT 与 TPOT。</p></div>`+
    command('两轮共用参数',plan.arguments.join(' '),'仅供已批准的 vLLM 0.23.0 单实例测量。数据、模型和目标地址在测量端配置。');
}

function controls(p,instance,d) {
  return `<div class="measure-grid"><label>目标模型<select id="measure-model" data-measure="model" ${instance?'disabled':''}>`+
    (instance?'':option('','选择规划模型',d.model))+
    (instance?[instance.model]:p.models.map(m=>m.id)).map(m=>option(m,m,d.model)).join('')+
    '</select></label>'+fields.map(([key,title,unit,mode])=>
      `<label><span>${title}<small>${unit}</small></span><input type="text" id="measure-${key}" data-measure="${key}"
        inputmode="${mode}" spellcheck="false" autocomplete="off" value="${esc(d[key])}"></label>`).join('')+'</div>';
}

export function measurement(s,instance) {
  const p=s.plan;
  if(!p.models.length) return section('准备压测',`<div class="prose"><p>先在清单登记待测模型，才能准备同量对照。</p></div>`,
    jump('登记模型','models','btn'));
  // The app clears on any inventory change. A selected instance also owns its own form.
  if(!current || current.instance?.id!==instance?.id) current={d:{model:instance?.model||''}};
  Object.assign(current,{p,instance});
  return section('准备同量压测',`<div class="measure">
    <div><p>以公开代号标识同一批请求。两轮只改变要比较的条件，不填地址、路径或请求原文。</p>
    ${controls(p,instance,current.d)}
    <div class="actions"><button type="button" class="primary" id="measure-save">下载测量方案</button>
      <button type="button" id="measure-clear">清空</button></div></div>
    <div id="measure-result" aria-live="polite">${result()}</div></div>`,
    badge('本地方案 · 不发请求','info'),
    '下载的目标值不计入实测。核对每轮请求总数、失败量和时限条件后，再分别导入两个客户端摘要。'+
    jump(instance?'查看导入命令':'查看接入步骤',instance?'sources/i/'+instance.id:'guide'),'measure-panel');
}

export function initMeasurement(page,save) {
  page.addEventListener('input',event=>{
    const field=event.target.dataset.measure;
    if(!current||!field) return;
    current.d[field]=event.target.value;
    page.querySelector('#measure-result').innerHTML=result();
  });
  page.addEventListener('click',event=>{
    if(!current) return;
    if(event.target.id==='measure-clear') {
      current.d={model:current.instance?.model||''};
      for(const el of page.querySelectorAll('[data-measure]')) el.value=current.d[el.dataset.measure]||'';
      page.querySelector('#measure-result').innerHTML=result();
    } else if(event.target.id==='measure-save') {
      const {field,plan}=compute(current.p,current.instance,current.d);
      if(plan) save('bench-plan.json',plan);
      else page.querySelector('#measure-'+field)?.focus();
    }
  });
}
