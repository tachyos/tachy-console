// One report holds two independent ledgers. Selecting a lane or strategy
// only changes the presentation, never the request or the exported bytes.
import {action,badge,card,link} from './common.js';
import {button,fields,form,picker,toggle,validate,values} from './token_business.js';
import {metrics} from './token_gravity.js';

export const mark='本机合成页 · CPU 参考计算';
const spec={
  gap_ms:['到达间隔','ms',120,false,1],lead_ms:['提前量','ms',160,false,1],
  net_kib_ms:['预取净速率','KiB/ms',4],held_kib:['原有占用','KiB',144],
  root_kib:['作业上限','KiB',384],price_fen_gib:['搬运单价','元/GiB',1000,true]
};
const cases={normal:'正常供数',gap:'首笔观察断档',cancel:'复制后取消',corrupt:'末页内容不符',
  rebound:'临读换代',late:'读者晚退',cut:'根额度归零'};
const presets={
  edge:['恰好到期',{lead_ms:'16'}],
  extra:['多给 1 ms',{lead_ms:'17'}],
  space:['等待读者',{held_kib:'96',case:'late'}],
  fast:['速率翻倍',{net_kib_ms:'2',phase:'6'}],
};
const modes={once:'仅到达时',queued:'事件重试'};
const reasons={deadline:'窗口已关',gap:'观察断档',budget:'额度不足',protected:'前台独占',space:'空间不足',
  rate:'速率不足',ready:'允许预取',started:'已启动',cancel:'已取消',corrupt:'校验失败',rebound:'临读换代',cut:'额度归零'};
export const defaults=()=>({case:'normal',gap_ms:'32',lead_ms:'80',net_kib_ms:'1',held_kib:'0',
  root_kib:'384',price_fen_gib:'0.12',unknown:false,phase:'2',mode:'queued'});
export const preset=k=>Object.hasOwn(presets,k)?{...defaults(),...presets[k][1]}:null;
export function read(d){
  const {result,errors}=values(spec,d,d.unknown?['price_fen_gib']:[]);
  return {input:{token_stream:{case:d.case,...result}},errors};
}
export const problem=d=>validate(spec,read(d).errors);
export function controls(d){
  return form('连续八笔 · 同一作业',`
    <div class="tc-section"><h3>快速对照 <span>选用一组预设</span></h3>
      <div class="ts-options">${Object.entries(presets).map(([k,[label]])=>button('preset',label,k,null,'ts-option')).join('')}</div></div>
    <div class="tc-section"><h3>到达与开槽 <span>每笔 48 KiB</span></h3>
      ${fields(spec,d,['gap_ms','lead_ms'])}
      <p>到达后可提前备数，G1 开槽时停止接受新预取。G2 晚 12 ms 开槽，交接尾时较短。</p></div>
    <div class="tc-section"><h3>共享出口 <span>上限 160 KiB</span></h3>
      ${fields(spec,d,['net_kib_ms','held_kib'])}
      ${fields(spec,d,['root_kib'],true)}
      <p>已给前台留出 1 KiB/ms 和 16 KiB。空间等核销，速率随时间补充，作业上限累计不退。</p></div>
    <div class="tc-section"><h3>故障与回收 <span>从第 1 笔注入</span></h3>
      <div class="ts-options ss-cases">${Object.entries(cases).map(([k,label])=>button('case',label,k,d.case,'ts-option')).join('')}</div>
      <p>根额度归零影响同一作业的所有在途和后续阶段。其他故障只改第一笔。</p></div>
    <div class="tc-section"><h3>搬运试算 <span>人民币 · 示例价</span></h3>
      ${fields(spec,d,['price_fen_gib'],true,d.unknown?['price_fen_gib']:[])}
      ${toggle('unknown','缺少单价，金额留空',d.unknown)}
      <p>只给已复制的数据估价，单价不参与选组。两条路径独立核对。</p>
      <p>要把转按需的请求也跑完，可打开 ${link('八笔同量对照','token',{view:'batch'},'text-link','arrow')}。</p>
      <div class="ts-actions">${action('重跑一次','token-retry','','small-btn','refresh')}${link('连续供数','token',{view:'window'},'text-link','arrow')}</div></div>`);
}

// Rebuild both time lines using only the bounded original input. The
// first group may be unavailable while two earlier attempts still hold it.
function expected(p,retry){
  const held=p.held_kib, rate=p.net_kib_ms, rows=[];
  let t=0, active=[], last=null, cut=null, grants=0, starts=0, peak=held, visits=0;
  for(let j=0;j<8;j++){
    const a=j*p.gap_ms, gate=a+p.lead_ms, fault=j?'normal':p.case;
    t=Math.max(t,a);
    const row={phase:j+1,arrival_ms:a,checks:[],outcome:null,handoff:null};
    rows.push(row);
    for(;;){
      active=active.filter(h=>h.release_ms>t);
      const room=144-held-48*active.length;
      const credit=!rate?0:last===null?48:Math.min(48,(t-last)*rate);
      const budget=cut!==null&&t>=cut?0:p.root_kib-48*grants;
      const reason=t>=gate?'deadline':fault==='gap'?'gap':budget<48?'budget':!rate?'protected':
        room<48?'space':credit<48?'rate':'ready';
      row.checks.push({at_ms:t,reason,room_kib:room,credit_kib:credit,budget_kib:budget});
      visits++;
      if(retry && reason==='space' && active.length) t=Math.min(gate,...active.map(h=>h.release_ms));
      else if(retry && reason==='rate') t=Math.min(gate,t+Math.ceil((48-credit)/rate));
      else {row.outcome=reason;break;}
      if(cut!==null) t=Math.min(t,cut);
    }
    if(row.outcome!=='ready') continue;
    const groups=[];
    for(const [g,tails] of [['G1',[18,16,24,52]],['G2',[8,8,8,10]]]){
      if(active.filter(h=>h.group===g).length===2) continue;
      const slot=gate+(g==='G2'?12:0);
      const visible=tails.map((v,i)=>t+Math.ceil(12*(i+1)/rate)+v);
      groups.push({group:g,slot_ms:slot,visible_ms:visible,predicted_ms:Math.max(slot,...visible)});
    }
    const checked=groups[0].predicted_ms===groups[0].slot_ms?1:groups.length;
    const best=groups.reduce((a,b)=>b.predicted_ms<a.predicted_ms?b:a);
    const start=best.predicted_ms;
    if(fault==='cut') cut=start;
    row.outcome=cut!==null&&start>=cut?'cut':['corrupt','cancel','rebound'].includes(fault)?fault:'started';
    if(fault==='corrupt') best.visible_ms[3]=null;
    const ok=row.outcome==='started';
    row.handoff={...best,admit_ms:t,start_ms:ok?start:null,release_ms:start+(fault==='late'?72:8),
      e_groups:groups.length,f_groups:checked,index_groups:checked,guard_calls:ok||fault==='rebound'?1:0,
      readers:ok?12:0,input_tokens:ok?45:0,tokens:ok?[87,131,218]:[],copy_kib:48,unread_kib:ok?0:48};
    grants++;starts+=Number(ok);last=t;
    active.push(row.handoff);peak=Math.max(peak,held+48*active.length);
  }
  const amount=n=>p.price_fen_gib===null?null:Math.round(n*48*p.price_fen_gib*10000000/1048576);
  const polls=rows.reduce((n,r)=>n+1+r.checks.at(-1).at_ms-r.checks[0].at_ms,0);
  const work={published_shards:64,previews:grants+Number(p.case==='gap'),full_plans:2*grants,poll_checks:polls};
  return {rows,cut_ms:cut,work,totals:{checks:visits,grants,starts,deferred:8-grants,
    charged_kib:48*grants,copy_kib:48*grants,unread_kib:48*(grants-starts),
    readers:12*starts,input_tokens:45*starts,output_tokens:3*starts,peak_held_kib:peak,
    final_held_kib:held,end_ms:Math.max(t,...active.map(h=>h.release_ms)),
    copy_nano:amount(grants),unread_nano:amount(grants-starts)}};
}
export function matches(input,r,same){
  const p=input.token_stream;
  return same(r,{schema:'tachy.token.stream.v1',source:'host-stream',synthetic:true,
    resource_lease:false,execution_allowed:false,inputs:p,once:expected(p,false),queued:expected(p,true)});
}

const stamp=t=>t===null?'—':t+' ms';
const micro=n=>n===null?'待补单价':(n/1000).toFixed(3)+' 微元';
const endOf=row=>row.handoff?.release_ms??row.checks.at(-1).at_ms;
const facts=items=>`<dl class="ss-facts">${items.map(([k,v])=>`<div><dt>${k}</dt><dd>${v}</dd></div>`).join('')}</dl>`;
function axis(end){
  return `<div class="ss-axis">${Array.from({length:5},(_,i)=>`<span>${i*end/4}${i===4?' ms':''}</span>`).join('')}</div>`;
}

function lane(row,paired,selected,end){
  const a=row.arrival_ms,h=row.handoff,b=endOf(row);
  const pct=x=>100*x/end+'%';
  const segment=(k,t,u)=>u<=t?'':`<i class="${k}" style="left:${pct(t)};width:${pct(u-t)}"></i>`;
  const point=(k,t)=>`<i class="${k}" style="left:${pct(t)}"></i>`;
  const done=h?.start_ms!=null;
  let bars=segment('waiting',a,h?.admit_ms??b);
  if(h){
    const visible=Math.max(...h.visible_ms.filter(t=>t!==null));
    bars+=segment('supply',h.admit_ms,visible);
    if(h.visible_ms.includes(null)) bars+=segment('incomplete',visible,h.predicted_ms);
    else bars+=segment('slack',visible,h.predicted_ms);
    if(done) bars+=segment('busy',h.start_ms,b)+point('start',h.start_ms);
    else bars+=segment('blocked',h.predicted_ms,b)+point('stop',h.predicted_ms);
  }else bars+=point('stop',b);
  const result=done?`${h.group} · ${h.start_ms} ms`:reasons[row.outcome];
  const peer=paired.handoff?.start_ms!=null?`${paired.handoff.group} · ${paired.handoff.start_ms} ms`:reasons[paired.outcome];
  const text=`第 ${row.phase} 笔，${a} ms 到达，${result}，${h?'归还':'转按需'} ${b} ms。另一条路径为${peer}`;
  return `<button type="button" class="ss-lane" data-do="business-option" data-value="phase/${row.phase}"
    aria-pressed="${row.phase===selected}" aria-label="${text}" title="${text}">
    <b>第 ${row.phase} 笔</b><span class="ss-track" aria-hidden="true">${bars}${point('arrival',a)}</span>
    <span class="${done?'ss-ok':h?'tk-loss':'tk-warn'}">${result}</span><span class="ss-other">${peer}</span></button>`;
}

function impact(d,idx){
  const shifts=d.queued.rows.map((row,i)=>{
    const a=d.once.rows[i].handoff?.start_ms,b=row.handoff?.start_ms;
    return a==null||b==null?null:b-a;
  });
  const shared=shifts.filter(x=>x!==null);
  if(!shared.length) return '两条路径没有共同启动的请求，无法比较开工时间。';
  const later=shared.filter(v=>v>0).length,earlier=shared.filter(v=>v<0).length;
  const difference=shifts[idx];
  const changed=difference===null?'':difference===0?'所选请求开工时间相同。':
    `所选请求${difference>0?'晚':'早'} ${Math.abs(difference)} ms 开工。`;
  return `两条路径都启动了其中 ${shared.length} 笔。事件重试后 ${earlier} 笔提前，${shared.length-earlier-later} 笔持平，${later} 笔延后。${changed}`;
}

function timeline(d,mode,idx,end){
  const alt=mode==='queued'?'once':'queued';
  const rows=d[mode].rows,peer=d[alt].rows;
  const selected=rows[idx],h=selected.handoff;
  const note=h?.start_ms!=null?`${h.group} 在 ${h.admit_ms} ms 取得预取额度，${h.start_ms} ms 开工，${h.release_ms} ms 归还。`:
    h?`${reasons[selected.outcome]}，${h.unread_kib} KiB 已复制但未读，${h.release_ms} ms 归还。`:
    `${reasons[selected.outcome]}，${endOf(selected)} ms 转按需，未扣预取额度。`;
  return card('八笔请求 · 同一时间轴',`<div class="ss-body">
    <div class="ss-legend">${['等待额度','准备数据','就绪等槽','启动至归还','停止或转按需'].map((k,i)=>`<span class="l${i}">${k}</span>`).join('')}</div>
    <div class="ss-lane ss-caption"><span>选择</span>${axis(end)}<span>${modes[mode]}</span><span class="ss-other">${modes[alt]}</span></div>
    ${rows.map((r,i)=>lane(r,peer[i],idx+1,end)).join('')}
    <div class="ss-note"><b>第 ${selected.phase} 笔</b><span>${note}</span></div>
    <p class="ss-impact">${impact(d,idx)}</p>
    <p class="ss-help">圆点标出实际开工。点选某一笔核对明细。转按需的后续工作未在本页运行。</p>
    </div>`,picker('mode','查看时间轴',modes,mode),'ss-card');
}

function detail(d,mode,idx){
  const row=d[mode].rows[idx],h=row.handoff;
  const gate=row.arrival_ms+d.inputs.lead_ms;
  const last=row.checks.at(-1);
  const why={
    deadline:`预取只在 [${row.arrival_ms}, ${gate}) ms 内受理。到 ${gate} ms 时窗口已关，剩余额度可以留给下一笔。`,
    gap:'缺失第 2 帧，整批观察失效。未按过往估计发起复制，后续阶段使用自己的完整清单。',
    budget:d[mode].cut_ms!==null?'根额度已归零，已扣流量仍保留。':'根作业剩余不足 48 KiB。释放在途空间不会退还累计预算。',
    protected:'速率已全部保留给前台，不再安排预取。',
    space:'在途余量不足一整笔。只能凭原传输和最后读者退出回执释放。',
    rate:'当时的速率额度不足一整笔。这条路径只检查一次。',
    corrupt:'末页一个字节不符。只有三个成员交接成功，完整性检查阻止了开工。',
    cancel:'数据已全部到齐，任务在读前取消。已经产生的复制费仍保留。',
    cut:`根上限在 ${d[mode].cut_ms} ms 降为零。已发出的传输仍需核销，读前检查不会借页。`,
    rebound:'四片曾经有效，临读时末页登记已换代。整批借用被拒，读者为零。'
  };
  let note=why[row.outcome];
  if(row.outcome==='budget'&&row.checks.length>1&&d[mode].cut_ms===last.at_ms){
    note=`在 ${last.at_ms} ms 收到降额，立即结束等待。已发出的预扣仍保留，不再发新预取。`;
  }
  if(h?.start_ms!=null){
    const visible=Math.max(...h.visible_ms),slack=h.slot_ms-visible;
    note=(slack>=0?`四片在 ${visible} ms 到齐，距 ${h.group} 开槽还有 ${slack} ms。`:
      `${h.group} 在 ${h.slot_ms} ms 有槽，还须等 ${-slack} ms 才收齐分片。`)+
      (h.release_ms-h.start_ms>8?'最后读者仍持有原页，首次归还被拒，继续持有 64 ms。':'首次启动后重放不会再次借页。');
  }
  if(h?.start_ms!=null && h.e_groups===1) {
    note+='此时另一组的两个准备位都在使用，不能接新预取。';
  }
  const verdict=h?(h.start_ms===null?'已拦截':'已启动'):'转按需';
  return card(`第 ${row.phase} 笔 · ${modes[mode]}`,`<div class="ss-body">
    <div class="ss-meta"><span>到达 ${stamp(row.arrival_ms)} · 预取截止 ${stamp(gate)}</span>
      <span>扣减前可用量 · KiB</span></div>
    <div class="ss-check head"><span>检查</span><span>根预算</span><span>空间</span><span>速率</span><span>结果</span></div>
    ${row.checks.map(c=>`<div class="ss-check"><b>${c.at_ms} ms</b><span>${c.budget_kib}</span>
      <span>${c.room_kib}</span><span>${c.credit_kib}</span><strong class="${c.reason==='ready'?'ss-ok':'tk-warn'}">${reasons[c.reason]}</strong></div>`).join('')}
    <div class="ss-note"><span>${note}</span></div>
    ${h?`<h3>${h.group} 交接 <small>成员可见时刻</small></h3>
      <div class="ss-ranks">${h.visible_ms.map((t,i)=>`<span class="${t===null?'failed':''}">成员 ${i+1}<b>${t===null?'未通过':stamp(t)}</b></span>`).join('')}</div>
      ${facts([['预计开工',stamp(h.predicted_ms)],['实际开工',stamp(h.start_ms)],['归还',stamp(h.release_ms)],
        ['评估组数 · E / F / 索引',`${h.e_groups} / ${h.f_groups} / ${h.index_groups}`],
        ['临读复核',h.guard_calls+' 次'],['原页读者',h.readers+' 个'],['逻辑输入',h.input_tokens+' 词元'],
        ['参考输出',h.tokens.join(' · ')||'无']])}
      <p class="ss-help">E 比较全部可用组，F 遇到能赶上开槽的组就停止扩查。只读索引预先汇总 8 片，逐次叠加当前余量。只有 F 的完整计划可申请预取。</p>`:
      `<p class="ss-help">${last.at_ms} ms 结束检查。没有新的预取、读者或输出，后续按需结果未知。</p>`}
    </div>`,badge('',h?.start_ms!=null?'green':'amber',verdict),'ss-card');
}

// Plot post-event occupancy. Drains precede new grants at the same tick.
function curve(path,initial,end){
  const events=new Map();
  for(const {handoff:h} of path.rows){
    if(!h) continue;
    for(const [t,change] of [[h.admit_ms,48],[h.release_ms,-48]])
      events.set(t,(events.get(t)||0)+change);
  }
  let y=160-initial,shape='M0 '+y;
  for(const [t,delta] of [...events].sort((a,b)=>a[0]-b[0])){
    y-=delta;
    shape+=' H'+(t*800/end)+' V'+y;
  }
  return shape+' H800';
}
function balance(d,mode,idx,end){
  const active=d[mode],row=active.rows[idx],p=d.inputs;
  const t=row.checks.at(-1).at_ms;
  const other=mode==='queued'?'once':'queued';
  const path=curve(active,p.held_kib,end),peer=curve(d[other],p.held_kib,end);
  const total=active.totals;
  const at=p.held_kib+48*active.rows.filter(({handoff:h})=>h&&h.admit_ms<=t&&t<h.release_ms).length;
  const label=`${modes[mode]}峰值 ${total.peak_held_kib} KiB，${modes[other]}峰值 ${d[other].totals.peak_held_kib} KiB。第 ${idx+1} 笔决定时刻 ${t} ms，全部同刻事件后占用 ${at} KiB。`;
  return card('共享出口 · 在途空间',`<div class="ss-body">
    <div class="ss-meta"><div class="ss-lines"><span>${modes[mode]}</span><span>${modes[other]}</span></div>
      <span>红线 · 第 ${idx+1} 笔决定于 ${t} ms</span></div>
    <div class="ss-chart">
      <span class="ss-cap">144</span><span class="ss-mid">72</span><span class="ss-zero">0</span>
      <svg role="img" aria-label="${label}" viewBox="0 0 800 160" preserveAspectRatio="none">
        <rect width="800" height="16" fill="#fff0d6"/>
        <path d="M0 16H800 M0 88H800 M0 159H800" stroke="#d8dfeb" fill="none"/>
        <path d="${path} V160 H0 Z" fill="#138777" fill-opacity=".09"/>
        <path d="${path}" stroke="#147c72" fill="none" stroke-width="2.7" vector-effect="non-scaling-stroke"/>
        <path d="${peer}" stroke="#647ca8" stroke-dasharray="5 4" stroke-width="1.8" fill="none" vector-effect="non-scaling-stroke"/>
        <path d="M${t*800/end} 0 V160" stroke="#b51042" stroke-width="1.7" vector-effect="non-scaling-stroke"/>
      </svg>${axis(end)}
    </div>
    <p class="ss-help">${label} 顶部浅黄色区域为前台保留的 16 KiB。两线相同时只看到一条轨迹。</p>
    ${facts([['出口检查',total.checks+' 次'],['转按需',total.deferred+' 笔'],['根累计预扣',total.charged_kib+' KiB'],['最终在途',total.final_held_kib+' KiB']])}
    </div>`,badge('','slate','上限 160 KiB'),'ss-card');
}
function checks(d,mode,idx){
  const {rows,totals,work}=d[mode];
  const visits=rows[idx].checks,first=visits[0].at_ms,last=visits.at(-1).at_ms;
  const bar=(label,n)=>`<div class="ss-meter"><span>${label}</span>
    <svg viewBox="0 0 100 8" preserveAspectRatio="none" aria-hidden="true">
      <rect width="100" height="8"/><rect width="${n*100/work.poll_checks}" height="8"/></svg>
    <b>${n} 次</b></div>`;
  const diff=work.poll_checks-totals.checks;
  const action=mode==='once'?'只在到达时检查，不等待。':
    diff?`同样的队首顺序，按事件唤醒少检查 ${diff} 次。`:'这一轮没有可省略的中间检查。';
  return card('队首检查与选组',`<div class="ss-body ss-work">
    <div>${bar('每毫秒检查',work.poll_checks)}${bar('实际检查',totals.checks)}
      <p class="ss-help">${action}第 ${idx+1} 笔从 ${first} ms 轮到队首，到 ${last} ms 决定，实际检查 ${visits.length} 次。按毫秒逐次检查会有 ${last-first+1} 次。</p></div>
    <div>${facts([['事先汇总',work.published_shards+' 片'],['只读索引',work.previews+' 次'],
      ['完整规划 E + F',work.full_plans+' 次'],['获批预取',totals.grants+' 笔']])}
      <p class="ss-help">两组都要整批 48 KiB。出口容不下一整笔时跳过选组。每笔获批前运行 E、F 各一次作对照，只有 F 能发起申请。
      ${d.inputs.case==='gap'?'首笔断档另查一次失效索引。':''}逐毫秒参照只算出口检查次数，未测 CPU 节省量。</p></div>
    </div>`,badge('','slate',modes[mode]),'ss-card ss-work-card');
}

function cost(d){
  const price=d.inputs.price_fen_gib;
  const body=Object.entries(modes).map(([key,label])=>{
    const t=d[key].totals;
    return `<div class="ss-bill"><div><b>${label}</b><span>${t.starts} 笔启动 · ${t.output_tokens} 个参考输出词元</span></div>
      <div><span>复制 ${t.copy_kib} KiB</span><b>${micro(t.copy_nano)}</b></div>
      <div><span>其中未读 ${t.unread_kib} KiB</span><b class="${t.unread_kib?'tk-warn':''}">${micro(t.unread_nano)}</b></div></div>`;
  }).join('');
  return card('搬运费用试算',`<div class="ss-body">${body}
    <p class="ss-help">1 微元等于百万分之一元。按本条路径的总复制量乘单价，未读部分已包含在内。缺少单价时保留用量。
    本页只核对提前准备和参考计算，未计入设备、存储、按需取数和交付质量，无法推算每百万合格词元成本。</p>
    <div class="ts-actions">${link('复核就绪选组','token',{view:'ready'})}${link('查看生产成本试算','token',{},'text-link','arrow')}</div>
    </div>`,badge('','slate',price===null?'价格未知':(price/100).toFixed(2)+' 元/GiB'),'ss-card');
}

export function report(d,view){
  const {mode,phase}=view;
  const idx=Number(phase)-1;
  const end=Math.ceil(Math.max(d.once.totals.end_ms,d.queued.totals.end_ms)/20)*20;
  const pair=k=>d.once.totals[k]+' → '+d.queued.totals[k];
  return metrics([['启动笔数',pair('starts'),'仅到达时 → 事件重试','tc-current'],
    ['转按需笔数',pair('deferred'),'后续计算未测'],
    ['复制量 · KiB',pair('copy_kib'),'每次预取 48 KiB'],
    ['未读量 · KiB',pair('unread_kib'),'已包含在复制量中',d.queued.totals.unread_kib?'tk-warn':'']])+
    timeline(d,mode,idx,end)+detail(d,mode,idx)+
    `<div class="ss-pair">${checks(d,mode,idx)}${balance(d,mode,idx,end)}${cost(d)}</div>`;
}
