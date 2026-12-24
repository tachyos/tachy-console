// Shared presentation primitives. Null always has a distinct visual form from zero.
export const $ = selector => document.querySelector(selector);
export const esc = value => String(value ?? '').replace(/[&<>"']/g,
  c => ({ '&':'&amp;', '<':'&lt;', '>':'&gt;', '"':'&quot;', "'":'&#39;' }[c]));
export const num = (v, digits=2) => Number.isFinite(v)
  ? v.toLocaleString('zh-CN', {maximumFractionDigits: digits}) : '—';
export const ms = v => Number.isFinite(v) ? num(v, 3) + ' ms' : '—';
export const pct = (a,b) => Number.isFinite(a) && b > 0 ? num(100 * a/b, 1) + '%' : '—';
export const gib = n => Number.isFinite(n) ? num(n / 2**30, 2) + ' GiB' : '—';
export const time = (t, short=false) => Number.isFinite(t)
  ? new Date(t).toLocaleString('zh-CN', {hour12:false, ...(short ? {} : {month:'2-digit', day:'2-digit'}),
      hour:'2-digit',minute:'2-digit',second:'2-digit'}) : '—';
export const data = item => item?.state === 'current' ? item.data : null;
export const badge = (label, tone='') => `<span class="badge ${tone}">${esc(label)}</span>`;
export const jump = (text, hash, cls='link') => `<a class="${cls}" href="#${esc(hash)}">${esc(text)}</a>`;
export const option = (name,label,current) => `<option value="${esc(name)}"${name===current?' selected':''}>${esc(label)}</option>`;
export const bar = (value, max, label='占用比例') => Number.isFinite(value) && max > 0
  ? `<meter min="0" max="${max}" value="${value}" aria-label="${esc(label)}"></meter>` : '';
export const keyed = (rows,id) => rows.find(r => r.id === id);

const paths = {
  guide:'M12 6C10 4 5 4 3 5v14c2-1 7-1 9 1 2-2 7-2 9-1V5c-2-1-7-1-9 1zM12 6v14',
  session:'M12 2 3 6v6c0 5 5 9 9 10 4-1 9-5 9-10V6zM8 12l3 3 5-6',
  'monitor':'M2 12h5l3-8 4 16 3-8h5',
  'scheduling':'M3 5h6v5H3zM15 14h6v5h-6zM9 7.5h6a3 3 0 0 1 0 6H9a3 3 0 0 0 0 6h2',
  'analytics':'M3 3v18h18M7 16v-5m5 5V6m5 10V9',
  'nodes':'M3 4h18v6H3zM3 14h18v6H3zM7 7h1m-1 10h1',
  'gpus':'M5 5h14v14H5zM9 9h6v6H9zM9 2v3m6-3v3M9 19v3m6-3v3M2 9h3m-3 6h3m14-6h3m-3 6h3',
  'storage':'M4 6c0-4 16-4 16 0s-16 4-16 0v12c0 4 16 4 16 0V6M4 12c0 4 16 4 16 0',
  'models':'M12 2 3 7v10l9 5 9-5V7zM3 7l9 5 9-5M12 12v10M8 4.5l9 5',
  'templates':'M4 4h16v16H4zM4 9h16M10 9v11',
  'deployments':'m3 12 9-5 9 5-9 5zM3 16l9 5 9-5M3 8l9-5 9 5',
  'studio':'m4 16 12-12 4 4L8 20H4zM13 7l4 4M12 20h9',
  'token':'M4 18V9M9 18V4M14 18v-5M19 18v-8M2 21h20M13 7l3 1 5-5',
  'factories':'M3 21V5h4v8l7-5v5l7-5v13zM7 17h1m4 0h1m4 0h1',
  'runs':'M4 5h16v14H4zM8 9l3 3-3 3m5 0h3',
  'data-layer':'M3 3h6v6H3zM15 15h6v6h-6zM7 14v4h5m5-8V6h-5',
  'tenants':'M14 20v-2a5 5 0 0 0-5-5H7a5 5 0 0 0-5 5v2M8 10a3.5 3.5 0 1 0 0-7 3.5 3.5 0 1 0 0 7M16 4a3 3 0 0 1 0 6m1 4c3 0 5 2 5 5',
  'approvals':'M9 4H5v17h14V4h-4M9 2h6v5H9zM8 14l3 3 5-6',
  'audit':'M3 11a9 9 0 1 1 2 7M3 5v6h5M12 7v5l3 2',
  'settings':'M4 7h5m5 0h6M4 17h9m5 0h2M14 7a2.5 2.5 0 1 1-5 0 2.5 2.5 0 1 1 5 0M18 17a2.5 2.5 0 1 1-5 0 2.5 2.5 0 1 1 5 0',
  'search':'M18 10a7 7 0 1 1-14 0 7 7 0 1 1 14 0m-2 5 5 6',
  'menu':'M3 6h18M3 12h18M3 18h18',
  overview:'M3 3h7v7H3zM14 3h7v7h-7zM3 14h7v7H3zM14 14h7v7h-7z',
  hosts:'M3 3h18v7H3zM3 14h18v7H3zM6 6.5h.5M6 17.5h.5M15 6.5h3M15 17.5h3',
  gpu:'M5 5h14v14H5zM9 9h6v6H9zM9 2v3M15 2v3M9 19v3M15 19v3M2 9h3M2 15h3M19 9h3M19 15h3',
  domain:'M9 3h6v5H9zM3 16h6v5H3zM15 16h6v5h-6zM12 8v4M6 16v-4h12v4',
  services:'m12 2 10 5-10 5L2 7zM2 12l10 5 10-5M2 17l10 5 10-5',
  performance:'M2 12h5l3-9 4 18 3-9h5',
  config:'M4 6h6m4 0h6M4 12h10m4 0h2M4 18h2m4 0h10M10 4v4h4V4zM14 10v4h4v-4zM6 16v4h4v-4z',
  sources:'M8 3v5m8-5v5M5 8h14M6 8v3a6 6 0 0 0 12 0V8M12 17v4',
  refresh:'M20 10a8 8 0 0 0-14-3L3 10m0 0V4m0 6h6m-5 4a8 8 0 0 0 14 3l3-3m0 0v6m0-6h-6',
  export:'M12 3v12M7 10l5 5 5-5M4 15v5h16v-5',
  arrow:'M5 12h14m-5-5 5 5-5 5',
  copy:'M8 8h12v13H8zM4 16V3h12',
  check:'m5 12 5 5L20 6',
  box:'M4 6c0-5 16-5 16 0s-16 5-16 0v12c0 5 16 5 16 0V6M4 12c0 5 16 5 16 0',
  clock:'M21 12a9 9 0 1 0-18 0 9 9 0 0 0 18 0M12 7v5l4 2',
};
export const icon = (name,size=18) => `<svg class="icon" width="${size}" height="${size}" viewBox="0 0 24 24" fill="none"
  stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
  <path d="${paths[name]}"/></svg>`;
export const pages = {
  overview:'集群概览',monitor:'监控中心',scheduling:'调度分析',analytics:'用量分析',performance:'TTFT 与吞吐',
  nodes:'计算节点',gpus:'加速器资源',storage:'存储与网络',models:'模型仓库',templates:'推理模板',
  deployments:'部署与 Profile',studio:'计划工作台',token:'Token 运营',factories:'Token / Agent 工厂',
  runs:'任务追踪','data-layer':'Data Layer',tenants:'租户与项目',session:'独立会话与权限',
  approvals:'审批与提议',audit:'审计与回放',settings:'设置',sources:'数据接入',config:'集群清单',guide:'操作指南',
};
export const names = {
  component:'组件或来源未通过核对',limit:'读取量超限',
  revision:'发布方或修订不符',static:'本代配置', model:'型号待核对', missing:'待采集', disabled:'未接入', current:'已观测', historical:'历史记录',
  partial:'不完整', stale:'已过期', unavailable:'读取失败', over_limit:'超出上限',
  rejected:'已拒收', error:'采集失败', cards:'卡号或卡数不符', source:'来源不符',
  generation:'代次不符', identity:'归属不符', backend:'存储角色不符', members:'成员不符',
  no_pool:'未启用池', rate:'速率不符', file:'文件无效', format:'格式无效', future:'时钟超前',
  series:'序列变化', window:'时间窗无效', restart:'计数重置', inconsistent:'计量不一致',
  unverified:'未核验', unsupported:'版本不支持', verified:'验证通过', unchecked:'未检查',
  incompatible:'不兼容', linked:'链接通过', mismatch:'不一致', consistent:'顺序一致',
  wrong_mode:'模式不符', unexpected:'身份不符', responding:'响应正常',
};
export const label = code => names[code] || '未知';
export function state(item, good='已观测') {
  if (!item) return badge('未接入');
  if (item.state === 'current') return badge(good,'ok');
  const level = {error:'warn',stale:'warn',partial:'warn',rejected:'bad',unavailable:'bad',historical:'info'};
  return badge(label(item.reason || item.state),level[item.state] || '');
}
export const heading = (title, subtitle, action='') => `<div class="heading"><div>
  <h1>${esc(title)}</h1><p>${esc(subtitle)}</p></div>${action}</div>`;
export const section = (title, body, action='', note='', cls='') => `<section class="panel ${cls}">
  <div class="head"><h2>${esc(title)}</h2>${action}</div>${body}
  ${note?`<div class="note">${note}</div>`:''}</section>`;
export const table = (labels, rows, empty='暂无记录') => rows.length
  ? `<div class="scroll"><table><thead><tr>${labels.map(v=>`<th scope="col">${esc(v)}</th>`).join('')}</tr></thead>
    <tbody>${rows.map(row=>`<tr>${row.map(cell=>`<td>${cell}</td>`).join('')}</tr>`).join('')}</tbody></table></div>`
  : `<div class="empty">${empty}</div>`;
export const metric = (title, value, unit, sub, glyph) => `<div class="metric">
  <div><span>${esc(title)}</span>${icon(glyph,19)}</div>
  <strong>${value}</strong> <small>${esc(unit)}</small>
  <p>${sub}</p></div>`;
export const tiles = (...items) => `<div class="tiles">${items.join('')}</div>`;
export const stamp = sample => sample?.timestamp ? `<span class="stamp">${time(sample.timestamp)}</span>` : '';
export const choose = (field, title, rows, current) => `<label class="pick">${esc(title)}
  <select id="${field}">${rows.map(r=>option(r.id,r.id,current)).join('')}</select></label>`;
