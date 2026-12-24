// Isolated browser checks. Every response is fulfilled in memory; no server or device.
'use strict';
const assert=require('node:assert/strict');
const path=require('node:path');
const fs=require('node:fs/promises');
const {chromium}=require('playwright');
const base=path.resolve(__dirname,'../ui/management');
const names={monitor:'监控中心',scheduling:'调度分析',analytics:'用量分析',gpus:'加速器资源',storage:'存储与网络'};
const end=1780000012345, missing={state:'missing'};
const current=data=>({state:'current',timestamp:end,data});
const past=data=>({state:'historical',timestamp:end,data});

function fixture(populated) {
  const nodes=[],instances=[],hosts=[],engines=[];
  for(let i=1;i<=6;i++) {
    const id='node-'+i, gpu=i<=4;
    nodes.push({id,role:gpu?'nodev':'kvbox',gpu_count:gpu?8:0,gpu_gb:gpu?84:null,
      gpu_model:gpu?'RTX-6000D-Blackwell':null,pool_gib:populated && i===1?64:null});
    if(!populated){hosts.push({id,host:missing,pool:missing,link:missing});continue;}
    const gpus=gpu?Array.from({length:i===2?7:8},(_,index)=>({index,name:'RTX-6000D-Blackwell',
      total_mib:80000,used_mib:index*10000+1000,utilization_pct:index*12,
      temperature_c:index===0?null:40+index})):null;
    const host=current({gpus,ram:{total_bytes:32*2**30,available_bytes:12*2**30}});
    if(i===2) Object.assign(host,{state:'partial',reason:'cards'});
    if(i===3)Object.assign(host,{state:'stale',timestamp:end-62000});
    const link=current({start_ms:end-2000,end_ms:end,rx_bytes:250000000,tx_bytes:125000000,
      rx_errors:0,tx_errors:0,rx_dropped:0,tx_dropped:i===1?1:0,speed_mbps:i===2?null:25000,
      up:i===2?null:i!==4});
    const pool=current({stats:{pool_slots:100,pool_used:i*10,evictions:0,io_failures:i===2?null:false}});
    if (i===2) {
      Object.assign(pool,{state:'partial',reason:'no_pool'});
      Object.assign(pool.data.stats,{pool_slots:0,pool_used:0,io_failures:true});
    }
    hosts.push({id,host,pool,link:i===3?missing:link});
    if(!gpu)continue;
    const instance='unit-'+i;
    instances.push({id:instance,node:id,model:'model-1',tp:8,pp:1,engine:'0',
      allocations:[{node:id,cards:[0,1,2,3,4,5,6,7]}]});
    const metrics={ttft_ms:[25,80,92],tpot_ms:[2,6,7],queue_ms:[500,950,990],output_tokens:240,
      output_tps:120,requests:3,failed:1,waiting:2,running:0,kv_usage:0.5,prefix_hits:6,prefix_queries:10,
      external_queries:0,external_hits:0};
    if(i===2)delete metrics.queue_ms;
    const live=current({instance,node:id,model:'model-1',engine:'0',source:'prometheus',
      start_ms:end-2000+i,end_ms:end+i,metrics,generation:1,cluster:'c',domain:'d'});
    if(i===3)Object.assign(live,{state:'stale',timestamp:end-62000});
    const client={input_tokens:81,qualified_requests:2,request_rate:'inf',max_concurrency:8};
    const bench=past({start_ms:end-2000,end_ms:end,metrics:{output_tokens:240,output_tps:120,requests:3,failed:1,client}});
    const baseline=past({start_ms:end-5000,end_ms:end-3000,metrics:{output_tokens:240,output_tps:120,requests:3,failed:null}});
    const candidate=current({candidate_tokens:i===1?null:64,within_bound:i<=2?null:i===3});
    engines.push({id:instance,connector:missing,candidate,live,offline:missing,bench,baseline});
  }
  const run={id:'task-a',project:'orchard',kind:'token',instance:'unit-1',model:'model-1',state:'succeeded',
    submitted_ms:end-1250,started_ms:end-1000,first_token_ms:end-800,finished_ms:end-500,
    input_tokens:100,output_tokens:85,delivered_tokens:78,qualified_tokens:70};
  const runs=[run,{...run,id:'task-b',project:'bay',output_tokens:40,delivered_tokens:null,qualified_tokens:null},
    {...run,id:'task-c',project:'bay',kind:'agent',instance:null,state:'queued',started_ms:null,
      first_token_ms:null,finished_ms:null,input_tokens:null,output_tokens:null,delivered_tokens:null,qualified_tokens:null}];
  const projects=[{id:'orchard',tenant:'north'},{id:'bay',tenant:'south'}];
  return {now_ms:end+3000,ttl_ms:60000,plan:{instances,nodes,domain:'d',generation:1},
    observations:{hosts,engines,domain:missing},services:populated?[{service:'loom',port:7312,state:'responding'},
      {service:'tachy-infer',port:7315,state:'unavailable'}]:[],
    operations:populated?past({runs,projects,issuer:'operator',revision:3,window_start_ms:end-3600000,observed_at_ms:end}):missing};
}

async function isolate(page,errors) {
  const shell='<!doctype html><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">'+
    '<link rel="stylesheet" href="style.css"><link rel="stylesheet" href="insights.css">'+
    '<div class="frame"><aside></aside><main><div id="page"></div></main></div>';
  await page.route('**/*',async r=>{
    const url=new URL(r.request().url()), file=url.pathname.slice(1);
    if(url.origin==='https://insights.invalid' && r.request().method()==='GET'){
      if(!file)return r.fulfill({body:shell,contentType:'text/html'});
      if(/^(?:style\.css|format\.js|cell_(?:trace|common)\.js|insights(?:_[a-z]+)?\.(?:css|js))$/.test(file)){
        const body=await fs.readFile(path.join(base,file),'utf8');
        return r.fulfill({body:body.replace(/@import[^;]+;/g,''),contentType:file.endsWith('.js')?'text/javascript':'text/css'});
      }
    }
    errors.push('unrequested resource '+file);
    return r.abort();
  });
  await page.goto('https://insights.invalid/');
  await page.evaluate(async()=>{
    const {insights}=await import('./insights.js');
    window.show=(s,fragment)=>{
      const [key,...parts]=fragment.split('/');
      const history=new Map(s.observations.engines.map(e=>[e.id,[e.live.data].filter(Boolean)]));
      const html=insights[key](s,parts.join('/'),history);
      document.querySelector('#page').innerHTML=html;
      document.querySelector('#page').dataset.route=fragment;
    };
    window.addEventListener('hashchange',()=>window.show(window.input,location.hash.slice(1)));
  });
}

async function main(){
  const browser=await chromium.launch({channel:'chrome',headless:true});
  try {
    const page=await browser.newPage({viewport:{width:1440,height:920},serviceWorkers:'block'});
    page.setDefaultTimeout(4500);
    const errors=[];
    page.on('pageerror',error=>errors.push(error.message));
    await isolate(page,errors);
    const render=async (s,route)=>{
      await page.evaluate(([s,key])=>{
        window.input=s;
        window.history.replaceState(null,'','#'+key);
        window.show(s,key);
      },[s,route]);
      assert.equal(await page.innerText('h1'),names[route.split('/')[0]]);
    };
    const check=async width=>{
      const result=await page.evaluate(()=>{
        const root=document.documentElement;
        return {overflow:root.scrollWidth-root.clientWidth,
          bad:/undefined|NaN|Invalid Date|Infinity|\[object Object\]/.test(document.querySelector('main').innerText),
          unsafe:document.querySelectorAll('main [style],main [onclick],main [onchange],main a:not([href^="#"])').length};
      });
      assert.deepEqual(result,{overflow:0,bad:false,unsafe:0},width+': '+JSON.stringify(result));
    };
    const text=()=>page.innerText('#page');
    const click=async route=>{
      await page.locator('a[href="#'+route+'"]').first().click();
      await page.waitForSelector('[data-route="'+route+'"]');
    };
    const pick=async route=>{
      await page.selectOption('#insight-choice',route);
      await page.waitForSelector('[data-route="'+route+'"]');
    };
    const empty=fixture(false), full=fixture(true);
    for(const [name,s] of [['empty',empty],['measured',full]]) {
      for(const width of [1440,1050,768,390,320]) {
        await page.setViewportSize({width,height:900});
        for(const key of Object.keys(names)) {
          await render(s,key);
          await check(width);
          if(process.env.INSIGHT_SCREENS && [390,1440].includes(width))
            await page.screenshot({fullPage:true,path:path.join(process.env.INSIGHT_SCREENS,name+'-'+key+'-'+width+'.png')});
        }
      }
    }
    await render(full,'monitor');
    assert.equal(await page.locator('.ix-pulse').count(),3);
    await click('monitor/gap');
    assert.doesNotMatch(await text(),/有错误或丢包/);
    await click('monitor/attention');
    assert.match(await text(),/有错误或丢包/);
    assert.match(await text(),/未启用池\s*有 I\/O 失败记录/);
    assert.match(await text(),/候选上限未知/);
    assert.match(await text(),/回调边界待核验/);
    assert.match(await text(),/超过上限/);
    assert.match(await text(),/末帧链路断开/);
    assert.equal(await page.locator('tr:has-text("node-2"):has-text("末帧链路断开")').count(),0);
    await render(full,'scheduling');
    assert.match(await text(),/950 ms/);
    assert.match(await text(),/250 ms/);
    assert.match(await text(),/历史运营快照/);
    assert.match(await text(),/发布方 operator · 修订 3/);
    await click('scheduling/unit-1/99');
    assert.match(await text(),/990 ms/);
    await pick('scheduling/unit-2/99');
    assert.equal(await page.locator('.metric strong').first().innerText(),'—');
    await render(full,'analytics');
    await click('analytics/token');
    assert.deepEqual(await page.locator('.metric strong').allInnerTexts(),['200','125','—','—']);
    await pick('analytics/token/orchard/north');
    assert.deepEqual(await page.locator('.metric strong').allInnerTexts(),['100','85','78','70']);
    await click('analytics/agent/orchard/north');
    assert.match(await text(),/该范围内没有提交记录/);
    await render(full,'analytics/token/orchard/south');
    assert.match(await text(),/项目归属已变化/);
    assert.equal(await page.locator('.metric strong').count(),0);
    await render(full,'analytics/token/prior-project');
    assert.match(await text(),/没有所选项目/);
    assert.doesNotMatch(await text(),/orchard|north/);
    await click('analytics/bench');
    assert.match(await text(),/50%/);
    await click('analytics/baseline');
    assert.doesNotMatch(await text(),/50%/);
    await render(full,'gpus');
    assert.equal(await page.locator('.ix-card').count(),32);
    assert.equal(await page.locator('.ix-absent').count(),9);
    await click('gpus/node-1/2/memory');
    assert.ok((await text()).includes('21,000 / 80,000 MiB'));
    await click('gpus/node-1/2/temperature');
    assert.match(await page.locator('.ix-card[aria-current]').innerText(),/42 °C/);
    await pick('gpus/node-3/0/temperature');
    assert.doesNotMatch(await page.locator('.ix-facts').innerText(),/80,000 MiB/);
    await render(full,'storage');
    await pick('storage/node-1');
    assert.deepEqual(await page.locator('.ix-scale b').allInnerTexts(),['1,000','500']);
    assert.match(await text(),/超总量/);
    await pick('storage/node-2');
    assert.match(await text(),/末帧状态未知/);
    assert.doesNotMatch(await text(),/末帧断开\s*1/);
    const stale=structuredClone(full);
    stale.operations.state='rejected';
    for(const e of stale.observations.engines)e.live.state='stale';
    await render(stale,'monitor');
    assert.equal(await page.locator('.ix-pulse').count(),0);
    await render(stale,'analytics/all');
    assert.doesNotMatch(await text(),/orchard|north|operator/);
    for (const key of ['gpus/node-1/42/memory','storage/old-host','scheduling/old-engine/95']) {
      await render(full,key);
      assert.match(await text(),/本代清单/);
      assert.equal(await page.locator('.metric strong').count(),0);
    }
    assert.deepEqual(errors,[]);
    console.log('D2 OK: 5 management views × 5 widths × empty/measured, filters, timing, project totals, GPU slots, NIC deltas, stale removal');
  } finally { await browser.close(); }
}

main().catch(error=>{console.error(error);process.exitCode=1;});
