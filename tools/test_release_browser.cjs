// Exercise the UI against an isolated gateway and compare the read-only CLI.
// No current operator database, deployment, model downloads or API credentials.
'use strict';
const assert=require('node:assert/strict');
const fs=require('node:fs/promises');
const os=require('node:os');
const path=require('node:path');
const {execFileSync}=require('node:child_process');
const {chromium}=require('playwright');
const {launch,stop,check,fit,modal,snapshot,confirm,close,selectScope}=require('./test_factory_browser.cjs');
const root=path.resolve(__dirname,'..');
const cli=process.env.TACHYCTL || path.resolve(process.env.CARGO_TARGET_DIR || path.join(root,'target'),'debug/tachyctl');
const binary=process.env.TACHY_FACTORY_LAB_BIN || path.resolve(root,
  '../tachy-ecosystem/tests/integration/factory-console/target/release/tachy-factory-console');
const outputs=[[1],[4,11,17],[10,11,14,17],[28,56,35,8,17]];

async function run() {
  const dir=await fs.mkdtemp(path.join(os.tmpdir(),'tachy-release-'));
  const errors=[];
  let service,browser,p;
  const read=(...args)=>JSON.parse(execFileSync(cli,['--url',service.url,'--json','lab',...args],
      {encoding:'utf8',timeout:8000,maxBuffer:2*1024*1024}));
  const capture=async name=>{
    if (!process.env.TACHY_TEST_PREVIEWS) return;
    await p.evaluate(async()=>{
      window.scrollTo({top:0,behavior:'instant'});
      await document.fonts.ready;
      await new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve)));
    });
    await p.screenshot({path:path.join(process.env.TACHY_TEST_PREVIEWS,name+'.png'),animations:'disabled'});
  };
  async function start() {
    service=await launch(dir);
    p=await browser.newPage({baseURL:service.url,viewport:{width:1440,height:1020},acceptDownloads:true});
    p.setDefaultTimeout(6000);
    const origin=service.url;
    p.on('pageerror',e=>errors.push(e.message));
    p.on('request',req=>{if (!req.url().startsWith(origin+'/')) errors.push('outside isolated gateway');});
    await p.goto('/#deployments');
    await p.waitForSelector('.release-next');
  }
  const toRelease=()=>check(p,'deployments','.release-next');
  function button(a,target) {
    return p.locator('main .release-next [data-value="'+a+'/'+target+'"]');
  }
  async function apply(action,target,phase,selector=button(action,target)) {
    const before=await snapshot(p);
    await selector.click();
    await modal(p,'确认演练操作');
    assert.equal((await snapshot(p)).revision,before.revision);
    const e=await confirm(p,target);
    assert.equal(e.action,action);
    assert.deepEqual(read('receipt',e.idempotency_key).receipt,e);
    const after=await snapshot(p);
    assert.equal(after.revision,before.revision+1);
    assert.equal(after.rollout?.phase,phase);
    assert.equal(after.resource_lease,false);
    assert.equal(after.execution_allowed,false);
    const copy=read('snapshot','platform');
    assert.deepEqual(copy.rollout,after.rollout);
    assert.deepEqual(copy.groups,after.groups);
    assert.deepEqual(copy.events[0],e);
    await close(p);
    await fit(p);
    return after;
  }
  async function blocked(action,target) {
    const fr=await snapshot(p);
    const res=await p.request.post('/api/lab/preview',{data:{scope:'platform',revision:fr.revision,action,target}});
    assert.equal(res.status(),200);
    const {preview}=await res.json();
    assert.equal(preview.allowed,false);
    const apply=await p.request.post('/api/lab/apply',{data:{scope:'platform',preview_id:preview.id,
      idempotency_key:'test-denied-'+fr.revision+'-'+action}});
    assert.equal(apply.status(),409);
    assert.equal((await snapshot(p)).revision,fr.revision);
  }
  const prepare=async()=>{
    const first=await apply('reprobe','G1','probed');
    const stage=await apply('stage','G1','staged');
    const ready=await apply('publish','G1','published');
    assert.equal(first.rollout.artifact_digest,'');
    assert.equal(stage.rollout.artifact_digest,ready.rollout.artifact_digest);
    assert.equal(first.rollout.manifest,ready.rollout.manifest);
    assert.match(ready.rollout.profile_digest,/^sha256:[a-f0-9]{64}$/);
    assert.equal(ready.ready_groups,1);
    return ready;
  };
  try {
    await fs.symlink(path.resolve(binary),path.join(dir,'projection'));
    browser=await chromium.launch({channel:'chrome',headless:true,args:['--disable-background-networking']});
    await start();
    const initial=await snapshot(p);
    assert.equal(initial.revision,1);
    assert.equal(initial.runs.length,100);
    await capture('release-start');
    for(const w of [1440,1280,1024,768,390,320]) {
      await p.setViewportSize({width:w,height:960});
      await fit(p);
      await p.locator('.release-nav a').last().click();
      await p.waitForSelector('main .steps');
      assert.match(await p.innerText('#environment .source'),/只读探测/);
      assert.equal(await p.locator('main [data-do=preview]').count(),0);
      await fit(p);
      await p.locator('.release-nav a').first().click();
      await p.waitForSelector('.release-next');
      assert.match(await p.innerText('#environment .source'),/合成数据/);
    }
    await p.setViewportSize({width:1440,height:1020});
    for (const [route,needle] of [['models','开始发布演练'],['templates','查看发布步骤']]) {
      await check(p,route,'main a[href="#deployments"]');
      await p.getByText(needle,{exact:true}).click();
      await p.waitForSelector('.release-next');
    }
    await p.locator('.release-group').nth(1).click();
    await button('drain','N5').waitFor();
    await p.locator('.release-group').first().click();
    await button('drain','N1').focus();
    await p.keyboard.press('Enter');
    await modal(p,'确认演练操作');
    await p.click('dialog [data-do=dismiss]');
    await p.locator('dialog').waitFor({state:'hidden'});
    assert.equal((await snapshot(p)).revision,1);
    console.log('PASS isolated deployment tabs, catalog and templates, 6 widths, keyboard withdrawal');

    const drained=await apply('drain','N1',undefined);
    assert.equal(drained.ready_groups,1);
    assert.equal(drained.runs[0].state,'recovering');
    await blocked('activate','G1');
    await prepare();
    await blocked('activate','G2');
    const failed=await apply('bad_canary','G1','failed');
    assert.equal(failed.rollout.canary_passed,3);
    assert.deepEqual(failed.rollout.outputs,[[1],[4,11,17],[10,11,14,18],[28,56,35,8,17]]);
    assert.equal(await p.innerText('.release-vectors mark'),'18');
    assert.equal(await button('activate','G1').count(),0);
    await blocked('activate','G1');
    await capture('release-failed');
    await p.locator('.release-log button').first().click();
    await p.waitForSelector('.history-grid');
    assert.match(await p.innerText('dialog'),/灰度未通过/);
    assert.match(await p.innerText('dialog'),/3 \/ 4/);
    await close(p);
    const aborted=await apply('abort','G1',undefined);
    assert.equal(aborted.ready_groups,1);
    assert.equal(aborted.groups[0].state,'drained');
    await check(p,'overview','.server');
    await p.click('[data-do=layout]');
    await p.click('[data-value="layout/single8"]');
    await modal(p,'确认演练操作');
    assert.match(await p.innerText('dialog .notice.warn'),/暂停接单/);
    assert.equal(await p.innerText('#toast'),'');
    await p.click('dialog [data-do=dismiss]');
    await p.locator('dialog').waitFor({state:'hidden'});
    assert.equal((await snapshot(p)).revision,aborted.revision);
    await toRelease();
    console.log('PASS last ready replica warning, withdrawn layout leaves revision unchanged');
    console.log('PASS 3/4 mismatch, only the injected value highlighted, no activation, abort keeps target drained');

    const published=await prepare();
    const verified=await apply('canary','G1','canary');
    assert.deepEqual(verified.rollout.outputs,outputs);
    assert.equal(verified.rollout.profile_digest,published.rollout.profile_digest);
    const [dl]=await Promise.all([p.waitForEvent('download'),p.click('main [data-do=export-release]')]);
    const report=JSON.parse(await fs.readFile(await dl.path(),'utf8'));
    assert.deepEqual(report.rollout,verified.rollout);
    assert.deepEqual(Object.keys(report).sort(),['execution_allowed','resource_lease','revision','rollout','scope','source','synthetic']);
    await capture('release-canary');
    for (const w of [1366,1024,800,600,390,320]) {
      await p.setViewportSize({width:w,height:900});
      await fit(p);
      if (w===390) await capture('mobile-release');
    }
    await p.context().close();
    await stop(service);
    await start();
    assert.deepEqual((await snapshot(p)).rollout,verified.rollout);
    const active=await apply('activate','G1','active');
    assert.deepEqual(active.rollout.outputs,outputs);
    assert.notEqual(active.rollout.manifest,verified.rollout.manifest);
    assert.notEqual(active.rollout.profile_digest,verified.rollout.profile_digest);
    assert.deepEqual(active.groups[1],initial.groups[1]);
    assert.equal(active.ready_groups,2);
    assert.equal(active.runs[0].state,'recovering');
    await blocked('rollback','previous');
    await check(p,'overview','.server');
    await p.locator('main .release-link').click();
    await button('revert','G1').waitFor();
    await check(p,'factories','.release-link');
    await p.locator('.release-link').click();
    await button('revert','G1').waitFor();
    const reverted=await apply('revert','G1','restored');
    assert.equal(reverted.rollout.variant,'v1');
    assert.ok(reverted.rollout.generation>active.rollout.generation);
    assert.deepEqual(reverted.rollout.outputs,outputs);
    assert.equal(reverted.runs[0].device_ms,drained.runs[0].device_ms);
    assert.deepEqual(reverted.groups[1],initial.groups[1]);
    console.log('PASS 4/4 release, export, restart, new generation, topology and factory links, guarded baseline rollback');

    await apply('drain','N1',undefined);
    await prepare();
    await apply('canary','G1','canary');
    await apply('activate','G1','active');
    for (const id of [1,2]) {
      await check(p,'overview','.server');
      await p.click('.server[data-value=N'+id+']');
      await modal(p,'节点 N'+id);
      const lost=await apply('fail','N'+id,'interrupted',p.locator('dialog [data-value="fail/N'+id+'"]'));
      assert.equal(lost.ready_groups,1);
      assert.equal(lost.pending_gpus,32);
    }
    await toRelease();
    await blocked('revert','G1');
    await capture('release-interrupted');
    const partial=await apply('recover','N1','interrupted');
    assert.equal(partial.pending_gpus,32);
    const clean=await apply('recover','N2','interrupted');
    assert.equal(clean.pending_gpus,0);
    assert.equal(clean.ready_groups,1);
    await blocked('recover','N1');
    const recovered=await apply('revert','G1','restored');
    assert.equal(recovered.ready_groups,2);
    await selectScope(p,'alpha-one');
    assert.equal('rollout' in read('snapshot','alpha-one'),false);
    assert.equal('rollout' in await snapshot(p,'alpha-one'),false);
    assert.equal(await p.locator('.release-link,.release-vectors,.release-summary,[data-do=export-release]').count(),0);
    assert.equal(await p.locator('[data-page=deployments]').isVisible(),false);
    assert.deepEqual(errors,[]);
    console.log('PASS two lost members, no early restart, 32 pending cards reconciled once, explicit return, tenant isolation, no external browser requests');
  } catch(e) {
    if (p && !p.isClosed()) {
      console.error(await p.evaluate(()=>[location.hash,document.querySelector('h1')?.textContent,document.querySelector('#toast')?.textContent,
        document.querySelector('dialog[open] h2')?.textContent,document.querySelector('main .release-next')?.textContent.trim().slice(0,120)]));
    }
    console.error(errors);
    throw e;
  } finally {
    await browser?.close();
    await stop(service);
    await fs.rm(dir,{recursive:true,force:true});
  }
}
run().catch(e=>{console.error(e);process.exitCode=1;});
