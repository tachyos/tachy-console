// Compare the actual editor, gateway, download and CLI on one private lab.
'use strict';
const assert=require('node:assert/strict');
const fs=require('node:fs/promises');
const os=require('node:os');
const path=require('node:path');
const {execFileSync}=require('node:child_process');
const {chromium}=require('playwright');
const exerciseBusiness=require('./test_token_business.cjs');
const exerciseBatch=require('./test_token_batch.cjs');
const exerciseStream=require('./test_token_stream.cjs');
const exerciseReady=require('./test_token_ready.cjs');
const exerciseScheduling=require('./test_token_scheduling.cjs');
const {launch,stop,snapshot,selectScope,fit}=require('./test_factory_browser.cjs');
const root=path.resolve(__dirname,'..');
const target=process.env.CARGO_TARGET_DIR || path.join(root,'target');
const cli=process.env.TACHYCTL || path.resolve(target,'debug/tachyctl');
const host=process.env.TACHY_FACTORY_LAB_BIN || path.resolve(root,
  '../tachy-ecosystem/tests/integration/factory-console/target/release/tachy-factory-console');
process.env.TACHY_COST_BIN ||= path.resolve(target,'release/tachy-cost-projection');
process.env.TACHY_BILLING_BIN ||= path.resolve(target,'release/tachy-billing-projection');
process.env.TACHY_CELL_BIN ||= path.resolve(process.env.CARGO_TARGET_DIR || path.join(root,'tools/cell-lab/target'),'release/tachy-cell-lab');
const download='[data-do=token-export]';

async function checkGuide(p,settled) {
  const routes=['#token',...['prepare','delivery','gravity','ready','window','stream','batch','cell','loss','allocation','billing'].map(v=>'#token?view='+v),'#monitor'];
  const names=['生产成本','调度推演','交付追踪','提前供数','就绪选组','连续供数','连续调度','同量对照','实例核对','故障复盘','成本分摊','价格核账','独立节点进程演练'];
  const panel=p.locator('#panel[open]');
  const group=panel.locator('[aria-label="Token 运营演练"]');
  await p.goto('/#factories?kind=token');
  await p.waitForSelector('main a[href="#token"]');
  await p.click('.sidebar-help');
  assert.deepEqual(await group.locator('a').evaluateAll(as=>as.map(a=>a.hash)),routes);
  assert.deepEqual(await group.locator('b').allTextContents(),names);
  assert.ok(await panel.locator('a[href="#overview"]').count());
  await group.locator('a').first().press('Enter');
  await settled();
  for (const [i,hash] of routes.entries()) {
    await p.setViewportSize({width:[320,390,560,768,960,1024,1120,1280,1440,1920,2560,3072,3840][i],height:840});
    const open=p.locator('main [data-do=guide]');
    await open.click();
    assert.ok(await panel.evaluate(el=>el.scrollWidth<=el.clientWidth+1));
    assert.equal(await group.locator('button').count(),0);
    await p.keyboard.press('Escape');
    assert.ok(await open.evaluate(el=>document.activeElement===el));
    await open.press('Enter');
    await group.locator('a').nth(i).press('Enter');
    await p.waitForFunction(h=>location.hash===h && !document.querySelector('#panel[open]'),hash);
    if (hash!=='#monitor') {
      await p.waitForSelector(`.token-nav a[href="${hash}"][aria-current=page]`);
      await settled(hash==='#token?view=prepare'?'.pp-top':['#token?view=delivery','#token?view=loss'].includes(hash)?'.tf-kpis':'.tc-kpis');
    }
  }
  await p.setViewportSize({width:1440,height:930});
  console.log('PASS platform guide opens thirteen read-only paths, keyboard return and narrow screens');
}

async function run() {
  const dir=await fs.mkdtemp(path.join(os.tmpdir(),'tachy-token-'));
  const errors=[];
  let service,browser,p,latest,matched=0;
  try {
    await fs.symlink(host,path.join(dir,'projection'));
    service=await launch(dir);
    browser=await chromium.launch({channel:'chrome',headless:true});
    const context=await browser.newContext({baseURL:service.url,viewport:{width:1440,height:930}});
    context.setDefaultTimeout(7500);
    await context.route('**/*',async route=>{
      const req=route.request(),url=new URL(req.url());
      if (url.origin!==service.url ||
          (req.method()!=='GET' && !/^\/api\/lab\/token\/(cost|delivery|allocation|billing|cell|gravity|window|ready|stream|batch|prepare)$/.test(url.pathname))) {
        errors.push(req.method()+' '+url.pathname);
        return route.abort();
      }
      if (url.pathname.startsWith('/api/') && !url.pathname.startsWith('/api/lab/'))
        return route.fulfill({status:503,json:{ok:false,message:'reference service offline'}});
      return route.continue();
    });
    p=await context.newPage();
    p.on('pageerror',e=>errors.push(e.message));
    p.on('response',res=>{if(res.url().includes('/api/lab/token/')) latest=res;});
    await p.addInitScript(()=>{
      const now=performance.now.bind(performance);
      let offset=0;
      Object.defineProperty(performance,'now',{value:()=>now()+offset});
      window.expire=()=>{offset+=61000;document.dispatchEvent(new Event('visibilitychange'));};
    });
    const settled=async (selector='.tc-kpis')=>{
      await p.waitForSelector('#token-report:not([aria-busy]) '+selector);
      await fit(p);
    };
    const click=(name,value)=>p.click(`[data-do="token-${name}"]`+
      (value===undefined?'':`[data-value="${value}"]`));
    const pick=async value=>{await click('pick',value);await settled();};
    const fill=async (key,value)=>{
      await p.fill('#tc-'+key,value);
      await settled();
    };
    const select=async (key,value)=>{
      await p.selectOption(`select[data-token-case="${key}"]`,value);
      await settled('.tf-kpis');
    };
    const nav=async view=>{
      const link=`.token-nav a[href="#token${view?'?view='+view:''}"]`;
      await p.click(link);
      await p.waitForSelector(link+'[aria-current=page]');
      await settled(['delivery','loss'].includes(view)?'.tf-kpis':'.tc-kpis');
    };
    const kpis=()=>p.locator('.tc-kpis strong').allTextContents();
    const read=(args,input)=>JSON.parse(execFileSync(cli,['--url',service.url,'--json','lab',...args],
      {input,encoding:'utf8',timeout:8000,maxBuffer:1024*1024}));
    let nextDownload=0;
    const compare=async name=>{
      const packet=await latest.json(),i=packet.input;
      const kind=(i.token_batch||i.token_expand)?'batch':i.token_stream?'stream':i.token_ready?'ready':i.token_cell?'cell':i.token_gravity?'gravity':i.token_window?'window':i.token_delivery?'delivery':
        i.token_allocation?'allocation':i.schema==='tachy.token.billing.v1'?'billing':'cost';
      const args=i.token_delivery?['delivery',i.token_delivery,i.case,i.quality]:[kind,i.token_cell||name||'-'];
      assert.deepEqual(read(args,JSON.stringify(i)),packet);
      assert.deepEqual(latest.request().postDataJSON(),{scope:'platform',input:i});
      // Keep separate user gestures when many synthetic inputs finish
      // together. Require a real download event for every single click.
      if(Date.now()<nextDownload) await p.waitForTimeout(nextDownload-Date.now());
      nextDownload=Date.now()+160;
      const [item]=await Promise.all([p.waitForEvent('download'),p.click(download)]).catch(async error=>{
        const status=await p.evaluate(selector=>({
          page:location.hash,focused:document.activeElement.id,status:document.body.dataset.readStatus,
          disabled:document.querySelector(selector)?.disabled,stale:!!document.querySelector('#token-report[data-stale]'),
          busy:!!document.querySelector('#token-report[aria-busy]'),
        }),download);
        console.error('Download did not finish',kind,matched,status);
        throw error;
      });
      const page=kind==='delivery' && i.token_delivery!=='four'?'loss':kind;
      const suffix={cost:i.price?.kind==='none'?'no-price':i.price?.kind,
        delivery:i.token_delivery,allocation:i.supply,billing:'r'+i.revision,cell:i.token_cell,ready:i.token_ready?.case,gravity:'policies',window:'admissions',stream:i.token_stream?.case,batch:i.token_expand?'expand-'+i.token_expand.case:i.token_batch?.case}[kind];
      assert.equal(item.suggestedFilename(),`tachy-token-${page}-${suffix}-demo.json`);
      assert.deepEqual(JSON.parse(await fs.readFile(await item.path(),'utf8')),packet);
      await item.delete();
      matched++;
      return packet.result;
    };
    let viewCount=0;
    const sizes=async()=>{
      viewCount++;
      for(const width of [320,390,768,1024,1280,1920,2560,3440,3840,1440]) {
        await p.setViewportSize({width,height:width===3840?2160:width>=2560?1440:930});
        await fit(p);
        const view=new URLSearchParams(new URL(p.url()).hash.split('?')[1]).get('view');
        if (view==='window'||view==='stream') {
          const axes=await p.locator(view==='window'?'.tw-axis':'.ss-track').evaluateAll(elements=>elements.map(el=>{
            const {left,right}=el.getBoundingClientRect();
            return [left,right];
          }));
          assert.equal(axes.length,8);
          for (const axis of axes) assert.deepEqual(axis,axes[0],`shared time axis at ${width}px`);
        }
        if(view==='batch'){
          const lanes=await p.locator('.bt-track').evaluateAll(nodes=>nodes.map(el=>{
            const {left,width}=el.getBoundingClientRect();
            return [left,width,el.querySelectorAll('button').length];
          }));
          assert.equal(lanes.length,3);
          assert.equal(lanes[0][2],8);
          for(const lane of lanes) assert.deepEqual(lane,lanes[0],'serial wire scale');
        }
        if(view==='stream'||view==='batch') {
          const gaps=await p.locator('.ss-axis').evaluateAll(axes=>axes.map(axis=>{
            const ticks=[...axis.children].filter(el=>getComputedStyle(el).visibility==='visible')
              .map(el=>el.getBoundingClientRect()).filter(r=>r.width);
            return ticks.length<2?-1:Math.min(...ticks.slice(1).map((r,i)=>r.left-ticks[i].right));
          }));
          assert.ok(gaps.length===(view==='stream'?2:1) && gaps.every(n=>n>=3),`${view} ticks at ${width}px: ${gaps}`);
        }
        const geometry=await p.evaluate(()=>{
          const box=el=>el.getBoundingClientRect();
          const plot=document.querySelector('.tc-chart > svg');
          const report=box(document.querySelector('#token-report'));
          if(!plot) return {right:report.width?innerWidth-report.right:null};
          const tick=i=>box(plot.querySelector('.tc-tick-'+i+' text:last-child'));
          const card=box(plot.closest('.card')), first=tick(0), last=tick(4);
          return {right:innerWidth-card.right,span:(last.right-first.left)/card.width,
            clipped:[...plot.querySelectorAll('text')].some(label=>{
              const r=box(label);
              return r.width && (r.left<card.left || r.right>card.right);
            }),point:box(plot.querySelector('circle:last-child')).width};
        });
        const context=[width,JSON.stringify(geometry)].join(' ');
        if(width>=1920) {
          assert.ok(geometry.right!=null && geometry.right<=32,context);
          if(geometry.span) assert.ok(geometry.span>.85,context);
        }
        if(geometry.span) assert.ok(!geometry.clipped && geometry.point>=8 && geometry.point<=13,context);
      }
    };

    const original=await snapshot(p);
    await checkGuide(p,settled);
    await p.goto('/#factories?kind=token');
    await p.click('main a[href="#token"]');
    await settled();
    await sizes();
    const a=await compare('A');
    assert.equal(a.unit,'11.11');
    assert.equal(a.quotes.A.delta,'43.52');
    assert.equal(a.quotes.A.breakeven,9019);
    assert.deepEqual((await kpis()).slice(2),['+¥43.52','9,019']);
    await pick('B');
    const b=await compare('B');
    assert.equal(b.cost,a.cost);
    assert.equal(b.qualified,a.qualified);
    assert.equal(b.quotes.B.delta,'-178.24');
    assert.deepEqual((await kpis()).slice(2),['−¥178.24','18,038']);
    await click('save');await settled();
    await fill('hit_pct','0');
    assert.equal((await compare()).quotes.A.blended,'28.00');
    await click('restore');await settled();
    assert.equal(await p.inputValue('#tc-hit_pct'),'80');
    await pick('A');await pick('owned');
    assert.equal((await compare('owned')).cost,'122.19');
    await p.selectOption('#tc-energy','facility');await settled();
    assert.equal((await compare()).parts.power,'24.00');
    await p.fill('#tc-principal','1000000000000.000001');
    await p.waitForSelector('#tc-principal[aria-invalid=true]');
    assert.ok(await p.isDisabled(download));
    await pick('inclusive');
    assert.equal((await compare('inclusive')).parts.power,null);
    await fill('hourly','0.000001');
    assert.equal((await compare()).quotes.A.breakeven,1);
    assert.equal(await p.locator('.tc-chart').count(),0);
    await pick('rental');await fill('tps','0');
    const zero=await compare('zero');
    assert.equal(zero.cost,'400.00');assert.equal(zero.unit,null);
    assert.equal((await kpis())[0],'—');
    await fill('tps','10000');await pick('custom');
    for (const field of ['normal','hit','output']) await fill(field,'0');
    assert.equal((await compare()).quotes.custom.breakeven_state,'no_contribution');
    await pick('none');
    assert.equal((await compare()).quotes,null);
    await click('environment','production');await settled('.tk-required');
    assert.deepEqual(await latest.json(),read(['cost','production']));
    assert.equal(await p.locator('.tc-kpis,.tk-table,.tc-chart,#tc-rent,'+download).count(),0);
    assert.equal(await p.locator('.tk-required>div').count(),4);
    await sizes();
    await click('environment','demo');await settled();
    assert.equal(await p.locator('[data-do=token-restore]').count(),0);
    console.log('PASS cost, A/B, hit pricing, owned, power meters, inclusive, zero, custom and missing evidence');
await nav('delivery');await sizes();
    const roots=(await compare()).requests;
    assert.deepEqual(roots.map(r=>[r.tenant,r.mode,r.qualified_tokens]),
      [['alpha','online',3],['beta','batch',3],['beta','batch',3]]);
    assert.match(await p.innerText('.tf-details'),/20\s*ms/);
    await click('target','T003');await select('quality','pending');
    assert.ok(await p.isVisible('[data-value=T003][aria-pressed=true]'));
    assert.deepEqual(await p.locator('.tf-window b').allTextContents(),['3','0','0','0','3']);
    await select('quality','late');
    assert.deepEqual(await p.locator('.tf-window b').allTextContents(),['3','0','3','0','0']);
    for (const defect of ['missing','duplicate','stale','hole','unauthorized','cancelled','unused']) {
      await select('case',defect);
      assert.equal((await kpis())[0],'0');
      const row=(await compare()).requests[2];
      assert.equal(row.deliveries,0);
      if (defect==='unused') assert.equal(row.attempts[0].supply.unused_bytes,49152);
    }
    console.log('PASS both tenants, overlapping batch, late evaluation and supply conditions');
    await nav('loss');await sizes();
    const r=(await compare()).requests[0];
    assert.equal(r.device_ms,14496);assert.equal(r.deliveries,1);
    assert.equal(r.qualified_tokens,89);
    assert.match((await kpis()).join(' '),/14\.496/);
    await click('step','5');await select('quality','late');
    assert.ok(await p.isVisible('[data-value="5"][aria-pressed=true]'));
    await select('token_delivery','retry3');
    await sizes();
    const history=await compare();
    assert.equal(history.requests[0].device_ms,18336);
    for (const number of [22,23,27,28]) {
      await click('step',String(number));
      assert.match(await p.innerText('.tf-point'),new RegExp('修订 '+number+' '));
    }
    assert.deepEqual(await p.locator('.tf-window b').allTextContents(),['89','0','89','0','0']);
    await select('token_delivery','single8');
    const single=await compare();
    assert.equal(single.groups[0].pending_gpus,64);
    assert.equal(single.requests[0].deliveries,0);
    console.log('PASS two independent R001 histories and single group with no replacement');

    await exerciseBusiness({p,nav,settled,sizes,kpis,read,compare,selectScope,download});
    await exerciseScheduling({p,nav,settled,sizes,kpis,compare,download});
    await exerciseReady({p,nav,settled,sizes,kpis,compare,download,selectScope});
    await exerciseStream({p,nav,settled,sizes,kpis,compare,download,selectScope});
    await exerciseBatch({p,nav,settled,sizes,kpis,compare,download,selectScope});
    await nav('');
    const hold=async()=>{
      let started,resolve,returned;
      const start=new Promise(r=>started=r),pause=new Promise(r=>resolve=r),finish=new Promise(r=>returned=r);
      await p.route('**/api/lab/token/cost',async route=>{
        const response=await route.fetch();
        started();await pause;await route.fulfill({response});returned();
      },{times:1});
      await p.fill('#tc-rent','51');await start;
      assert.ok(await p.isDisabled(download));
      return async()=>{resolve();await finish;await p.waitForLoadState('networkidle');};
    };
    let release=await hold();
    await fill('rent','6');await release();
    assert.match(await p.innerText('.tc-composition'),/192\.00/);
    await p.evaluate(()=>window.expire());
    await p.waitForSelector('#token-report[data-stale]');
    assert.ok(await p.isDisabled(download));
    assert.ok(await p.isDisabled('[data-do=token-save]'));
    await p.click('#token-report [data-do=refresh]');await settled();
    assert.equal(await p.inputValue('#tc-rent'),'6');
    await p.route('**/api/lab/token/cost',route=>route.abort(),{times:1});
    await p.fill('#tc-rent','7');await p.waitForSelector('[data-do=token-retry]');
    assert.ok(await p.isDisabled(download));
    await click('retry');await settled();
    await p.route('**/api/lab/token/cost',async route=>{
      const packet=await (await route.fetch()).json();
      packet.result.quotes.A.delta=null;
      await route.fulfill({json:packet});
    },{times:1});
    await p.fill('#tc-rent','8');await p.waitForSelector('[data-do=token-retry]');
    assert.ok(await p.isDisabled(download));
    await click('retry');await settled();
    await click('save');await settled();
    release=await hold();
    await selectScope(p,'alpha');await release();
    assert.equal(await p.locator('#token-report,[data-page=token]:visible,'+download).count(),0);
    await p.click('.sidebar-help');
    assert.equal(await p.locator('#panel a').count(),2);
    assert.equal(await p.locator('#panel a[href^="#token"],#panel a[href="#monitor"],main [data-do=guide]').count(),0);
    await p.keyboard.press('Escape');
    await selectScope(p,'beta');
    assert.equal(await p.locator('#token-report,[data-page=token]:visible,'+download).count(),0);
    await selectScope(p,'platform');await p.click('[data-page=token]');await settled();
    assert.equal(await p.inputValue('#tc-rent'),'12');
    assert.equal(await p.locator('[data-do=token-restore]').count(),0);
    assert.deepEqual(errors,[]);
    const final=await snapshot(p);
    assert.equal(final.revision,original.revision);
    assert.deepEqual(final.events,original.events);
    console.log('PASS offline, stale, invalid response, scope change, discarded late response and unchanged journal');
    console.log(`PASS ${matched} equal HTTP/CLI/download packets, ${viewCount} states × ten viewport widths`);
  } finally {
    await browser?.close();
    await stop(service);
    await fs.rm(dir,{recursive:true,force:true});
  }
}
run().catch(e=>{console.error(e);process.exitCode=1;});
