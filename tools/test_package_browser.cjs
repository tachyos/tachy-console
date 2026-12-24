// Drive two real local transfers. All state and commands stay in a disposable directory.
'use strict';
const assert=require('node:assert/strict');
const fs=require('node:fs/promises');
const os=require('node:os');
const path=require('node:path');
const {execFileSync}=require('node:child_process');
const {chromium}=require('playwright');
const {launch,stop,check,fit,modal,snapshot,confirm,close,selectScope}=require('./test_factory_browser.cjs');
const root=path.resolve(__dirname,'..');
const cli=process.env.TACHYCTL||path.resolve(process.env.CARGO_TARGET_DIR||path.join(root,'target'),'debug/tachyctl');
const binary=process.env.TACHY_FACTORY_LAB_BIN||path.resolve(root,
  '../tachy-ecosystem/tests/integration/factory-console/target/release/tachy-factory-console');

async function run() {
  const dir=await fs.mkdtemp(path.join(os.tmpdir(),'tachy-package-'));
  const errors=[];
  let server,browser,p;
  const read=(...args)=>JSON.parse(execFileSync(cli,['--url',server.url,'--json','lab',...args],
    {encoding:'utf8',timeout:9000,maxBuffer:2*1024*1024}));
  const models=()=>check(p,'models','.package-card');
  const deployment=()=>check(p,'deployments','.release-next');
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
    server=await launch(dir);
    const origin=server.url;
    p=await browser.newPage({baseURL:origin,viewport:{width:1440,height:990}});
    p.setDefaultTimeout(6500);
    p.on('pageerror',e=>errors.push(e.message));
    p.on('request',req=>{if (!req.url().startsWith(origin+'/')) errors.push('external request');});
    await p.goto('/#models');
    await p.waitForSelector('.package-card progress');
  }
  async function move(action,status,target='window-1') {
    const before=await snapshot(p);
    await p.click('main [data-value="'+action+'/'+target+'"]');
    await modal(p,'确认演练操作');
    if (action==='pkg_revoke') assert.match(await p.innerText('dialog'),/不能续传|不能重新/);
    assert.equal((await snapshot(p)).revision,before.revision);
    const event=await confirm(p,target);
    assert.equal(event.action,action);
    const after=await snapshot(p);
    assert.equal(after.revision,before.revision+1);
    assert.equal(after.package.status,status);
    assert.equal(after.package.intact,true);
    assert.equal(after.execution_allowed,false);
    assert.equal(after.resource_lease,false);
    const cliView=read('snapshot','platform');
    assert.deepEqual(cliView.package,after.package);
    assert.deepEqual(cliView.rollout,after.rollout);
    assert.deepEqual(read('receipt',event.idempotency_key).receipt,event);
    assert.doesNotMatch(JSON.stringify(after),/"(chunk|held|signature_hex|public_key_hex|parameters)"\s*:/);
    if (target==='window-1') await p.click('dialog .panel-actions [data-do=close]');
    else await close(p);
    await fit(p);
    return after;
  }
  async function widths() {
    for (const width of [1440,1200,1024,768,390,320]) {
      await p.setViewportSize({width,height:960});
      await fit(p);
      const rect=await p.locator('.package-card').evaluate(el=>[el.scrollWidth,el.clientWidth]);
      assert.ok(rect[0]<=rect[1]+1,'package overflow '+width+' '+rect);
    }
    await p.setViewportSize({width:1440,height:990});
  }
  try {
    await fs.copyFile(binary,path.join(dir,'projection'));
    browser=await chromium.launch({channel:'chrome',headless:true,args:['--disable-background-networking']});
    await start();
    await widths();
    assert.match(await p.innerText('#environment .source'),/制品演练/);
    assert.match(await p.innerText('main'),/本机目录 · 只读/);
    await capture('package-start');
    const trigger=p.locator('[data-value="pkg_start/window-1"]');
    await trigger.focus();
    await p.keyboard.press('Enter');
    await modal(p,'确认演练操作');
    await p.click('dialog [data-do=dismiss]');
    await p.locator('dialog').waitFor({state:'hidden'});
    assert.equal((await snapshot(p)).revision,1);
    let step=await move('pkg_start','paused');
    assert.equal(step.package.received,192);
    await p.close();await stop(server);await start();
    assert.deepEqual((await snapshot(p)).package,step.package);
    await p.click('.package-info summary');
    await widths();
    await p.click('.package-info summary');
    await capture('package-resume');
    await p.setViewportSize({width:390,height:940});
    await capture('mobile-package');
    await p.setViewportSize({width:1440,height:990});
    await deployment();
    await p.locator('.release-next a[href="#models"]').click();
    await p.waitForSelector('.package-card');
    await move('pkg_fault','quarantine');
    step=await move('pkg_verify','invalid');
    assert.notEqual(step.package.observed,step.package.expected);
    assert.equal(step.package.reference,'');
    assert.equal(await p.locator('[data-value="pkg_publish/window-1"]').count(),0);
    await p.waitForSelector('.package-mismatch');
    await capture('package-invalid');
    await widths();
    console.log('PASS paused restart, keyboard withdrawal, six widths, one changed byte denied, no handle');
    await move('pkg_start','paused');
    await move('pkg_cancel','cancelled');
    await move('pkg_start','paused');
    step=await move('pkg_resume','quarantine');
    assert.equal(step.package.received,410);
    assert.equal(step.package.reference,'');
    await move('pkg_verify','verified');
    step=await move('pkg_publish','published');
    assert.ok(step.package.reference.endsWith(step.package.expected));
    await capture('package-published');
    await p.click('.package-card [data-do=compare]');
    await p.waitForSelector('.history-grid .package-history');
    assert.match(await p.innerText('dialog'),/验包通过/);
    assert.match(await p.innerText('dialog'),/引用已发布/);
    await close(p);
    await p.click('.package-card a[href="#templates"]');
    await p.waitForSelector('.package-source');
    await p.click('main a[href="#deployments"]');
    await p.waitForSelector('.release-next');
    assert.match(await p.innerText('.package-source'),/引用已发布/);
    for (const op of ['drain','reprobe','stage','publish','canary','activate']) {
      step=await move(op,'published',op==='drain'?'N1':'G1');
    }
    assert.equal(step.rollout.canary_passed,4);
    assert.equal(step.rollout.artifact_digest,step.package.model_digest);
    await capture('package-active');
    console.log('PASS cancel, clean receive, quarantine, verification, publication, audit, template, delivery and CLI');
    await p.click('.package-source a[href="#models"]');
    await p.waitForSelector('.package-card');
    step=await move('pkg_revoke','revoked');
    assert.equal(step.rollout.phase,'interrupted');
    assert.equal(step.ready_groups,1);
    assert.equal(await p.locator('[data-value="pkg_purge/window-1"]').count(),0);
    await capture('package-revoked');
    await deployment();
    await move('revert','revoked','G1');
    await models();
    step=await move('pkg_purge','purged');
    assert.equal(step.package.received,0);
    assert.equal(await p.locator('[data-value="pkg_start/window-1"]').count(),0);
    await p.reload();
    await p.waitForSelector('.package-card');
    assert.match(await p.innerText('.package-card'),/缓存已清理/);
    await selectScope(p,'alpha-one');
    assert.equal(await p.locator('[data-page=models]').isVisible(),false);
    const scoped=await snapshot(p,'alpha-one');
    assert.equal('package' in scoped,false);
    assert.equal('package' in read('snapshot','alpha-one'),false);
    assert.deepEqual(errors,[]);
    console.log('PASS active revoke stops one replica, revert before purge, no resurrection, scoped read, no network egress');
  } finally {
    if(browser) await browser.close();
    await stop(server);
    await fs.rm(dir,{recursive:true,force:true});
  }
}
if (require.main===module) run().catch(e=>{console.error(e);process.exitCode=1;});
