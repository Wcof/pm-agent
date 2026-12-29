import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { createRequire } from 'node:module';
import { execFileSync, spawn } from 'node:child_process';
import { once } from 'node:events';
import { createInterface } from 'node:readline';
import { catalog, digest, discover } from '../src/canvas/catalog.mjs';
import { registeredBrowserChecks, runBrowserVerification } from '../.agents/skills/pm-studio/scripts/verify-browser.mjs';
import { deduplicateFragmentIds, stripRuntimeAttributes } from '../src/canvas/source.mjs';
import { repo, setup, tmp } from './canvas-fixture.mjs';

// ---------------------------------------------------------------------------
// v3 真实 Chrome E2E（复核补强）
// ---------------------------------------------------------------------------
async function startCanvasUi(t, root) {
  const proc = spawn(process.execPath, [path.join(repo, 'src/canvas/server.mjs'), '--root', root, '--no-open', '--', 'rooms']);
  t.after(() => proc.kill());
  const [line] = await once(createInterface({ input: proc.stdout }), 'line');
  const { canvas, preview } = JSON.parse(line);
  const { chromium } = createRequire(import.meta.url)(process.env.PM_STUDIO_PLAYWRIGHT || 'playwright');
  const browser = await chromium.launch({ channel: process.env.PM_STUDIO_BROWSER || 'chromium' });
  t.after(() => browser.close());
  const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
  await page.goto(canvas);
  await page.waitForTimeout(500);
  return { proc, canvas, preview, browser, page };
}
async function waitPageFrame(page, substr) {
  for (let i = 0; i < 60; i++) {
    const f = page.frames().find((item) => item.url().includes(substr));
    if (f) return f;
    await page.waitForTimeout(200);
  }
  throw new Error('frame not found: ' + substr);
}
const frameNorm = async (fr, sel) =>
  fr.locator(sel).first().evaluate((el) => {
    const r = el.getBoundingClientRect();
    return [(r.left + r.width / 2) / innerWidth, (r.top + r.height / 2) / innerHeight];
  });
async function clickInFrame(page, fr, sel) {
  const box = await page.locator('iframe:visible').first().boundingBox();
  const n = await frameNorm(fr, sel);
  await page.mouse.click(box.x + n[0] * box.width, box.y + n[1] * box.height);
  await page.waitForTimeout(350);
}

test('v3 E2E: ⌘C/⌘V same-page and cross-page paste stay editable and deletable', { timeout: 120000 }, async (t) => {
  const dir = setup(t);
  fs.writeFileSync(
    path.join(dir, 'rooms/other.html'),
    '<!doctype html><html><head><meta charset="utf-8"><title>另一个页面</title></head><body><h1 class="app-name">另一个页面</h1></body></html>',
  );
  const { canvas, page } = await startCanvasUi(t, dir);
  await page.locator('.board').first().dblclick();
  await page.waitForTimeout(800);
  let fr = page.frames().find((f) => f.url().includes('index.html'));
  await clickInFrame(page, fr, '.app-name');
  await page.keyboard.press('Control+c');
  await page.waitForTimeout(250);
  await page.keyboard.press('Control+v');
  await page.waitForTimeout(900);
  fr = await waitPageFrame(page, 'index.html');
  const src = () => fs.readFileSync(path.join(dir, 'rooms/index.html'), 'utf8');
  assert.equal((src().match(/class="app-name"/g) || []).length, 2, 'same-page paste adds one copy');
  assert.ok(src().includes('translate:16px 16px'), 'same-page paste offsets by 16px');
  assert.ok(!/data-pm-source|data-pm-text|data-pm-template/.test(src()), 'pasted html strips runtime attributes');
  // 粘贴后继续编辑与删除（粘贴会选中新元素并打开属性面板）
  await page.waitForTimeout(500);
  const textarea = page.getByLabel('文字内容');
  if (await textarea.count()) {
    await textarea.fill('粘贴后改字');
    await page.waitForTimeout(800);
    await waitPageFrame(page, 'index.html');
    assert.ok(src().includes('粘贴后改字'));
    await page.keyboard.press('Delete');
    await page.waitForTimeout(800);
    await waitPageFrame(page, 'index.html');
  }
  assert.equal((src().match(/class="app-name"/g) || []).length >= 1, true);
  // 跨页：在 index 复制后再切回全部画板列表，进入 other.html 粘贴
  await clickInFrame(page, await waitPageFrame(page, 'index.html'), '.app-name');
  await page.keyboard.press('Control+c'); await page.waitForTimeout(200);
  await page.locator('#back-to-boards').click();
  await page.locator('.layer-board').filter({ hasText: '另一个页面' }).first().dblclick();
  await page.waitForTimeout(800);
  const other = page.frames().find((f) => f.url().includes('other.html'));
  await other.evaluate(() => window.dispatchEvent(new KeyboardEvent('keydown', { key: 'v', code: 'KeyV', ctrlKey: true, bubbles: true })));
  await page.waitForTimeout(900);
  const osrc = fs.readFileSync(path.join(dir, 'rooms/other.html'), 'utf8');
  assert.equal((osrc.match(/class="app-name"/g) || []).length, 2, 'cross-page paste copies subtree');
  assert.ok(!/data-pm-source|data-pm-text/.test(osrc));
});

test('v3 E2E: 0-token flow — quick text, distribution, group/ungroup, token var -> editToken recolors', { timeout: 150000 }, async (t) => {
  const dir = setup(t);
  const { canvas, page } = await startCanvasUi(t, dir);
  await page.locator('.board').first().dblclick(); await page.waitForTimeout(800);
  let fr = page.frames().find((f) => f.url().includes('index.html'));
  // 快捷元件 文字
  await page.click('#quick'); await page.waitForTimeout(200);
  await page.locator('.quick-card').filter({ hasText: '文字' }).click(); await page.waitForTimeout(800);
  let html = fs.readFileSync(path.join(dir, 'rooms/index.html'), 'utf8');
  assert.match(html, /<p data-pm-added="1" style="margin:0;/);
  // 让保存后的新 iframe 文档加载完成（新插的 p 出现在 DOM）再选。
  fr = await waitPageFrame(page, 'index.html');
  await fr.locator('[data-pm-added]').first().waitFor({ timeout: 5000 });
  await page.waitForTimeout(200);
  // 3 个元素多选 + 水平分布 + 成组
  await page.keyboard.down('Shift');
  await clickInFrame(page, fr, '.app-name'); await clickInFrame(page, fr, '#avatar'); await clickInFrame(page, fr, '#identity');
  await page.keyboard.up('Shift'); await page.waitForTimeout(400);
  assert.ok(await page.getByRole('button', { name: '水平分布' }).count());
  await page.getByRole('button', { name: '水平分布' }).click(); await page.waitForTimeout(700);
  html = fs.readFileSync(path.join(dir, 'rooms/index.html'), 'utf8');
  assert.ok(html.includes('translate:'), 'distribution writes translate styles');
  await page.waitForTimeout(1200);
  await page.keyboard.down('Shift');
  fr = await waitPageFrame(page, 'index.html');
  await clickInFrame(page, fr, '.app-name'); await clickInFrame(page, fr, '#avatar'); await clickInFrame(page, fr, '#identity');
  await page.keyboard.up('Shift'); await page.waitForTimeout(300);
  await page.getByRole('button', { name: '成组', exact: true }).click(); await page.waitForTimeout(1200);
  html = fs.readFileSync(path.join(dir, 'rooms/index.html'), 'utf8');
  assert.ok(html.includes('data-pm-group="1"') && html.includes('pm-group'));
  // 通过源码偏移选中刚生成的分组容器，出现解组按钮并点击
  fr = await waitPageFrame(page, 'index.html');
  const groupOffset = await fr.evaluate(() => {
    const el = document.querySelector('[data-pm-group]');
    return el ? Number(el.dataset.pmSource) : null;
  });
  assert.ok(Number.isInteger(groupOffset));
  await page.evaluate((offset) => [...document.querySelectorAll('iframe')].find((f) => f.getClientRects().length > 0).contentWindow.postMessage({ type: 'select', offset }, '*'), groupOffset);
  await page.waitForTimeout(500);
  const ungroupBtn = page.getByRole('button', { name: '解组', exact: true });
  assert.ok(await ungroupBtn.count(), 'ungroup button exposed for selected group');
  await ungroupBtn.click(); await page.waitForTimeout(700);
  html = fs.readFileSync(path.join(dir, 'rooms/index.html'), 'utf8');
  assert.ok(!html.includes('data-pm-group="1"'));
  // Token 色块：绑定 --brand 到文字色，然后 AI editToken 联动变色
  fr = await waitPageFrame(page, 'index.html');
  await clickInFrame(page, fr, '.app-name'); await page.waitForTimeout(200);
  assert.ok(await page.locator('.token-swatch').count());
  await page.locator('.token-swatch').filter({ hasText: '--brand' }).first().click(); await page.waitForTimeout(700);
  html = fs.readFileSync(path.join(dir, 'rooms/index.html'), 'utf8');
  assert.ok(html.includes('var(--brand)'), 'token swatch writes var(--token)');
  const { openProject: openProjectForToken } = await import('../src/canvas/project.mjs');
  const proj = openProjectForToken(dir, 'rooms');
  const snap = proj.snapshot();
  const token = snap.tokens.find((x) => x.name === '--brand' && x.category === 'color');
  assert.ok(token);
  proj.save({ ...snap, action: 'editToken', file: token.file, offset: token.offset, value: '#123456', hash: snap.hashes[token.file] });
  // 等画布轮询刷新后读计算色
  let color = '';
  for (let i = 0; i < 40; i++) {
    const f = page.frames().find((x) => x.url().includes('index.html'));
    if (f) color = await f.locator('.app-name').evaluate((el) => getComputedStyle(el).color).catch(() => '');
    if (color === 'rgb(18, 52, 86)') break;
    await page.waitForTimeout(250);
  }
  assert.equal(color, 'rgb(18, 52, 86)', 'computed color follows editToken: ' + color);
});

test('v3 E2E: overview z>=0.45 inline element editing and Esc back to board arrangement', { timeout: 90000 }, async (t) => {
  const dir = setup(t);
  const { page } = await startCanvasUi(t, dir);
  await page.locator('.board').first().locator('.label').click(); await page.waitForTimeout(200);
  for (let i = 0; i < 20; i++) {
    const z = parseInt((await page.locator('#zoom').innerText()).replace('%', ''), 10);
    if (z >= 45) break;
    await page.click('#plus'); await page.waitForTimeout(100);
  }
  const z = parseInt((await page.locator('#zoom').innerText()).replace('%', ''), 10);
  assert.ok(z >= 45, 'zoom at least 45%: ' + z);
  // 把放大后的画板平移到 stage 可见区域（空格拖动）。
  await page.keyboard.down('Space');
  await page.mouse.move(900, 500); await page.mouse.down();
  await page.mouse.move(1400, 800, { steps: 8 }); await page.mouse.up();
  await page.keyboard.up('Space'); await page.waitForTimeout(300);
  await page.locator('.board').first().locator('.label').click(); await page.waitForTimeout(300);
  const fr = page.frames().find((f) => f.url().includes('index.html'));
  const box = await page.locator('iframe:visible').first().boundingBox();
  const n = await frameNorm(fr, '.app-name');
  const px = box.x + n[0] * box.width, py = box.y + n[1] * box.height;
  await page.mouse.click(px, py); await page.waitForTimeout(500);
  assert.ok((await page.locator('aside').innerText()).includes('编辑元素'), 'overview inline opens element inspector');
  const textarea = page.getByLabel('文字内容');
  if (await textarea.count()) {
    await textarea.fill('总览直编标题');
    await page.waitForTimeout(800);
    assert.ok(fs.readFileSync(path.join(dir, 'rooms/index.html'), 'utf8').includes('总览直编标题'));
  }
  await page.evaluate(() => document.activeElement?.blur());
  await page.keyboard.press('Escape'); await page.waitForTimeout(200);
  assert.ok(await page.locator('aside').isHidden());
  assert.equal(await page.locator('#stage').getAttribute('data-mode'), 'pick');
});

test('Figma interaction fix: floating left sidebar context switch, direct drag at fit zoom (<45%), Backspace element & board delete', { timeout: 120000 }, async (t) => {
  const dir = setup(t);
  const file = path.join(dir, 'rooms/index.html');
  const { canvas, page } = await startCanvasUi(t, dir);
  // 1. 不存在《编辑当前画板》按钮，默认即为 pick 直编模式；左侧悬浮窗默认可见且在全局态展示画板名称
  assert.equal(await page.locator('#home-edit').count(), 0);
  assert.equal(await page.getByText('编辑当前画板').count(), 0);
  assert.equal(await page.locator('#stage').getAttribute('data-mode'), 'pick');
  assert.ok(await page.locator('#layers').isVisible());
  assert.ok(await page.locator('#boards-head').isVisible());
  assert.ok(await page.locator('#layer-groups').isVisible());
  assert.ok(await page.locator('#element-dock').isHidden());
  const layerStyle = await page.locator('#layers').evaluate((el) => {
    const cs = getComputedStyle(el);
    return { left: cs.left, radius: cs.borderTopLeftRadius };
  });
  assert.equal(layerStyle.left, '12px');
  assert.equal(layerStyle.radius, '12px');

  // 2. 在 4 画板总览默认 Fit 缩放（<45%）下，无需点选画板或进单页，直接拖拽画板内元素即可移位保存
  const z = parseInt((await page.locator('#zoom').innerText()).replace('%', ''), 10);
  assert.ok(z < 45, '4-board fit zoom is under 45%: ' + z);
  let fr = await waitPageFrame(page, 'state=schedule');
  await fr.locator('.app-name').waitFor();
  const boardBox = await page.locator('.board[data-id="index.html?state=schedule"] iframe').boundingBox();
  const norm = await frameNorm(fr, '.app-name');
  const startX = boardBox.x + norm[0] * boardBox.width;
  const startY = boardBox.y + norm[1] * boardBox.height;
  const directDragSaved = page.waitForResponse((r) => r.url() === canvas + 'save');
  await page.mouse.move(startX, startY);
  await page.mouse.down();
  await page.mouse.move(startX + 24, startY + 12, { steps: 6 });
  await page.mouse.up();
  assert.ok((await directDragSaved).ok());
  assert.match(fs.readFileSync(file, 'utf8'), /class="app-name" style="translate:/);

  // 聚焦到画板内元素后，左侧悬浮窗自动切换为该画板内的元素树
  await page.locator('#element-dock').waitFor({ state: 'visible' });
  assert.ok(await page.locator('#boards-head').isHidden());
  assert.equal(await page.locator('#focused-board-title').innerText(), '会议室日程');
  await page.locator('#element-layers .layer-row').first().waitFor();

  // 3. 在全局画布态选中元素（包括从左侧图层树点击元素后焦点在外层 button 上），按 Backspace 直接删除元素
  fr = await waitPageFrame(page, 'state=schedule');
  await fr.locator('#today').waitFor();
  await page.locator('#element-layers .layer-row').filter({ hasText: '今天' }).first().click();
  await page.locator('aside').waitFor({ state: 'visible' });
  const delElemSaved = page.waitForResponse((r) => r.url() === canvas + 'save');
  await page.keyboard.press('Backspace');
  assert.ok((await delElemSaved).ok());
  assert.ok(!fs.readFileSync(file, 'utf8').includes('id="today"'), 'Backspace deleted element in overview');

  // 4. 点击「← 画板」返回全局画板名称列表；点击画板标题聚焦画板后按 Backspace 删除该状态画板，且可 Undo 恢复
  await page.locator('#back-to-boards').click();
  assert.ok(await page.locator('#boards-head').isVisible());
  assert.ok(await page.locator('#element-dock').isHidden());
  assert.equal(await page.locator('.board').count(), 4);
  await page.locator('.board[data-id="index.html?state=records"] .label').click();
  assert.ok(await page.locator('#element-dock').isVisible());
  assert.equal(await page.locator('#focused-board-title').innerText(), '管理记录');
  const delBoardSaved = page.waitForResponse((r) => r.url() === canvas + 'save');
  await page.keyboard.press('Backspace');
  assert.ok((await delBoardSaved).ok());
  await page.waitForFunction(() => document.querySelectorAll('.board').length === 3);
  assert.equal(await page.locator('#boards-head').isVisible(), true);
  assert.equal(await page.locator('#layer-count').innerText(), '3 块');
  const undoBoardSaved = page.waitForResponse((r) => r.url() === canvas + 'save');
  await page.locator('#undo').click();
  assert.ok((await undoBoardSaved).ok());
  await page.waitForFunction(() => document.querySelectorAll('.board').length === 4);

  // 5. 直接在全局画板 iframe 内点击元素后（焦点在 iframe 内）按 Backspace 同样立即删除
  fr = await waitPageFrame(page, 'state=schedule');
  await fr.locator('#create').waitFor();
  const createNorm = await frameNorm(fr, '#create');
  const scheduleBox = await page.locator('.board[data-id="index.html?state=schedule"] iframe').boundingBox();
  await page.mouse.click(scheduleBox.x + createNorm[0] * scheduleBox.width, scheduleBox.y + createNorm[1] * scheduleBox.height);
  await page.locator('aside').waitFor({ state: 'visible' });
  const delInIframeSaved = page.waitForResponse((r) => r.url() === canvas + 'save');
  await page.keyboard.press('Backspace');
  assert.ok((await delInIframeSaved).ok());
  assert.ok(!fs.readFileSync(file, 'utf8').includes('id="create"'), 'Backspace inside iframe deleted #create');
});

test('v3 E2E: ⌘I request → claim → batch → review bar whole-round rollback', { timeout: 150000 }, async (t) => {
  const dir = setup(t);
  const { canvas, page } = await startCanvasUi(t, dir);
  await page.locator('.board').first().dblclick(); await page.waitForTimeout(800);
  let fr = page.frames().find((f) => f.url().includes('index.html'));
  await clickInFrame(page, fr, '.app-name');
  await page.keyboard.press('Control+i'); await page.waitForTimeout(200);
  assert.equal(await page.locator('#selection-bubble-form').isVisible(), true, 'v4.9：⌘I 原地展开选区气泡');
  await page.locator('#selection-bubble-input').fill('把标题改短'); await page.waitForTimeout(100);
  const waitReq = page.waitForResponse((r) => r.url() === canvas + 'request');
  await page.locator('#selection-bubble-dispatch').click();
  const reqRes = await waitReq; assert.ok(reqRes.ok());
  await page.waitForTimeout(500);
  assert.ok(await page.locator('#request-dock').isVisible());
  assert.ok(await page.getByRole('button', { name: '复制指令' }).count());
  const state = await (await fetch(canvas + 'state')).json();
  assert.equal(state.requests.length, 1);
  const req = state.requests[0];
  assert.equal(req.status, 'pending');
  assert.ok(Buffer.byteLength(req.snippet || '') <= 4096 && req.snippet.includes('<span'), 'snippet has cleaned real html');
  assert.ok(!req.snippet.includes('data-pm-source'));
  const bin = process.env.PM_STUDIO_BIN || path.join(repo, 'target/debug/pm-studio');
  const call = (tool, input) => JSON.parse(execFileSync(bin, ['--root', dir, 'call', tool, '--input', JSON.stringify(input)]).toString());
  const claimed = call('design_requests', { directory: 'rooms', action: 'claim', id: req.id, actor: 'agent-e2e', run_id: 'run-e2e' });
  assert.equal(claimed.request.status, 'claimed');
  const requestEdit = {
    directory: 'rooms', schema_version: 1, scope: 'file', file_hashes: { [req.file]: claimed.file_hash },
    group_id: 'grp-e2e-1', actor: { id: 'agent-e2e', name: 'E2E Agent', color: '#2F6BFF' },
    change: { action: 'batch', ops: [{ action: 'edit', file: 'index.html', selector: '.app-name', text: '已改标题' }] },
  };
  assert.throws(() => call('design_edit', requestEdit), (e) => String(e.stderr).includes('REQUEST_NOT_OWNED'));
  const gedited = call('design_edit', {
    ...requestEdit, change: { ...requestEdit.change, run_id: claimed.request.run_id },
  });
  assert.equal(gedited.group_id, 'grp-e2e-1');
  call('design_requests', { directory: 'rooms', action: 'complete', id: req.id, run_id: 'run-e2e', group_id: 'grp-e2e-1', note: '改好了' });
  await page.waitForFunction(() => !document.getElementById('review-bar').hidden, null, { timeout: 8000 });
  assert.match(await page.locator('#review-bar').innerText(), /E2E Agent/);
  await page.locator('#review-bar').getByRole('button', { name: '整轮撤回' }).click();
  await page.waitForTimeout(800);
  assert.ok(!fs.readFileSync(path.join(dir, 'rooms/index.html'), 'utf8').includes('已改标题'));
  assert.ok(fs.readFileSync(path.join(dir, 'rooms/index.html'), 'utf8').includes('会议室预约'));
});


test('v3 fix: paste fragments strip runtime attributes and dedupe ids', () => {
  const html = '<!doctype html><html><body><div id="app">原稿</div></body></html>';
  const fragment =
    '<div id="app" data-pm-source="12" data-pm-text="旧" data-pm-template="1" data-pm-hover="x" data-pm-multi="1" data-pm-generation="r" data-pm-diff-flash="1" style="color:#f00">副本</div>';
  const stripped = stripRuntimeAttributes(fragment);
  assert.ok(!/data-pm-/.test(stripped));
  assert.ok(stripped.includes('style="color:#f00"'));
  const deduped = deduplicateFragmentIds(html, fragment);
  assert.ok(!/data-pm-source|data-pm-text|data-pm-template|data-pm-hover|data-pm-multi|data-pm-generation|data-pm-diff-flash/.test(deduped));
  assert.ok(deduped.includes('id="app-2"'));
});

test('v4.1 WP2: design_measure reports design warnings for mock annotation leak and empty viewport', { timeout: 120000 }, (t) => {
  const dir = fs.mkdtempSync(path.join(tmp, 'measure-warning-'));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  fs.mkdirSync(path.join(dir, 'demo'));
  const bin = process.env.PM_STUDIO_BIN || path.join(repo, 'target/debug/pm-studio');
  const call = (tool, input) => JSON.parse(execFileSync(bin, ['--root', dir, 'call', tool, '--input', JSON.stringify(input)]).toString());
  fs.writeFileSync(
    path.join(dir, 'demo/index.html'),
    '<!doctype html><html><head><meta charset="utf-8"><title>客户列表</title></head><body style="margin:0"><main style="padding:24px"><h1>客户列表</h1><p>对应 FR-01 客户分级</p><p>数据来源：mock</p></main></body></html>',
  );
  const empty = call('design_measure', { directory: 'demo', file: 'index.html', viewport: [1280, 800] });
  const codes = empty.design_warnings.map((warning) => warning.code);
  assert.ok(codes.includes('EMPTY_VIEWPORT_RATIO'));
  assert.ok(codes.includes('DEBUG_ANNOTATION_LEAK'));
  assert.ok(empty.design_warnings.find((warning) => warning.code === 'DEBUG_ANNOTATION_LEAK').matches.length >= 2);

  fs.writeFileSync(
    path.join(dir, 'demo/clipped.html'),
    '<!doctype html><html><head><meta charset="utf-8"><title>订单列表</title></head><body style="margin:0"><nav aria-label="主导航"><a class="active" aria-current="page" href="#">客户管理</a><a href="#">订单列表</a></nav><h1>订单列表</h1><div style="height:600px;overflow:hidden"><div style="height:1000px">很长的内容</div><div>底部卡片</div></div></body></html>',
  );
  const clipped = call('design_measure', { directory: 'demo', file: 'clipped.html', viewport: [1280, 800] });
  const clippedCodes = clipped.design_warnings.map((warning) => warning.code);
  assert.ok(clippedCodes.includes('BOTTOM_CLIPPED_ELEMENT'));
  assert.ok(clippedCodes.includes('STALE_NAV_ACTIVE'));
});

test('v4.2 WP4: design_measure flags extended leaks, demo copy density, subpage nav and tighter blank threshold', { timeout: 120000 }, (t) => {
  const dir = fs.mkdtempSync(path.join(tmp, 'measure-warning-v42-'));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  fs.mkdirSync(path.join(dir, 'demo'));
  const bin = process.env.PM_STUDIO_BIN || path.join(repo, 'target/debug/pm-studio');
  const call = (tool, input) => JSON.parse(execFileSync(bin, ['--root', dir, 'call', tool, '--input', JSON.stringify(input)]).toString());
  fs.writeFileSync(
    path.join(dir, 'demo/index.html'),
    '<!doctype html><html><head><meta charset="utf-8"><title>客户列表</title></head><body style="margin:0">' +
      '<aside class="sidebar"><nav><a href="#">客户管理</a><a href="#">新建客户</a><a href="#">客户详情</a></nav></aside>' +
      '<main style="padding:24px"><h1>客户列表</h1><p>流程演示：这不是产品界面</p><p>来源标识：演示</p><p>评审关注：流程</p>' +
      '<p>示例数据，示例数据，（示例），占位演示，假定方案，mock</p>' +
      '<div class="flow-bar">步骤</div><div class="review-strip">评审</div><div data-trace-ref="flow-demo">演示</div>' +
      '<div style="position:absolute;top:460px;left:24px">底部业务卡片</div></main></body></html>',
  );
  const measured = call('design_measure', { directory: 'demo', file: 'index.html', viewport: [1280, 800] });
  const byCode = (code) => measured.design_warnings.find((warning) => warning.code === code);
  const leak = byCode('DEBUG_ANNOTATION_LEAK');
  assert.ok(leak, JSON.stringify(measured.design_warnings));
  for (const match of ['流程演示', '来源标识：', '评审关注：', '.flow-bar', '.review-strip', '[data-trace-ref="flow-demo"]']) {
    assert.ok(leak.matches.includes(match), `missing leak match ${match}`);
  }
  const density = byCode('DEMO_COPY_DENSITY');
  assert.ok(density);
  assert.ok(density.count >= 3);
  assert.ok(density.samples.length >= 2);
  const subpage = byCode('SUBPAGE_IN_PRIMARY_NAV');
  assert.deepEqual(subpage.items, ['新建客户', '客户详情']);
  const empty = byCode('EMPTY_VIEWPORT_RATIO');
  assert.ok(empty);
  assert.ok(empty.ratio > 0.35 && empty.ratio <= 0.45, `expected the 35% threshold to catch a 40% blank area, got ${empty.ratio}`);
  assert.match(empty.message, /35%/);
});

function browserProof(t, { avatarB = '林' } = {}) {
  const root = fs.mkdtempSync(path.join(tmp, 'browser-proof-v42-'));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const proto = path.join(root, 'pm/artifacts/proto');
  fs.mkdirSync(proto, { recursive: true });
  const html = (name, avatar) =>
    `<!doctype html><html><head><meta charset="utf-8"><title>${name}</title></head><body style="margin:0">` +
    `<header style="height:40px"><span class="brand">同一品牌</span><span class="avatar">${avatar}</span></header><h1>${name}</h1></body></html>`;
  const a = html('页面 A', '林');
  const b = html('页面 B', avatarB);
  fs.writeFileSync(path.join(proto, 'a.html'), a);
  fs.writeFileSync(path.join(proto, 'b.html'), b);
  const fileDigests = { 'pm/artifacts/proto/a.html': digest(a), 'pm/artifacts/proto/b.html': digest(b) };
  const artifactDigest = digest(Buffer.from(JSON.stringify(Object.fromEntries(Object.keys(fileDigests).sort().map((key) => [key, fileDigests[key]])))));
  const checkCase = (id, check) => ({
    id, check, procedure: `检查 ${check}`, expected: { seen: true }, covers: ['page:a'],
    assertions: [{ id: 'seen', pointer: '/visible/count', operator: 'at_least', operand: { kind: 'literal', value: 1 } }],
    steps: [{ action: 'open', page: 'a' }, { action: 'observe', id: 'visible', selector: 'h1', storage_key: null }],
  });
  const manifest = {
    schema_version: 3, verification_digest: 'b'.repeat(64), id: 'proto', kind: 'prototype',
    path: 'pm/artifacts/proto/a.html', artifact_digest: artifactDigest, file_digests: fileDigests,
    prototype_pages: { a: 'pm/artifacts/proto/a.html', b: 'pm/artifacts/proto/b.html' },
    prototype_plan: { pages: [{ id: 'a' }, { id: 'b' }], viewports: [{ id: 'desktop', width: 1280, height: 800 }] },
    verification_cases: [
      checkCase('content-check', 'business_content'),
      checkCase('accessibility-check', 'accessibility'),
      { id: 'layout-check', check: 'layout', procedure: '测量页面宽度', expected: { measured: true }, covers: ['page:a'], assertions: [{ id: 'measured', pointer: '/measured', operator: 'equal', operand: { kind: 'literal', value: 2 } }], steps: [] },
    ],
  };
  return { root, proto, manifest, write: () => fs.writeFileSync(path.join(root, 'manifest.json'), JSON.stringify(manifest)), artifactDigest };
}

test('v4.2 WP6: verify-browser isolates evidence, --all summarizes, chrome warns and old runs prune', { timeout: 180000 }, async (t) => {
  const fix = browserProof(t);
  fix.write();
  assert.deepEqual(registeredBrowserChecks(fix.manifest), ['business_content', 'accessibility', 'layout']);
  await assert.rejects(
    runBrowserVerification({ root: fix.root, manifestPath: 'manifest.json', outputDir: 'pm/artifacts/proto/out', check: 'layout', playwrightModule: process.env.PM_STUDIO_PLAYWRIGHT, channel: process.env.PM_STUDIO_BROWSER || 'chrome' }),
    /Evidence outputDir must NOT be inside the prototype source directory; use pm\/artifacts\/\.evidence\/<artifact-id>\/<check>-<run>/,
  );
  // 默认输出自动落在 .evidence/<artifact-id>/<check>-<timestamp>。
  const auto = await runBrowserVerification({ root: fix.root, manifestPath: 'manifest.json', check: 'layout', playwrightModule: process.env.PM_STUDIO_PLAYWRIGHT, channel: process.env.PM_STUDIO_BROWSER || 'chrome' });
  assert.equal(auto.report.status, 'passed');
  assert.match(auto.report.evidence[0], /^pm\/artifacts\/\.evidence\/proto\/layout-/);
  assert.ok(fs.existsSync(path.join(fix.root, auto.report.evidence[0])));

  const evidenceBase = path.join(fix.root, 'pm/artifacts/.evidence/proto');
  fs.mkdirSync(path.join(evidenceBase, 'referenced'), { recursive: true });
  fs.writeFileSync(path.join(evidenceBase, 'referenced/old.json'), '{}');
  fix.manifest.reports = [{ check: 'layout', evidence: ['pm/artifacts/.evidence/proto/referenced/old.json'] }];
  fix.write();
  for (let i = 1; i <= 4; i++) {
    const dir = path.join(evidenceBase, `old-${i}`);
    fs.mkdirSync(dir, { recursive: true });
    fs.writeFileSync(path.join(dir, 'old.json'), '{}');
    const stamp = new Date(Date.now() - (10 - i) * 60000);
    fs.utimesSync(dir, stamp, stamp);
  }
  const cli = path.join(repo, '.agents/skills/pm-studio/scripts/verify-browser.mjs');
  const stdout = execFileSync(process.execPath, [cli, '--root', fix.root, '--manifest', 'manifest.json', '--all', '--playwright', process.env.PM_STUDIO_PLAYWRIGHT || 'playwright', '--channel', process.env.PM_STUDIO_BROWSER || 'chrome'], { encoding: 'utf8', maxBuffer: 8 * 1024 * 1024, env: { ...process.env } });
  const summary = JSON.parse(stdout);
  assert.deepEqual(summary.checks.map((item) => item.check), ['business_content', 'accessibility', 'layout']);
  assert.ok(summary.checks.every((item) => item.status === 'passed'));
  for (const item of summary.checks) {
    assert.ok(Array.isArray(item.evidence) && item.evidence.length === 1);
    assert.match(item.evidence[0], new RegExp(`^pm/artifacts/\\.evidence/proto/${item.check}-`));
    assert.ok(item.report && item.report.status === 'passed');
    assert.ok(Array.isArray(item.failed_assertions));
    assert.ok(Array.isArray(item.design_warnings));
  }
  assert.equal(summary.failed_assertions.length, 0);
  assert.ok(fs.existsSync(path.join(fix.root, summary.summary_file)));
  assert.equal(summary.summary_file, 'pm/artifacts/.evidence/proto/summary.json');
  assert.ok(fs.existsSync(path.join(evidenceBase, 'referenced')), 'manifest 引用的旧证据必须保留');
  assert.equal(fs.existsSync(path.join(evidenceBase, 'old-1')), false, '未被引用且超过最近 2 次的旧目录应自动清理');

  // 跨页 Chrome 一致性：头像跳变产生 INCONSISTENT_GLOBAL_CHROME 警告。
  const bad = browserProof(t, { avatarB: '安' });
  bad.write();
  const layout = await runBrowserVerification({ root: bad.root, manifestPath: 'manifest.json', check: 'layout', playwrightModule: process.env.PM_STUDIO_PLAYWRIGHT, channel: process.env.PM_STUDIO_BROWSER || 'chrome' });
  assert.equal(layout.report.status, 'passed');
  assert.ok(layout.design_warnings.some((warning) => warning.code === 'INCONSISTENT_GLOBAL_CHROME'), JSON.stringify(layout.design_warnings));

  // 隐藏目录不是画布页面，也不能进入 ZIP。
  fs.mkdirSync(path.join(fix.proto, '.check-old'), { recursive: true });
  fs.mkdirSync(path.join(fix.proto, '.evidence'), { recursive: true });
  fs.writeFileSync(path.join(fix.proto, '.check-old/index.html'), '<h1>旧检查目录</h1>');
  fs.writeFileSync(path.join(fix.proto, '.evidence/index.html'), '<h1>证据目录</h1>');
  const discovered = discover(fix.proto);
  assert.equal(Object.keys(discovered.hashes).some((file) => file.split('/').some((part) => part.startsWith('.'))), false);
  const { render } = await import('../src/canvas/export.mjs');
  const zipped = await render(null, null, { ...discovered, hashes: { ...discovered.hashes, '.check-old/index.html': 'x' } }, { id: discovered.boards[0].id, size: discovered.boards[0].size, format: 'zip' }, fix.proto);
  const zipFile = path.join(fix.root, 'hidden-check.zip');
  fs.writeFileSync(zipFile, zipped.bytes);
  const names = execFileSync('unzip', ['-Z1', zipFile], { encoding: 'utf8' });
  assert.equal(names.includes('.check-old'), false);
  assert.equal(names.includes('.evidence'), false);
});

test('v4.6 WP1: layer toggle patches in place with zero iframe loads and fresh offsets', { timeout: 120000 }, async (t) => {
  const dir = setup(t);
  const { page } = await startCanvasUi(t, dir);
  await page.locator('.board[data-id="index.html?state=records"] .label').click();
  await page.waitForTimeout(800);
  const frame = page.frames().find((item) => item.url().includes('state=records'));
  assert.ok(frame, '应进入记录画板');
  await frame.locator('table').waitFor();
  if (!(await page.locator('#element-dock').isVisible())) await page.locator('#layerlist').click();
  await page.locator('#element-layers .layer-row').first().waitFor();
  const names = await page.locator('#element-layers .layer-name').allInnerTexts();
  assert.ok(names.includes('数据表格'), 'table 应显示中文语义名');
  assert.ok(names.includes('顶部栏'), 'header 应显示中文语义名');
  assert.ok(names.includes('容器区块'), '无文本 div 应显示中文语义名');
  for (const raw of ['div', 'span', 'section', 'nav', 'table', 'button', 'input', 'p']) {
    assert.equal(names.includes(raw), false, '图层正文不能裸露原始标签 ' + raw);
  }
  const tableRow = page
    .locator('#element-layers .layer-row')
    .filter({ has: page.locator('.layer-name', { hasText: /^数据表格$/ }) })
    .first();
  await tableRow.waitFor();
  assert.match(await tableRow.getAttribute('title'), /^table(?:[.#]|$)/, '原始 tag 仅悬停可见');
  const tablePath = await tableRow.getAttribute('data-path');
  const oldOffset = await frame.locator('table').getAttribute('data-pm-source');
  const theadRow = page
    .locator('#element-layers .layer-row')
    .filter({ has: page.locator('.layer-name', { hasText: /^表头$/ }) })
    .first();
  const theadPath = await theadRow.getAttribute('data-path');
  const oldTheadOffset = await frame.locator('table thead').getAttribute('data-pm-source');
  await page.evaluate(() => {
    window.__v46LayerLoads = 0;
    for (const frame of document.querySelectorAll('iframe')) {
      frame.addEventListener('load', () => { window.__v46LayerLoads++; });
    }
  });
  const savedResponse = page.waitForResponse(
    (response) => response.url().endsWith('/save') && response.request().method() === 'POST',
  );
  const entry = tableRow.locator('..');
  await entry.hover();
  await entry.locator('.layer-state').filter({ hasText: /^隐藏$/ }).click();
  const response = await savedResponse;
  const saved = await response.json();
  assert.ok(response.ok());
  assert.ok(saved.offsets && Number.isInteger(saved.offsets[tablePath]));
  assert.equal(saved.offsets[tablePath], Number(oldOffset));
  assert.ok(Number.isInteger(saved.offsets[theadPath]));
  await frame.waitForFunction(() => getComputedStyle(document.querySelector('table')).visibility === 'hidden');
  await frame.waitForFunction(
    (expected) => document.querySelector('table thead').dataset.pmSource === expected,
    String(saved.offsets[theadPath]),
  );
  assert.notEqual(String(saved.offsets[theadPath]), oldTheadOffset);
  assert.equal(await page.evaluate(() => window.__v46LayerLoads), 0, '显隐切换不得重载 iframe');
  assert.match(fs.readFileSync(path.join(dir, 'rooms', 'index.html'), 'utf8'), /<table[^>]*style="[^"]*visibility:\s*hidden/);
  await page.waitForFunction(() => document.querySelector('#status').textContent.includes('已保存'));
  assert.ok((await page.locator('#element-layers .layer-row').count()) > 5, '增量 layers 状态应立即刷新图层树');
});

test('v4.6 WP9: direct file writes pulse updated boards without forging Agent cursors and fade after 2.8s', { timeout: 120000 }, async (t) => {
  const dir = setup(t);
  const rooms = path.join(dir, 'rooms');
  fs.rmSync(rooms, { recursive: true, force: true });
  fs.mkdirSync(rooms);
  const pageHtml = (title, heading) =>
    `<!doctype html><html><head><meta charset="utf-8"><title>${title}</title><link rel="stylesheet" href="shared.css"></head>` +
    `<body><main><h1 id="title">${heading}</h1><p id="copy">外部改盘验证</p></main></body></html>`;
  fs.writeFileSync(path.join(rooms, 'detail.html'), pageHtml('详情页', '初始详情'));
  fs.writeFileSync(path.join(rooms, 'about.html'), pageHtml('说明页', '初始说明'));
  fs.writeFileSync(path.join(rooms, 'shared.css'), 'h1{color:rgb(20,30,40)}');
  fs.writeFileSync(
    path.join(rooms, 'canvas.json'),
    JSON.stringify({
      version: 1,
      title: '外部改盘验证',
      pages: [
        { file: 'detail.html', title: '详情页' },
        { file: 'about.html', title: '说明页' },
      ],
    }),
  );
  const { page } = await startCanvasUi(t, dir);
  const detailBoard = page.locator('.board[data-id="detail.html"]');
  const aboutBoard = page.locator('.board[data-id="about.html"]');
  const detailFrame = page.frameLocator('iframe[name="detail.html"]');
  const aboutFrame = page.frameLocator('iframe[name="about.html"]');
  await detailFrame.locator('#title').filter({ hasText: '初始详情' }).waitFor();
  await aboutFrame.locator('#title').filter({ hasText: '初始说明' }).waitFor();
  assert.equal(await page.locator('.board').count(), 2);
  assert.equal(await page.locator('.board.updated-pulse').count(), 0, '初始加载不得触发外部更新脉冲');
  assert.equal(await page.locator('#cursor-layer .agent-cursor').count(), 0);

  // 1) 直接 fs.writeFileSync（不写 generation/*.json）：内容刷新 + 只有无 Agent 身份的视觉反馈。
  const detailFile = path.join(rooms, 'detail.html');
  fs.writeFileSync(detailFile, pageHtml('详情页', '外部写入一'));
  await detailFrame.locator('#title').filter({ hasText: '外部写入一' }).waitFor({ timeout: 8000 });
  await page.waitForFunction(
    () => document.querySelector('.board[data-id="detail.html"]').classList.contains('updated-pulse'),
    null,
    { timeout: 8000 },
  );
  const shownAt = Date.now();
  assert.equal(await detailBoard.locator('.update-badge').innerText(), '刚刚更新');
  assert.equal(await detailBoard.locator('.update-badge').isVisible(), true);
  assert.equal(await aboutBoard.locator('.update-badge').isVisible(), false);
  assert.equal(await aboutBoard.evaluate((el) => el.classList.contains('updated-pulse')), false);
  assert.equal(
    await detailBoard.locator('.screen').evaluate((el) => getComputedStyle(el).animationName),
    'board-update-pulse',
  );
  assert.equal(
    await detailBoard.locator('.screen').evaluate((el) => getComputedStyle(el).animationDuration),
    '2.8s',
  );
  const detailLayer = page.locator('.layer-board[data-id="detail.html"]');
  assert.equal(await detailLayer.evaluate((el) => el.classList.contains('updated-pulse')), true);
  assert.equal(await detailLayer.locator('.board-update-dot').isVisible(), true);
  assert.equal(await page.locator('.layer-board[data-id="about.html"] .board-update-dot').isVisible(), false);
  assert.equal(await page.locator('#status').isVisible(), true);
  assert.equal(await page.locator('#status').innerText(), '已同步外部更新：detail.html（1 块画板）');
  assert.equal(await page.locator('#status').getAttribute('data-kind'), 'external-update');
  assert.equal(await page.locator('#cursor-layer .agent-cursor').count(), 0, '外部直改不得伪造 Agent 光标');
  assert.equal(await page.locator('#agents-bar .agent-chip').count(), 0, '外部直改不得伪造 Agent 名称');

  await page.waitForFunction(
    () => !document.querySelector('.board[data-id="detail.html"]').classList.contains('updated-pulse'),
    null,
    { timeout: 6000 },
  );
  const goneAt = Date.now();
  assert.ok(goneAt - shownAt >= 2300 && goneAt - shownAt <= 3600, `脉冲应持续约 2.8s，实际 ${goneAt - shownAt}ms`);
  assert.equal(await detailBoard.locator('.update-badge').isVisible(), false);
  assert.equal(await detailLayer.locator('.board-update-dot').isVisible(), false);
  assert.equal(await page.locator('#status').isVisible(), false, '外部更新提示随脉冲一起消退');

  // 2) 重复触发重置倒计时：第一次已显示约 1.5 秒后再写同一画板，不应按第一次的截止时间提前消失。
  fs.writeFileSync(detailFile, pageHtml('详情页', '外部写入二'));
  await page.waitForFunction(
    () => document.querySelector('.board[data-id="detail.html"]').classList.contains('updated-pulse'),
    null,
    { timeout: 8000 },
  );
  await detailFrame.locator('#title').filter({ hasText: '外部写入二' }).waitFor({ timeout: 8000 });
  const repeatShownAt = Date.now();
  await page.waitForTimeout(1500);
  assert.equal(await detailBoard.evaluate((el) => el.classList.contains('updated-pulse')), true);
  fs.writeFileSync(detailFile, pageHtml('详情页', '外部写入三'));
  await detailFrame.locator('#title').filter({ hasText: '外部写入三' }).waitFor({ timeout: 8000 });
  const repeatResetAt = Date.now();
  await page.waitForTimeout(Math.max(0, repeatShownAt + 3050 - Date.now()));
  assert.equal(
    await detailBoard.evaluate((el) => el.classList.contains('updated-pulse')),
    true,
    '重复触发必须重置 2.8s 计时器',
  );
  await page.waitForFunction(
    () => !document.querySelector('.board[data-id="detail.html"]').classList.contains('updated-pulse'),
    null,
    { timeout: 6000 },
  );
  assert.ok(Date.now() - repeatResetAt <= 3600, '重置后的脉冲仍应在约 2.8s 后消退');

  // 3) 共享 CSS 命中全部画板；仍然没有 Agent 光标。
  fs.writeFileSync(path.join(rooms, 'shared.css'), 'h1{color:rgb(90,80,70)}');
  await page.waitForFunction(() => document.querySelectorAll('.board.updated-pulse').length === 2, null, { timeout: 8000 });
  assert.equal(await page.locator('#status').innerText(), '已同步外部更新：shared.css 等 2 块画板');
  assert.equal(await detailBoard.locator('.update-badge').isVisible(), true);
  assert.equal(await aboutBoard.locator('.update-badge').isVisible(), true);
  assert.equal(await page.locator('#cursor-layer .agent-cursor').count(), 0);
  await page.waitForFunction(() => document.querySelectorAll('.board.updated-pulse').length === 0, null, { timeout: 6000 });

  // 4) 活跃的 design_generation 轮次优先：有 Agent 光标的画板不能再叠加外部更新脉冲。
  const generationDir = path.join(dir, catalog(dir, 'rooms').location, 'generation');
  fs.mkdirSync(generationDir, { recursive: true });
  const runFile = path.join(generationDir, 'a'.repeat(64) + '.json');
  fs.writeFileSync(
    runFile,
    JSON.stringify({
      schema_version: 1,
      run_id: 'agent-external-pulse-guard',
      phase: 'begin',
      action: 'edit_style',
      actor: { id: 'agent-external-pulse-guard', name: '详情绘制师', color: '#2F6BFF' },
      files: ['detail.html'],
      targets: [],
      label: '正在调整详情页',
      at: Date.now(),
    }),
  );
  await page.waitForFunction(() => document.querySelectorAll('.board.generating').length > 0, null, { timeout: 8000 });
  await page.locator('#cursor-layer .agent-cursor:not([hidden])').waitFor({ timeout: 8000 });
  assert.equal(await detailBoard.evaluate((el) => el.classList.contains('generating')), true);
  fs.writeFileSync(detailFile, pageHtml('详情页', 'Agent 轮次内的直接写入'));
  await detailFrame.locator('#title').filter({ hasText: 'Agent 轮次内的直接写入' }).waitFor({ timeout: 8000 });
  await page.waitForTimeout(250);
  assert.equal(await page.locator('.board.updated-pulse').count(), 0, '已有活跃 Agent 光标时不得叠加脉冲');
  assert.equal(await detailBoard.locator('.update-badge').isVisible(), false);
  assert.equal(await page.locator('#cursor-layer .agent-cursor:not([hidden])').count(), 1);
  fs.rmSync(runFile);
  await page.waitForFunction(() => document.querySelectorAll('.board.generating').length === 0, null, { timeout: 8000 });

  // 5) prefers-reduced-motion：保留静态边界提示，不播放动画。
  await page.emulateMedia({ reducedMotion: 'reduce' });
  fs.writeFileSync(detailFile, pageHtml('详情页', '减弱动效写入'));
  await page.waitForFunction(
    () => document.querySelector('.board[data-id="detail.html"]').classList.contains('updated-pulse'),
    null,
    { timeout: 8000 },
  );
  assert.equal(
    await detailBoard.locator('.screen').evaluate((el) => getComputedStyle(el).animationName),
    'none',
  );
});

test('v4.9 画布选区气泡：选中浮出 → 展开 → 派发并复制口令 → 队列落盘 → 拖动隐藏 → 不污染 HTML 原稿', { timeout: 120000 }, async (t) => {
  const dir = setup(t);
  const { page } = await startCanvasUi(t, dir);
  await page.context().grantPermissions(['clipboard-read', 'clipboard-write']);
  const sourceFile = path.join(dir, 'rooms/index.html');
  const beforeHtml = fs.readFileSync(sourceFile, 'utf8');
  await page.locator('.board').first().dblclick();
  await page.waitForTimeout(800);
  let fr = await waitPageFrame(page, 'index.html');
  await clickInFrame(page, fr, '.app-name');
  await page.locator('#selection-bubble').waitFor({ state: 'visible' });
  assert.match(await page.locator('#selection-bubble-toggle').innerText(), /✨ 让 AI 改这里/);
  assert.equal(await page.locator('#selection-bubble-form').isHidden(), true);

  await fr.evaluate(() => window.parent.postMessage({ type: 'drag-state', active: true }, '*'));
  await page.waitForFunction(() => document.querySelector('#selection-bubble').hidden === true);
  await fr.evaluate(() => window.parent.postMessage({ type: 'drag-state', active: false }, '*'));
  await page.waitForFunction(() => document.querySelector('#selection-bubble').hidden === false);

  await page.locator('#selection-bubble-toggle').click();
  await page.locator('#selection-bubble-input').waitFor({ state: 'visible' });
  const targetLabel = await page.locator('#selection-bubble-target').innerText();
  assert.ok(targetLabel.includes('·'));
  assert.equal(targetLabel.includes('div#'), false);
  await page.locator('#selection-bubble-input').fill('把标题改短');
  await page.locator('#selection-bubble-dispatch').click();
  await page.waitForFunction(() => document.querySelector('#status').textContent.includes('已派发'));
  const phrase = await page.evaluate(() => navigator.clipboard.readText());
  assert.match(phrase, /^请调用 pm-studio 的 workbench_requests 工具认领并处理派单 req-/);
  assert.ok(phrase.includes('修改') && phrase.includes('区域'));

  const canvasDir = path.join(dir, '.pm-studio/canvas');
  const requests = [];
  for (const name of fs.readdirSync(canvasDir)) {
    const file = path.join(canvasDir, name, 'requests.json');
    if (fs.existsSync(file)) requests.push(...JSON.parse(fs.readFileSync(file, 'utf8')).requests);
  }
  assert.equal(requests.length, 1);
  assert.equal(requests[0].prompt, '把标题改短');
  assert.equal(requests[0].status, 'pending');
  assert.equal(requests[0].targets[0].selector.length > 0, true);
  assert.equal(fs.readFileSync(sourceFile, 'utf8'), beforeHtml, '选区气泡不得写入任何 HTML 属性');
  assert.equal(beforeHtml.includes('selection-bubble'), false);

  // 多选：Shift 点两个元素后胶囊显示 N 处（refresh(force) 已清掉单选态）。
  await page.waitForTimeout(1200);
  fr = await waitPageFrame(page, 'index.html');
  await fr.locator('.app-name').waitFor();
  await page.keyboard.down('Shift');
  await clickInFrame(page, fr, '.app-name');
  await clickInFrame(page, fr, '#avatar');
  await page.keyboard.up('Shift');
  await page.waitForFunction(() => document.querySelector('#selection-bubble-toggle')?.textContent.includes('✨ 让 AI 改这 2 处'));
});

test('v5.0 WP1: 画布选区气泡剪贴板失败提示手动复制，指令列表复制完整带 id 唤醒口令', { timeout: 120000 }, async (t) => {
  const dir = setup(t);
  const { page, canvas } = await startCanvasUi(t, dir);
  await page.context().grantPermissions(['clipboard-read', 'clipboard-write']);
  await page.locator('.board').first().dblclick();
  await page.waitForTimeout(800);
  const fr = await waitPageFrame(page, 'index.html');
  await clickInFrame(page, fr, '.app-name');
  await page.locator('#selection-bubble').waitFor({ state: 'visible' });
  await page.locator('#selection-bubble-toggle').click();
  await page.locator('#selection-bubble-input').fill('改个标题');
  await page.evaluate(() => {
    window.__wp1Clipboard = navigator.clipboard.writeText.bind(navigator.clipboard);
    navigator.clipboard.writeText = () => Promise.reject(new Error('blocked'));
  });
  await page.locator('#selection-bubble-dispatch').click();
  await page.waitForFunction(() => document.querySelector('#status').textContent.includes('请手动复制口令'));
  const failedText = await page.locator('#status').innerText();
  assert.equal(failedText.includes('已复制口令'), false);
  const state = await (await fetch(canvas + 'state')).json();
  assert.equal(state.requests.length, 1);
  await page.evaluate(() => { navigator.clipboard.writeText = window.__wp1Clipboard; });
  await page.getByRole('button', { name: '复制指令' }).first().click();
  const copied = await page.evaluate(() => navigator.clipboard.readText());
  assert.ok(copied.includes(state.requests[0].id));
  assert.match(copied, /^请调用 pm-studio 的 workbench_requests 工具认领并处理派单/);
});

test('v5.0 measure guard: design_measure reports BROKEN_IMAGE, DUPLICATE_DOM_ID, PSEUDO_MULTI_PAGE_SPA and HIDDEN_ASSET_IMG', { timeout: 120000 }, (t) => {
  const dir = fs.mkdtempSync(path.join(tmp, 'measure-guard-'));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  fs.mkdirSync(path.join(dir, 'demo'));
  fs.writeFileSync(
    path.join(dir, 'demo/index.html'),
    '<!doctype html><html><head><meta charset="utf-8"><title>守卫测试</title></head><body style="margin:0"><main style="padding:24px">' +
      '<h1>守卫测试</h1><img src="" alt="破损主图" id="hero-img"><div id="toast">a</div><div id="toast">b</div>' +
      '<section class="page" style="display:none">隐藏页1</section><section class="page" style="display:none">隐藏页2</section>' +
      '<section class="page" style="display:none">隐藏页3</section>' +
      '<img data-map-ref src="missing-map.png" style="display:none" alt="隐藏底图">' +
      '</main></body></html>',
  );
  const bin = process.env.PM_STUDIO_BIN || path.join(repo, 'target/debug/pm-studio');
  const measured = JSON.parse(
    execFileSync(bin, ['--root', dir, 'call', 'design_measure', '--input', JSON.stringify({ directory: 'demo', file: 'index.html', viewport: [1280, 800] })], {
      encoding: 'utf8',
      env: { ...process.env },
    }),
  );
  const byCode = (code) => measured.design_warnings.find((warning) => warning.code === code);
  const broken = byCode('BROKEN_IMAGE');
  assert.ok(broken, JSON.stringify(measured.design_warnings));
  assert.ok(broken.count >= 1);
  assert.ok(broken.images.some((image) => image.src === '' && image.alt === '破损主图' && image.id === 'hero-img'));
  const duplicate = byCode('DUPLICATE_DOM_ID');
  assert.ok(duplicate, JSON.stringify(measured.design_warnings));
  assert.ok(duplicate.ids.includes('toast'));
  const pseudo = byCode('PSEUDO_MULTI_PAGE_SPA');
  assert.ok(pseudo, JSON.stringify(measured.design_warnings));
  assert.ok(pseudo.count >= 3);
  const hidden = byCode('HIDDEN_ASSET_IMG');
  assert.ok(hidden, JSON.stringify(measured.design_warnings));
  assert.ok(hidden.count >= 1);
});
