// Exercise source loss and clock expiry in a disposable browser and journal only.
'use strict';
const {launch,stop,check,fit,modal,snapshot,confirm,close,selectScope}=require('./test_factory_browser.cjs');
const {chromium}=require('playwright');
const assert=require('node:assert/strict');
const path=require('node:path');
const fs=require('node:fs/promises');
const os=require('node:os');

(async()=>{
  const dir=await fs.mkdtemp(path.join(os.tmpdir(),'factory-source-'));
  const binary=process.env.TACHY_FACTORY_LAB_BIN||path.resolve(__dirname,
    '../../tachy-ecosystem/tests/integration/factory-console/target/release/tachy-factory-console');
  const errors=[], posts=[];
  let browser,server,p;
  try {
    await fs.symlink(path.resolve(binary),path.join(dir,'projection'));
    server=await launch(dir);
    browser=await chromium.launch({channel:'chrome',headless:true});
    p=await browser.newPage({baseURL:server.url,viewport:{width:1440,height:970}});
    p.on('pageerror',e=>errors.push(e.message));
    p.on('request',r=>{
      if(new URL(r.url()).origin!==server.url)errors.push('off-site request');
      if(r.method()==='POST')posts.push(new URL(r.url()).pathname);
    });
    p.setDefaultTimeout(8000);
    await p.addInitScript(()=>{
      const real=performance.now.bind(performance);
      window.advanceClock=()=>Object.defineProperty(performance,'now',{value:()=>real()+61000});
    });
    const refresh=async()=>{
      await p.click('#refresh');
      await p.waitForFunction(()=>!document.querySelector('#refresh').classList.contains('spinning'));
    };
    const details=async()=>{
      await p.focus('#environment');
      await p.keyboard.press('Enter');
      await modal(p,'数据来源与时效');
    };
    const take=async name=>{
      if(!process.env.TACHY_SOURCE_SHOTS)return;
      await p.evaluate(async()=>{
        await document.fonts.ready;
        await new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve)));
      });
      await p.screenshot({path:path.join(process.env.TACHY_SOURCE_SHOTS,name+'.png'),animations:'disabled'});
    };
    const expectStatus=async code=>{
      await p.waitForFunction(c=>document.body.dataset.readStatus===c,code);
      await fit(p);
    };
    const oneSnapshot=(edit)=>p.route('**/api/lab/snapshot?*',async route=>{
      const data=await (await route.fetch()).json();
      edit(data);
      await route.fulfill({json:data});
    },{times:1});
    await oneSnapshot(data=>data.projected_at_ms-=61000);
    await p.goto('/');
    await expectStatus('expired');
    assert.equal(await p.locator('[data-do=submit]:enabled, [data-do=preview]:enabled').count(),0);
    assert.deepEqual(posts,[]);
    await p.click('main [data-do=refresh]');
    await expectStatus('current');
    for (const [hash,selector] of [['overview','.server'],['nodes','[data-do=node]'],
        ['runs?id=R001','h1'],['factories','.plant']]) {
      await check(p,hash,selector);
      await details();
      assert.match(await p.innerText('#read-details'),/修订 01/);
      assert.equal(await p.locator('.read-state').count(),4);
      assert.match(await p.innerText('#read-details'),/Control 事件流尚未接入/);
      if(hash==='overview'){
        await take('source-desktop');
        for(const width of [1440,1200,1024,768,390,320]){
          await p.setViewportSize({width,height:850});
          await fit(p);
          assert.ok(await p.locator('dialog').evaluate(d=>d.scrollWidth<=d.clientWidth+1));
          const button=p.locator('dialog [data-do=reread]');
          const bounds=await button.boundingBox();
          assert.ok(bounds && bounds.y>0 && bounds.y+bounds.height<=850,'refresh must be reachable');
          await button.click({trial:true});
          if(width===390)await take('source-mobile');
        }
        await p.setViewportSize({width:1440,height:970});
      }
      await close(p);
      assert.equal(await p.evaluate(()=>document.activeElement.id),'environment');
    }
    await check(p,'overview','.server');
    await p.route('**/api/overview',r=>r.abort('failed'),{times:1});
    await refresh();
    await details();
    assert.equal(await p.locator('.read-state.unknown').count(),4);
    assert.match(await p.innerText('.read-probes'),/读取中断/);
    assert.match(await p.innerText('.read-lead'),/已核对/);
    await p.click('[data-do=reread]');
    await p.waitForFunction(()=>!document.querySelector('#refresh').classList.contains('spinning'));
    await close(p);
    console.log('PASS keyboard source detail on four routes, six widths and independent local probe outage');

    // The previously valid modal must no longer issue a write after suspension.
    await p.click('[data-do=submit]');
    await p.click('[data-value="submit/agent"]');
    await modal(p,'确认演练操作');
    assert.ok(await p.isEnabled('dialog [data-do=apply]'));
    await p.evaluate(()=>{window.advanceClock();document.dispatchEvent(new Event('visibilitychange'));});
    await expectStatus('expired');
    await p.locator('dialog .read-stop').waitFor();
    await modal(p,'演练操作已暂停');
    assert.doesNotMatch(await p.innerText('dialog'),/待确认|秒后过期/);
    assert.ok(await p.isDisabled('dialog [data-do=apply]'));
    assert.ok(await p.isEnabled('dialog [data-do=dismiss]'));
    await take('source-expired');
    await p.click('dialog [data-do=resync]');
    await expectStatus('current');
    await check(p,'approvals','[data-do=review]');
    await p.click('main [data-do=review]');
    await modal(p,'当前操作已阻断');
    assert.equal(await p.locator('dialog [data-do=apply]').count(),0);
    await close(p);
    await selectScope(p,'alpha-one');
    await selectScope(p,'platform');
    await check(p,'approvals','[data-do=review]');
    for(const reload of [false,true]){
      if(reload)await p.reload();
      await p.click('main [data-do=review]');
      await modal(p,'当前操作已阻断');
      assert.equal(await p.locator('dialog [data-do=apply]').count(),0);
      await close(p);
    }
    await p.route('**/api/lab/snapshot?*',r=>r.abort('failed'),{times:1});
    await refresh();
    await expectStatus('unavailable');
    assert.equal(await p.locator('main [data-do=review]').count(),0);
    assert.equal(await p.locator('main [data-do=dismiss]').count(),1);
    await p.click('main [data-do=dismiss]');
    await p.waitForSelector('dialog',{state:'hidden'});
    await expectStatus('current');
    assert.equal((await snapshot(p)).revision,1);
    assert.deepEqual(posts,['/api/lab/preview','/api/lab/dismiss']);
    console.log('PASS mid-confirmation expiry, no resubmission, prior preview invalidation and withdrawal');

    // A stale local probe cannot supply a current status in a different view.
    await check(p,'monitor','#services-table');
    await p.route('**/api/overview',async route=>{
      const data=await (await route.fetch()).json();
      data.as_of-=61000;
      data.checks.console.tenant_preview=true;
      await route.fulfill({json:data});
    },{times:1});
    await refresh();
    assert.equal(await p.innerText('#probe-count'),'—');
    assert.equal(await p.locator('#services-table .badge.green').count(),0);
    assert.equal(await p.isVisible('#tenancy-entry'),false);
    await check(p,'overview','.server');
    assert.equal(await p.locator('.service-line .good').count(),0);
    assert.equal(await p.locator('.service-line').count(),4);
    await refresh();
    console.log('PASS hard reload and project switch preserve preview cutoff, offline withdrawal, stale probes agree');

    await p.click('[data-do=submit]');
    await p.click('[data-value="submit/agent"]');
    await modal(p,'确认演练操作');
    await confirm(p,'agent');
    await close(p);
    assert.equal((await snapshot(p)).revision,2);
    for(const [code,edit] of [
      ['regressed',x=>{x.revision=1;x.events=[];}],
      ['incomplete',x=>{x.events=[];}],
      ['regressed',x=>{x.events[0].preview_id='a'.repeat(32);}],
      ['invalid',x=>{x.source='other';}],
      ['clock',x=>{x.projected_at_ms+=60000;}]
    ]){
      await oneSnapshot(edit);
      await refresh();
      await expectStatus(code);
      assert.equal(await p.locator('main [data-do=preview]').count(),0);
      await details();
      assert.match(await p.innerText('#read-details'),/修订 02/);
      await close(p);
      await refresh();
      await expectStatus('current');
    }
    await p.route('**/api/lab/snapshot?*',r=>r.abort('failed'),{times:1});
    await refresh();
    await expectStatus('unavailable');
    assert.equal(await p.locator('main [data-do=journal]').count(),1);
    await refresh();
    await expectStatus('current');

    // A delayed old reply cannot replace a new reading, even when it arrives last.
    let release,notify;
    const held=new Promise(resolve=>release=resolve);
    const started=new Promise(resolve=>notify=resolve);
    await p.route('**/api/lab/snapshot?*',async r=>{
      const data=await (await r.fetch()).json();
      notify();
      await held;
      await r.fulfill({json:{...data,revision:1,events:[]}});
    },{times:1});
    const oldRead=p.evaluate(()=>window.loadDashboard());
    await started;
    await p.evaluate(()=>window.loadDashboard());
    release();
    await oldRead;
    await expectStatus('current');
    assert.match(await p.innerText('main .revision'),/02/);
    await details();
    assert.equal(await p.locator('.read-log li').count(),12);
    await take('source-history');
    await close(p);
    await selectScope(p,'alpha-one');
    await details();
    assert.equal(await p.locator('.read-log li').count(),1);
    assert.equal(await p.locator('.read-services').count(),0);
    assert.equal(await p.textContent('#source-warning'),'');
    assert.doesNotMatch(await p.innerText('#read-details'),/平台全局|本机参考服务|可见回执|当前操作已阻断/);
    await take('source-scoped');
    await close(p);
    await selectScope(p,'platform');
    // A second operator advances a real disposable journal beyond the last 50 receipts.
    // Neither the browser's first reread nor its background poll can silently rebase.
    for(let revision=2;revision<53;revision++){
      const preview=await p.request.post('/api/lab/preview',{data:{
        scope:'platform',revision,action:'reset',target:'dual4'}});
      assert.equal(preview.status(),200);
      const {preview:plan}=await preview.json();
      assert.equal(plan.allowed,true);
      const applied=await p.request.post('/api/lab/apply',{data:{
        scope:'platform',preview_id:plan.id,idempotency_key:'second-tab-'+revision}});
      assert.equal(applied.status(),200);
      assert.equal((await applied.json()).revision,revision+1);
    }
    await refresh();
    await expectStatus('gap');
    await p.evaluate(()=>window.loadDashboard(false,true));
    await expectStatus('gap');
    await details();
    await take('source-gap');
    assert.match(await p.innerText('#read-details'),/最近 50 条回执/);
    await p.click('dialog [data-do=reread]');
    await expectStatus('current');
    assert.match(await p.innerText('#read-details'),/修订 53/);
    await p.click('dialog summary');
    assert.match(await p.innerText('.read-log'),/已重新同步/);
    await close(p);
    assert.equal((await snapshot(p)).revision,53);
    console.log('PASS 51 intervening operations, no implicit resync, explicit fresh baseline at revision 53');
    // Preserve input and focus if an operator begins editing during an automatic read.
    await check(p,'audit','#lookup input');
    let finish,start;
    const updated=new Promise(resolve=>finish=resolve);
    const fetching=new Promise(resolve=>start=resolve);
    await p.route('**/api/lab/snapshot?*',async route=>{
      const data=await (await route.fetch()).json();
      start();
      await updated;
      await route.fulfill({json:data});
    },{times:1});
    const automatic=p.evaluate(()=>window.loadDashboard(false,true));
    await fetching;
    await p.fill('#lookup input','manual-key-07');
    finish();
    await automatic;
    assert.equal(await p.inputValue('#lookup input'),'manual-key-07');
    assert.ok(await p.locator('#lookup input').evaluate(el=>document.activeElement===el));

    // A preview or proposal list from a different source cannot promote an action.
    await check(p,'overview','.server');
    for(const [key,value] of Object.entries({source:'other',synthetic:false,execution_allowed:true,resource_lease:true})){
      await p.route('**/api/lab/preview',async route=>{
        const data=await (await route.fetch()).json();
        await route.fulfill({json:{...data,[key]:value}});
      },{times:1});
      await p.click('[data-do=submit]');
      await p.click('[data-value="submit/agent"]');
      await p.locator('dialog .panel-error').waitFor();
      assert.equal(await p.locator('dialog [data-do=apply]').count(),0);
      await close(p);
    }
    await p.route('**/api/lab/proposals?*',async route=>{
      const data=await (await route.fetch()).json();
      assert.ok(data.proposals.length>0);
      await route.fulfill({json:{...data,source:'other'}});
    },{times:1});
    await refresh();
    await check(p,'approvals','#lookup');
    assert.equal(await p.locator('main [data-do=review],main [data-do=dismiss]').count(),0);
    assert.equal((await snapshot(p)).revision,53);
    console.log('PASS editing during automatic read, preview and proposal source mismatches never enable confirmation');
    // Use a separate browser page so that the clock used for interval testing
    // cannot affect snapshot expiry or an action on the primary page.
    const tabs=await browser.newContext({baseURL:server.url});
    tabs.setDefaultTimeout(8000);
    const prefs=await tabs.newPage(),observer=await tabs.newPage();
    for(const tab of [prefs,observer]){
      tab.on('pageerror',e=>errors.push(e.message));
      tab.on('request',r=>{
        if(new URL(r.url()).origin!==server.url || r.method()!=='GET')errors.push('unexpected polling request');
      });
    }
    await observer.clock.install();
    await prefs.goto('/#settings');
    await prefs.waitForSelector('#interval');
    await observer.goto(server.url+'/#overview');
    await observer.waitForSelector('.server');
    await observer.evaluate(()=>window.addEventListener('storage',e=>{
      if (e.key==='tachy.ui.interval') window.lastInterval=e.newValue;
    }));
    await prefs.selectOption('#interval','15');
    await observer.bringToFront();
    await observer.waitForFunction(()=>window.lastInterval==='15');
    let polls=0;
    observer.on('request',req=>{if(req.url().includes('/api/lab/snapshot?'))polls++;});
    await Promise.all([
      observer.waitForResponse(r=>r.url().includes('/api/lab/snapshot?')),
      observer.clock.fastForward(15500)
    ]);
    await observer.waitForFunction(()=>!document.querySelector('#refresh').classList.contains('spinning'));
    assert.equal(polls,1);
    await prefs.selectOption('#interval','0');
    await observer.bringToFront();
    await observer.waitForFunction(()=>window.lastInterval==='0');
    await observer.clock.fastForward(16000);
    await observer.waitForLoadState('networkidle');
    assert.equal(polls,1);
    await tabs.close();
    console.log('PASS second tab follows 15 s refresh and stops when manual refresh is selected');
    assert.equal(posts.filter(x=>x==='/api/lab/apply').length,1);
    assert.deepEqual(errors,[]);
    console.log('PASS current revision retained, late old response ignored, scoped source reset and no off-site requests');
  } catch (e) {
    if(p&&!p.isClosed())console.error(await p.evaluate(()=>[location.hash,document.body.dataset.readStatus,
      document.querySelector('#toast').textContent,document.querySelector('dialog h2')?.textContent]),errors);
    throw e;
  } finally {
    if(browser)await browser.close();
    await stop(server);
    await fs.rm(dir,{recursive:true,force:true});
  }
})().catch(e=>{console.error(e);process.exitCode=1;});
