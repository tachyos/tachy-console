// Exercise rendered projections in a private, loopback-only browser session.
'use strict';
const assert=require('node:assert/strict');
const fs=require('node:fs/promises');
const os=require('node:os');
const path=require('node:path');
const {execFileSync}=require('node:child_process');
const {chromium}=require('playwright');
const {launch,stop,snapshot,selectScope,fit}=require('./test_factory_browser.cjs');
const frozen=require('./cell-lab/prepare-cases.json');
const root=path.resolve(__dirname,'..');
const host=process.env.TACHY_FACTORY_LAB_BIN || path.resolve(root,
  '../tachy-ecosystem/tests/integration/factory-console/target/release/tachy-factory-console');
const cli=process.env.TACHYCTL || path.resolve(process.env.CARGO_TARGET_DIR || path.join(root,'target'),'debug/tachyctl');
process.env.TACHY_CELL_BIN ||= path.resolve(process.env.CARGO_TARGET_DIR || path.join(root,'tools/cell-lab/target'),'release/tachy-cell-lab');
const api='/api/lab/token/prepare', download='[data-do=token-export]';
const option=(key,v)=>`[data-do="business-option"][data-value="${key}/${v}"]`;
const widths=[320,360,390,480,768,900,1024,1280,1680,2560];

async function checkBatch(p,packet,count){
  const earlier=count();
  for(const mode of ['demand','once','queued']){
    await p.click(option('mode',mode));
    for(const row of packet[mode].rows){
      await p.click(option('phase',row.phase));
      const h=row.handoff;
      const view=p.locator('.bt-shadow');
      const open=packet[mode].rows.filter(({handoff:g})=>g.admit_ms<h.admit_ms&&g.release_ms>h.admit_ms);
      const options=['G1','G2'].filter(k=>open.filter(x=>x.handoff.group===k).length<2);
      const all=options.map(group=>{
        const start=Math.max(row.gate_ms,row.wire_end_ms+(group==='G1'?52:10))-row.arrival_ms;
        const decode=row.gate_ms-row.arrival_ms+(group==='G1'?150:0);
        return {group,start,first:Math.max(start+40,decode)+10};
      });
      const best=all.reduce((a,b)=>b.first<a.first?b:a);
      assert.equal(options.length,h.e_groups);
      for(const objective of ['f','shadow']){
        await p.click(option('objective',objective));
        const result=objective==='f'?h.group:best.group;
        const wanted=all.find(x=>x.group===result);
        const lane=view.locator('.pp-prediction.chosen .pp-bar');
        assert.equal(await lane.getAttribute('aria-label'),`${result} · ${wanted.start} 毫秒开工 · ${wanted.first} 毫秒首词元`);
        assert.equal(await view.locator('.pp-prediction').count(),options.length);
      }
    }
  }
  assert.equal(count(),earlier);
}

async function main(){
  const dir=await fs.mkdtemp(path.join(os.tmpdir(),'tachy-prepare-'));
  const errors=[];
  let server,browser,p,latest,posted=0,matched=0,notBefore=0;
  try{
    await fs.symlink(host,path.join(dir,'projection'));
    server=await launch(dir);
    browser=await chromium.launch({channel:'chrome',headless:true});
    const context=await browser.newContext({baseURL:server.url,viewport:{width:1440,height:940}});
    context.setDefaultTimeout(8000);
    await context.route('**/*',route=>{
      const req=route.request(),u=new URL(req.url());
      if(u.origin!==server.url || (req.method()!=='GET' &&
          (req.method()!=='POST'||![api,'/api/lab/token/batch'].includes(u.pathname)))){
        errors.push(req.method()+' '+u.pathname);
        return route.abort();
      }
      if(u.pathname.startsWith('/api/')&&!u.pathname.startsWith('/api/lab/'))
        return route.fulfill({status:503,json:{ok:false,message:'reference service offline'}});
      return route.continue();
    });
    p=await context.newPage();
    p.on('pageerror',e=>errors.push(e.message));
    p.on('request',r=>{if(r.method()==='POST')posted++;});
    p.on('response',res=>{if(res.url().includes('/api/lab/token/'))latest=res;});
    await p.addInitScript(()=>{
      const now=performance.now.bind(performance);
      let offset=0;
      Object.defineProperty(performance,'now',{value:()=>now()+offset});
      window.expire=()=>{offset+=61000;document.dispatchEvent(new Event('visibilitychange'));};
    });
    const click=(key,v)=>p.click(option(key,v));
    const ready=async(sel='.pp-top')=>{
      await p.waitForSelector('#token-report:not([aria-busy]) '+sel);
      await fit(p);
      assert.equal(await p.isDisabled(download),false);
    };
    const select=async(k,v)=>{await p.selectOption('#tb-'+k,v);await ready();};
    const fill=async(k,v)=>{await p.fill('#tb-'+k,String(v));await ready();};
    const equal=async()=>{
      const packet=await latest.json(), i=packet.input, name=i.token_prepare?.case;
      assert.deepEqual(latest.request().postDataJSON(),{scope:'platform',input:i});
      const command=name?'prepare':'batch';
      assert.deepEqual(JSON.parse(execFileSync(cli,['--url',server.url,'--json','lab',command,'-'],
        {input:JSON.stringify(i),encoding:'utf8',timeout:8000})),packet);
      if(Date.now()<notBefore)await p.waitForTimeout(notBefore-Date.now());
      notBefore=Date.now()+170;
      const [item]=await Promise.all([p.waitForEvent('download'),p.click(download)]);
      assert.equal(item.suggestedFilename(),`tachy-token-${command}-${name||i.token_batch.case}-demo.json`);
      assert.deepEqual(JSON.parse(await fs.readFile(await item.path(),'utf8')),packet);
      await item.delete();
      ++matched;
      return packet.result;
    };
    await p.goto('/#token?view=prepare');
    await ready();
    const original=await snapshot(p);
    const first=posted;
    const result=await equal();
    assert.deepEqual(result.inputs,frozen.default);
    for(const pane of ['graph','layout','receive','choice','cost']){
      await click('pane',pane);
      for(const width of widths){
        await p.setViewportSize({width,height:850});
        await fit(p);
      }
      await p.setViewportSize({width:1440,height:940});
      assert.equal(await p.getAttribute(option('pane',pane),'aria-pressed'),'true');
      if(pane==='graph'){
        for(const key of ['base','variant']){
          await click('reference',key);
          for(const [i,segment] of result.analysis.segments.entries()){
            await click('position',i);
            assert.ok((await p.locator('.pp-edge[aria-pressed=true]').textContent()).includes(`[${segment.start}, ${segment.end})`));
          }
        }
      }else if(pane==='layout'){
        for(const layout of result.layouts)for(const loss of ['healthy','lost']){
          await click('layout',layout.layout);await click('loss',loss);
          const expected=layout[loss];
          const summary=await p.innerText('.pp-summary');
          assert.ok(summary.includes(`${expected.ready} 个`)&&summary.includes(`${expected.paths} 条`));
          assert.equal(await p.locator('.pp-slots .down').count(),Number(loss==='lost'));
        }
      }else if(pane==='receive'){
        for(let i=1;i<=4;i++){
          await click('member',i);
          assert.ok((await p.innerText('.pp-note')).includes('目标 '+i));
        }
      }else if(pane==='choice'){
        for(const k of ['f','shadow']){
          await click('objective',k);
          assert.ok((await p.innerText('.pp-prediction.chosen')).includes(k==='f'?'G1':'G2'));
        }
      }else for(const rate of [2,6,10,14,18]){
        await p.click(`.pp-hit[for="pp-qps-${rate}"]`);
        assert.equal(await p.getAttribute(option('rate',rate),'aria-pressed'),'true');
        await click('rate',rate);
        assert.ok((await p.innerText('.pp-note')).includes(`每秒 ${rate} 个请求`));
      }
    }
    assert.equal(first,posted);
    assert.deepEqual(await equal(),result);
    console.log('PASS 5 views × 10 widths, six layout states, references, members, objectives and rates stay local');
    await click('pane','receive');
    for(const [name,difference] of Object.entries(frozen.difference)){
      if(name==='normal')continue;
      await select('case',name);
      const r=await equal();
      assert.equal(r.inputs.case,name);
      assert.equal(r.attempt.difference,difference);
      if(!r.attempt.verified)assert.equal(r.attempt.unique,0);
      assert.doesNotMatch(await p.innerText('#token-report'),/NaN|undefined|\[object Object\]/);
    }
    await select('case','normal');
    await select('storage','shared');
    assert.equal((await equal()).attempt.receipt.start_ms,180);
    await select('storage','staging');await click('pane','choice');
    for(const proof of ['estimated','no_supply','prefill','filtered','no_candidate','fixed']){
      await select('proof',proof);
      const d=(await equal()).decision;
      assert.equal(await p.locator('.pp-prediction').count(),d.full?.eligible||0);
      if(proof==='estimated')assert.equal(d.selected.expanded,d.selected.eligible);
    }
    for(const n of [0,80,150,300]){
      await fill('decode_ms',n);
      const d=(await equal()).decision;
      if(n===80)assert.equal(d.selected.expanded,2);
      assert.equal(d.selected.shadow,n<=80?'G1':'G2');
    }
    await click('pane','cost');
    for(const yuan of [0,1373,10000,360]){
      await fill('hourly_yuan',yuan);
      const r=await equal();
      if(!yuan){
        assert.deepEqual(r.windows.cheapest,Array(5).fill(null));
        assert.doesNotMatch(await p.innerText('#token-report'),/¥/);
      }
      assert.doesNotMatch(await p.innerText('#token-report'),/NaN|Infinity|undefined/);
    }
    const beforeInvalid=posted;
    for(const [name,value] of [['hourly_yuan','10001'],['hourly_yuan','-1'],['hourly_yuan','1.5']]){
      await p.fill('#tb-'+name,value);
      await p.waitForSelector('#tb-'+name+'[aria-invalid=true]');
      assert.equal(await p.isDisabled(download),true);
    }
    assert.equal(posted,beforeInvalid);
    await fill('hourly_yuan',360);
    console.log('PASS 20 cases, 6 proofs, 2 storage modes, price and decode boundaries, invalid drafts');

    const retry='#token-report [data-do=token-retry]';
    for(const change of [
      x=>{x.result.stage.tenant='beta';},
      x=>{x.scope='alpha';},
      x=>{x.result.attempt.verified.actual.recovery[0]++;},
      x=>{x.result.attempt.receipt.rows[0].read_ms=0;},
      x=>{x.result.attempt.unique=2;},
      x=>{x.result.decision.full.rows[1].first_ms++;},
      x=>{x.result.windows.cheapest[4]='mixed';},
      x=>{x.resource_lease=true;},
    ]){
      await p.route('**'+api,async route=>{
        const packet=await (await route.fetch()).json();
        change(packet);
        await route.fulfill({json:packet});
      },{times:1});
      await p.fill('#tb-decode_ms',String(Number(await p.inputValue('#tb-decode_ms'))-1));
      await p.waitForSelector(retry);
      assert.equal(await p.isDisabled(download),true);
      assert.equal(await p.locator('.pp-top').count(),0);
      await p.click(retry);await ready();
    }
    await p.evaluate(()=>window.expire());
    await p.waitForSelector('#token-report[data-stale]');
    assert.ok(await p.isDisabled(download));
    await p.click('#token-report [data-do=refresh]');await ready();
    await p.reload();await ready();
    assert.deepEqual((await equal()).inputs,frozen.default);
    await p.goto('/#token?view=batch');await ready('.bt-shadow');
    const batch=await equal();
    await checkBatch(p,batch,()=>posted);
    assert.deepEqual(await equal(),batch);
    await p.click(option('case','late'));await ready('.bt-shadow');
    await checkBatch(p,await equal(),()=>posted);
    for(const width of widths){
      await p.setViewportSize({width,height:850});await fit(p);
      await click('objective','shadow');await click('objective','f');
      assert.equal(await p.locator('.bt-shadow .pp-prediction.chosen').count(),1);
    }
    await p.setViewportSize({width:1280,height:880});
    await p.click(option('case','corrupt'));await ready('.bt-shadow');
    assert.equal(await p.locator('.bt-shadow .pp-prediction').count(),0);
    assert.match(await p.innerText('.bt-shadow'),/停止首词元比较/);
    await p.click('.bt-shadow a');await ready();
    assert.equal(await p.getAttribute(option('pane','choice'),'aria-pressed'),'true');
    console.log('PASS 2 × 24 admission snapshots × 2 objectives, failed admission stopped, no extra POST');
    for(const [origin,pane] of [['overview','layout'],['runs','graph'],['models','graph'],
        ['deployments','layout'],['scheduling','choice'],['factories?kind=token','graph']]){
      await p.goto('/#'+origin);
      const target=p.locator('main a[href^="#token?view=prepare"]').first();
      await target.click();await ready();
      if((await p.evaluate(()=>location.hash)).includes('focus='))
        assert.equal(await p.getAttribute(option('pane',pane),'aria-pressed'),'true');
      const back=p.locator(`main a.btn[href="#${origin}"]`).first();
      await back.click();
      await p.waitForFunction(value=>location.hash==='#'+value,origin);
      await p.waitForSelector('main a[href^="#token?view=prepare"]');
    }
    await p.goto('/#token?view=prepare');await ready();
    const hold=async value=>{
      let started,resume,finish;
      const begin=new Promise(r=>started=r),pause=new Promise(r=>resume=r),end=new Promise(r=>finish=r);
      await p.route('**'+api,async route=>{
        const response=await route.fetch();started();await pause;
        await route.fulfill({response});finish();
      },{times:1});
      await p.fill('#tb-decode_ms',value);await begin;
      assert.ok(await p.isDisabled(download));
      return async()=>{resume();await end;await p.waitForLoadState('networkidle');};
    };
    let release=await hold('51');
    await fill('decode_ms',80);await release();
    assert.equal(await p.inputValue('#tb-decode_ms'),'80');
    assert.ok((await p.innerText('.pp-top')).includes('选择相同'));
    release=await hold('151');
    await selectScope(p,'alpha');await release();
    for(const who of ['alpha','beta']){
      if(who==='beta')await selectScope(p,who);
      assert.equal(await p.locator('#token-report,.pp-top,main a[href^="#token"],'+download).count(),0);
    }
    await selectScope(p,'platform');await p.goto('/#token?view=prepare');await ready();
    assert.deepEqual((await equal()).inputs,frozen.default);
    const final=await snapshot(p);
    assert.equal(final.revision,original.revision);
    assert.deepEqual(final.events,original.events);
    assert.deepEqual(errors,[]);
    console.log(`PASS ${matched} equal HTTP/CLI/download packets, 8 rejected changes, 6 entry points and returns, reload, expiry, late replies and tenant switch, unchanged journal`);
  }catch(e){
    if(p)console.error('At',await p.evaluate(()=>location.hash).catch(()=>''),matched,errors.slice(0,3));
    throw e;
  }finally{
    await browser?.close();
    await stop(server);
    await fs.rm(dir,{recursive:true,force:true});
  }
}
main().catch(error=>{console.error(error);process.exitCode=1;});
