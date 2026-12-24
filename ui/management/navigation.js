import {$, pages, esc, icon, jump} from './format.js';

export const groups=[
  ['概览','overview'],
  ['监控与分析','monitor','scheduling','analytics','performance'],
  ['算力资源','nodes','gpus','storage'],
  ['模型与推理','models','templates','deployments','studio'],
  ['工厂运营','token','factories','runs','data-layer'],
  ['租户与治理','tenants','session','approvals','audit','settings'],
  ['接入与帮助','sources','config','guide'],
];

const aliases={hosts:'nodes',services:'deployments',domain:'data-layer'};
const nav=$('#nav'), drawer=$('#drawer'), search=$('#finder');
const input=$('#query'), matches=$('#matches');
const narrow=matchMedia('(max-width:850px)');
let entries=[];

function address() {
  const [route,query]=location.hash.slice(1).split('?');
  const [key,...rest]=route.split('/');
  const active=Object.hasOwn(pages,key)?key:Object.hasOwn(aliases,key)?aliases[key]:'overview';
  // Old bookmarks retain the business area. Never inherit object selection,
  // project scope, preview state or a command from a query string.
  const parts=query===undefined && key && (key===active || Object.hasOwn(aliases,key))
    && rest.every(p=>/^[A-Za-z0-9][A-Za-z0-9_.-]{0,63}$/.test(p))?rest:[];
  const normalized='#'+[active,...parts].join('/');
  if (location.hash && normalized!==location.hash) history.replaceState(null,'',normalized);
  return {active,pageId:parts.join('/')};
}

function reveal() {
  const link=nav.querySelector('[aria-current]');
  const scroll=link?.closest('#drawer[open],aside');
  if (!link || !scroll || !scroll.clientHeight) return;
  const b=link.getBoundingClientRect(), r=scroll.getBoundingClientRect();
  if (b.bottom>r.bottom-10 || b.top<r.top) scroll.scrollTop+=b.top-r.top-70;
}

export function selectPage() {
  closeNavigation();
  const target=address();
  for(const a of nav.querySelectorAll('[data-nav]')) {
    if (a.dataset.nav===target.active) a.setAttribute('aria-current','page');
    else a.removeAttribute('aria-current');
  }
  document.title=pages[target.active]+' · 管理模式 · Tachy Console';
  reveal();
  return target;
}

function searchNow() {
  const term=input.value.trim().toLowerCase();
  const hits=entries.filter(([kind,name])=>(kind+' '+name).toLowerCase().includes(term));
  const top=hits.slice(0,60);
  matches.innerHTML=top.map(([kind,name,hash])=>
    `<a href="#${esc(hash)}"><span>${esc(name)}</span><small>${esc(kind)}</small></a>`).join('')
    || '<p class="quiet">当前清单及可见记录中没有匹配项。</p>';
  $('#found').textContent=top.length===hits.length?`${hits.length} 项`:`显示前 60 项，共 ${hits.length} 项`;
}

export function indexSearch(s) {
  entries=groups.flatMap(([name,...ids])=>ids.map(id=>[name,pages[id],id]));
  const p=s?.plan, d=s?.operations?.data;
  if (p) for(const [name,rows,path] of [
    ['计算节点',p.nodes,'nodes'],['模型',p.models,'models'],['实例',p.instances,'deployments'],
    ['任务',d?.runs,'runs'],['项目',d?.projects,'tenants'],['提议',d?.proposals,'approvals'],
    ['审计事件',d?.events,'audit']]) {
    for(const r of rows||[]) entries.push([name,r.id,path+'/'+r.id]);
  }
  if (search.open) searchNow();
}

export function closeNavigation() {
  if (drawer.open) drawer.close();
  if (search.open) search.close();
}

export function initNavigation(route) {
  nav.innerHTML=groups.map(([name,...ids])=>`<div class="nav-group"><small>${name}</small>`+
    ids.map(id=>`<a href="#${id}" data-nav="${id}" data-page="${id}">${icon(id,17)}<span>${pages[id]}</span></a>`).join('')+'</div>').join('');
  $('#menu').innerHTML=icon('menu',19);
  $('#find').innerHTML=icon('search',17)+'<span>搜索</span><kbd>⌘ K</kbd>';
  const restore=()=>{
    $('#rail').prepend(nav);
    $('#menu').setAttribute('aria-expanded','false');
  };
  drawer.addEventListener('close',restore);
  $('#menu').addEventListener('click',()=>{
    drawer.append(nav);
    drawer.showModal();
    $('#menu').setAttribute('aria-expanded','true');
    reveal();
    nav.querySelector('[aria-current]')?.focus({preventScroll:true});
  });
  narrow.addEventListener('change',()=>{if(!narrow.matches && drawer.open) drawer.close();});
  for(const dialog of [drawer,search]) {
    dialog.querySelector('button').addEventListener('click',()=>dialog.close());
    dialog.addEventListener('click',e=>{
      const b=dialog.getBoundingClientRect();
      if (e.target===dialog && (e.clientX<b.left||e.clientX>b.right||e.clientY<b.top||e.clientY>b.bottom)) dialog.close();
    });
  }
  for(const container of [nav,matches]) container.addEventListener('click',event=>{
    const a=event.target.closest('a');
    if (!a) return;
    closeNavigation();
    if(a.hash===location.hash) route();
  });
  input.addEventListener('input',searchNow);
  input.addEventListener('keydown',event=>{
    if(event.key==='Enter') matches.querySelector('a')?.click();
    if(event.key==='ArrowDown') { event.preventDefault(); matches.querySelector('a')?.focus(); }
  });
  $('#find').addEventListener('click',()=>{
    input.value='';
    searchNow();
    search.showModal();
    input.focus();
  });
  search.addEventListener('close',()=>{input.value='';matches.replaceChildren();});
  document.addEventListener('keydown',event=>{
    if ((event.metaKey||event.ctrlKey) && event.key.toLowerCase()==='k' && !drawer.open && !search.open) {
      event.preventDefault(); $('#find').click();
    }
  });
}
