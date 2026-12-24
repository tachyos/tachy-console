import {esc, num, pct, gib, time, badge, jump, data, keyed, bar, tiles, metric, heading, section, table} from './format.js';
import {tabs, picker, interval, measured, status, muted, countPair, panel} from './insights_ui.js';

function inventory(s) {
  const owners=new Map();
  for (const i of s.plan.instances)
    for (const a of i.allocations) for (const n of a.cards) owners.set(a.node+'/'+n,i.id);
  return s.plan.nodes.filter(n=>n.role==='nodev').map(node=>{
    const host=keyed(s.observations.hosts,node.id)?.host;
    const cards=measured(host)?.gpus||[];
    const bySlot=new Map(cards.map(g=>[g.index,g]));
    return {node,host,cards,id:node.id,slots:Array.from({length:node.gpu_count},(_,index)=>
      ({index,gpu:bySlot.get(index),owner:owners.get(node.id+'/'+index)}))};
  });
}

const axes=[['memory','显存占用'],['util','利用率'],['temperature','温度']];
function reading(card,axis) {
  if (!card) return null;
  if (axis==='memory') return card.used_mib*100/card.total_mib;
  return axis==='util'?card.utilization_pct:card.temperature_c;
}
const mark=(value,axis)=>Number.isFinite(value)?num(value,1)+(axis==='temperature'?' °C':'%'):'—';
const path=(id,index,axis)=>`gpus/${id}/${index}/${axis}`;

function cardMap(hosts,focus,slot,axis) {
  // Show all 32 slots in the four-machine profile. Bound DOM growth on larger inventories.
  const offset=Math.floor(hosts.indexOf(focus)/4)*4;
  const subset=hosts.slice(offset,offset+4);
  const peak=axis==='temperature'?Math.max(1,...subset.flatMap(h=>h.cards.map(c=>c.temperature_c||0))):100;
  const rows=subset.map(h=>{
    const start=focus===h?Math.floor(slot.index/64)*64:0;
    const cards=h.slots.slice(start,start+64).map(({index,gpu,owner})=>{
      const value=reading(gpu,axis);
      const selected=focus===h && slot.index===index;
      const title=`${h.id} · GPU ${index} · ${owner||'未分配'} · ${mark(value,axis)}`;
      return `<a href="#${path(h.id,index,axis)}" title="${esc(title)}" aria-label="${esc(title)}"
        class="ix-card${owner?' ix-owned':''}${gpu?'':' ix-absent'}"${selected?' aria-current="true"':''}>
        <span>GPU ${index}</span><b>${mark(value,axis)}</b>
        ${bar(value,peak,'GPU '+index) || '<span class="track ix-unmeasured"></span>'}</a>`;
    }).join('');
    const more=h.slots.length>64?`<div class="ix-meta">卡号范围 ${Array.from({length:Math.ceil(h.slots.length/64)},(_,j)=>
      jump(`${64*j} – ${Math.min(h.slots.length-1,64*j+63)}`,path(h.id,64*j,axis))).join(' · ')}</div>`:'';
    return `<article><h3>${jump(h.id,'nodes/'+h.id)} ${status(h.host)}
      <small>${h.cards.length} / ${h.slots.length} 张可见</small></h3>
      <div class="ix-slots">${cards}</div>${more}</article>`;
  });
  const filter=tabs('卡位读数',axes.map(([a,title])=>[path(focus.id,slot.index,a),title]),path(focus.id,slot.index,axis));
  const info=hosts.length>4?`显示第 ${offset+1} 至 ${offset+subset.length} 台，在上方切换主机。`:'';
  return section('物理卡位',`<div class="ix-racks">${rows.join('')}</div>`,filter,
    `${info}选择卡位查看详情。酒红色下边线表示已有规划归属，斜纹表示未观测。${axis==='temperature'?'温度条按本组最高读数缩放。':''}显存和利用率按单卡百分比显示。`);
}

function cardDetails(h,slot) {
  const g=slot.gpu;
  const facts=[
    ['规划实例',slot.owner?jump(slot.owner,'deployments/'+slot.owner):'未分配'],
    ['规划型号',esc(h.node.gpu_model)],['标称显存',`${num(h.node.gpu_gb)} GB`],
    ['驱动报告型号',esc(g?.name||'—')],['已用 / 总显存',g?`${num(g.used_mib)} / ${num(g.total_mib)} MiB`:'—'],
    ['显存差额',g?`${num(g.total_mib-g.used_mib)} MiB`:'—'],
    ['GPU 利用率',mark(g?.utilization_pct,'util')],['温度',mark(g?.temperature_c,'temperature')],
  ];
  return section(`${h.id} · GPU ${slot.index}`,`<div class="ix-facts">${facts.map(([title,value])=>
    `<div><small>${title}</small><b>${value}</b></div>`).join('')}</div>`,jump('核对主机','nodes/'+h.id),
    `${status(h.host)} ${time(h.host?.timestamp)} · 驱动报告显存与标称容量单位不同。总量减已用量未扣除模型、通信和运行时预留。`);
}

function gpus(s,id,history) {
  const [host,key,requested]=id.split('/');
  const hosts=inventory(s);
  const focus=keyed(hosts,host)||hosts[0];
  const axis=axes.some(([a])=>a===requested)?requested:'memory';
  if (!focus) return heading('加速器资源','按主机和物理卡号核对规划与观测。')+
    section('物理卡位',panel(`当前清单没有 GPU 节点。${jump('编辑清单','config')}`));
  const slot=focus.slots.find(x=>String(x.index)===key)||focus.slots[0];
  if ((host && host!==focus.id) || (key && String(slot.index)!==key))
    return heading('加速器资源','所选主机或卡位不在本代清单中。',jump('重新选择卡位','gpus','btn'));
  const select=picker('定位主机',hosts.map(h=>[path(h.id,0,axis),h.id]),path(focus.id,0,axis));
  const slots=hosts.flatMap(h=>h.slots);
  const seen=slots.filter(c=>c.gpu), assigned=slots.filter(c=>c.owner);
  const total=field=>seen.reduce((n,c)=>n+c.gpu[field],0);
  const rows=s.plan.instances.map(i=>{
    const owned=assigned.filter(c=>c.owner===i.id);
    const visible=owned.filter(c=>c.gpu).length;
    return [jump(i.id,'deployments/'+i.id),esc(i.model),`${i.tp} × ${i.pp}`,num(owned.length),
      countPair(visible,owned.length),i.allocations.map(a=>jump(a.node,path(a.node,a.cards[0],axis))).join(' · '),
      status(keyed(s.observations.engines,i.id)?.live)];
  });
  return heading('加速器资源','清单归属、驱动读数和引擎观测分开核对。',select)+
    tiles(metric('规划卡位',num(slots.length),'张',`${hosts.length} 台 GPU 主机`,'gpu'),
      metric('已分配卡位',num(assigned.length),'张',`清单剩余 ${num(slots.length-assigned.length)} 张`,'services'),
      metric('本次可见卡',countPair(seen.length,slots.length),'','含部分上报的主机','hosts'),
      metric('可见卡显存占用',pct(total('used_mib'),total('total_mib')),'',
        seen.length?`${num(total('used_mib')/1024)} / ${num(total('total_mib')/1024)} GiB`:'待采集驱动读数','performance'))+
    cardMap(hosts,focus,slot,axis)+cardDetails(focus,slot)+
    section('实例卡位核账',table(['实例','模型','TP × PP','规划卡位','可见 / 规划','所在主机','引擎采样'],rows,
      `没有登记实例。${jump('配置实例','config')}`),jump('查看调度分析','scheduling'),
      '主机独立采样。分配关系来自清单，观测缺失不能推断设备离线，卡位可见也不意味着已取得执行授权。');
}

const rate=(bytes,duration)=>Number.isFinite(bytes) && duration>0 ? bytes*0.008/duration : null;
const mbps=value=>!Number.isFinite(value)?'—':value>0 && value<0.001?'&lt; 0.001':num(value,3);
const linkState=r=>r.up===null?badge('末帧状态未知'):r.up?badge('末帧已连接','ok'):badge('末帧断开','warn');

function links(rows) {
  const peak=Math.max(0,...rows.flatMap(x=>[x.rx||0,x.tx||0]));
  const charts=rows.map(({node,link,item,rx,tx})=>{
    const head=`<h3>${jump(node.id,'nodes/'+node.id)}${link?linkState(link):status(item.link)}
      <small>${node.role==='nodev'?'DRAM · nodev':'TachyKVBox'}</small></h3>`;
    if (!link) return `<article>${head}<div class="ix-meta">${jump('接入网卡计数','sources/n/'+node.id)}</div></article>`;
    const line=(name,amount,cls)=>`<div class="ix-scale ${cls}"><span>${name}</span>
      ${bar(amount,peak||1,name+' Mbit/s')}<b>${mbps(amount)}</b></div>`;
    return `<article>${head}${line('接收',rx,'ix-blue')}${line('发送',tx,'')}
      <div class="ix-meta">${interval(link)} · 协商速率 ${link.speed_mbps==null?'—':num(link.speed_mbps)+' Mbit/s'}</div></article>`;
  });
  const tableRows=rows.filter(r=>r.link).map(({node,link:l})=>[
    jump(node.id,'sources/n/'+node.id),num((l.end_ms-l.start_ms)/1000,3),num(l.rx_bytes),num(l.tx_bytes),
    num(l.rx_errors),num(l.tx_errors),num(l.rx_dropped),num(l.tx_dropped)]);
  return section('单网卡收发速率 · Mbit/s',`<div class="ix-charts">${charts.join('')}</div>`,
    muted('接收与发送分列'),'按授权网卡的字节增量和原窗口时长计算，条带以所选范围最高单向速率为基准。主机之间可能重复观察同一流量，不作汇总，也无法据此推断 RDMA 或 KV 专属流量。')+
    section('窗口内网卡计数',table(['主机','时长 · s','接收字节','发送字节','接收错误','发送错误','接收丢包','发送丢包'],
      tableRows,'未收到有效网卡窗口。请选择主机查看接入命令。'),jump('采集命令','sources/n/'+rows[0].node.id));
}

function capacity(rows) {
  const cells=rows.map(({node:n,item,pool})=>{
    const ram=measured(item.host)?.ram;
    const planned=n.pool_gib;
    const exceeds=planned && ram && planned*2**30>ram.total_bytes;
    const budget=planned?`${num(planned)} GiB`:'—';
    const faults=pool?.io_failures==null?'—':pool.io_failures?badge('有记录','warn'):'未见';
    const occupied=pool?`<div class="capacity">${num(pool.pool_used)} / ${num(pool.pool_slots)}${bar(pool.pool_used,pool.pool_slots,'已用槽位')}</div>`:'—';
    return [jump(n.id,'nodes/'+n.id),n.role==='nodev'?'DRAM · nodev':'TachyKVBox',
      exceeds?badge(budget+' 超总量','warn'):budget,gib(ram?.available_bytes),gib(ram?.total_bytes),
      status(item.pool),occupied,num(pool?.evictions),faults,time(item.pool?.timestamp)];
  });
  return section('主机内存与缓存池',table(['主机','角色','池预算','当前可用','主存总量','池采样','已用 / 总槽位','累计驱逐','I/O 失败','采样时间'],cells),
    jump('共享域明细','data-layer'),'池预算取自清单，容量核对仅标出超过主存总量的配置。槽位不折算为字节。I/O 失败按来源保留，旧版未上报时留空。');
}

function storage(s,id,history) {
  const active=keyed(s.plan.nodes,id);
  if (id && !active) return heading('存储与网络','所选主机不在本代清单中。',jump('重新选择主机','storage','btn'));
  const rows=(active?[active]:s.plan.nodes).map(node=>{
    const item=keyed(s.observations.hosts,node.id);
    const link=data(item.link);
    const duration=link?.end_ms-link?.start_ms;
    return {node,item,link,pool:measured(item.pool)?.stats,
      rx:rate(link?.rx_bytes,duration),tx:rate(link?.tx_bytes,duration)};
  });
  const observed=rows.filter(r=>r.link);
  const dropped=observed.filter(({link:l})=>l.rx_errors || l.tx_errors || l.rx_dropped || l.tx_dropped).length;
  const known=observed.filter(r=>r.link.up!==null);
  const budget=rows.filter(r=>r.node.pool_gib!=null);
  const select=picker('主机',[['storage','所有主机'],...s.plan.nodes.map(n=>['storage/'+n.id,n.id])],
    active?'storage/'+active.id:'storage');
  return heading('存储与网络','对照主机池预算、槽位占用与每台主机的一条授权网卡。',select)+
    tiles(metric('网卡采样',countPair(observed.length,rows.length),'','各主机独立窗口','domain'),
      metric('末帧断开',known.length?num(known.filter(r=>!r.link.up).length):'—','条',`已知链路状态 ${known.length} 条`,'sources'),
      metric('有错误或丢包',observed.length?num(dropped):'—','条','以收发计数增量为准','performance'),
      metric('已填池预算',budget.length?num(budget.reduce((n,r)=>n+r.node.pool_gib,0)):'—','GiB',
        `已填 ${budget.length} / ${rows.length} 台`,'box'))+
    links(rows)+capacity(rows);
}

export {gpus, storage};
