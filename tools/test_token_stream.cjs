// Verify both runs on the same synthetic input. The UI may switch
// between the two ledgers without reissuing requests or changing exports.
'use strict';
const assert=require('node:assert/strict');
const samples=require('./cell-lab/stream-cases.json');
const workloads=require('./cell-lab/work-cases.json');

module.exports=async function({p,nav,settled,sizes,kpis,compare,download,selectScope}){
  let posts=0;
  const count=req=>{if(req.url().endsWith('/api/lab/token/stream')) posts++;};
  p.on('request',count);
  const pick=async value=>{
    const btn=p.locator('[data-do=business-option][data-value="'+value+'"]');
    await btn.press('Enter');
    await settled();
    if(!value.startsWith('preset/')){
      assert.equal(await btn.getAttribute('aria-pressed'),'true');
      assert.ok(await btn.evaluate(el=>el===document.activeElement));
    }
  };
  const reset=async()=>{await p.click('[data-do=business-reset]');await settled();};
  const fill=async(k,v)=>{await p.fill('#tb-'+k,String(v));await settled();};
  const pair=(r,read)=>[r.once,r.queued].map(read);
  const report=()=>p.innerText('#token-report');
  await nav('stream');
  const normal=await compare('demo');
  assert.deepEqual(normal.inputs,samples.default);
  assert.deepEqual(await kpis(),['4 → 7','4 → 1','192 → 336','0 → 0']);
  assert.match(await report(),/21\.973 微元/);
  assert.match(await report(),/38\.452 微元/);
  assert.match(await report(),/0 笔提前，1 笔持平，3 笔延后/);
  assert.equal(await p.locator('.ss-chart svg').count(),1);
  assert.deepEqual(await p.locator('.ss-meter b').allTextContents(),['248 次','16 次']);
  assert.deepEqual(await p.locator('.ss-work dd').allTextContents(),['64 片','7 次','14 次','7 笔']);
  await sizes();
  const before=posts;
  for(const mode of ['once','queued']){
    await pick('mode/'+mode);
    assert.deepEqual(await p.locator('.ss-meter b').allTextContents(),
      mode==='once'?['8 次','8 次']:['248 次','16 次']);
    for(const row of normal[mode].rows){
      await pick('phase/'+row.phase);
      assert.equal(await p.locator('.ss-ranks span').count(),row.handoff?4:0);
      assert.deepEqual(await p.locator('.ss-check:not(.head)').evaluateAll(nodes=>nodes.map(n=>
        [...n.children].slice(0,4).map(cell=>parseInt(cell.textContent,10)))),
        row.checks.map(c=>[c.at_ms,c.budget_kib,c.room_kib,c.credit_kib]));
      if(row.phase===3)assert.match(await report(),/所选请求晚 40 ms/);
      if(mode==='queued'&&row.phase===6)assert.match(await report(),/到 240 ms 时窗口已关/);
      if(mode==='queued'&&row.phase===7)assert.match(await report(),/240 ms 取得预取额度/);
    }
  }
  assert.equal(posts,before);
  assert.deepEqual(await compare(),normal);
  const notes={gap:/缺失第 2 帧/,cancel:/读前取消/,corrupt:/只有三个成员/,rebound:/登记已换代/,
    late:/首次归还被拒/,cut:/92 ms 降为零/};
  for(const name of samples.cases.slice(1)){
    await pick('case/'+name);
    const r=await compare(name);
    assert.match(await report(),notes[name]);
    assert.deepEqual(pair(r,v=>v.totals.final_held_kib),[0,0]);
    if(name==='cut'){
      assert.deepEqual(await kpis(),['0 → 0','6 → 6','96 → 96','96 → 96']);
      await pick('phase/3');
      assert.match(await report(),/92 ms 收到降额，立即结束等待/);
      assert.deepEqual(await p.locator('.ss-meter b').allTextContents(),['52 次','10 次']);
      for(const v of [r.once,r.queued])for(const row of v.rows){
        assert.equal(row.handoff?.guard_calls??0,0);
        assert.equal(row.handoff?.readers??0,0);
      }
      await sizes();
    }else if(['cancel','corrupt','rebound'].includes(name)){
      assert.deepEqual(pair(r,v=>v.totals.unread_kib),[48,48]);
      assert.deepEqual(pair(r,v=>v.rows[0].handoff.guard_calls),name==='rebound'?[1,1]:[0,0]);
    }
  }
  for(const {change,...want} of samples.probes){
    await reset();
    for(const [key,value] of Object.entries(change)){
      if(key==='case')await pick('case/'+value);
      else if(value===null){await p.check('#tb-unknown');await settled();}
      else await fill(key,value);
    }
    const r=await compare();
    assert.deepEqual(r.inputs,{...samples.default,...change});
    for(const [key,value] of Object.entries(want)){
      assert.deepEqual(pair(r,v=>key==='phase2'?v.rows[1].outcome:v.totals[key]),value);
    }
    if('price_fen_gib' in change){
      assert.deepEqual(pair(r,v=>v.rows),pair(normal,v=>v.rows));
      assert.match(await report(),change.price_fen_gib===null?/价格未知/:/0\.00 元\/GiB/);
    }
  }
  for(const {change,expect} of Object.values(workloads)){
    await reset();
    for(const [key,value] of Object.entries(change)){
      if(key==='case')await pick('case/'+value);
      else await fill(key,value);
    }
    const [checks,polls,grants,phase,t,outcome]=expect;
    await pick('phase/'+phase);
    const {queued:q}=await compare();
    assert.equal(q.totals.grants,grants);
    assert.equal(q.rows[phase-1].outcome,outcome);
    assert.equal(q.rows[phase-1].checks.at(-1).at_ms,t);
    assert.deepEqual(await p.locator('.ss-meter b').allTextContents(),[polls+' 次',checks+' 次']);
  }
  await reset();
  await fill('gap_ms',120);await fill('lead_ms',160);
  await sizes();
  assert.equal((await compare()).queued.totals.end_ms,1008);
  for(const [preset,outcome] of [['edge','deadline'],['extra','started'],['space','deadline'],['fast','started']]){
    await pick('preset/'+preset);
    const r=await compare();
    assert.equal(r.queued.rows[1].outcome,outcome);
    if(preset==='fast'){
      assert.deepEqual(pair(r,v=>v.totals.starts),[7,8]);
      assert.equal(r.once.rows[5].outcome,'space');
      assert.deepEqual(r.queued.rows[5].checks.map(c=>[c.at_ms,c.room_kib,c.credit_kib]),
        [[160,0,48],[164,48,48]]);
      assert.match(await report(),/第 6 笔 · 事件重试/);
    }
  }
  await reset();
  for(const [k,bad] of Object.entries({gap_ms:'0',lead_ms:'161',net_kib_ms:'1.9',
    held_kib:'145',root_kib:'-1',price_fen_gib:'0.001'})){
    await p.fill('#tb-'+k,bad);
    await p.waitForSelector('#tb-'+k+'[aria-invalid=true]');
    assert.ok(await p.isDisabled(download));
    assert.equal(await p.locator('.ss-track').count(),0);
    await reset();
  }
  for(const edit of [
    r=>r.inputs.gap_ms=33,
    r=>r.once.rows[0].handoff.group='G1',
    r=>r.queued.rows[1].checks[1].at_ms=47,
    r=>r.queued.rows[1].handoff.visible_ms.reverse(),
    r=>r.queued.rows[2].handoff.guard_calls=0,
    r=>r.queued.rows[5].outcome='started',
    r=>r.queued.rows[6].handoff.tokens.push(1),
    r=>r.queued.totals.copy_nano=0,
    r=>r.queued.work.poll_checks=247,
    r=>r.queued.work.previews=0,
    r=>r.once.work.published_shards=0,
    r=>r.once.totals.final_held_kib=1,
    r=>r.synthetic=false,r=>r.execution_allowed=true,r=>r.resource_lease=true,r=>r.extra={},
  ]){
    await p.route('**/api/lab/token/stream',async route=>{
      const packet=await (await route.fetch()).json();
      edit(packet.result);await route.fulfill({json:packet});
    },{times:1});
    await p.click('.ts-actions [data-do=token-retry]');
    await p.waitForSelector('#token-report [data-do=token-retry]');
    assert.ok(await p.isDisabled(download));
    assert.equal(await p.locator('.ss-track').count(),0);
    await p.click('#token-report [data-do=token-retry]');await settled();
  }
  let release,accepted,returned;
  const hold=new Promise(r=>release=r),start=new Promise(r=>accepted=r),end=new Promise(r=>returned=r);
  await p.route('**/api/lab/token/stream',async route=>{
    const response=await route.fetch();
    accepted();await hold;await route.fulfill({response});returned();
  },{times:1});
  await p.click('[data-value="case/cut"]');await start;
  assert.ok(await p.isDisabled(download));
  await selectScope(p,'alpha');
  release();await end;await p.waitForLoadState('networkidle');
  assert.equal(await p.locator('#token-report,[data-page=token]:visible,'+download).count(),0);
  await selectScope(p,'platform');await p.click('[data-page=token]');await settled();
  await nav('stream');
  assert.deepEqual(await compare(),normal);
  p.off('request',count);
  console.log('PASS two independent timelines, seven cases, 17 boundary probes, 16 rejected reports and scope change');
};
