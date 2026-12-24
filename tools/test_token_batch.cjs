// One export covers the three paths. Focus and drill-down must neither
// run a new experiment nor change any downloaded observations.
'use strict';
const assert=require('node:assert/strict');
const samples=require('./cell-lab/batch-cases.json');

module.exports=async function({p,nav,settled,sizes,kpis,compare,download,selectScope}){
  let posts=0;
  const count=req=>{if(req.url().endsWith('/api/lab/token/batch')) posts++;};
  p.on('request',count);
  const pick=async value=>{
    const btn=p.locator('[data-do=business-option][data-value="'+value+'"]');
    await btn.press('Enter');
    await settled();
    if(!value.startsWith('preset/')){
      assert.equal(await btn.getAttribute('aria-pressed'),'true',value);
      assert.ok(await btn.evaluate(el=>el===document.activeElement),value);
    }
  };
  const reset=async()=>{await p.click('[data-do=business-reset]');await settled();};
  const fill=async(k,v)=>{await p.fill('#tb-'+k,String(v));await settled();};
  const report=()=>p.innerText('#token-report');
  const numbers=(r,k)=>samples.order.map(m=>r[m].totals[k]);
  await p.click('.tc-form a[href="#token?view=batch"]');
  await settled('.bt-usage');
  const normal=await compare('demo');
  assert.deepEqual(normal.inputs,samples.default);
  assert.deepEqual(await kpis(),['402 ms','8 / 8','170 ms','384 KiB']);
  assert.match(await report(),/第 3、6 笔更晚/);
  assert.match(await report(),/恰好在开槽时发送/);
  assert.deepEqual(await p.locator('.bt-count b').allTextContents(),['3/8','6/8','8/8']);
  assert.deepEqual(await p.locator('.bt-phase strong').allTextContents(),['0','−58','+10','−64','−64','+58','−16','−16']);
  await sizes();
  const before=posts;
  for(const m of samples.order){
    await pick('mode/'+m);
    for(const row of normal[m].rows){
      await pick('trace/'+m+'.'+row.phase);
      const h=row.handoff;
      assert.equal(await p.locator('.bt-block.chosen').count(),3);
      assert.equal(await p.locator('.bt-phase[aria-pressed=true]').getAttribute('data-value'),'phase/'+row.phase);
      assert.equal(await p.locator('.bt-choice[aria-pressed=true]').getAttribute('data-value'),'mode/'+m);
      assert.deepEqual(await p.locator('.ss-ranks b').allTextContents(),h.visible_ms.map(v=>v+' ms'));
      assert.ok((await p.innerText('.bt-selection')).includes(h.admit_ms+'–'+row.wire_end_ms+' ms'));
    }
  }
  await pick('phase/3');
  assert.match(await p.innerText('.bt-detail'),/第 3 笔/);
  assert.deepEqual(await compare(),normal);
  assert.equal(posts,before);
  for(const c of ['late','cancel','corrupt','rebound']){
    await pick('case/'+c);
    const r=await compare(c);
    if(c==='late'){
      assert.deepEqual(numbers(r,'end_ms'),[482,418,426]);
      assert.match(await report(),/晚 8 ms，达标多 1 笔/);
      assert.match(await report(),/仍有读者/);
    }else{
      assert.equal(r.comparable,false);
      assert.equal((await kpis())[0],'已暂停');
      assert.deepEqual(numbers(r,'last_start_ms'),[null,null,null]);
      assert.ok((await p.locator('.bt-phase strong').allTextContents()).every(x=>x==='—'));
      assert.doesNotMatch(await report(),/比全按需|整批归还[早晚]|让第/);
      assert.match(await report(),/48 KiB 未读/);
      if(c==='corrupt'){
        assert.equal(await p.locator('.ss-ranks .failed').count(),1);
        await sizes();
      }
    }
  }
  for(const key of ['slow','fast','edge','blocked']){
    await pick('preset/'+key);
    const r=await compare();
    for(const [k,expected] of Object.entries(samples.probes[key])){
      if(k!=='change') assert.deepEqual(numbers(r,k),expected,key+' '+k);
    }
  }
  for(const {change,...expected} of Object.values(samples.probes)){
    await reset();
    for(const [k,v] of Object.entries(change)){
      if(k==='case') await pick('case/'+v);
      else await fill(k,v);
    }
    const r=await compare();
    for(const [k,values] of Object.entries(expected)) assert.deepEqual(numbers(r,k),values,k);
  }
  await reset();
  await fill('gap_ms',120);await fill('lead_ms',160);await fill('wire_kib_ms',4);await fill('target_ms',1600);
  const long=await compare();
  assert.equal(long.queued.totals.met,8);
  assert.match(await report(),/评估组数 E \/ F \/ 索引\s*16 \/ 8 \/ 8/);
  await sizes();
  await reset();
  for(const [k,bad] of Object.entries({gap_ms:'0',lead_ms:'161',wire_kib_ms:'0',
    held_kib:'113',root_kib:'384.0',target_ms:'1601'})){
    const mark=posts;
    await p.fill('#tb-'+k,bad);
    await p.waitForSelector('#tb-'+k+'[aria-invalid=true]');
    assert.ok(await p.isDisabled(download));
    assert.equal(posts,mark);
    assert.equal(await p.locator('.bt-track').count(),0);
    await reset();
  }
  for(const edit of [
    r=>r.comparable=false,r=>r.inputs.target_ms=170,r=>r.source='host-stream',
    r=>r.demand.rows[0].wire_end_ms=127,r=>r.once.rows[1].route='prefetch',
    r=>r.queued.rows[5].handoff.start_ms=240,r=>r.queued.rows[0].handoff.guard_calls=0,
    r=>r.queued.totals.met=7,r=>r.once.totals.final_held_kib=1,r=>r.demand.totals.charged_kib=384,
    r=>r.execution_allowed=true,r=>r.resource_lease=true,r=>r.extra=true,
  ]){
    await p.route('**/api/lab/token/batch',async route=>{
      const packet=await (await route.fetch()).json();
      edit(packet.result);await route.fulfill({json:packet});
    },{times:1});
    await p.click('.ts-actions [data-do=token-retry]');
    await p.waitForSelector('#token-report [data-do=token-retry]');
    assert.ok(await p.isDisabled(download));
    assert.equal(await p.locator('.bt-track').count(),0);
    await p.click('#token-report [data-do=token-retry]');await settled();
  }
  await reset();
  const toggle=async()=>{
    await p.locator('#tb-expand').press('Space');
    await settled();
    assert.ok(await p.locator('#tb-expand').evaluate(el=>el===document.activeElement));
  };
  await toggle();
  const expanded=await compare('expand');
  assert.equal(expanded.schema,'tachy.token.expand.v1');
  assert.deepEqual(expanded.inputs,normal.inputs);
  assert.equal(await p.locator('.bx-matrix button').count(),24);
  assert.equal(await p.locator('.bx-matrix .bx-full').count(),24);
  assert.equal(await p.locator('.bx-matrix .bx-summary').count(),24);
  assert.deepEqual(await p.locator('.bx-count strong').allTextContents(),Array(3).fill('64 → 32'));
  const first=posts;
  for(const m of samples.order){
    assert.deepEqual(expanded[m].rows,normal[m].rows);
    assert.deepEqual(expanded[m].totals,normal[m].totals);
    for(const row of expanded[m].rows){
      await pick('work/'+m+'.'+row.phase);
      assert.equal(await p.locator('.bt-block[aria-pressed=true]').getAttribute('data-value'),'trace/'+m+'.'+row.phase);
      assert.equal(await p.locator('.bx-matrix [aria-pressed=true] .bx-full').innerText(),row.handoff.group);
    }
  }
  assert.equal(posts,first);
  await sizes();
  for(const c of ['late','cancel','corrupt','rebound']){
    await pick('case/'+c);
    const r=await compare();
    assert.deepEqual(samples.order.map(m=>r[m].work.matched),[8,8,8]);
    if(c==='late'){
      assert.deepEqual(await p.locator('.bx-count strong').allTextContents(),['60 → 32','60 → 32','64 → 32']);
      await pick('work/demand.3');
      assert.match(await p.innerText('.bx-card'),/只有 G1 可用/);
      await sizes();
    }else{
      assert.match(await p.innerText('.bx-card'),/该笔未启动/);
      assert.equal(r.comparable,false);
    }
  }
  await pick('preset/blocked');
  assert.equal((await compare()).schema,'tachy.token.expand.v1');
  await pick('preset/single');
  assert.ok(await p.locator('[data-value="preset/single"]').evaluate(el=>el===document.activeElement));
  const one=await compare();
  assert.deepEqual(samples.order.map(m=>one[m].work.reference_shards),[64,32,32]);
  assert.equal(await p.locator('.bx-matrix .bx-skip').count(),16);
  assert.match(await p.innerText('.bx-card'),/原规划已早停 · 持平/);
  await sizes();
  for(const edit of [
    r=>r.source='host-batch',r=>r.schema='tachy.token.batch.v1',r=>delete r.demand.work,
    r=>r.once.work.matched=7,r=>r.queued.work.reference_shards=64,
    r=>r.demand.work.planned_shards=31,r=>r.queued.work.groups=16,r=>r.once.work.published_shards=32,
  ]){
    await p.route('**/api/lab/token/batch',async route=>{
      const packet=await (await route.fetch()).json();
      edit(packet.result);await route.fulfill({json:packet});
    },{times:1});
    await p.click('.ts-actions [data-do=token-retry]');
    await p.waitForSelector('#token-report [data-do=token-retry]');
    assert.ok(await p.isDisabled(download));
    assert.equal(await p.locator('.bx-card').count(),0);
    await p.click('#token-report [data-do=token-retry]');await settled();
  }
  await toggle();
  const old=await compare();
  assert.equal(old.schema,'tachy.token.batch.v1');
  assert.deepEqual(old.inputs,one.inputs);
  assert.equal(await p.locator('.bx-card').count(),0);
  await reset();
  await toggle();
  console.log('PASS complete-plan expansion, 24 choices, zero reduction, 8 rejected changes');
  let release,accepted,returned;
  const hold=new Promise(r=>release=r),start=new Promise(r=>accepted=r),end=new Promise(r=>returned=r);
  await p.route('**/api/lab/token/batch',async route=>{
    const response=await route.fetch();
    accepted();await hold;await route.fulfill({response});returned();
  },{times:1});
  await p.click('[data-value="case/rebound"]');await start;
  assert.ok(await p.isDisabled(download));
  await selectScope(p,'alpha');
  release();await end;await p.waitForLoadState('networkidle');
  assert.equal(await p.locator('#token-report,[data-page=token]:visible,'+download).count(),0);
  await selectScope(p,'platform');await p.click('[data-page=token]');await settled();
  await nav('batch');assert.deepEqual(await compare(),normal);
  p.off('request',count);
  console.log('PASS three equal-input paths, 24 selections, 12 frozen probes, 13 rejected reports and scope change');
};
