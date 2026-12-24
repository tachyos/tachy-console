// Local accounting draft. Keep yuan, energy and hours exact until presentation.
// All amounts returned to the UI are integer fen. Nothing is charged or posted.
const MICRO=1_000_000n, HOUR=3_600_000n;
const round=(n,d)=>(2n*n+d)/(2n*d);
const fail=(key,message)=>{ throw Object.assign(new Error(message),{key}); };

function quantity(raw,key,label,places=0,optional=false) {
  const text=String(raw ?? '').trim();
  if (!text && optional) return null;
  if (!text) fail(key,`请填写${label}，没有发生时请明确填 0。`);
  const [whole,fraction='',...rest]=text.split('.');
  if (!/^\d{1,16}$/.test(whole) || rest.length || (text.includes('.') &&
      (!/^\d+$/.test(fraction) || fraction.length>places))) {
    fail(key,`${label}须为非负${places?'数，最多 '+places+' 位小数':'整数'}，整数部分最多 16 位。`);
  }
  return BigInt(whole+fraction.padEnd(places,'0'));
}

export function localTime(ms) {
  const d=new Date(ms);
  return new Date(ms-d.getTimezoneOffset()*60000).toISOString().slice(0,23);
}
function instant(value,key,name) {
  if(!value) fail(key,`请选择${name}。`);
  const ms=new Date(value).getTime();
  if(!Number.isSafeInteger(ms) || ms<0 || !localTime(ms).startsWith(value) ||
     !/^\d{4}-\d\d-\d\dT\d\d:\d\d(?::\d\d(?:\.\d{1,3})?)?$/.test(value)) {
    fail(key,`${name}无效，请按本机时间重新选择。`);
  }
  return ms;
}

export function production(f,cards) {
  // A local timestamp may occur twice when daylight saving time ends. Preserve
  // the original UTC span on explicit import until an endpoint is edited.
  let span=f.sourceDuration;
  if(span==null) {
    const start=instant(f.start,'start','窗口开始时间'), end=instant(f.end,'end','窗口结束时间');
    span=end-start;
  }
  if(span<=0) fail('end','结束时间必须晚于开始时间。');
  const duration=BigInt(span);
  const units=BigInt(cards);
  const money=(key,name)=>quantity(f[key],key,name,6);
  let core,divisor,energy=0n,other=0n;
  if(f.mode==='bundle') {
    core=money('bundle','全包时价')*duration;
    divisor=HOUR;
  } else {
    if (f.mode==='owned') {
      const purchase=money('purchase','购置总额'), residual=money('residual','预计残值');
      if(residual>purchase) fail('residual','预计残值不能高于购置总额。');
      const life=money('life','折旧总小时数');
      if(!life || life*HOUR<duration*MICRO) fail('life','折旧总小时数须为正，且不少于本窗口时长。');
      core=(purchase-residual)*duration*MICRO;
      divisor=life*HOUR;
    } else if (f.mode==='lease') {
      if(!units) fail('mode','当前范围未配置 GPU，请改用全包时价或自购摊销。');
      core=money('rent','每卡时租')*units*duration;
      divisor=HOUR;
    } else fail('mode','请核对生产成本口径。');
    energy=money('electricity','设施电量')*money('tariff','每度电价');
    other=money('other','其他费用');
  }
  const n=core*MICRO+divisor*(energy+other*MICRO), d=divisor*MICRO*10000n;
  const volume=(key,name)=>quantity(f[key],key,name,0,true);
  const output=volume('output','实际输出量'), delivered=volume('delivered','已交付输出量');
  const qualified=volume('qualified','合格输出量');
  if(delivered!=null && (output==null || delivered>output))
    fail('delivered','请先填写实际输出量，交付量不得超过实际输出量。');
  if(qualified!=null && (delivered==null || qualified>delivered))
    fail('qualified','请先填写已交付量，合格量不得超过交付量。');
  const requests=volume('requests','请求总数'), good=volume('good','达标请求数');
  if(good!=null && (requests==null || good>requests))
    fail('good','请先填写请求总数，达标请求数不得超过请求总数。');
  return {duration,cards,mode:f.mode,output,delivered,qualified,requests,good,
    total:round(n,d), hourly:round(n*HOUR,d*duration),
    unit:qualified ? round(n*MICRO,d*qualified) : null,
    perRequest:good ? round(n,d*good) : null,
    parts:[round(core,divisor*10000n),round(energy,MICRO*10000n),round(other,10000n)]};
}

// Allocate the once-rounded bill by largest remainder. Keep any unassigned
// card-time or eligible volume as a separate row instead of charging a tenant.
export function apportion(cost,kind,entries) {
  const weights=entries.map((v,i)=>quantity(v,'weight-'+i,`对象 ${i+1} 的权重`,kind==='qualified'?0:6));
  if(kind==='cards') weights.forEach((v,i)=>{weights[i]=v*HOUR;});
  const used=weights.reduce((a,b)=>a+b,0n);
  const basis=kind==='cards'?cost.duration*BigInt(cost.cards)*MICRO:
    kind==='qualified'?cost.qualified:used;
  if(!basis) fail('basis','分摊依据必须大于 0。请补充合格量、清单卡数或协议权重。');
  if(used>basis) fail('basis',kind==='cards'?'分摊卡时超过窗口内的清单卡时。':'项目合格量超过窗口合格量。');
  if(used<basis) weights.push(basis-used);
  const rows=weights.map((w,i)=>({index:i,share:Number(w)/Number(basis),
    amount:cost.total*w/basis,remainder:cost.total*w%basis}));
  let left=cost.total-rows.reduce((n,r)=>n+r.amount,0n);
  const order=[...rows].sort((a,b)=>a.remainder===b.remainder?a.index-b.index:a.remainder>b.remainder?-1:1);
  for (const row of order) {
    if(!left) break;
    row.amount+=1n;
    left--;
  }
  return {rows, unassigned:rows[entries.length]?.amount??0n};
}

export function reconciliation(f,cost) {
  const count=(key,name)=>quantity(f[key],key,name);
  const input=count('input','计价输入量'), hits=count('cache','计价命中量'), output=count('sale','计价输出量');
  if(hits>input) fail('cache','命中输入量不得超过计价输入总量。');
  if(cost.qualified==null || output>cost.qualified)
    fail('sale','请核对合格输出量，本口径计价输出不能超过合格输出。');
  const values=[input-hits,hits,output];
  const rates=['regular','discount','rate'].map((key,i)=>quantity(f[key],key,
    ['常规输入单价','命中输入单价','输出单价'][i],6));
  const exact=values.map((n,i)=>n*rates[i]);
  const gross=round(exact.reduce((a,b)=>a+b,0n),10_000_000_000n);
  const credit=quantity(f.credit,'credit','合同减免及退款',2);
  if(credit>gross) fail('credit','本窗减免与退款不能超过本窗计价金额。');
  const billed=quantity(f.billed,'billed','账单净额',2,true);
  const received=quantity(f.received,'received','已收净额',2,true);
  const net=gross-credit;
  return {units:values,gross,credit,net,billed,received,delta:billed==null?null:billed-net,
    balance:billed==null || received==null ? null : billed-received, spread:net-cost.total};
}

export function yuan(fen) {
  if(fen==null) return '—';
  const amount=fen<0n?-fen:fen;
  return (fen<0n?'−':'')+(amount/100n).toLocaleString('zh-CN')+'.'+String(amount%100n).padStart(2,'0');
}
export function covered(rows,field) {
  const present=rows.filter(row=>Number.isSafeInteger(row[field]) && row[field]>=0);
  return {count:present.length, total:present.length?present.reduce((sum,r)=>sum+BigInt(r[field]),0n):null};
}
