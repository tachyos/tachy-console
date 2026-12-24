// Chrome exercises a private gateway and disposable SQLite file, never an operator's lab.
// Requires Playwright, a local Chrome, Python 3.11+ and a built integration adapter.
'use strict';
const assert = require('node:assert/strict');
const {spawn} = require('node:child_process');
const {once} = require('node:events');
const {createInterface} = require('node:readline');
const fs = require('node:fs/promises');
const os = require('node:os');
const path = require('node:path');
const {chromium} = require('playwright');
const root = path.resolve(__dirname,'..');
const demo = process.env.TACHY_FACTORY_LOCAL_MODEL === '1';
const boot = `
import os, sys, random
sys.path.insert(0,'tools')
from http.server import ThreadingHTTPServer
import console
requested = int(sys.argv[1])
handler = console.make_handler(console.arguments(sys.argv[2:]))
if os.environ.get('TACHY_FACTORY_LOCAL_MODEL') != '1':
    # A disposable browser run must not probe any installed control service.
    import demo_server
    def offline(*args, **kwargs):
        raise OSError('browser test has no upstream')
    demo_server._local_open = offline
for port in ([requested] if requested else random.sample(range(18000,19000), 64)):
    if not 18000 <= port < 19000 or '4' in str(port):
        continue
    try:
        http = ThreadingHTTPServer(('127.0.0.1',port),handler)
        break
    except OSError:
        continue
else:
    raise SystemExit(2)
print(port,flush=True)
http.serve_forever()
`;
async function launch(dir, {port=0, database='audit.sqlite3'}={}) {
  const child = spawn('python3',['-IB','-c',boot,String(port),'--demo-db',path.join(dir,database)],
    {cwd:root,env:{...process.env,TACHY_FACTORY_LAB_BIN:path.join(dir,'projection')},
    stdio:['ignore','pipe','inherit']});
  const lines = createInterface({input:child.stdout});
  try {
    const port = await Promise.race([once(lines,'line').then(([line])=>Number(line)),
      once(child,'exit').then(()=>{throw Error('test server exited');})]);
    assert.ok(port>1024 && port<65536);
    return {child,url:'http://127.0.0.1:'+port};
  } catch (e) { child.kill();throw e; }
}
async function stop(service) {
  if (!service || service.child.exitCode!==null || service.child.signalCode) return;
  const finished = once(service.child,'exit');
  service.child.kill();
  await finished;
}
const check = async (page,fragment,selector) => {
  await page.evaluate(hash=>location.hash=hash,fragment);
  await page.waitForFunction(([fragment,selector])=>location.hash==='#'+fragment &&
    !!document.querySelector(selector) && !!document.querySelector('#main h1'),[fragment,selector]);
};
const fit = async page => {
  const o = await page.evaluate(()=>{
    const doc = document.documentElement;
    return {name:location.hash,width:doc.clientWidth,scroll:doc.scrollWidth,
      bad:/undefined|NaN|功能准备中|\[object Object\]/.test(document.querySelector('main').innerText)};
  });
  assert.ok(o.width>=o.scroll && !o.bad,JSON.stringify(o));
};
const modal = (p,title) => p.locator('dialog[open] h2').filter({hasText:title}).waitFor();
async function snapshot(page,scope='platform') {
  const res=await page.request.get('/api/lab/snapshot?scope='+scope);
  assert.equal(res.status(),200);
  return res.json();
}
async function confirm(page, target) {
  const response=page.waitForResponse(res=>res.url().endsWith('/api/lab/apply'));
  await page.locator('dialog [data-do=apply]').click();
  const r=await response;
  assert.equal(r.status(),200);
  const result=await r.json();
  assert.equal(result.receipt.target,target);
  await modal(page,'操作回执');
  await page.waitForFunction(n=>document.querySelector('#main .revision')?.textContent.includes(String(n).padStart(2,'0')),result.revision);
  return result.receipt;
}
async function close(page) {
  await page.keyboard.press('Escape');
  await page.locator('dialog').waitFor({state:'hidden'});
}
async function selectScope(page,s) {
  await page.selectOption('#scope',s);
  await page.waitForSelector('#overview-metrics .metric');
}
// The workspace starts after the sidebar. Verify the real content bounds too:
// a full-width background can hide a fixed, centred dashboard inside it.
async function workspace(p,name) {
  const view=await p.evaluate(()=>{
    const rect=s=>document.querySelector(s)?.getBoundingClientRect();
    const main=rect('#main'), head=rect('.page-head'), top=rect('.topbar');
    return {width:document.documentElement.clientWidth, height:window.innerHeight,
      left:main.left-top.left,right:top.right-main.right,bottom:main.bottom+scrollY,
      inset:head?[head.left-top.left,top.right-head.right]:[],
      dashboard:rect('#main > :last-child')?.bottom+scrollY,
      editor:rect('#draft')?.height};
  });
  const msg=name+' '+JSON.stringify(view);
  assert.ok(Math.abs(view.left)<1 && Math.abs(view.right)<1 && view.bottom>=view.height-1,msg);
  assert.ok(view.inset.every(v=>v>=0 && v<=32),msg);
  if(name==='overview') assert.ok(view.dashboard>=view.height-42,msg);
  if(name==='studio') assert.ok(view.editor>=view.height*.55,msg);
}
async function matrix(p) {
  const entries=await p.locator('nav [data-page]').evaluateAll(a=>a.map(x=>x.dataset.page));
  assert.deepEqual(entries, ['overview','monitor','scheduling','analytics','nodes','gpus','storage',
    'models','templates','deployments','studio','token','factories','runs','data-layer','tenants','approvals','audit','settings']);
  for (const width of [3840, 3440, 2560, 1920, 1440, 1280, 1024, 768, 390, 320]) {
    const height=width===3840?2160:width>=2560?1440:width>=1920?1080:900;
    await p.setViewportSize({width,height});
    for(const name of [...entries,'runs?id=R001','runs?id=R005']) {
      await p.evaluate(s=>{location.hash=s;},name);
      await p.waitForFunction(([name])=>location.hash==='#'+name && document.querySelector('nav a[aria-current]')?.dataset.page===name.split('?')[0] &&
        (!name.includes('id=') || document.querySelector('h1')?.textContent.includes(name.split('=')[1])),[name]);
      await fit(p);
      if(width>=1920) await workspace(p,name);
      if(name==='overview') assert.equal(await p.locator('.overview-recent').isVisible(),height>=1750);
      if(name==='scheduling') assert.ok(await p.locator('.wait-table').evaluate(table=>{
        const box=table.parentNode;
        return box.scrollWidth<=box.clientWidth+1;
      }),'candidate comparison overflows at '+width);
    }
  }
  console.log('PASS 19 routes and 2 details at 10 widths, including wide workspaces');
  await p.setViewportSize({width:390,height:844});
  await p.click('#mobile-menu');
  await p.click('nav [data-page=overview]');
  await p.waitForSelector('.server');
  await p.click('.server[data-value=N1]');
  await modal(p,'节点 N1');
  await fit(p);
  await close(p);
  await p.setViewportSize({width:1380,height:910});
}
async function verifyNavigation(p,base) {
  await check(p,'nodes','#node-filter');
  await p.locator('.skip').focus();
  await p.keyboard.press('Enter');
  await p.waitForFunction(()=>document.activeElement===document.querySelector('#main'));
  assert.equal(new URL(p.url()).hash,'#nodes');
  await p.fill('#node-filter','N1');
  assert.equal(await p.locator('#node-rows tbody tr').count(),1);
  await p.click('#refresh');
  await p.waitForFunction(()=>!document.querySelector('#refresh').classList.contains('spinning'));
  assert.equal(await p.inputValue('#node-filter'),'N1');
  const n=base.runs.filter(r=>r.group==='G1' && ['running','queued'].includes(r.state)).length;
  await p.click('#node-rows a[href*="state=active"]');
  await p.waitForSelector('[data-filter=period]');
  assert.equal(await p.locator('[data-run]').count(),n);
  await p.click('[data-do=clear-filters]');
  await p.waitForSelector('[data-filter=state] option[value=""][selected]',{state:'attached'});
  assert.equal(await p.inputValue('[data-filter=period]'),'');
  await p.selectOption('[data-filter=period]','10');
  await p.waitForURL('**/#runs?period=10');
  const recent=base.runs.filter(r=>r.submitted_ms>=50000).length;
  assert.ok((await p.innerText('.pagination')).includes('共 '+recent+' 项'));
  await check(p,'data-layer?id=R005','#data-run');
  await p.click('[data-do=baseline]');
  assert.equal(await p.inputValue('#data-run'),'R005');
  assert.ok((await p.innerText('.prefix')).includes('整段未交付'));
  await check(p,'scheduling?id=R001','.wait-comparison');
  const candidates=base.runs.find(r=>r.id==='R001').candidates;
  const maximum=Math.max(...candidates.map(c=>c.estimate_ms));
  const tracks=await p.locator('.wait-lane i').evaluateAll(elements=>elements.map(i=>
    i.getBoundingClientRect().width/i.parentNode.getBoundingClientRect().width));
  const expected=candidates.flatMap(c=>[c.queue_ms/maximum,c.data_ready_ms/maximum]);
  assert.equal(tracks.length,expected.length);
  assert.ok(tracks.every((t,i)=>Math.abs(t-expected[i])<0.001));
  assert.deepEqual(await p.locator('.wait-reason').allTextContents(),['额外等数据 15 ms','等计算槽']);
  const inactive=base.runs.find(r=>r.candidates.every(c=>!c.eligible));
  await p.selectOption('#decision-run',inactive.id);
  await p.waitForSelector('.wait-comparison.excluded');
  assert.equal(await p.locator('.wait-reason').count(),0);
  assert.equal(await p.locator('.wait-comparison.excluded').count(),inactive.candidates.length);
  console.log('PASS same scale for all candidate wait estimates, excluded replicas keep no start prediction');
  await check(p,'overview','.server');
  assert.equal(await p.locator('.plot > a').count(),6);
  console.log('PASS skip link, persistent node filters, matching counts, time filter, right-closed bins and trial context');
}

async function recoverUnsent(p,competing) {
  const initial=await snapshot(p);
  await check(p,'runs?id=R010','[data-value="cancel/R010"]');
  await p.click('[data-value="cancel/R010"]');
  await modal(p,'确认演练操作');
  const pid=await p.getAttribute('dialog [data-do=apply]','data-value');
  // No request gets to the gateway. A second tab may still confirm the preview.
  await p.route('**/api/lab/apply',route=>route.abort('failed'),{times:1});
  await p.click('dialog [data-do=apply]');
  await modal(p,'操作结果待核对');
  await p.reload();
  await p.waitForSelector('[data-value="cancel/R010"]');
  await p.click('[data-value="cancel/R010"]');
  await p.click('dialog [data-do=receipt]');
  await p.waitForSelector('dialog [data-do=withdraw]');
  if (competing) {
    const ok=await p.request.post('/api/lab/apply',{data:{scope:'platform',preview_id:pid,idempotency_key:'second-tab'}});
    assert.equal(ok.status(),200);
  }
  await p.click('dialog [data-do=withdraw]');
  if (competing) {
    await modal(p,'操作回执');
    assert.match(await p.innerText('dialog'),/另一条命令/);
    assert.match(await p.innerText('dialog'),/second-tab/);
    await close(p);
  }
  await p.waitForSelector('dialog',{state:'hidden'});
  await p.waitForFunction(()=>!document.querySelector('#refresh').classList.contains('spinning'));
  assert.equal((await snapshot(p)).revision,initial.revision+Number(competing));
  const replay=await p.request.post('/api/lab/apply',{data:{scope:'platform',preview_id:pid,idempotency_key:'never-sent'}});
  assert.equal(replay.status(),409);
  assert.equal((await replay.json()).error,competing?'already_applied':'preview_dismissed');
  await check(p,'approvals','#lookup');
  assert.equal(await p.inputValue('#lookup input'),'');
}
async function run() {
  const dir=await fs.mkdtemp(path.join(os.tmpdir(),'tachy-browser-'));
  let service, browser;
  const errors=[];
  let p;
  try {
    const projection=path.join(dir,'projection');
    const binary=process.env.TACHY_FACTORY_LAB_BIN || path.resolve(root,
      '../tachy-ecosystem/tests/integration/factory-console/target/release/tachy-factory-console');
    await fs.symlink(path.resolve(binary),projection);
    service=await launch(dir,{database:'original.sqlite3'});
    browser=await chromium.launch({channel:'chrome',headless:true,args:['--disable-background-networking']});
    const make=async()=>{
      const context=await browser.newContext({baseURL:service.url,viewport:{width:1380,height:910}});
      context.setDefaultTimeout(7000);
      context.on('page',page=>{
        page.on('pageerror',e=>errors.push(String(e.stack)));
        page.on('request',r=>{if (!r.url().startsWith(service.url+'/')) errors.push('unexpected request');});
      });
      const page=await context.newPage();
      await page.goto('/');
      await page.waitForSelector('.server',{timeout:10000});
      const mode=await page.request.get('/api/mode');
      assert.deepEqual(await mode.json(),{mode:'demo'});
      const id=mode.headers()['x-console-session'];
      assert.match(id,/^[a-f0-9]{16}$/);
      assert.equal(await page.locator('meta[name="tachy-session"]').getAttribute('content'),id);
      return page;
    };
    // A tab keeps an unconfirmed command across reloads of the same launch.
    // Even a byte-for-byte copy behind the same URL starts a new workspace.
    p=await make();
    const first=await p.locator('meta[name=tachy-session]').getAttribute('content');
    await check(p,'runs?id=R010','[data-value="cancel/R010"]');
    await p.click('[data-value="cancel/R010"]');
    await modal(p,'确认演练操作');
    let submissions=0;
    p.on('request',request=>{if(request.url().endsWith('/api/lab/apply')) ++submissions;});
    await p.route('**/api/lab/apply',async route=>{
      assert.equal((await route.fetch()).status(),200);
      await route.abort('failed');
    },{times:1});
    await p.click('dialog [data-do=apply]');
    await modal(p,'操作结果待核对');
    await close(p);
    await check(p,'approvals','#lookup');
    await p.reload();
    const original=await p.inputValue('#lookup input');
    assert.match(original,/^lab-/);
    await selectScope(p,'alpha-one');
    await stop(service);
    await fs.copyFile(path.join(dir,'original.sqlite3'),path.join(dir,'copy.sqlite3'));
    service=await launch(dir,{port:new URL(service.url).port,database:'copy.sqlite3'});
    await p.reload();
    await p.waitForSelector('#overview-metrics .metric');
    assert.notEqual(await p.locator('meta[name=tachy-session]').getAttribute('content'),first);
    assert.equal(await p.inputValue('#scope'),'platform');
    await check(p,'approvals','#lookup');
    assert.equal(await p.inputValue('#lookup input'),'');
    await p.fill('#lookup input',original);
    await p.click('#lookup button');
    await modal(p,'操作回执');
    assert.equal(submissions,1);
    await p.context().close();
    await stop(service);
    console.log('PASS tab state isolated on same-port journal switch, original receipt recovered manually');
    service=await launch(dir);
    p=await make();
    const base=await snapshot(p);
    assert.equal(base.runs.length,100);
    assert.equal(base.ready_groups,2);
    await matrix(p);
    await verifyNavigation(p,base);
    // A separate observer may change health without changing lab revision.
    await p.route('**/api/overview',async route=>{
      const response=await route.fetch();
      const data=await response.json();
      data.services.find(s=>s.id==='loom').state='degraded';
      await route.fulfill({response,json:data});
    },{times:1});
    await p.evaluate(()=>window.loadDashboard(false,true));
    assert.match(await p.locator('.service-line').filter({hasText:'Loom'}).innerText(),/未核实/);
    await p.evaluate(()=>window.loadDashboard(false,true));
    assert.equal((await snapshot(p)).revision,base.revision);
    await check(p,'monitor','#services-table');
    assert.match(await p.innerText('.page-head'),/本机演示投影/);
    for (const id of ['loom','warp','infer']) {
      assert.match(await p.innerText('#services-table [data-service='+id+']'),/未探测/);
    }
    await p.click('#services-table [data-service=warp] [data-do=service]');
    await modal(p,'Warp Provider');
    assert.match(await p.innerText('dialog'),/切换到集群管理/);
    assert.doesNotMatch(await p.innerText('dialog'),/已声明后端|读取时间|环境纪元/);
    await close(p);
    const healthFile=p.waitForEvent('download');
    await p.click('[data-do=export-health]');
    const health=JSON.parse(await fs.readFile(await (await healthFile).path(),'utf8'));
    assert.equal(health.mode,'demo');
    assert.deepEqual(health.services.filter(s=>s.state==='not_probed').map(s=>s.id).sort(),['infer','loom','warp']);
    await check(p,'analytics','.usage-ledger');
    assert.equal(await p.locator('.usage-ledger tbody tr').count(),3);
    assert.equal(await p.locator('.usage-ledger .time-share').count(),3);
    const usageDownload=p.waitForEvent('download');
    await p.click('[data-do=export-usage]');
    const accountingExport=JSON.parse(await fs.readFile(await (await usageDownload).path(),'utf8'));
    const cardTime=accountingExport.logical_devices;
    assert.equal(cardTime.busy_ms+cardTime.overlap_ms,cardTime.attributed_ms);
    assert.equal(cardTime.attributed_ms,accountingExport.items.reduce((n,r)=>n+r.device_ms,0));
    assert.equal(accountingExport.allocated_gpu_hours,null);
    await check(p,'factories?kind=agent','.plant');
    await p.click('a[href*="state=open"]:text("查看全部")');
    await p.waitForSelector('#run-body');
    assert.equal(await p.inputValue('[data-filter=kind]'),'agent');
    await p.selectOption('[data-filter=kind]','');
    const working=base.runs.filter(r=>!['completed','cancelled'].includes(r.state));
    await p.waitForSelector('#run-body .kind.token');
    assert.equal(await p.inputValue('[data-filter=kind]'),'');
    assert.match(await p.innerText('#run-body .pagination'),new RegExp('共 '+working.length+' 项'));
    const allKinds=p.waitForEvent('download');
    await p.click('[data-do=export-runs]');
    const exported=JSON.parse(await fs.readFile(await (await allKinds).path(),'utf8'));
    assert.deepEqual(exported.runs.map(r=>r.id),working.map(r=>r.id));
    await p.click('main a:text("返回工厂视图")');
    await p.waitForSelector('.plant');
    assert.equal(new URLSearchParams(new URL(p.url()).hash.split('?')[1]).get('kind'),'agent');
    await check(p,'overview','.server');
    console.log('PASS independent local health, all-factory export and original Agent selection');
    // Enter via keyboard, inspect a node and hold a first preview.
    await p.keyboard.press('Control+k');
    await p.fill('#global-query','N1');
    await p.keyboard.press('Enter');
    await modal(p,'节点 N1');
    await p.click('dialog [data-value="drain/N1"]');
    await modal(p,'确认演练操作');
    assert.equal((await snapshot(p)).revision,1);
    await p.click('dialog [data-do=dismiss]');
    await p.waitForSelector('dialog',{state:'hidden'});
    await p.waitForFunction(()=>!document.querySelector('#refresh').classList.contains('spinning'));
    assert.equal((await snapshot(p)).revision,1);
    await p.click('.server[data-value=N1]');
    await p.click('dialog [data-value="fail/N1"]');
    await modal(p,'确认演练操作');
    const view=await p.locator('dialog .impact').innerText();
    assert.match(view,/2 → 1/);
    const fail=await confirm(p,'N1');
    assert.deepEqual(fail.affected_run_ids,['R001','R011','R013','R015','R017','R019']);
    const lost=await snapshot(p);
    assert.equal(lost.pending_gpus,32);
    assert.equal(lost.online_gpus,56);
    await p.click('dialog [data-do=compare]');
    await p.waitForSelector('.hist-snapshot:nth-child(2)');
    assert.equal(await p.locator('.hist-snapshot').count(),2);
    assert.equal(await p.locator('.hist-snapshot:nth-child(1) .hist-group.fenced').count(),0);
    assert.equal(await p.locator('.hist-snapshot:nth-child(2) .hist-group.fenced').count(),1);
    assert.equal(await p.locator('dialog tbody tr').count(),6);
    await p.click('dialog [data-do=journal][data-value=R001]');
    await p.waitForSelector('dialog [data-do=receipt]');
    assert.equal(await p.locator('dialog tbody tr').count(),1);
    await close(p);
    assert.equal((await snapshot(p)).revision,lost.revision);
    await check(p,'factories','.plant');
    await p.selectOption('#factory-project','alpha-one');
    await p.selectOption('#factory-slot','5');
    const scoped=lost.runs.filter(r=>r.kind==='token' && r.project==='alpha-one' &&
       Math.floor(Math.max(0,r.submitted_ms+r.duration_ms-1)/10000)===5);
    assert.equal(Number(await p.locator('.metrics .metric strong').first().textContent()),scoped.length);
    assert.equal(await p.locator('.plant-group.fenced').count(),1);
    const flow=p.locator('[data-do=map][data-value=flow]');
    await flow.scrollIntoViewIfNeeded();
    const y=await p.evaluate(()=>window.scrollY);
    await flow.click();
    await p.waitForSelector('.stage-stream');
    assert.ok(Math.abs(await p.evaluate(()=>window.scrollY)-y)<50);
    assert.equal(await p.locator('.stage-stream .stage').count(),7);
    const tally=await p.locator('.stage b').allTextContents();
    assert.equal(tally.reduce((s,n)=>s+parseInt(n,10),0),scoped.length);
    const incident=p.locator('.incident [href*="id=R001"]');
    await incident.scrollIntoViewIfNeeded();
    const origin=await p.evaluate(()=>window.scrollY);
    await incident.click();
    await p.waitForSelector('[data-value="retry/R001"]');
    await p.click('main a:text("返回工厂视图")');
    await p.waitForSelector('.stage-stream');
    assert.equal(await p.inputValue('#factory-project'),'alpha-one');
    assert.equal(await p.inputValue('#factory-slot'),'5');
    assert.ok(Math.abs(await p.evaluate(()=>window.scrollY)-origin)<50);
    const heat=p.locator('.heat.selected');
    assert.equal(await heat.count(),1);
    await heat.click();
    await p.waitForSelector('#run-body');
    assert.equal(await p.locator('[data-run]').count(),scoped.length);
    assert.equal(await p.inputValue('[data-filter=project]'),'alpha-one');
    console.log('PASS factory group outage, stage flow, project/time heat map and return to the same selection');
    await check(p,'overview','.server');
    await p.click('.server[data-value=N5]');
    await p.click('dialog [data-value="drain/N5"]');
    await modal(p,'当前操作已阻断');
    assert.equal(await p.locator('dialog [data-do=apply]').count(),0);
    await close(p);
    await check(p,'runs?id=R001','[data-value="retry/R001"]');
    await p.click('[data-value="retry/R001"]');
    await confirm(p,'R001');
    await close(p);
    const retry=(await snapshot(p)).runs[0];
    assert.equal(retry.group,'G2');
    assert.equal(retry.attempts,2);
    assert.equal(retry.tokens,0);
    assert.equal(await p.locator('[data-value="finish/R001"]').count(),0);
    assert.match(await p.innerText('.timeline'),/421 ms/);
    await p.click('[data-value="start/R001"]');
    const started=await confirm(p,'R001');
    assert.deepEqual(started.affected_run_ids,['R001']);
    await close(p);
    assert.equal((await snapshot(p)).groups[1].free_slots,0);
    await check(p,'runs?id=R010','[data-value="start/R010"]');
    await p.click('[data-value="start/R010"]');
    await modal(p,'当前操作已阻断');
    assert.match(await p.innerText('dialog'),/没有可用执行槽/);
    assert.equal(await p.locator('dialog [data-do=apply]').count(),0);
    await close(p);
    assert.equal((await snapshot(p)).runs[9].state,'queued');
    await check(p,'runs?id=R001','[data-value="finish/R001"]');
    await p.click('[data-value="finish/R001"]');
    await confirm(p,'R001');
    await close(p);
    const finished=(await snapshot(p)).runs[0];
    assert.equal((await snapshot(p)).groups[1].free_slots,1);
    assert.equal(finished.device_ms,14496);
    assert.equal(finished.tokens,89);
    assert.equal(finished.attempt_log.filter(a=>a.published).length,1);
    assert.equal(await p.locator('[data-value="finish/R001"]').count(),0);
    await p.click('[data-do=decision][data-value="R001/1"]');
    await p.waitForSelector('dialog .revision');
    assert.match(await p.innerText('dialog'),/G1 · 第 1 代/);
    assert.match(await p.innerText('dialog'),/95 ms/);
    await close(p);
    await p.click('[data-do=decision][data-value="R001/2"]');
    await p.waitForSelector('dialog .revision');
    assert.match(await p.innerText('dialog'),/G2 · 第 1 代/);
    assert.match(await p.innerText('dialog'),/成员未就绪/);
    await p.click('dialog [data-do=journal]');
    await p.waitForSelector('dialog [data-do=receipt]');
    assert.equal(await p.locator('dialog tbody tr').count(),4);
    await close(p);
    console.log('PASS pre/post revision comparison, isolated historical candidates and per-run audit');
    await check(p,'audit','#event-filter');
    await p.click('[data-do=receipt][data-value="'+fail.idempotency_key+'"]');
    await modal(p,'操作回执');
    assert.ok((await p.locator('dialog').innerText()).includes(fail.idempotency_key));
    await close(p);
    console.log('PASS N1, blocked drain, G2 retry, full slot rejection, release, one publication and original command lookup');
    await check(p,'overview','.server');
    await p.click('.server[data-value=N1]');
    await p.click('[data-value="recover/N1"]');
    await confirm(p,'N1');
    await close(p);
    await p.click('[data-do=submit]');
    await p.click('[data-value="submit/agent"]');
    await modal(p,'确认演练操作');
    assert.match(await p.innerText('dialog .affected'),/R101 · 待创建/);
    assert.equal(await p.locator('dialog .affected a').count(),0);
    await p.click('dialog .panel-actions [data-do=close]');
    await p.click('#command-center');
    await p.waitForSelector('[data-do=review]');
    await p.locator('[data-do=review]').first().click();
    // Lose only the reply, after commit. Refresh must not issue a second POST.
    let writes=0;
    p.on('request',request=>{ if(request.url().endsWith('/apply')) ++writes; });
    await p.route('**/api/lab/apply',async route=>{
      const response=await route.fetch();
      assert.equal(response.status(),200);
      await route.abort('failed');
    },{times:1});
    await p.click('dialog [data-do=apply]');
    await modal(p,'操作结果待核对');
    await p.reload();
    await p.waitForSelector('#lookup');
    const key=await p.inputValue('#lookup input');
    assert.match(key,/^lab-/);
    await p.click('#lookup button');
    await modal(p,'操作回执');
    await close(p);
    assert.equal(writes,1);
    assert.equal(await p.inputValue('#lookup input'),'');
    assert.equal((await snapshot(p)).runs.length,101);
    await check(p,'runs?id=R101','[data-value="cancel/R101"]');
    await p.click('[data-value="cancel/R101"]');
    await confirm(p,'R101');
    await close(p);
    console.log('PASS proposal queue, lost reply, no resubmission after reload, cancel');
    await recoverUnsent(p,false);
    await recoverUnsent(p,true);
    console.log('PASS absent command, withdrawal and competing confirmation using original preview');
    for (const [layout,nodes,groups] of [['fleet16',16,4],['split4',8,2],['single8',8,1]]) {
      await check(p,'overview','.server');
      await p.click('[data-do=layout]');
      await p.click('[data-value="layout/'+layout+'"]');
      await confirm(p,layout);
      await close(p);
      const data=await snapshot(p);
      assert.equal(data.nodes.length,nodes);
      assert.equal(data.ready_groups,groups);
      assert.equal(data.runs.at(-1).state,'cancelled');
    }
    // N5 used to be part of G2. It is now in G1. A group name alone
    // cannot identify which historical attempt used this node.
    const regrouped=await snapshot(p);
    const priorG2=regrouped.runs.filter(r=>r.state==='recovering' && r.attempt_log.at(-1).group==='G2');
    assert.ok(priorG2.length>0);
    await p.click('.server[data-value=N5]');
    await modal(p,'节点 N5');
    const panelIds=await p.locator('dialog .event-line b').allTextContents();
    assert.deepEqual(panelIds,priorG2.map(r=>r.id));
    await p.click('dialog a:text("按原成员查看")');
    await p.waitForSelector('#run-body');
    assert.deepEqual(await p.locator('#run-body [data-run]').evaluateAll(rs=>rs.map(r=>r.dataset.run)),panelIds);
    await check(p,'runs?group=G2&state=linked','#run-body');
    assert.equal(await p.inputValue('[data-filter=group]'),'G2');
    assert.match(await p.innerText('[data-filter=group]'),/仅历史/);
    assert.deepEqual(await p.locator('#run-body [data-run]').evaluateAll(rs=>rs.map(r=>r.dataset.run)),panelIds);
    await check(p,'overview','.server');
    await p.click('.server[data-value=N1]');
    await p.click('[data-value="fail/N1"]');
    await confirm(p,'N1');
    await close(p);
    const held=await snapshot(p);
    assert.equal(held.ready_groups,0);
    assert.equal(held.pending_gpus,64);
    await p.click('[data-do=layout]');
    await p.click('[data-value="layout/dual4"]');
    await modal(p,'当前操作已阻断');
    assert.equal(await p.locator('dialog [data-do=apply]').count(),0);
    assert.match(await p.innerText('dialog'),/N1/);
    await close(p);
    await check(p,'settings','#density');
    await p.click('[data-value="rollback/previous"]');
    await modal(p,'当前操作已阻断');
    assert.equal(await p.locator('dialog [data-do=apply]').count(),0);
    assert.equal((await snapshot(p)).revision,held.revision);
    await p.click('dialog [data-do=node][data-value=N1]');
    await p.click('dialog [data-value="recover/N1"]');
    await confirm(p,'N1');
    await close(p);
    assert.equal((await snapshot(p)).pending_gpus,0);
    assert.equal((await snapshot(p)).ready_groups,1);
    // Exercise a legitimate layout rollback only after cleanup.
    await check(p,'overview','.server');
    await p.click('[data-do=layout]');
    await p.click('[data-value="layout/split4"]');
    await confirm(p,'split4');
    await close(p);
    await check(p,'settings','#density');
    await p.click('[data-value="rollback/previous"]');
    await confirm(p,'previous');
    await close(p);
    assert.equal((await snapshot(p)).layout,'single8');
    console.log('PASS historical N5 membership, removed G2 filter, held cards and recovery before resize');
    await p.click('[data-value="reset/dual4"]');
    await confirm(p,'dual4');
    await close(p);
    assert.equal((await snapshot(p)).runs.at(-1).state,'cancelled');
    console.log('PASS four layouts, zero usable replicas, rollback and preserved terminal attempts');
    await check(p,'scheduling','#simulate');
    await p.fill('[name=queue]','120');
    await p.click('#simulate [type=submit]');
    await p.waitForSelector('#result :text("最早启动 120 ms")');
    await p.selectOption('[name=sample]','hole');
    await p.click('#simulate [type=submit]');
    await p.waitForSelector('#result :text("16 / 45")');
    await check(p,'factories','.plot');
    const tokenCount=(await snapshot(p)).runs.filter(r=>r.kind==='token').length;
    const tokenTally=await p.locator('.steps b').allTextContents();
    assert.equal(tokenTally.reduce((a,b)=>a+Number(b),0),tokenCount);
    await p.click('.segments [data-value=agent]');
    await p.waitForSelector('.plot a[href*="kind=agent"]');
    await p.locator('.plot a').first().click();
    await p.waitForSelector('#run-body');
    assert.equal(await p.locator('#run-body .kind.token').count(),0);
    await p.click('[data-do=clear-filters]');
    await p.waitForURL('**/#runs');
    await p.fill('#run-search','R001');
    assert.equal(await p.locator('#run-body [data-run]').count(),1);
    await p.fill('#run-search','');
    await p.click('[data-do=turn][data-value="2"]');
    await p.waitForURL('**/#runs?p=2');
    await p.selectOption('[data-filter=quality]','passed');
    await p.waitForURL('**/#runs?quality=passed');
    assert.equal(await p.locator('#run-body .badge:not(.green)').count(),0);
    console.log('PASS overlap and sparse prefix, factory drill-down, search, paging, quality');
    await selectScope(p,'alpha-one');
    assert.equal(await p.locator('.server').count(),0);
    assert.match(await p.innerText('#main'),/R101/);
    await check(p,'analytics','[data-do=export-usage]');
    assert.equal(await p.locator('.usage-ledger').count(),0);
    const scopedUsage=p.waitForEvent('download');
    await p.click('[data-do=export-usage]');
    const small=JSON.parse(await fs.readFile(await (await scopedUsage).path(),'utf8'));
    assert.ok(!('logical_devices' in small) && !('allocated_gpu_hours' in small));
    assert.ok(small.items.every(r=>r.project==='alpha-one' && !('attempt_log' in r)));
    await check(p,'runs?group=G1','#run-body');
    assert.equal(await p.locator('[data-filter=group]').count(),0);
    assert.ok(await p.locator('#run-body [data-run]').count()>0);
    await p.waitForSelector('#run-body');
    const wait=p.waitForEvent('download');
    await p.click('[data-do=export-runs]');
    const file=await wait;
    const data=JSON.parse(await fs.readFile(await file.path(),'utf8'));
    assert.ok(data.runs.length>0 && data.runs.every(r=>r.project==='alpha-one' && !('group' in r) && !('candidates' in r)));
    await p.goto('/#runs?id=R002');
    await p.waitForSelector('text=当前范围内无此任务');
    const other=await p.context().newPage();
    await other.goto('/');
    await other.waitForSelector('#overview-metrics .metric');
    assert.equal(await other.inputValue('#scope'),'alpha-one');
    await selectScope(p,'beta');
    await other.waitForFunction(()=>document.querySelector('#scope').value==='beta');
    await other.close();
    assert.equal(await p.locator('.server').count(),0);
    await selectScope(p,'platform');
    await p.waitForSelector('.server');
    console.log('PASS project switch, private export, cross-tab view invalidation, invisible deep link');
    await check(p,'models','#model-pull-preview');
    await p.click('#model-pull-preview');
    await p.waitForSelector('#model-pull-result :text("未执行下载")');
    await check(p,'studio','#draft');
    await p.fill('#draft','{');
    await p.click('[data-do=validate]');
    await p.waitForSelector('#validation:text("JSON")');
    await p.click('[data-value=spark][data-do=use-template]');
    await p.click('dialog [data-do=replace]');
    if (demo) {
      await p.click('[data-do=placement]');
      await p.waitForSelector('#placement-result :text("未知")');
      await p.click('[data-value=local][data-do=use-template]');
      await p.fill('#prompt','只回复两个汉字：就绪');
      let release, sent;
      const held=new Promise(f=>release=f);
      const posted=new Promise(f=>sent=f);
      await p.route('**/api/generate',async route=>{
        sent();
        const result=await route.fetch({timeout:125000});
        await held;
        await route.fulfill({response:result});
      },{times:1});
      await p.click('#generate');
      await posted;
      await check(p,'monitor','#service-filter');
      await check(p,'studio','#generate');
      assert.ok(await p.isDisabled('#generate'));
      const reads=[];
      const track=r=>reads.push(new URL(r.url()).pathname);
      p.on('request',track);
      await p.focus('#prompt');
      release();
      await p.waitForSelector('#generation .answer',{timeout:125000});
      await p.waitForSelector('#generate:not([disabled])');
      p.off('request',track);
      assert.ok(reads.includes('/api/runs') && !reads.includes('/api/lab/snapshot'));
      assert.equal(await p.evaluate(()=>document.activeElement.id),'prompt');
      await check(p,'monitor','#service-filter');
      assert.ok((await p.locator('main').innerText()).includes('qwen2.5:0.5b'));
      assert.ok(!(await p.locator('main').innerText()).includes('只回复两个汉字'));
      await p.click('[data-do=localEvidence]');
      await modal(p,'本机模型回执');
      assert.match(await p.innerText('dialog'),/preview:[a-f0-9]{64}/);
      assert.doesNotMatch(await p.innerText('dialog'),/只回复两个汉字/);
      await close(p);
      console.log('PASS loopback Rust plan preview, Spark blocked and local model completion linked to plan');
    }
    const final=await snapshot(p);
    await p.context().close();
    await stop(service);
    service=await launch(dir);
    p=await make();
    const recovered=await snapshot(p);
    assert.deepEqual(recovered.runs,final.runs);
    assert.deepEqual(recovered.events,final.events);
    const replay=await p.request.get('/api/lab/receipt?scope=platform&idempotency_key='+key);
    assert.equal((await replay.json()).receipt.idempotency_key,key);
    // Lose the adapter as well as a request. The journal has its own recovery path.
    await p.click('[data-do=submit]');
    await p.click('[data-value="submit/agent"]');
    await modal(p,'确认演练操作');
    await p.route('**/api/lab/apply',route=>route.abort('failed'),{times:1});
    await p.click('dialog [data-do=apply]');
    await modal(p,'操作结果待核对');
    await fs.unlink(projection); // Only this test's temporary symlink.
    await p.reload();
    await p.click('main [data-do=journal]');
    await p.locator('dialog [data-do=receipt]').first().click();
    await modal(p,'操作回执');
    assert.match(await p.innerText('dialog'),/原回执已核对/);
    assert.equal(await p.locator('dialog [data-do=compare],dialog [data-do=apply]').count(),0);
    await close(p);
    await check(p,'approvals','#lookup');
    assert.match(await p.inputValue('#lookup input'),/^lab-/);
    await p.click('#lookup button');
    await p.click('dialog [data-do=withdraw]');
    await p.waitForSelector('dialog',{state:'hidden'});
    await p.waitForFunction(()=>document.querySelector('#lookup input')?.value==='');
    await p.selectOption('#scope','alpha-one');
    await p.waitForSelector('main :text("未取得当前演练快照")');
    assert.equal(await p.locator('main #lookup,main [data-do=journal],main [data-do=receipt]').count(),0);
    await fs.symlink(path.resolve(binary),projection);
    assert.equal((await snapshot(p)).revision,recovered.revision);
    console.log('PASS offline projection, journal receipt, unconfirmed withdrawal, project isolation');
    assert.deepEqual(errors,[]);
    console.log('PASS restart, original receipt, no browser exceptions, no offsite requests');
  } catch (error) {
    if (p && !p.isClosed()) {
      console.error(await p.evaluate(()=>[location.hash,document.querySelector('h1')?.textContent,document.querySelector('#toast')?.textContent,
        document.querySelector('dialog[open] h2')?.textContent]));
    }
    console.error(errors);
    throw error;
  } finally {
    await browser?.close();
    await stop(service);
    await fs.rm(dir,{recursive:true,force:true});
  }
}
if (require.main===module) run().catch(e=>{console.error(e);process.exitCode=1;});
module.exports={launch,stop,check,fit,modal,snapshot,confirm,close,selectScope};
