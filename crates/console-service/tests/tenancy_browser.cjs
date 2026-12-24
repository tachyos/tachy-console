// Invoked by tenancy_http.py --browser with Playwright and Chrome available.
// The file contains a throwaway synthetic key. Keep its contents out of logs.
'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const {chromium} = require('playwright');
const [url, file] = process.argv.slice(2);
const sample = fs.readFileSync(path.resolve(__dirname, '../../../examples/plan-draft.json'), 'utf8');

async function verifyNavigation(page) {
  // Load the existing demo UI from disk, isolating its dashboard APIs from the
  // real cluster. The product links are checked without accessing those ports.
  const ui = path.resolve(__dirname, '../../../ui');
  const entry = page.locator('#tenancy-entry');
  const session = '1111222233334444';
  let mode = 'demo';
  let enabled = false;
  let observed = 'missing';
  const synthetic = {
    ok: true, nodes: [], signals: {}, policies: [], events: [], series: [],
    node_memory: [], services: [], devices: [], models: [], profiles: [], factories: [],
    runs: [], summary: {}, flow: [], demands: [], completions: [], stores: [],
    adapter_contract: {required: [], forbidden: []},
  };
  for (const name of ['index.html', 'styles.css', 'app.js', 'cluster.js', 'tasks.js',
    'common.js', 'analysis.js', 'local.js', 'operations.js', 'history.js', 'factory.js', 'release.js', 'packages.js',
    'token.js', 'token_flow.js', 'token_cost.js', 'token.css',
    'token_business.js', 'token_allocation.js', 'token_billing.js', 'token_business.css',
    'token_gravity.js', 'token_cell.js', 'token_window.js', 'token_scheduling.css', 'token_ready.js', 'token_ready.css',
    'token_stream.js', 'token_stream.css', 'token_batch.js', 'token_batch.css',
    'token_prepare.js', 'token_prepare.css', 'token_prepare_check.js', 'token_decision.js']) {
    await page.route(url + '/' + name, route => name === 'index.html'
      ? route.fulfill({contentType:'text/html', body:fs.readFileSync(path.join(ui,name),'utf8').replace('DEMO_SESSION_KEY',session)})
      : route.fulfill({path: path.join(ui, name)}));
  }
  await page.route(url + '/api/**', route => {
    if (route.request().url() === url + '/api/mode')
      return route.fulfill({json:{mode:'demo'}, headers:{'X-Console-Session':session}});
    const control = {mode, service: 'tachy-console', ok: true, port: 7311, tenant_preview: enabled, control_only: true};
    const asOf = observed === 'missing' ? undefined : Date.now() - (observed === 'stale' ? 61000 : 0);
    return route.fulfill({json: {...synthetic, scope: 'localhost-read-model', as_of: asOf,
      services: [{id: 'console', port: 7311, state: 'ready'}], checks: {console: control}}});
  });
  await page.goto(url + '/index.html');
  await page.waitForFunction(() => typeof window.loadDashboard === 'function' &&
    document.querySelector('#overview-metrics')?.children.length > 0);
  assert.equal(await entry.isVisible(), false);
  assert.ok(!(await page.locator('#overview-metrics').textContent()).includes('undefined'));
  assert.equal(await entry.getAttribute('href'), null);
  enabled = true;
  for (const state of ['missing', 'stale']) {
    observed = state;
    await page.evaluate(() => loadDashboard());
    assert.equal(await entry.isVisible(), false);
    assert.equal(await entry.getAttribute('href'), null);
  }
  observed = 'current';
  mode = 'management';
  await page.evaluate(() => loadDashboard());
  assert.equal(await entry.isVisible(), false);
  assert.equal(await entry.getAttribute('href'), null);
  mode = 'demo';
  await page.evaluate(() => loadDashboard());
  assert.equal(await entry.isVisible(), true);
  assert.equal(await entry.getAttribute('href'), 'http://127.0.0.1:7311/tenancy');
  assert.equal(await entry.getAttribute('rel'), 'noreferrer');
  assert.equal(await page.locator('#toast').textContent(), '');
  if (process.env.CT0_SCREENSHOTS) {
    await entry.scrollIntoViewIfNeeded();
    await page.screenshot({path: path.join(process.env.CT0_SCREENSHOTS, 'console-entry.png')});
  }
  enabled = false;
  await page.evaluate(() => loadDashboard());
  assert.equal(await entry.isVisible(), false);
  assert.equal(await entry.getAttribute('href'), null);
  enabled = true;
  await page.evaluate(() => loadDashboard());
  await entry.evaluate(link => { link.href = '/tenancy'; });
  await entry.click();
  await page.waitForURL(url + '/tenancy');
  assert.equal(await page.locator('#home').getAttribute('href'), 'http://127.0.0.1:7316/');
  assert.equal(await page.evaluate(() => document.referrer), '');
  assert.equal(await page.locator('#home').getAttribute('rel'), 'noreferrer');
}

async function run() {
  const browser = await chromium.launch({channel: 'chrome', headless: true, args: ['--disable-background-networking']});
  try {
    const page = await browser.newPage({viewport: {width: 1366, height: 900}});
    page.setDefaultTimeout(7000);
    const errors = [];
    page.on('pageerror', error => errors.push(error.name));
    page.on('request', request => {
      if (!request.url().startsWith(url + '/')) errors.push('offsite request');
    });
    const choices = page.locator('#choices button');
    const rows = page.locator('#rows');
    const quality = page.locator('#quality-cards');
    async function inspectQuality(tokenVerdict, agentVerdict) {
      await page.click('[data-query="quality"]');
      await quality.locator('article').nth(1).waitFor();
      assert.deepEqual(await quality.locator('h3 + span').allTextContents(), [tokenVerdict, agentVerdict]);
      assert.equal(await rows.textContent(), '');
      assert.ok((await quality.textContent()).includes('GPU 时间'));
      await fits();
    }
    async function rejectStaleQuality(mode) {
      await connect();
      await select(0, 'tenant-a / campus');
      await page.evaluate(async mode => {
        const read = window.fetch;
        window.fetch = async (...args) => {
          if (args[0] !== '/v1/scoped/quality') return read(...args);
          window.fetch = read;
          const result = await (await read(...args)).json();
          const row = result.rows[1];
          if (mode === 'wrong-scope') row.scope.tenant_id = 'tenant-b';
          if (mode === 'inflated') row.qualified_tasks = 1;
          if (mode === 'future') row.observed_at_ms += 900000;
          if (mode === 'expiry') row.valid_until_ms = Date.now() + 250;
          return {ok: true, json: async () => result};
        };
        await show('quality');
        if ((mode === 'expiry') !== (document.querySelectorAll('#quality-cards article').length === 2)) {
          throw new Error('quality response policy failed');
        }
      }, mode);
      await cleared();
    }
    async function connect() {
      await page.locator('#file').setInputFiles(file);
      await choices.nth(2).waitFor();
      assert.equal(await choices.count(), 3);
    }
    async function select(index, title) {
      await choices.nth(index).click();
      await rows.getByText('factory:agent').waitFor();
      assert.equal(await page.textContent('#scope'), title);
      assert.equal(await quality.textContent(), '');
    }
    async function emptyDraft() {
      assert.equal(await page.inputValue('#draft'), '');
      assert.equal(await page.textContent('#result'), '');
    }
    async function cleared() {
      await page.locator('#connect').waitFor();
      await emptyDraft();
      assert.equal(await choices.count(), 0);
      assert.equal(await rows.textContent(), '');
      assert.equal(await page.textContent('#scope'), '');
      assert.equal(await quality.textContent(), '');
    }
    async function fits() {
      assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth));
    }
    await verifyNavigation(page);
    await connect();
    await select(0, 'tenant-a / campus');
    await inspectQuality('合格', '待评');
    if (process.env.CT0_SCREENSHOTS) {
      await page.screenshot({path: path.join(process.env.CT0_SCREENSHOTS, 'console-quality.png'), fullPage: true});
    }
    await page.click('[data-query="providers"]');
    await rows.getByText('provider:campus').waitFor();
    if (process.env.CT0_SCREENSHOTS) {
      await page.screenshot({path: path.join(process.env.CT0_SCREENSHOTS, 'console-desktop.png'), fullPage: true});
    }
    await page.click('#studio summary');
    await page.fill('#draft', sample);
    await page.click('#preview');
    await page.locator('#result').filter({hasText: 'preview:v1'}).waitFor();
    await fits();
    assert.ok(await page.evaluate(() =>
      !document.body.innerHTML.includes(state.token) && !localStorage.length && !sessionStorage.length && !document.cookie
    ));

    // A delayed successful query must never repaint a different tenant.
    await page.evaluate(() => {
      const read = window.fetch;
      window.fetch = async (...args) => {
        window.fetch = read;
        const response = await read(...args);
        const value = await response.json();
        await new Promise(resolve => { window.releasePrevious = resolve; });
        return {ok: true, json: async () => value};
      };
      window.inflight = show('quality');
    });
    await page.waitForFunction(() => !!window.releasePrevious);
    await select(1, 'tenant-a / archive');
    await page.evaluate(async () => { window.releasePrevious(); await window.inflight; });
    await emptyDraft();
    assert.equal(await rows.locator('tr').count(), 2);
    assert.ok(!(await rows.textContent()).includes('provider:campus'));
    assert.equal(await quality.textContent(), '');
    await page.setViewportSize({width: 390, height: 820});
    await inspectQuality('已撤回', '合格');
    if (process.env.CT0_SCREENSHOTS) {
      await page.screenshot({path: path.join(process.env.CT0_SCREENSHOTS, 'console-quality-mobile.png'), fullPage: true});
    }
    await page.click('[data-query="nodes"]');
    await rows.getByText('archive-local').waitFor();
    await fits();
    if (process.env.CT0_SCREENSHOTS) {
      await page.screenshot({path: path.join(process.env.CT0_SCREENSHOTS, 'console-mobile.png'), fullPage: true});
    }
    await select(2, 'tenant-b / campus');
    await inspectQuality('待评', '已撤回');
    await page.click('[data-query="providers"]');
    await rows.getByText('provider:small').waitFor();
    assert.equal(await rows.locator('tr').count(), 1);
    await page.click('#studio summary');
    await page.fill('#draft', sample);

    // Another local client switches scope. Revalidation must clear every view.
    await page.evaluate(async () => {
      const info = await call('session', undefined, state.seq);
      const command = {generation: info.generation, scope_digest: info.scopes[0].scope_digest};
      await call('select', JSON.stringify(command), state.seq);
      await checkSession();
    });
    await cleared();
    await connect();
    await select(0, 'tenant-a / campus');
    await page.click('#disconnect');
    await cleared();
    for (const mode of ['wrong-scope', 'inflated', 'future', 'expiry']) await rejectStaleQuality(mode);
    await connect();
    await select(0, 'tenant-a / campus');
    await page.click('#studio summary');
    await page.fill('#draft', sample);
    await page.locator('#home').evaluate(link => { link.href = '/index.html'; });
    await page.click('#home');
    await page.waitForURL(url + '/index.html');
    assert.equal(await page.evaluate(() => document.referrer), '');
    assert.equal(await page.evaluate(() => localStorage.length + sessionStorage.length), 0);
    await page.goBack();
    await cleared();
    assert.deepEqual(errors, []);
    console.log('PASS Chrome scope switch, delayed responses, quality isolation and expiry, history, disconnect, mobile layout');
  } finally {
    await browser.close();
  }
}
run().catch(error => { console.error(error.name, error.stack.split('\n').filter(line => line.includes('tenancy_browser.cjs'))); process.exitCode = 1; });
