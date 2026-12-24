// Verify the management rail with a disposable, explicitly supplied operations window.
'use strict';
const {chromium}=require('playwright');
const {spawn}=require('node:child_process');
const {once}=require('node:events');
const readline=require('node:readline');
const fs=require('node:fs/promises');
const path=require('node:path');
const os=require('node:os');
const assert=require('node:assert/strict');
const root=path.resolve(__dirname,'..');
const boot=`
from pathlib import Path
from http.server import ThreadingHTTPServer
import sys, json, time
sys.path.insert(0,'tools')
import management
from test_management_records import documents
tmp=Path(sys.argv[1])
plan,ops=documents(time.time_ns()//1000000-1000)
ops['proposals'][0].update(id='request17',project='tools')
ops['events'][1]['target']='request17'
(tmp/'cluster.json').write_text(json.dumps(plan))
(tmp/'obs').mkdir()
(tmp/'obs'/'operations.json').write_text(json.dumps(ops))
management.Services.current=lambda self:[]
management._preflight=lambda:dict(state='observed',checked_ms=ops['observed_at_ms'],
    gates={key:'blocked' for key in management.GATES},execution_allowed=False)
handler=management.make_handler(tmp/'cluster.json',tmp/'obs')
with ThreadingHTTPServer(('127.0.0.1',0),handler) as server:
    print(server.server_port,flush=True)
    server.serve_forever()
`;
async function main() {
  const dir=await fs.mkdtemp(path.join(os.tmpdir(),'console-admin-'));
  const child=spawn('python3',['-IB','-c',boot,dir],{cwd:root,stdio:['ignore','pipe','inherit']});
  const errors=[];
  let browser,p;
  try {
    const reader=readline.createInterface({input:child.stdout});
    const [port]=await Promise.race([once(reader,'line'),once(child,'exit').then(()=>{throw Error('no server');})]);
    const base='http://127.0.0.1:'+port;
    const file=path.join(dir,'obs','operations.json');
    const doc=JSON.parse(await fs.readFile(file,'utf8'));
    browser=await chromium.launch({channel:'chrome',headless:true});
    p=await browser.newPage({baseURL:base,viewport:{width:1366,height:768}});
    p.setDefaultTimeout(5000);
    p.on('pageerror',e=>errors.push(e.message));
    await p.route('**/*',r=>{
      if(new URL(r.request().url()).origin===base&&r.request().method()==='GET')return r.continue();
      errors.push('unexpected access '+r.request().method());
      return r.abort();
    });
    const wait=async hash=>p.waitForFunction(k=>location.hash==='#'+k&&
      document.querySelector('#nav [aria-current]')?.dataset.nav===k.split('/')[0]&&document.querySelector('h1'),hash);
    const go=async hash=>{await p.evaluate(k=>location.hash=k,hash);await wait(hash);};
    const get=async selector=>{
      const [d]=await Promise.all([p.waitForEvent('download'),p.click(selector)]);
      const obj=JSON.parse(await fs.readFile(await d.path(),'utf8'));
      await d.delete();
      assert.equal(obj.execution_allowed,false);
      return obj;
    };
    const refresh=async()=>{
      await p.click('#refresh');
      await p.waitForSelector('#refresh:not([aria-busy])');
    };
    const send=async()=>{
      const next=path.join(dir,'part');
      await fs.writeFile(next,JSON.stringify(doc));
      await fs.rename(next,file);
      await refresh();
    };
    await p.goto('/#overview');
    await wait('overview');
    const ids=await p.locator('#nav a').evaluateAll(links=>links.map(a=>a.dataset.nav));
    assert.equal(ids.length,24);
    for(const width of [1366,375]) {
      await p.setViewportSize({width,height:768});
      for(const id of ids) {
        if(width===375) await p.click('#menu');
        await p.click('a[data-nav="'+id+'"]');
        await wait(id);
        assert.ok(!await p.locator('#drawer').isVisible());
        assert.ok((await p.innerText('main')).length>80,id);
        assert.ok(await p.evaluate(()=>document.documentElement.scrollWidth<=innerWidth),id);
      }
    }
    console.log('PASS every rail link and corresponding desktop and phone page with authorized records');
    await p.keyboard.press('Control+k');
    await p.fill('#query','request17');
    assert.equal(await p.locator('#matches a').count(),2);
    await p.keyboard.press('Enter');
    await wait('runs/request17');
    await p.click('a[href="#audit/runs/request17"]');
    await wait('audit/runs/request17');
    assert.deepEqual((await get('[data-desk="events"]')).rows.map(r=>r.action),['submit','finish']);
    await p.click('a[href="#audit/runs/request17/event1"]');
    await p.click('a[href="#audit/runs/request17/event3"]');
    await p.waitForSelector('.event-detail');
    assert.equal((await get('[data-desk="events"]')).rows.length,2);
    await go('approvals/request17');
    await p.click('a[href="#audit/approvals/request17"]');
    assert.deepEqual((await get('[data-desk="events"]')).rows.map(r=>r.action),['approve']);
    await go('audit');
    await p.selectOption('#event-kind','runs');
    assert.equal((await get('[data-desk="events"]')).rows.length,2);
    await go('runs/project/main');
    assert.equal((await get('[data-desk="runs"]')).rows.length,2);
    await p.selectOption('#task-project','tools');
    await wait('runs/project/tools');
    await refresh();
    assert.deepEqual((await get('[data-desk="runs"]')).rows.map(r=>r.id),['task3']);
    console.log('PASS global search, scoped audit playback, same public id in separate projects, export and project selection');
    const submit='#desk-form button[type=submit]';
    await go('tenants/main');
    await p.fill('#desk-tenant','CLIENT');
    await p.fill('#desk-project','another');
    await p.fill('#desk-quota','16');
    await p.click(submit);
    assert.match(await p.innerText('#desk-result'),/大小写/);
    await p.fill('#desk-tenant','client');
    await p.fill('#desk-project','main');
    assert.deepEqual((await get(submit)).request,{tenant:'client',project:'main',quota:16});
    await go('approvals');
    await p.selectOption('#desk-action','deploy');
    const ticket=await get(submit);
    assert.equal(ticket.approved,false);
    assert.equal(ticket.request.target,'one');
    await go('approvals/p2');
    await p.fill('#desk-reference','independent');
    await p.selectOption('#desk-opinion','consider');
    const review=await get(submit);
    assert.equal(review.request.proposal,'p2');
    assert.equal(review.approved,false);
    await go('session');
    assert.equal((await p.request.get('/api/management/preflight')).status(),409);
    await p.click('#inspect-api');
    await p.waitForSelector('#gate-details table');
    assert.equal(await p.locator('#gate-details tbody tr').count(),12);
    await go('settings');
    await p.selectOption('#density','compact');
    await p.selectOption('#interval','15');
    assert.equal(await p.getAttribute('body','data-density'),'compact');
    await go('runs/project/tools');
    doc.revision++;
    doc.tenants.push({id:'another'});
    doc.projects[1].tenant='another';
    await send();
    assert.match(await p.innerText('#run-list'),/重新选择/);
    assert.equal(await p.locator('[data-desk=runs]').count(),0);
    await p.selectOption('#task-project','main');
    await wait('runs/project/main');
    assert.equal((await get('[data-desk="runs"]')).rows.length,2);
    await go('approvals/p2');
    doc.revision++;
    doc.proposals[1].expires_ms=doc.observed_at_ms+1;
    await send();
    assert.equal(await p.locator('#desk-reference').count(),0);
    doc.runs[0].prompt='private';
    await send();
    assert.ok(!/private|request17|task3/.test(await p.innerText('main')));
    await p.click('#find');
    await p.fill('#query','request17');
    assert.equal(await p.locator('#matches a').count(),0);
    await p.keyboard.press('Escape');
    for(const [old,id] of [['hosts','nodes'],['services','deployments'],['domain','data-layer']]){
      await p.evaluate(k=>location.hash=k,old);
      await wait(id);
    }
    assert.deepEqual(errors,[]);
    console.log('PASS project, review, proposal, session checks, settings, ownership change, expiration, invalidation, legacy URLs, zero writes');
  } catch(e) {
    if(p) console.error(new URL(p.url()).hash,errors,await p.innerText('main',{timeout:400}).then(s=>s.slice(-490)).catch(()=>''));throw e;
  } finally {
    if(browser) await browser.close();
    if(child.exitCode===null){child.kill();await once(child,'exit');}
    await fs.rm(dir,{recursive:true,force:true});
  }
}
main().catch(e=>{console.error(e);process.exitCode=1;});
