// The test server uses a private database. No requests are sent to 7316.
'use strict';
const assert=require('node:assert/strict');
const samples=require('./cell-lab/ready-cases.json');
const cap=require('./cell-lab/limit-case.json');

module.exports=async function({p,nav,settled,sizes,kpis,compare,download,selectScope}){
  let posts=0;
  const count=req=>{if(req.url().endsWith('/api/lab/token/ready'))posts++;};
  p.on('request',count);
  const pick=async value=>{
    await p.click(`[data-do=business-option][data-value="${value}"]`);
    await settled();
  };
  const retry='.ts-actions [data-do=token-retry]';
  await nav('ready');
  await sizes();
  const normal=await compare('demo');
  assert.deepEqual(normal.inputs,samples.input.token_ready);
  assert.deepEqual(await kpis(),['4 / 4','G1','8 → 1','4 → 0']);
  const initial=posts;
  for(const [n,expected] of [[1,'多处理 28 片'],[8,'分片数相同'],[16,'少处理 32 片']]){
    await pick('queries/'+n);
    assert.ok((await p.innerText('.tr-outcome')).includes(expected));
  }
  for(const [i,record] of samples.normal.entries()){
    await p.press(`[data-value="tick/${i}"]`,'Enter');
    await p.waitForSelector(`[data-value="tick/${i}"][aria-pressed=true]`);
    assert.ok(await p.locator(`[data-value="tick/${i}"]`).evaluate(el=>el===document.activeElement));
    assert.equal((await kpis())[1],record[4]);
    assert.equal(await p.locator('.tr-lane i.done').count(),i+1);
    assert.ok((await p.innerText('[data-policy=indexed]')).includes(record[5]+' ms'));
  }
  assert.equal(posts,initial,'Checkpoint selection must not rerun the load');
  for(const [name,expected] of Object.entries({...samples.expect,budget:cap.expect})){
    if(name!=='ready')await pick('sample/'+name);
    const r=await compare(name);
    const t=r.actual.totals,last=r.rows[3];
    assert.deepEqual([last.host.filter(Boolean).length,last.visible.filter(Boolean).length,
      last.sequence,last.state,last.indexed?.group??null,last.indexed?.start_ms??null,
      r.first_difference,t.starts,t.readers,t.unread_bytes,t.output],expected);
    assert.equal(r.actual.checks.egress_after_bytes,0);
    const ui=await p.innerText('#token-report');
    assert.ok(ui.includes(t.starts?'启动一次':'未启动'),name);
    if(!t.starts)assert.match(ui,/48 KiB/);
    if(name==='relist')assert.match(ui,/更新 5.*全量 6/);
    if(name==='revoked'||name==='gap')await sizes();
    if(last.state==='mismatch'||name==='gap'||name==='expired')assert.match(ui,/按队列/);
    if(name==='rebound')assert.match(ui,/已到齐仍可能无法读取/);
    if(name==='budget'){
      assert.deepEqual(r.limit,cap.limit);
      assert.match(ui,/49,152 → 49,151 B/);
      assert.match(ui,/临读检查 0 次/);
      await sizes();
    }else assert.equal(r.limit,undefined);
  }
  await p.click('[data-do=business-reset]');await settled();
  await p.fill('#tb-groups','9');
  await p.waitForSelector('#tb-groups[aria-invalid=true]');
  assert.ok(await p.isDisabled(download));
  await p.fill('#tb-groups','4');await settled();
  for(const room of ['35','36']){
    await p.fill('#tb-headroom_kib',room);await settled();
    await pick('tick/0');
    const r=await compare();
    assert.equal(r.rows[0].indexed.group,room==='35'?'G4':'G1');
    assert.deepEqual(r.actual,normal.actual);
  }
  await p.fill('#tb-backup_ms','0');await settled();
  assert.equal((await compare()).rows[0].indexed.group,'G4');
  await p.click('[data-do=business-reset]');await settled();
  const rejectAltered=async edit=>{
    await p.route('**/api/lab/token/ready',async route=>{
      const packet=await (await route.fetch()).json();
      edit(packet.result);await route.fulfill({json:packet});
    },{times:1});
    await p.click(retry);
    await p.waitForSelector('#token-report [data-do=token-retry]');
    assert.ok(await p.isDisabled(download));
    assert.equal(await p.locator('.tr-member').count(),0);
    await p.click('#token-report [data-do=token-retry]');await settled();
  };
  for(const edit of [
    r=>r.rows[3].indexed.online_shards=4,
    r=>r.rows[3].events[0].sequence=8,
    r=>r.rows[3].prepared_shards=0,
    r=>r.rows[2].indexed.start_ms=124,
    r=>r.rows[0].visible.reverse(),
    r=>r.actual.scope[3]='beta',
    r=>r.rows[2].barrier.ready_ms=60,
    r=>r.actual.totals.readers=11,
    r=>r.actual.execution_allowed=true,
    r=>r.resource_lease=true,
    r=>r.limit=cap.limit,
  ])await rejectAltered(edit);
  await pick('sample/budget');
  await rejectAltered(r=>r.limit.guard_calls=1);
  await rejectAltered(r=>r.limit.debited_bytes=0);
  await p.setViewportSize({width:320,height:825});
  await p.selectOption('#tb-sample','stale');await settled();
  const fault=await compare();
  assert.equal(fault.rows[3].barrier.remaining,1);
  assert.match(await p.innerText('.tr-explain'),/拒绝了旧代回执/);
  await p.setViewportSize({width:1440,height:930});
  // Late responses must neither overwrite a newer view nor survive leaving
  // the operator role. Also cover invalidation of a previously verified export.
  for(const leaving of [false,true]){
    let release,accepted,returned;
    const hold=new Promise(r=>release=r),start=new Promise(r=>accepted=r),end=new Promise(r=>returned=r);
    await p.route('**/api/lab/token/ready',async route=>{
      const response=await route.fetch();
      accepted();await hold;await route.fulfill({response});returned();
    },{times:1});
    await p.click('[data-value="sample/relist"]');await start;
    assert.ok(await p.isDisabled(download));
    if(leaving)await selectScope(p,'alpha');
    else await pick('sample/corrupt');
    release();await end;await p.waitForLoadState('networkidle');
    if(leaving){
      assert.equal(await p.locator('#token-report,[data-page=token]:visible,'+download).count(),0);
      await selectScope(p,'platform');await p.click('[data-page=token]');await settled();
      await nav('ready');assert.equal((await compare()).inputs.case,'ready');
    } else assert.match(await p.innerText('.tr-explain'),/末页字节校验失败/);
  }
  await p.evaluate(()=>window.expire());
  await p.waitForSelector('#token-report[data-stale]');
  assert.ok(await p.isDisabled(download));
  await p.click('#token-report [data-do=refresh]');await settled();
  p.off('request',count);
  console.log('PASS four observed instants, 13 readiness cases, indexed work, 13 altered packets, expired and delayed replies');
};
