#!/usr/bin/env node
// v5.1 WP0-A：运行态 Demo / 前端快照抓取。
// 仅允许回环 URL；所有输出严格位于 --root 内部且拒绝符号链接逃逸。
import fs from 'node:fs/promises';
import fsSync from 'node:fs';
import path from 'node:path';
import { createHash } from 'node:crypto';
import { spawnSync } from 'node:child_process';
import { createRequire } from 'node:module';
import { parseArgs } from 'node:util';
import { pathToFileURL } from 'node:url';

const MAX_ROUTES = 20;
const ROUTE_TIMEOUT_MS = 20000;

function output(value, code = 0) {
  console.log(JSON.stringify(value, null, 2));
  process.exitCode = code;
}

function unavailable(hint) {
  output({ ok: false, code: 'CAPTURE_UNAVAILABLE', hint }, 1);
}

function isLoopbackUrl(value) {
  try {
    const url = new URL(value);
    if (url.protocol !== 'http:' && url.protocol !== 'https:') return false;
    return ['127.0.0.1', 'localhost', '[::1]', '::1'].includes(url.hostname);
  } catch {
    return false;
  }
}

/** 解析并校验工作区内的相对/绝对路径；逐级拒绝符号链接。 */
async function resolveInside(root, relative) {
  const canonicalRoot = await fs.realpath(root);
  const target = path.isAbsolute(relative)
    ? path.resolve(relative)
    : path.resolve(canonicalRoot, relative);
  const rel = path.relative(canonicalRoot, target);
  if (!rel || rel.startsWith('..') || path.isAbsolute(rel)) throw new Error('输出目录必须位于工作区根内部');
  let probe = canonicalRoot;
  for (const part of rel.split(path.sep).filter(Boolean)) {
    probe = path.join(probe, part);
    try {
      const stat = await fs.lstat(probe);
      if (stat.isSymbolicLink()) throw new Error('输出路径不能包含符号链接');
    } catch (error) {
      if (error?.code === 'ENOENT') break;
      throw error;
    }
  }
  return target;
}

function slugFor(route) {
  let pathname = route;
  try {
    pathname = new URL(route, 'http://localhost').pathname;
  } catch {
    /* 保留原始路由字符串 */
  }
  const slug = pathname
    .split('/')
    .filter(Boolean)
    .join('-')
    .replace(/[^A-Za-z0-9_\u4e00-\u9fa5-]/g, '-')
    .replace(/-+/g, '-')
    .replace(/^-|-$/g, '')
    .slice(0, 80);
  return slug || 'index';
}

function withTimeout(promise, milliseconds, message) {
  let timer;
  return Promise.race([
    promise,
    new Promise((_, reject) => {
      timer = setTimeout(() => reject(new Error(message)), milliseconds);
    }),
  ]).finally(() => clearTimeout(timer));
}

async function collectTokens(page) {
  return page.evaluate(() => {
    const maps = { colors: new Map(), backgrounds: new Map(), fonts: new Map(), font_sizes: new Map(), radii: new Map(), spacing: new Map() };
    const bump = (map, value) => {
      if (!value) return;
      const key = String(value).trim();
      if (!key || ['none', 'normal', '0px', 'rgba(0, 0, 0, 0)', 'transparent'].includes(key)) return;
      map.set(key, (map.get(key) || 0) + 1);
    };
    for (const node of document.querySelectorAll('body *')) {
      if (!(node instanceof Element)) continue;
      const style = getComputedStyle(node);
      if (style.display === 'none' || style.visibility === 'hidden') continue;
      bump(maps.colors, style.color);
      bump(maps.backgrounds, style.backgroundColor);
      bump(maps.fonts, style.fontFamily);
      bump(maps.font_sizes, style.fontSize);
      bump(maps.radii, style.borderRadius);
      const padding = [style.paddingTop, style.paddingRight, style.paddingBottom, style.paddingLeft].join(' ');
      if (!/^0(px)?( 0(px)?){3}$/.test(padding)) bump(maps.spacing, padding);
      if (style.gap && style.gap !== 'normal' && style.gap !== '0px') bump(maps.spacing, 'gap ' + style.gap);
    }
    return Object.fromEntries(Object.entries(maps).map(([key, map]) => [key, [...map.entries()].sort((a, b) => b[1] - a[1]).slice(0, 24).map(([value, count]) => ({ value, count }))]));
  });
}

async function snapshotHtml(page) {
  return page.evaluate(() => {
    const clone = document.documentElement.cloneNode(true);
    const original = [...document.querySelectorAll('*')];
    const copy = [...clone.querySelectorAll('*')];
    const keys = ['display', 'color', 'background-color', 'font-family', 'font-size', 'font-weight', 'line-height', 'border-radius', 'padding', 'gap'];
    for (let index = 0; index < original.length && index < copy.length && index < 400; index++) {
      const computed = getComputedStyle(original[index]);
      const declaration = keys
        .map((key) => `${key}:${computed.getPropertyValue(key)}`)
        .filter((part) => !part.endsWith(':'))
        .join(';');
      if (declaration) {
        const existing = copy[index].getAttribute('style') || '';
        copy[index].setAttribute('style', existing ? `${existing};${declaration}` : declaration);
      }
    }
    clone.querySelectorAll('script, noscript, iframe, [data-pm-runtime], [data-runtime], [data-reactroot]').forEach((node) => node.remove());
    for (const element of clone.querySelectorAll('*')) {
      for (const attribute of [...element.attributes]) if (/^on/i.test(attribute.name)) element.removeAttribute(attribute.name);
      if (element.tagName === 'INPUT' || element.tagName === 'TEXTAREA') {
        element.removeAttribute('value');
        element.textContent = '';
      }
    }
    return '<!doctype html>\n' + clone.outerHTML;
  });
}

function mergeTokens(total, pageTokens) {
  for (const [key, rows] of Object.entries(pageTokens || {})) {
    total[key] ??= new Map();
    for (const row of rows) total[key].set(row.value, (total[key].get(row.value) || 0) + row.count);
  }
}

function serialiseTokens(total) {
  return Object.fromEntries(Object.entries(total).map(([key, map]) => [key, [...map.entries()].sort((a, b) => b[1] - a[1]).slice(0, 32).map(([value, count]) => ({ value, count }))]));
}

/** 与 Rust 侧保守检查同一语义：--pm-locked 的显式值不是 0 即视为锁定。 */
function hasLockedMarker(text) {
  const needle = '--pm-locked';
  let offset = 0;
  while (offset < text.length) {
    const found = text.indexOf(needle, offset);
    if (found < 0) return false;
    let after = text.slice(found + needle.length).trimStart();
    if (after.startsWith(':')) after = after.slice(1).trimStart();
    const match = /^[^;}"'>\r\n]*/.exec(after);
    const raw = (match ? match[0] : '').trim().toLowerCase();
    const value = raw.replace(/!important$/, '').trim();
    if (value !== '0') return true;
    offset = found + needle.length;
  }
  return false;
}

function relativeTo(root, file) {
  return path.relative(root, file).split(path.sep).join('/');
}

async function dataRootOf(rootReal) {
  try {
    const value = JSON.parse(await fs.readFile(path.join(rootReal, '.pm-studio/project.json'), 'utf8'));
    if (
      typeof value?.data_root === 'string' &&
      value.data_root.trim() &&
      !value.data_root.startsWith('/') &&
      !value.data_root.includes('\\') &&
      !value.data_root.split('/').includes('..')
    ) {
      return value.data_root.replace(/\/+$/, '');
    }
  } catch {
    /* 未初始化时沿用默认数据目录，交给 CLI 返回可读错误 */
  }
  return 'pm';
}

/** 复用 hook.mjs --binary 与 setup.mjs 项目内运行程序的既有定位方式。 */
function resolveCliBinary(values, rootReal) {
  const candidates = [
    values.binary,
    process.env.PM_STUDIO_BINARY,
    process.env.PM_STUDIO_BIN,
    path.join(rootReal, '.pm-studio/runtime/bin/pm-studio' + (process.platform === 'win32' ? '.exe' : '')),
  ].filter(Boolean);
  for (const candidate of candidates) {
    try {
      if (fsSync.statSync(candidate).isFile()) return path.resolve(candidate);
    } catch {
      /* 尝试下一个候选 */
    }
  }
  return null;
}

function cliCall(binary, root, tool, input) {
  const result = spawnSync(binary, ['--root', root, 'call', tool, '--input', '-'], {
    cwd: root,
    encoding: 'utf8',
    timeout: 30000,
    maxBuffer: 32 * 1024 * 1024,
    input: JSON.stringify(input),
    env: { ...process.env, PM_STUDIO_HOST: 'cli', PM_STUDIO_PURPOSE: 'capture_snapshot' },
  });
  if (result.error) throw new Error(`PM Studio CLI 调用失败：${result.error.message}`);
  if (result.status !== 0) {
    let detail = (result.stderr || result.stdout || '').trim();
    try {
      const error = JSON.parse(detail);
      detail = [error.code, error.message, error.next_action].filter(Boolean).join(' · ');
    } catch {
      /* 保留原始 stderr */
    }
    let code = 'M1_WRITE_FAILED';
    try {
      code = JSON.parse((result.stderr || result.stdout || '').trim()).code || code;
    } catch {
      /* 保留默认码 */
    }
    const error = new Error(detail.slice(-1000));
    error.code = code;
    throw error;
  }
  try {
    return JSON.parse(result.stdout);
  } catch (error) {
    throw new Error(`PM Studio CLI 输出不是 JSON：${error.message}`);
  }
}

/** 已签收画布页保护：复用 signoff 的 artifact_digest 对应关系，不把有效签收页静默覆盖。 */
async function signedCanvasPaths(rootReal, dataRoot) {
  const result = new Set();
  const signoffDir = path.join(rootReal, dataRoot, 'signoffs');
  const manifestDir = path.join(rootReal, dataRoot, 'manifests');
  let names = [];
  try {
    names = await fs.readdir(signoffDir);
  } catch {
    return result;
  }
  for (const name of names) {
    if (!name.endsWith('.json')) continue;
    let signoff;
    let manifest;
    try {
      signoff = JSON.parse(await fs.readFile(path.join(signoffDir, name), 'utf8'));
      manifest = JSON.parse(await fs.readFile(path.join(manifestDir, name), 'utf8'));
    } catch {
      continue;
    }
    if (!manifest || typeof manifest.artifact_digest !== 'string') continue;
    const entries = [];
    if (signoff.overall && typeof signoff.overall === 'object') entries.push(signoff.overall);
    if (Array.isArray(signoff.items)) for (const item of signoff.items) if (item && typeof item === 'object') entries.push(item);
    const valid = entries.some(
      (entry) => typeof entry.decision === 'string' && entry.artifact_digest === manifest.artifact_digest,
    );
    if (!valid) continue;
    for (const target of [manifest.path, ...Object.keys(manifest.file_digests || {}), ...Object.values(manifest.prototype_pages || {})]) {
      if (typeof target === 'string' && target) result.add(target);
    }
  }
  return result;
}

async function main() {
  const { values } = parseArgs({
    options: {
      root: { type: 'string' },
      url: { type: 'string' },
      routes: { type: 'string' },
      out: { type: 'string' },
      viewport: { type: 'string', default: '1920x1080' },
      'to-canvas': { type: 'string' },
      playwright: { type: 'string' },
      channel: { type: 'string' },
      binary: { type: 'string' },
    },
  });
  if (!values.root || !values.url) {
    output({ ok: false, code: 'INVALID_INPUT', hint: '需要 --root 与 --url' }, 1);
    return;
  }
  if (!isLoopbackUrl(values.url)) {
    output({ ok: false, code: 'URL_REJECTED', hint: '--url 仅允许本机回环地址（http://127.0.0.1 或 http://localhost）' }, 1);
    return;
  }
  const viewportMatch = /^(\d{2,5})x(\d{2,5})$/i.exec(values.viewport.trim());
  if (!viewportMatch) {
    output({ ok: false, code: 'INVALID_VIEWPORT', hint: '--viewport 使用 1920x1080 格式' }, 1);
    return;
  }
  const viewport = { width: Number(viewportMatch[1]), height: Number(viewportMatch[2]) };
  let routes = (values.routes || '/').split(',').map((route) => route.trim()).filter(Boolean);
  if (!routes.length) routes = ['/'];
  if (routes.length > MAX_ROUTES) {
    output({ ok: false, code: 'TOO_MANY_ROUTES', hint: `一次最多抓取 ${MAX_ROUTES} 页` }, 1);
    return;
  }
  let rootReal;
  try {
    rootReal = await fs.realpath(values.root);
  } catch (error) {
    output({ ok: false, code: 'PATH_REJECTED', hint: error.message }, 1);
    return;
  }
  const dataRoot = await dataRootOf(rootReal);
  const dataPrefix = dataRoot.replace(/\/+$/, '') + '/';
  const outValue = values.out || `${dataRoot}/sources/captured`;
  let outDir;
  let canvasDir = null;
  try {
    outDir = await resolveInside(rootReal, outValue);
    if (values['to-canvas']) canvasDir = await resolveInside(rootReal, values['to-canvas']);
  } catch (error) {
    output({ ok: false, code: 'PATH_REJECTED', hint: error.message }, 1);
    return;
  }
  const outRel = relativeTo(rootReal, outDir);
  const canvasRel = canvasDir ? relativeTo(rootReal, canvasDir) : null;
  if (!outRel.startsWith(dataPrefix) || (canvasRel && !canvasRel.startsWith(dataPrefix))) {
    output({ ok: false, code: 'PATH_REJECTED', hint: `--out 与 --to-canvas 必须位于数据目录 ${dataRoot}/ 下（经 M1 事务写入）` }, 1);
    return;
  }
  let chromium;
  try {
    const loader = createRequire(path.join(rootReal, 'package.json'));
    ({ chromium } = loader(values.playwright || process.env.PM_STUDIO_PLAYWRIGHT || 'playwright'));
  } catch (error) {
    unavailable('未找到 Playwright：设置 PM_STUDIO_PLAYWRIGHT 指向本机 playwright 模块目录后重试');
    return;
  }
  const binary = resolveCliBinary(values, rootReal);
  if (!binary) {
    output({ ok: false, code: 'CLI_UNAVAILABLE', hint: '未找到 pm-studio 程序：用 --binary 或 PM_STUDIO_BINARY 指定，或先执行 setup.mjs 安装' }, 1);
    return;
  }
  let revision;
  try {
    revision = String(cliCall(binary, rootReal, 'project_open', {}).revision || '');
  } catch (error) {
    output({ ok: false, code: error.code || 'M1_WRITE_FAILED', hint: error.message }, 1);
    return;
  }
  if (!revision) {
    output({ ok: false, code: 'M1_WRITE_FAILED', hint: 'project_open 未返回 revision' }, 1);
    return;
  }
  const channel = values.channel || process.env.PM_STUDIO_BROWSER || '';
  let browser;
  try {
    browser = await chromium.launch({ headless: true, ...(channel && channel !== 'chromium' ? { channel } : {}) });
  } catch (error) {
    output({ ok: false, code: 'CAPTURE_UNAVAILABLE', hint: `无法启动浏览器：${error.message}` }, 1);
    return;
  }
  const base = new URL(values.url);
  const pages = [];
  const tokensTotal = {};
  const usedSlugs = new Set();
  try {
    for (const route of routes) {
      let target;
      try {
        target = new URL(route, base).href;
      } catch {
        pages.push({ route, error: '路由无法解析' });
        continue;
      }
      if (!isLoopbackUrl(target) || new URL(target).origin !== base.origin) {
        pages.push({ route, error: '路由必须与 --url 同源且位于回环地址' });
        continue;
      }
      let slug = slugFor(route);
      let suffix = 2;
      while (usedSlugs.has(slug)) slug = `${slugFor(route)}-${suffix++}`;
      usedSlugs.add(slug);
      const context = await browser.newContext({ viewport, serviceWorkers: 'block' });
      const page = await context.newPage();
      page.setDefaultTimeout(15000);
      try {
        await withTimeout(
          (async () => {
            await page.goto(target, { waitUntil: 'load', timeout: 15000 });
            await page.waitForTimeout(150);
            const title = await page.title();
            const png = await page.screenshot({ fullPage: true });
            const html = await snapshotHtml(page);
            const tokens = await collectTokens(page);
            mergeTokens(tokensTotal, tokens);
            pages.push({
              route,
              url: target,
              slug,
              title,
              screenshot: `screenshots/${slug}.png`,
              html: `pages/${slug}.html`,
              html_bytes: Buffer.byteLength(html),
              tokens,
              _png: png,
              _html: html,
            });
          })(),
          ROUTE_TIMEOUT_MS,
          `路由抓取超过 ${ROUTE_TIMEOUT_MS}ms 上限`,
        );
      } catch (error) {
        pages.push({ route, error: error.message });
      } finally {
        await context.close();
      }
    }
  } finally {
    await browser.close();
  }

  const accepted = pages.filter((page) => !page.error && !page.error?.message);
  const skippedLocked = [];
  const skippedSigned = [];
  const skippedOversize = [];
  const canvasPages = [];
  const signedPaths = canvasDir ? await signedCanvasPaths(rootReal, dataRoot) : new Set();
  let signedCanvas = false;
  if (canvasDir) {
    const signedPrefix = canvasRel.replace(/\/+$/, '') + '/';
    signedCanvas = [...signedPaths].some((path) => path.startsWith(signedPrefix));
    if (signedCanvas) signedPaths.add(signedPrefix + 'canvas.json');
    for (const page of accepted) {
      let locked = hasLockedMarker(page._html || '');
      if (!locked) {
        try {
          locked = hasLockedMarker(await fs.readFile(path.join(canvasDir, page.slug + '.html'), 'utf8'));
        } catch {
          /* 画布尚无该页 */
        }
      }
      const pageRel = relativeTo(rootReal, path.join(canvasDir, page.slug + '.html'));
      if (locked) skippedLocked.push({ route: page.route, slug: page.slug });
      else if (signedCanvas || signedPaths.has(pageRel)) skippedSigned.push({ route: page.route, slug: page.slug });
      else canvasPages.push(page);
    }
  }
  for (const page of accepted) {
    if (page._png && page._png.length > 4 * 1024 * 1024) {
      skippedOversize.push({ route: page.route, slug: page.slug, bytes: page._png.length });
      page.screenshot = null;
      page.screenshot_omitted = 'oversize';
    }
  }

  const generatedAt = new Date().toISOString();
  const tokensText = JSON.stringify(
    { schema_version: 1, generated_at: generatedAt, viewport, tokens: serialiseTokens(tokensTotal) },
    null,
    2,
  );
  const manifest = {
    schema_version: 1,
    generated_at: generatedAt,
    source_url: values.url,
    viewport,
    routes,
    pages: pages.map(({ _png, _html, ...rest }) => rest),
    tokens: 'tokens.json',
    ...(canvasDir ? { canvas_dir: canvasRel } : {}),
    ...(skippedLocked.length ? { skipped_locked: skippedLocked } : {}),
    ...(skippedSigned.length ? { skipped_signed: skippedSigned } : {}),
    ...(skippedOversize.length ? { skipped_oversize: skippedOversize } : {}),
  };
  const manifestText = JSON.stringify(manifest, null, 2);

  const pending = new Map();
  const addText = (rel, text) => pending.set(rel, { path: rel, content: text });
  const addBase64 = (rel, buffer) => pending.set(rel, { path: rel, content: buffer.toString('base64'), encoding: 'base64' });
  for (const page of accepted) {
    if (page._png && page.screenshot !== null) addBase64(relativeTo(rootReal, path.join(outDir, 'screenshots', page.slug + '.png')), page._png);
    addText(relativeTo(rootReal, path.join(outDir, 'pages', page.slug + '.html')), page._html);
  }
  addText(relativeTo(rootReal, path.join(outDir, 'tokens.json')), tokensText);
  addText(relativeTo(rootReal, path.join(outDir, 'capture-manifest.json')), manifestText);

  if (canvasDir && !signedCanvas) {
    for (const page of canvasPages) {
      addText(relativeTo(rootReal, path.join(canvasDir, page.slug + '.html')), page._html);
    }
    const canvasFile = path.join(canvasDir, 'canvas.json');
    let canvas = { version: 1, pages: [], links: [] };
    let canvasText = null;
    try {
      canvasText = await fs.readFile(canvasFile, 'utf8');
    } catch (error) {
      if (error.code !== 'ENOENT') throw error;
    }
    if (canvasText !== null) {
      let existing = null;
      try {
        existing = JSON.parse(canvasText);
      } catch {
        existing = null;
      }
      if (!(existing?.version === 1 && Array.isArray(existing.pages))) {
        output({ ok: false, code: 'INVALID_CANVAS_CONFIG', hint: '目标 canvas.json 损坏，不能当作空白画布新建；先修复或归档旧画布' }, 1);
        return;
      }
      canvas = {
        version: 1,
        title: existing.title || '抓取快照画布',
        pages: existing.pages,
        links: Array.isArray(existing.links) ? existing.links : [],
      };
    }
    for (const page of canvasPages) {
      const file = page.slug + '.html';
      if (!canvas.pages.some((entry) => entry?.file === file)) {
        canvas.pages.push({
          file,
          title: String(page.title || file).slice(0, 120),
          size: [viewport.width, viewport.height],
        });
      }
    }
    addText(relativeTo(rootReal, canvasFile), JSON.stringify(canvas, null, 2));
  }

  const artifacts = [...pending.values()];
  const operationId = `capture-snapshot-${createHash('sha256')
    .update(JSON.stringify({ revision, artifacts }))
    .digest('hex')
    .slice(0, 20)}`;
  const request = {
    operation_id: operationId,
    expected_revision: revision,
    reason: 'capture-snapshot 运行态快照（M1 事务）',
    records: [],
    artifacts,
    auto_apply: true,
  };
  if (Buffer.byteLength(JSON.stringify(request)) > 8 * 1024 * 1024) {
    output({ ok: false, code: 'CAPTURE_LIMIT_EXCEEDED', hint: '一次快照超过 8 MiB 事务上限：减少路由或缩小视口后重试' }, 1);
    return;
  }
  let applied;
  try {
    applied = cliCall(binary, rootReal, 'changes_prepare', request);
  } catch (error) {
    output({ ok: false, code: error.code || 'M1_WRITE_FAILED', hint: error.message }, 1);
    return;
  }
  const failures = pages.filter((page) => page.error);
  const manifestRel = relativeTo(rootReal, path.join(outDir, 'capture-manifest.json'));
  output({
    ok: failures.length === 0,
    manifest: manifestRel,
    pages: accepted.length,
    failures: failures.map((page) => ({ route: page.route, error: page.error })),
    tokens: 'tokens.json',
    ...(canvasDir ? { canvas_dir: canvasRel } : {}),
    skipped_locked: skippedLocked,
    skipped_signed: skippedSigned,
    skipped_signed_canvas: signedCanvas,
    skipped_oversize: skippedOversize,
    operation_id: operationId,
    revision: applied.revision,
  }, failures.length ? 1 : 0);
}

if (process.argv[1] && import.meta.url === pathToFileURL(path.resolve(process.argv[1])).href) {
  main().catch((error) => output({ ok: false, code: error.code || 'CAPTURE_FAILED', hint: error.message }, 1));
}
