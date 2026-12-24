import {esc, option, num, time, badge, state} from './format.js';

// The URL holds only public choices. Reconstruct every number from the current snapshot.
function tabs(label, options, current) {
  return `<div class="ix-tabs" role="group" aria-label="${esc(label)}">${options.map(([path,name])=>
    `<a href="#${esc(path)}"${path===current?' aria-current="true"':''}>${esc(name)}</a>`).join('')}</div>`;
}

function picker(title, options, current) {
  return `<label class="pick">${esc(title)}<select id="insight-choice">${options.map(([path,name])=>
    option(path,name,current)).join('')}</select></label>`;
}

if (typeof document!=='undefined') document.addEventListener('change',event=>{
  const el=event.target;
  if (el.id==='insight-choice' && /^(scheduling|analytics|gpus|storage)(\/[A-Za-z0-9_.-]{1,64}){0,3}$/.test(el.value))
    location.hash=el.value;
});

const clock = t => Number.isFinite(t) ? `${time(t,true)}.${String(t%1000).padStart(3,'0')}` : '—';
const interval = r => r ? `${clock(r.start_ms)} – ${clock(r.end_ms)}` : '—';
const historyData = item => item?.state==='historical' ? item.data : null;
const measured = item => ['current','partial'].includes(item?.state) ? item.data : null;
const status = item => item?.state==='error' && item.reason==='missing'
  ? badge('缺少必需指标','warn') : state(item);
const muted = text => `<span class="muted">${esc(text)}</span>`;
const countPair = (n,total) => `${num(n)} <span class="ix-total">/ ${num(total)}</span>`;
const panel = text => `<div class="ix-note">${text}</div>`;

export {tabs, picker, clock, interval, historyData, measured, status, muted, countPair, panel};
