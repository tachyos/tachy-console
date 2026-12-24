// Observation-only timing and economics. Selection never changes the submitted inputs.
import {card, link, number} from './common.js';
import {button, picker, money} from './token_business.js';

const notes={
  shared:'接收与计算共槽。接收开始受槽位制约，独立暂存的时间公式不再适用。',
  prefill:'首词元在预填充端产生。交接与解码不再位于相同的关键路径。',
  no_candidate:'两个实例均已隔离。没有合法候选，等待重新激活。',
  revoked:'当前许可已经撤回。请先重新核验许可，再建立新的候选快照。',
  no_supply:'一份供给观测已过期。必须取得同一时刻的完整供给，再比较两种目标。',
};
export function choiceText(r){
  const c=r.decision.selected;
  return c?c.f===c.shadow?c.f+' · 选择相同':c.f+' → '+c.shadow:'停止比较';
}
export function timing(row,max,selected){
  const {target,gate_ms:p,work_ms:w,start_ms:s,decode_ms:d,tail_ms:tail,first_ms:t}=row;
  const pieces=[[0,s,'queue'],[s,s+w,'prefill'],[s+w,t-tail,'delay'],[t-tail,t,'token']];
  return `<div class="pp-prediction ${target===selected?'chosen':''}">
    <div class="pp-eyebrow"><b>${target}　${selected===target?'当前目标首选':''}</b><strong>${t} ms</strong></div>
    <div class="pp-lane pp-bar" aria-label="${target} · ${s} 毫秒开工 · ${t} 毫秒首词元">
      ${pieces.map(([l,h,c])=>h>l?`<i class="${c}" style="left:${100*l/max}%;width:${100*(h-l)/max}%"></i>`:'').join('')}
      <em aria-hidden="true" style="left:${100*d/max}%"></em>
    </div>
    <div class="pp-meta"><span>预填充可用 ${p} ms</span><span>开工 ${s} ms</span><span>交接结束 ${s+w} ms</span><span>解码可用 ${d} ms</span><span>解码等候 ${Math.max(0,d-s-w)} ms</span></div>
  </div>`;
}
export function comparison(r,d){
  const {selected:f,full,reason,prepared_shards:parts}=r.decision;
  const header=`<p class="pp-foot">另取同一请求排队时的快照，假设必要数据已在两端就绪。时间均相对入队。下方选择不会改变已绑定的 G1，也不会产生第二笔预取、执行或交付。</p>`;
  if(!f)return card('当前停止首词元对照',`<div class="pp-body"><p>${notes[reason]}</p>
      <div class="actions">${button('preset','恢复正常条件','restore',null,'btn')}
      ${button('pane','检查接收记录','receive',null,'as-link')}</div></div>`+header);
  const id=d.objective==='f'?f.f:f.shadow;
  const first=full.f_first_ms-f.shadow_first_ms;
  const max=Math.max(...full.rows.map(x=>x.first_ms));
  const selected=full.rows.find(x=>x.target===id);
  const verdict=first?`${f.f} 更早开工，${f.shadow} 的首词元早 ${first} ms`:
    f.eligible===1?'只有一个实例可选':full.rows[0].first_ms===full.rows[1].first_ms?'首词元同时到达，按稳定编号选择':'两个目标选择同一实例';
  return card('开工和首词元为什么会选出不同实例',`<div class="pp-body pp-duo">
    <div class="pp-diagram">
      <div class="pp-eyebrow"><h3>${verdict}</h3><span>预测 · 非派发</span></div>
      ${full.rows.map(x=>timing(x,max,id)).join('')}
      <div class="pp-key prediction"><span>等待开工</span><span>预填充与交接</span><span>等待解码</span><span>生成首词元</span></div>
      <p>虚线标出解码可用时刻。G1 解码可用时刻可以在上方修改。
        ${button('preset','试试 80 ms 平局','tie',null,'as-link')}</p>
    </div>
    <aside class="pp-note"><div class="pp-eyebrow"><b>${id} · ${d.objective==='f'?'原策略 F':'只读旁路'}</b><span>第 ${f.sequence} 帧</span></div>
      <h3>${selected.start_ms} ms 开工 · ${selected.first_ms} ms 首词元</h3>
      <p>预填充和交接占 ${selected.work_ms} ms。交接结束且解码可用后，再用 ${selected.tail_ms} ms 生成首词元。</p>
      <dl><dt>候选上限 / 提名</dt><dd>${f.limit} / ${f.nominated}</dd><dt>授权与供给复核</dt><dd>${f.eligible} 个可选</dd>
        <dt>已汇总分片</dt><dd>${parts} 份</dd><dt>F 评估开工</dt><dd>${f.f_evaluated} 个</dd>
        <dt>旁路展开 / 完整复核</dt><dd>${f.expanded} / ${full.expanded} 个</dd></dl>
    </aside>
    </div>${header}`,picker('objective','查看选择目标',{f:'最早开工 F',shadow:'最早首词元'},d.objective),'pp-card')+
    card('逐个核对候选',`<div class="pp-body">
      <div class="pp-candidates">${f.rows.map(row=>{
        const ctrl=full.rows.find(c=>c.target===row.target);
        return `<div><b>${row.target}</b><span>下界 ${row.lower_ms==null?'未知':row.lower_ms+' ms'}</span>
          <span>${row.expanded?'展开 '+row.first_ms+' ms':'跳过 · 下界严格更晚'}</span>
          <span>完整复核 ${ctrl.first_ms} ms</span></div>`;
      }).join('')}</div>
      ${f.filtered.length?'<p>已隔离的实例不提供可用容量。仅列合法候选，隐藏被过滤项的身份与时间。</p>':''}
      <p>${f.bounded?'忽略输入等待可得到最早可能时刻。只有剩余下界严格晚于已知最优值时才停止，相等时继续比较。':'耗时来自估计，无法证明下界。对全部合法候选逐项比较。'}
      展开次数不代表 CPU 节省。独立完整复核的工作量单列。</p></div>`,
      `<span class="pp-ok">选择与完整复核一致</span>`,'pp-card');
}

const labels={mixed:'混部',split:'分离',batch:'组批',reuse:'状态复用',staging:'独立接收'};
const palette=['#52617a','#ad6115','#7755b1','#2164ba','#007867'];
function selectedIndex(d){return ['2','6','10','14','18'].indexOf(d.rate);}
export function economyText(r,d){
  const i=selectedIndex(d);
  return !r.inputs.hourly_yuan?'成本待核':labels[r.windows.cheapest[i]]||'无达标方案';
}
function plot(methods,i){
  const x=j=>40+j*135,y=p=>174-(p-55)*3.4;
  const rates=methods[0].samples.map(s=>s.qps);
  const ticks=[60,70,80,90,100];
  return `<div class="pp-plot">
    <div class="pp-chart"><svg viewBox="0 0 610 183" role="img" aria-label="五档合成负载的请求达标率，虚线为九成达标门槛，下方列出各档明细">
      <rect x="${x(i)-12}" width="24" y="9" height="155" rx="6" fill="#f5e9ef"/>
      ${ticks.map(t=>`<line x1="40" x2="585" y1="${y(t)}" y2="${y(t)}" stroke="${t===90?'#95425f':'#d8deea'}" stroke-dasharray="${t===90?'6 4':'0'}"/>
        <text x="0" y="${y(t)+4}" fill="#57657c" font-size="12">${t}%</text>`).join('')}
      ${methods.map((m,k)=>`<polyline points="${m.samples.map((s,j)=>x(j)+','+y(s.percent)).join(' ')}"
        fill="none" stroke="${palette[k]}" stroke-width="2.3" stroke-linejoin="round"/>
        ${m.samples.map((s,j)=>`<circle cx="${x(j)}" cy="${y(s.percent)}" r="${j===i?5:3}" stroke="white" stroke-width="1" fill="${palette[k]}"><title>${labels[m.method]} · ${s.qps} 请求/秒 · ${s.percent}%</title></circle>`).join('')}`).join('')}
    </svg>
    ${rates.map((v,j)=>`<label aria-hidden="true" class="pp-hit" for="pp-qps-${v}" style="left:${100*(x(j)-30)/610}%"
      title="${v} 请求/秒 · ${methods.map(m=>labels[m.method]+' '+m.samples[j].percent+'%').join(' · ')}"></label>`).join('')}
    </div>
    <div class="pp-rates" role="group" aria-label="选择每秒请求数">
      ${rates.map((v,j)=>`<button type="button" id="pp-qps-${v}" class="pp-rate" aria-pressed="${i===j}"
        data-do="business-option" data-value="rate/${v}" aria-label="每秒 ${v} 个请求">${v}</button>`).join('')}
    </div>
    <div class="pp-eyebrow"><span>选择曲线上的采样点或下方请求数</span><span>虚线 · 90% 门槛</span></div>
  </div>`;
}
export function economics(r,d){
  const i=selectedIndex(d), w=r.windows, chosen=w.cheapest[i], price=r.inputs.hourly_yuan;
  const sample=w.methods[0].samples[i];
  const winner=w.methods.find(m=>m.method===chosen)?.samples[i];
  const head=winner?`${labels[chosen]} · ${money(winner.fen_per_million)} / 百万词元`:price?'没有方案达到 90% 门槛':'基础成本待核，暂停比较';
  return card('哪一档负载下更经济',`<div class="pp-body pp-duo">
    <div class="pp-diagram"><div class="pp-methods">${w.methods.map((m,k)=>`<span style="--series:${palette[k]}">${k?'+ ':''}${labels[m.method]}</span>`).join('')}</div>
      ${plot(w.methods,i)}
    </div>
    <aside class="pp-note"><div class="pp-eyebrow"><b>每秒 ${d.rate} 个请求</b><span>合成估计</span></div>
      <h3>${head}</h3>
      <p>${winner?`本档 ${winner.qualified} / ${winner.requests} 个请求达标，交付 ${number(winner.tokens)} 个合格词元。按未舍入的单位成本选取。`:
        '保留原始交付计数，不据此推荐执行方式。'}</p>
      <dl><dt>整窗 / 接单</dt><dd>60 秒 / 50 秒</dd><dt>短 / 长请求</dt><dd>${sample.requests*3/4} / ${sample.requests/4}</dd>
      <dt>每笔合格交付</dt><dd>128 词元</dd><dt>基础成本</dt><dd>${price?'¥'+number(price)+' / 时':'未知'}</dd></dl>
      <div class="actions">${button('preset','模拟缺报价','zero',null,'as-link')}</div>
    </aside></div>
    <p class="pp-foot">五种方案按图例逐步加上优化。负载、模型与八卡配置相同。费用含估计的空闲与准备消耗。样例与 T001 的一次执行分开核算。基础成本填 0 表示未知。</p>`,
    link('展开生产成本','token',{},'text-link','arrow'),'pp-card')+
    card('同一负载下的交付和完整成本',`<div class="pp-body"><div class="pp-cohorts">
    ${w.methods.map((m,k)=>{
      const s=m.samples[i];
      return `<section style="--series:${palette[k]}" class="${chosen===m.method?'best':''}">
       <h3>${labels[m.method]}<span>${s.percent}%</span></h3>
       <strong>${money(s.fen_per_million)}</strong><small>每百万合格词元</small>
       <dl><dt>达标短 / 长</dt><dd>${s.short} / ${s.long}</dd>
       <dt>合格词元/秒</dt><dd>${number(s.tokens/60,1)}</dd>
       <dt>首词元</dt><dd>${s.ttft_ms} ms</dd><dt>平均每词元</dt><dd>${s.tpot_ms} ms</dd>
       <dt>流式间隔</dt><dd>${s.gap_ms} ms</dd><dt>长请求等待</dt><dd>${s.wait_ms} ms</dd>
       <dt>每时增量</dt><dd>${price?'¥'+m.extra_yuan:'待核'}</dd>
       <dt>连续达标档</dt><dd>${m.peak_qps}</dd><dt>90% 插值</dt><dd>${(m.crossing_milli_qps/1000).toFixed(3)}</dd></dl>
       </section>`;
    }).join('')}</div><p>时延均为窗口 P95。达标率取逐请求联合判定的汇总结果。连续达标档是最后一个达标采样点，插值只估计相邻档之间的交点，两者单位均为请求/秒。</p>
    <div class="actions">${button('pane','回看推理实例','layout',null,'as-link')}${button('pane','查看请求 T001','receive',null,'as-link')}</div>
    </div>`,`<span class="muted small">人民币 · 演示估值</span>`,'pp-card');
}
