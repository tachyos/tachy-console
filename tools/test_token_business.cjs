// Additional cases for test_token_browser.cjs, sharing the same private browser
// and database. Each comparison includes the real CLI and the JSON download.
'use strict';
const assert=require('node:assert/strict');

module.exports=async ({p,nav,settled,sizes,kpis,read,compare,selectScope,download})=>{
  const control=async (name,value)=>{
    const id='#tb-'+name;
    if (typeof value==='boolean') await p.setChecked(id,value);
    else if (['supply','revision'].includes(name)) await p.selectOption(id,value);
    else await p.fill(id,value);
    await settled();
  };
  const choose=async value=>{
    await p.click(`[data-do=business-option][data-value="${value}"]`);
    await settled();
  };
  const reset=async()=>{
    await p.click('[data-do=business-reset]');
    await settled();
  };
  await nav('allocation');await sizes();
  const a=await compare('demo');
  assert.deepEqual(await kpis(),['¥12.00','¥7.00','¥2.00','¥0.00']);
  assert.equal(a.totals.idle,300);
  await choose('period/shared');await choose('project/alpha');
  assert.equal(await p.locator('.tb-ledger tbody tr').count(),1);
  assert.equal(await p.locator('.tb-ledger td[data-key=甲方]').textContent(),'¥4.00');
  assert.deepEqual(await compare(),a);
  await control('noBeta',true);
  assert.deepEqual(await kpis(),['¥12.00','¥3.00','¥0.00','¥6.00']);
  assert.ok(await p.isDisabled('#tb-beta'));
  const missing=await compare();
  await control('repeat',true);
  const replay=await compare();
  assert.deepEqual(replay.segments,missing.segments);assert.equal(replay.totals.duplicates,1);
  for (const condition of ['unused','cancelled','hole','stale','ready']) {
    await control('supply',condition);
    const proof=await compare();
    assert.deepEqual(proof.totals,replay.totals);
    const original=read(['delivery','four',condition,'passed']).result.requests[0];
    assert.deepEqual(proof.supply,original.attempts[0].supply);
  }
  await reset();await control('rent','0.03');await control('alpha','1');
  const tie=await compare();
  assert.deepEqual(tie.segments.map(s=>s.cost),[1,1,1]);
  assert.equal(tie.totals.alpha,2);
  await control('rent','1000000');await sizes();
  await p.fill('#tb-rent','1000000.01');await p.waitForSelector('#tb-rent[aria-invalid=true]');
  assert.ok(await p.isDisabled(download));
  await reset();
  console.log('PASS shared, idle, missing weights, filters, tie, duplicate and T001 physical consumption');

  await nav('billing');await sizes();
  const first=await compare('demo');
  assert.deepEqual(await kpis(),['¥14.32','¥425.00','待核','待核']);
  assert.deepEqual(first.sales.map(s=>s.plan),['A','B']);
  assert.equal(first.history.length,1);
  await choose('writeMode/additive');
  const extra=await compare();
  assert.equal(extra.quote.total,1632);assert.deepEqual(extra.history,first.history);
  await choose('writeMode/exclusive');
  await control('context','32769');
  assert.equal((await compare()).quote.total,2864);
  await p.check('#tb-batch');await p.waitForSelector('#tb-context[aria-invalid=true]');
  assert.ok(await p.isDisabled(download));
  await control('context','32768');assert.equal((await compare()).quote.total,716);
  await control('batch',false);
  await p.fill('#tb-read','9000001');await p.waitForSelector('#tb-write[aria-invalid=true]');
  assert.ok(await p.isDisabled(download));
  await control('read','8000000');await control('writeRate','5.13');
  await choose('copy/B');
  assert.equal(await p.inputValue('#tb-writeRate'),'5.13');
  assert.equal(await p.inputValue('#tb-hit'),'0.02');
  assert.deepEqual((await compare()).history,first.history);
  await reset();
  await control('input','10002500');assert.equal((await compare()).quote.total,1433);
  await control('input','10000000');
  await control('boundary','29');assert.equal((await compare()).history[0].quoted,1232);
  await control('boundary','31');assert.equal((await compare()).history[0].quoted,2464);
  await control('boundary','30');
  for (const rev of [2,3,4,5]) {
    await choose('revision/'+rev);
    assert.equal(await p.evaluate(()=>document.activeElement.dataset.value),'revision/'+rev);
    const report=await compare(),last=report.history.at(-1);
    assert.equal(report.history.length,rev);
    assert.equal(await p.locator('.tb-ledger tbody tr').count(),rev);
    assert.equal(last.cost,42000);assert.equal(last.estimated,false);
    assert.deepEqual(report.history[0],first.history[0]);
    assert.equal(last.margin,[null,null,null,-40152,-40352,-40352][rev]);
    assert.equal(last.cash,rev===5?1648:null);
  }
  await sizes();
  await control('repeat',true);
  const repeat=await compare();
  assert.equal(repeat.duplicates,1);assert.equal(repeat.history[4].settled,1648);
  await control('commitment','20');
  assert.equal((await compare()).history.at(-1).cash,1800);
  await control('revision','1');
  assert.ok(await p.isDisabled('#tb-repeat'));
  assert.equal(await p.isChecked('#tb-repeat'),false);
  assert.equal(await p.locator('.tb-ledger tbody tr').count(),1);
  const old=await compare();
  assert.equal(old.history[0].cost,42500);
  assert.equal(old.history[0].settled,null);assert.equal(old.history[0].cash,null);
  assert.doesNotMatch(await p.innerText('#token-report'),/16\.48|18\.00|403\.52|420\.00/);
  console.log('PASS exclusive and additive pricing, tier, batch, rounding, old invoices, refund and receipts');

  await selectScope(p,'alpha');
  await p.evaluate(()=>{location.hash='token?view=billing';});
  await p.waitForSelector('#main .empty');
  assert.equal(await p.locator('#tb-boundary,#token-report,.tb-ledger,'+download).count(),0);
  await selectScope(p,'platform');
  const from='factories?kind=token&project=alpha-one&slot=0';
  await p.evaluate(s=>{location.hash=s;},from);
  await p.click('main a[href="#token"]');
  await settled();await nav('billing');
  assert.equal(await p.inputValue('#tb-commitment'),'0');
  await p.click(`main a[href="#${from}"]`);
  await p.waitForFunction(s=>location.hash==='#'+s &&
    document.activeElement.getAttribute('href')==='#token',from);
  await p.evaluate(()=>{location.hash='runs?id=R001';});
  await p.click('main a[href="#token?view=loss"]');await settled('.tf-kpis');
  await p.waitForSelector('main a[href="#runs?id=R001"]');
  console.log('PASS scoped deep links, discarded billing draft, filtered factory return and R001 navigation');
};
