// Exercise only the disposable test gateway inherited from test_token_browser.
'use strict';
const assert = require('node:assert/strict');
const cells=require('./cell-lab/cell-cases.json');
const faults=require('./cell-lab/read-cases.json');
const gravity=require('./cell-lab/gravity-cases.json');
const trace=require('./cell-lab/window-cases.json');

module.exports=async function({p,nav,settled,sizes,kpis,compare,download}) {
  const select=async(key,value)=>{
    await p.click(`[data-do=business-option][data-value="${key}/${value}"]`);
    await settled();
  };
  const mutate=async(path,change,trigger)=>{
    await p.route('**/api/lab/token/'+path,async route=>{
      const packet=await (await route.fetch()).json();
      change(packet.result);
      await route.fulfill({json:packet});
    },{times:1});
    await trigger();
    await p.waitForSelector('#token-report [data-do=token-retry]');
    assert.ok(await p.isDisabled(download));
    await p.click('#token-report [data-do=token-retry]');
    await settled();
  };
  await nav('gravity');
  await sizes();
  const report=await compare();
  assert.deepEqual(await kpis(),['80 ms','100 ms','0 ms','24 KiB']);
  assert.equal(await p.locator('.ts-row').count(),6);
  for(const row of report.rows) {
    assert.deepEqual(gravity.columns.map(k=>row[k]),gravity.default[row.policy]);
    const choice=p.locator(`[data-value="strategy/${row.policy}"]`);
    await choice.press('Enter');
    assert.equal(await choice.getAttribute('aria-pressed'),'true');
    assert.ok(await choice.evaluate(el=>el===document.activeElement));
    assert.ok((await p.innerText('.ts-detail')).includes(row.copy_kib+' KiB'));
  }
  await select('preset','cold');
  assert.equal((await compare()).rows[5].extra_ms,20);
  await select('preset','close');
  assert.equal((await compare()).rows[5].group,'G2');
  await select('preset','busy');
  assert.equal((await compare()).rows[2].reason,'protected');
  await p.fill('#tb-busy_kib','16');await settled();
  assert.equal((await compare()).rows[2].preload,true);
  await p.fill('#tb-rate_kib_ms','0');
  assert.equal(await p.getAttribute('#tb-rate_kib_ms','aria-invalid'),'true');
  assert.ok(await p.isDisabled(download));
  await p.fill('#tb-rate_kib_ms','2');await settled();
  await select('resident_ranks','4');
  assert.equal((await compare()).rows[5].copy_kib,0);
  await p.uncheck('#tb-fresh');await settled();
  assert.equal((await compare()).rows[5].extra_ms,null);
  assert.match(await p.innerText('.ts-detail'),/过期/);
  await mutate('gravity',r=>r.rows[2].visible_ms[3]++,
    ()=>p.check('#tb-fresh'));
  await mutate('gravity',r=>r.rows[5].evaluated=9,
    ()=>p.click('[data-do=business-reset]'));
  await p.setViewportSize({width:320,height:800});

  await p.fill('#tb-slot_ms','30');await settled();
  assert.equal((await compare()).inputs.slot_ms,30);
  await p.setViewportSize({width:1440,height:930});
  await nav('window');await sizes();
  const initial=await compare('demo');
  assert.deepEqual(initial.rows.map(r=>trace.columns.map(key=>r[key])),trace.default);
  assert.deepEqual(await kpis(),['4 / 8','1,500','1,000','96 KiB']);
  assert.equal(await p.locator('.tw-row').count(),8);
  const phase4=p.locator('[data-value="phase/4"]');
  await phase4.press('Enter');
  assert.ok(await phase4.evaluate(el=>el===document.activeElement));
  assert.equal(await phase4.getAttribute('aria-pressed'),'true');
  assert.match(await p.innerText('.tw-balances'),/32 KiB/);
  for(const [key,index] of [['exact',1],['full',3],['budget',6],['cancel',9]]){
    await select('preset',key);
    if(key==='budget'){
      const solo=await compare();
      assert.equal(solo.inputs.cancel_first,false);
      assert.deepEqual(solo.rows.map(r=>r.outcome),['admitted',...Array(7).fill('budget')]);
      assert.equal(solo.totals.cancelled,0);
      await p.check('#tb-cancel_first');await settled();
    }
    const t=await compare();
    assert.deepEqual(t.inputs,{...trace.input.token_window,...trace.edits[index][0]});
    assert.deepEqual(trace.totals.map(k=>t.totals[k]),trace.edits[index][1]);
    if(key==='full'){
      assert.equal(t.rows[3].outcome,'space');
      assert.equal(t.rows[3].credit_kib,48);
      assert.match(await p.innerText('.ts-why'),/在途空间不足/);
    }
  }
  await p.fill('#tb-protect_kib_ms','3');
  await p.waitForSelector('#tb-protect_kib_ms[aria-invalid=true]');
  assert.ok(await p.isDisabled(download));
  await p.fill('#tb-protect_kib_ms','2');await settled();
  assert.equal((await compare()).totals.grants,0);
  await p.uncheck('#tb-fresh');await settled();
  assert.ok((await compare()).rows.every(r=>r.outcome==='stale'));
  await mutate('window',r=>r.rows[1].budget_kib++,()=>p.click('[data-value="preset/cancel"]'));
  await mutate('window',r=>r.totals.rate_fit=false,()=>p.click('[data-value="preset/full"]'));
  await mutate('window',r=>r.rows[3].outcome='admitted',()=>p.click('[data-value="preset/full"]'));
  await p.setViewportSize({width:320,height:770});
  await select('preset','exact');
  await select('phase','3');
  assert.equal((await compare()).rows[2].group,'G2');
  await p.setViewportSize({width:1440,height:930});
  console.log('PASS eight arrivals, four quick comparisons, mobile, missing authority for prefetch and three inconsistent window reports');
  await nav('cell');await sizes();
  for(const [scenario,expected] of Object.entries({...cells.expect,...faults.expect})){
    if(scenario!=='ready') await select('sample',scenario);
    const r=await compare();
    assert.equal(r.case,scenario);
    assert.deepEqual(cells.columns.map(k=>r.totals[k]),expected,scenario);
    assert.equal(await p.locator('.ts-member').count(),4);
    const texts=await kpis();
    assert.equal(texts[1],r.totals.starts?'100 ms':'未启动');
    assert.equal(texts[3],r.totals.pending_devices+' / 32');
    if(scenario==='unmetered')assert.match(await p.innerText('.ts-pair'),/待核/);
    if(scenario==='corrupt'){
      assert.match(await p.innerText('.ts-callout'),/1 个字节/);
      assert.match(await p.locator('.ts-member').last().innerText(),/校验失败/);
    }
    if(scenario==='rebound'){
      assert.match(await p.innerText('.ts-callout'),/登记代次从 2 变为 3/);
      assert.match(await p.locator('.ts-member').last().innerText(),/100 ms/);
      assert.equal(await p.locator('.ts-member').last().locator('.ts-rebound').count(),1);
      assert.match(await p.innerText('.ts-member-key'),/末页临读失效/);
      assert.match(await p.innerText('.ts-stats'),/4 \/ 4 片曾可见/);
      assert.ok((await p.locator('.ts-member .ts-bytes').allInnerTexts()).every(t=>t.includes('0 读者')));
    }
  }
  await mutate('cell',r=>r.totals.first_difference='stale_registration',()=>p.click('[data-value="sample/corrupt"]'));
  await mutate('cell',r=>r.totals.first_difference='no_consumer',()=>p.click('[data-value="sample/rebound"]'));
  await select('sample','unmetered');
  await mutate('cell',r=>r.totals.prefill=0,()=>p.click('.ts-actions [data-do=token-retry]'));
  await mutate('cell',r=>r.scope[4]='beta-one',()=>p.click('[data-value="sample/ready"]'));
  await mutate('cell',r=>r.members[3].released=true,()=>p.click('[data-value="sample/lost_member"]'));
  await mutate('cell',r=>r.checks.held_at_cancel=false,()=>p.click('[data-value="sample/cancelled"]'));
  await p.setViewportSize({width:390,height:812});
  await p.selectOption('#tb-sample','rebound');await settled();
  assert.equal((await compare()).totals.readers,0);
  await p.selectOption('#tb-sample','ready');await settled();
  assert.deepEqual((await compare()).reference_output,[87,131,218]);
  await p.selectOption('#tb-sample','late_reader');await settled();
  assert.equal((await compare()).checks.held_at_110,true);
  await p.setViewportSize({width:1440,height:930});
  await p.evaluate(()=>window.expire());
  await p.waitForSelector('#token-report[data-stale]');
  assert.ok(await p.isDisabled(download));
  await p.click('#token-report [data-do=refresh]');await settled();
  await p.click('.ts-actions [data-do=token-retry]');await settled();
  assert.equal((await compare()).case,'late_reader');
  console.log('PASS six strategies, source age, traffic margin, 13 four-process cases, narrow controls and eight altered reports');
};
