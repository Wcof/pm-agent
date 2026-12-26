import fs from 'node:fs/promises';
import path from 'node:path';
import http from 'node:http';
import { createHash } from 'node:crypto';
import { createRequire } from 'node:module';
import { pathToFileURL, fileURLToPath } from 'node:url';
import { parseArgs, isDeepStrictEqual } from 'node:util';
import { execFileSync } from 'node:child_process';

const hash = bytes => createHash('sha256').update(bytes).digest('hex');
export const BROWSER_CHECKS = ['browser_interaction', 'business_content', 'accessibility', 'layout'];

export function artifactsRootFor(manifest, root) {
  const parts = String(manifest.path || '').split('/');
  const index = parts.indexOf('artifacts');
  if (index < 0 || index === parts.length - 1) throw new Error('manifest.path must be under an artifacts directory');
  return path.resolve(root, parts.slice(0, index + 1).join('/'));
}

export function registeredBrowserChecks(manifest) {
  return BROWSER_CHECKS.filter(check => (manifest.verification_cases || []).some(item => item.check === check));
}

function evidenceFilenamePart(value) {
  return String(value || 'artifact').replace(/[^A-Za-z0-9_.-]/g, '_');
}

async function defaultEvidenceOutput(root, manifest, check) {
  const base = path.join(artifactsRootFor(manifest, root), '.evidence', evidenceFilenamePart(manifest.id));
  await fs.mkdir(base, { recursive: true });
  const stamp = new Date().toISOString().replace(/[-:.]/g, '').replace('T', '-').replace('Z', '');
  let candidate = path.join(base, `${check}-${stamp}`);
  let suffix = 1;
  while (true) {
    try {
      await fs.access(candidate);
      candidate = path.join(base, `${check}-${stamp}-${suffix++}`);
    } catch {
      return candidate;
    }
  }
}

export async function pruneEvidenceRuns({ root, manifest, keep = 2 }) {
  const canonical = await fs.realpath(root);
  const base = path.join(artifactsRootFor(manifest, canonical), '.evidence', evidenceFilenamePart(manifest.id));
  let entries;
  try {
    entries = await fs.readdir(base, { withFileTypes: true });
  } catch (error) {
    if (error?.code === 'ENOENT') return { removed: [], kept: [] };
    throw error;
  }
  const rows = [];
  for (const entry of entries) {
    if (!entry.isDirectory()) continue;
    const full = path.join(base, entry.name);
    const stat = await fs.stat(full);
    rows.push({ name: entry.name, full, mtimeMs: stat.mtimeMs });
  }
  rows.sort((a, b) => b.mtimeMs - a.mtimeMs || b.name.localeCompare(a.name));
  const recent = new Set(rows.slice(0, keep).map(row => row.name));
  const manifestText = JSON.stringify(manifest);
  const referenced = new Set(
    rows
      .filter(row => manifestText.includes(path.relative(canonical, row.full).split(path.sep).join('/')))
      .map(row => row.name),
  );
  const removed = [];
  for (const row of rows) {
    if (recent.has(row.name) || referenced.has(row.name)) continue;
    await fs.rm(row.full, { recursive: true, force: true });
    removed.push(row.name);
  }
  return { removed, kept: rows.filter(row => !removed.includes(row.name)).map(row => row.name) };
}

/** Resolve only registered JSON pointers; missing observations never become truthy successes. */
export function evaluateAssertions(testCase, observations) {
  const read = pointer => {
    if (!pointer.startsWith('/')) return undefined;
    let value = observations;
    for (const part of pointer.slice(1).split('/').map(p => p.replace(/~1/g, '/').replace(/~0/g, '~'))) {
      if (value === null || typeof value !== 'object' || !Object.hasOwn(value, part)) return undefined;
      value = value[part];
    }
    return value;
  };
  return Object.fromEntries(testCase.assertions.map(assertion => {
    const left = read(assertion.pointer);
    const right = assertion.operand.kind === 'literal' ? assertion.operand.value : read(assertion.operand.pointer);
    let passed = false;
    if (left !== undefined && right !== undefined) {
      switch (assertion.operator) {
        case 'equal': passed = isDeepStrictEqual(left, right); break;
        case 'not_equal': passed = left !== null && right !== null && !isDeepStrictEqual(left, right); break;
        case 'contains': passed = typeof left === 'string' && typeof right === 'string' ? left.includes(right) : Array.isArray(left) && left.some(value => isDeepStrictEqual(value, right)); break;
        case 'at_least': passed = typeof left === 'number' && typeof right === 'number' && left >= right; break;
        case 'at_most': passed = typeof left === 'number' && typeof right === 'number' && left <= right; break;
        default: throw new Error(`Unsupported assertion: ${assertion.operator}`);
      }
    }
    return [assertion.id, passed];
  }));
}

/** Execute registered UI steps in isolated storage; output observations, never alter project task state. */
async function auditPageStructure(page) {
  return page.evaluate(() => {
    const hidden = (node) => {
      for (let item = node; item && item !== document.documentElement; item = item.parentElement) {
        const style = getComputedStyle(item);
        if (style.display === 'none' || style.visibility === 'hidden') return true;
      }
      return false;
    };
    const brokenImages = [...document.images]
      .filter((img) => !hidden(img) && (!img.complete || img.naturalWidth === 0 || (img.getAttribute('src') || '') === ''))
      .map((img) => ({ src: img.getAttribute('src') || '', alt: img.getAttribute('alt') || '', id: img.id || '' }));
    const idCounts = new Map();
    for (const node of document.querySelectorAll('[id]')) if (node.id) idCounts.set(node.id, (idCounts.get(node.id) || 0) + 1);
    const duplicateIds = [...idCounts].filter(([, count]) => count >= 2).sort((a, b) => b[1] - a[1]);
    const containers = [...new Set(document.querySelectorAll('section.page, [data-page]'))];
    const hiddenPages = containers.filter((node) => getComputedStyle(node).display === 'none' || !node.classList.contains('active'));
    return {
      broken_images: brokenImages.length,
      broken_image_details: brokenImages.slice(0, 20),
      duplicate_ids: duplicateIds.slice(0, 10).map(([id, count]) => ({ id, count })),
      hidden_pages: hiddenPages.length,
    };
  });
}

function recordStructuralAudit(audit, designWarnings, errors) {
  if (audit.broken_images > 0) {
    designWarnings.push({ code: 'BROKEN_IMAGE', message: `可见图片加载失败或 src 为空：${audit.broken_images} 张`, count: audit.broken_images, images: audit.broken_image_details });
    errors.push(`BROKEN_IMAGE: ${audit.broken_images} 张可见图片加载失败或 src 为空`);
  }
  if (audit.duplicate_ids.length > 0) {
    designWarnings.push({ code: 'DUPLICATE_DOM_ID', message: `同一 DOM id 重复出现：${audit.duplicate_ids.map((item) => item.id + '×' + item.count).join('、')}`, count: audit.duplicate_ids.length, ids: audit.duplicate_ids });
    errors.push(`DUPLICATE_DOM_ID: ${audit.duplicate_ids.map((item) => item.id).join('、')}`);
  }
  if (audit.hidden_pages >= 3) {
    designWarnings.push({ code: 'PSEUDO_MULTI_PAGE_SPA', message: `同一 HTML 内有 ${audit.hidden_pages} 个隐藏的跨页容器`, count: audit.hidden_pages });
  }
}

export async function runBrowserVerification({ root, manifestPath, outputDir, playwrightModule, channel = 'chromium', check = 'browser_interaction', prune = true, browser: sharedBrowser = null, preview = false, pages = [], page = null }) {
  root = await fs.realpath(root);
  const pageFilter = new Set([pages, page]
    .flatMap(value => Array.isArray(value) ? value : value == null ? [] : [value])
    .flatMap(value => String(value).split(','))
    .map(value => value.trim())
    .filter(Boolean));
  const resolve = async relative => {
    const absolute = await fs.realpath(path.resolve(root, relative));
    if (!absolute.startsWith(root + path.sep)) throw new Error(`Path escapes project: ${relative}`);
    return absolute;
  };
  const manifest = JSON.parse(await fs.readFile(await resolve(manifestPath), 'utf8'));
  if (manifest.schema_version !== 3 || manifest.kind !== 'prototype') throw new Error('Register a protocol 3 prototype before execution');
  if (!/^[a-f0-9]{64}$/.test(manifest.verification_digest)) throw new Error('Missing verification contract digest; register the artifact first');
  if (!['browser_interaction', 'business_content', 'accessibility', 'layout'].includes(check)) throw new Error('Visual and business judgement require an actual reviewer; this runner does not approve them');
  let cases = manifest.verification_cases.filter(c => c.check === check);
  if (pageFilter.size) {
    const known = new Set(manifest.prototype_plan.pages.map(item => item.id));
    const unknown = [...pageFilter].filter(id => !known.has(id));
    if (unknown.length) throw new Error(`Unknown --page: ${unknown.join(', ')}；known: ${[...known].join(', ')}`);
    cases = cases.filter(c => c.steps.some(step => step.action === 'open' && pageFilter.has(step.page)));
  }
  if (!cases.length) throw new Error(`No registered cases for ${check}`);
  const identifiers = [...cases.map(c => c.id), ...manifest.prototype_plan.pages.map(p => p.id), ...manifest.prototype_plan.viewports.map(v => v.id), ...cases.flatMap(c => c.steps.filter(step => 'id' in step).map(step => step.id))];
  if (identifiers.some(id => typeof id !== 'string' || !/^[A-Za-z0-9_-]{1,100}$/.test(id))) throw new Error('Invalid case, page, viewport or observation identifier');
  const files = new Map();
  const initialFileDigests = {};
  for (const [relative, expected] of Object.entries(manifest.file_digests)) {
    const absolute = await resolve(relative);
    const bytes = await fs.readFile(absolute);
    const actual = hash(bytes);
    if (!preview && actual !== expected) throw new Error(`Artifact changed: ${relative}`);
    initialFileDigests[relative] = actual;
    files.set(relative, { absolute, bytes });
  }
  const artifactDigest = files.size === 1 ? Object.values(initialFileDigests)[0] : hash(Buffer.from(JSON.stringify(Object.fromEntries(Object.keys(manifest.file_digests).sort().map(key => [key, initialFileDigests[key]])))));
  if (!preview && artifactDigest !== manifest.artifact_digest) throw new Error('Manifest artifact digest mismatch');
  const artifactsRoot = artifactsRootFor(manifest, root);
  const sourceDirectory = path.resolve(root, path.dirname(manifest.path));
  const output = outputDir ? path.resolve(root, outputDir) : await defaultEvidenceOutput(root, manifest, check);
  const evidenceDir = path.join(artifactsRoot, '.evidence') + path.sep;
  const sanctionedEvidenceOutput = output.startsWith(evidenceDir);
  if ((output === sourceDirectory || output.startsWith(sourceDirectory + path.sep)) && !sanctionedEvidenceOutput) {
    throw new Error('Evidence outputDir must NOT be inside the prototype source directory; use pm/artifacts/.evidence/<artifact-id>/<check>-<run>');
  }
  if (!output.startsWith(artifactsRoot + path.sep)) throw new Error(`Evidence outputDir must stay under artifactsRoot (${path.relative(root, artifactsRoot)}); use pm/artifacts/.evidence/<artifact-id>/<check>-<run>`);
  // Re-runs get a new directory, so failed evidence is never silently overwritten.
  await fs.mkdir(path.dirname(output), { recursive: true });
  await resolve(path.relative(root, path.dirname(output)));
  await fs.mkdir(output);
  const relative = filename => path.relative(root, path.join(output, filename)).split(path.sep).join('/');
  const require = createRequire(path.join(root, 'package.json'));
  const { chromium } = require(playwrightModule || 'playwright');
  let browser = sharedBrowser;
  const server = http.createServer((request, response) => {
    let file;
    try { file = files.get(decodeURIComponent(new URL(request.url, 'http://localhost').pathname.slice(1))); } catch { response.writeHead(400).end(); return; }
    if (!file) { response.writeHead(404).end(); return; }
    const types = { '.html': 'text/html; charset=utf-8', '.css': 'text/css', '.js': 'application/javascript', '.json': 'application/json', '.svg': 'image/svg+xml', '.png': 'image/png' };
    response.setHeader('Content-Type', types[path.extname(file.absolute)] || 'application/octet-stream');
    response.end(file.bytes);
  });
  await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
  const base = `http://127.0.0.1:${server.address().port}`;
  const results = [], errorsByCase = [], failures = [];
  const designWarnings = [];
  const chromeByPage = new Map();
  try {
    if (!browser) browser = await chromium.launch({ headless: true, ...(channel === 'chromium' ? {} : { channel }) });
    for (const testCase of cases) {
      const observations = {}, errors = [], attachments = [];
      const viewport = manifest.prototype_plan.viewports[0];
      const first = testCase.steps[0];
      const { fixed_time_ms: fixedTime, timezone_id: timezoneId } = first?.action === 'open' ? first : {};
      const context = await browser.newContext({ viewport: { width: viewport.width, height: viewport.height }, timezoneId, serviceWorkers: 'block', acceptDownloads: true });
      const page = await context.newPage();
      if (fixedTime != null) {
        if (!Number.isSafeInteger(fixedTime) || testCase.steps.some(step => step.action === 'advance_time')) throw new Error('Invalid fixed clock');
        await page.clock.setFixedTime(new Date(fixedTime));
      } else if (testCase.steps.some(step => step.action === 'advance_time')) {
        await page.clock.install({ time: new Date() });
      }
      page.setDefaultTimeout(5000);
      page.setDefaultNavigationTimeout(10000);
      context.on('page', popup => { errors.push(`Unexpected popup: ${popup.url()}`); void popup.close(); });
      page.on('pageerror', error => errors.push(`Page error: ${error.message}`));
      await context.route('**/*', async route => {
        const url = new URL(route.request().url());
        if (url.origin !== base || !files.has(decodeURIComponent(url.pathname.slice(1)))) {
          if (!url.pathname.endsWith('/favicon.ico')) errors.push(`Unregistered resource or route: ${url.pathname}`);
          await route.abort();
        } else await route.continue();
      });
      const open = async id => {
        const target = manifest.prototype_pages[id] || (manifest.prototype_plan.pages.some(p => p.id === id) ? manifest.path : null);
        if (!target) throw new Error(`Unknown page: ${id}`);
        await page.goto(`${base}/${target}`);
      };
      try {
        if (check === 'layout') {
          observations.layout = [];
          for (const target of manifest.prototype_plan.viewports) {
            await page.setViewportSize({ width: target.width, height: target.height });
            for (const planned of manifest.prototype_plan.pages.filter(item => !pageFilter.size || pageFilter.has(item.id))) {
              await open(planned.id);
              const measurement = await page.evaluate(() => ({ width: innerWidth, height: innerHeight, document_width: document.documentElement.scrollWidth }));
              recordStructuralAudit(await auditPageStructure(page), designWarnings, errors);
              const screenshot = relative(`${testCase.id}-${planned.id}-${target.id}.png`);
              await page.screenshot({ path: path.join(root, screenshot), fullPage: false });
              attachments.push(screenshot);
              observations.layout.push({ page: planned.id, viewport: target.id, ...measurement, screenshot });
              if (!chromeByPage.has(planned.id)) {
                chromeByPage.set(planned.id, await page.evaluate(() => ({
                  avatar: (document.querySelector('.avatar')?.textContent || '').trim(),
                  brand: (document.querySelector('.brand')?.textContent || document.querySelector('header h1')?.textContent || '').trim(),
                })));
              }
              if (measurement.document_width > target.width + 1 || measurement.document_width < target.width) errors.push(`Layout overflow: ${planned.id}/${target.id} ${measurement.document_width}/${target.width}`);
            }
          }
          observations.measured = observations.layout.length;
          if (chromeByPage.size > 1) {
            const rows = [...chromeByPage].map(([page, chrome]) => ({ page, ...chrome }));
            const avatars = new Set(rows.map(row => row.avatar));
            const brands = new Set(rows.map(row => row.brand));
            if (avatars.size > 1 || brands.size > 1) {
              designWarnings.push({
                code: 'INCONSISTENT_GLOBAL_CHROME',
                message: '同一系统的顶部 .avatar 文本或品牌名（.brand / header h1）跨页不一致',
                pages: rows,
                avatars: Object.fromEntries(rows.map(row => [row.page, row.avatar])),
                brands: Object.fromEntries(rows.map(row => [row.page, row.brand])),
              });
            }
          }
        } else {
          if (!testCase.steps.length) throw new Error('No registered executable steps');
          observations._execution = [];
          for (const step of testCase.steps) {
            if ('id' in step && Object.hasOwn(observations, step.id)) throw new Error(`Duplicate observation: ${step.id}`);
            switch (step.action) {
              case 'open': await open(step.page); break;
              case 'click': await page.locator(step.selector).click(); break;
              case 'fill': await page.locator(step.selector).fill(step.value); break;
              case 'select': await page.locator(step.selector).selectOption(step.value); break;
              case 'check': await page.locator(step.selector).check(); break;
              case 'press': await page.locator(step.selector).press(step.key); break;
              case 'wait_for': await page.locator(step.selector).waitFor({ state: 'visible' }); break;
              case 'reload': await page.reload(); break;
              case 'advance_time': {
                if (!Number.isSafeInteger(step.milliseconds) || step.milliseconds < 1 || step.milliseconds > 31_536_000_000) throw new Error('Clock advance must be between 1 ms and 365 days');
                const before = await page.evaluate(() => Date.now());
                await page.clock.fastForward(step.milliseconds);
                const after = await page.evaluate(() => Date.now());
                (observations._clock ??= []).push({ before, after, milliseconds: step.milliseconds });
                break;
              }
              case 'observe': {
                const locator = page.locator(step.selector);
                const count = await locator.count();
                const visible = count === 1 && await locator.isVisible();
                const text = count === 1 ? await locator.textContent() : null;
                const attributes = count === 1 ? await locator.evaluate(element => Object.fromEntries(Array.from(element.attributes, a => [a.name, a.value]))) : {};
                const raw = step.storage_key ? await page.evaluate(key => localStorage.getItem(key), step.storage_key) : null;
                const details = count === 1 ? await locator.evaluate(element => {
                  const box = element.getBoundingClientRect();
                  return {
                    focused: document.activeElement === element,
                    value: element.value ?? null,
                    in_viewport: box.top >= 0 && box.left >= 0 && box.bottom <= innerHeight && box.right <= innerWidth,
                  };
                }) : {};
                const observation = { url: new URL(page.url()).pathname, count, visible, text, attributes, storage: raw === null ? null : JSON.parse(raw),
                  ...details, in_viewport: visible && details.in_viewport, enabled: count === 1 && await locator.isEnabled() };
                if (count > 1) observation.warning = `selector matched ${count} elements; use a unique #id selector`;
                if (step.screenshot) {
                  const screenshot = relative(testCase.id + '-' + step.id + '.png');
                  await page.screenshot({ path: path.join(root, screenshot), scale: 'css', fullPage: false });
                  attachments.push(screenshot);
                  observation.screenshot = screenshot;
                }
                observations[step.id] = observation;
                break;
              }
              case 'download': {
                const [download] = await Promise.all([page.waitForEvent('download'), page.locator(step.selector).click()]);
                const file = relative(`${testCase.id}-${step.id}.download`);
                await download.saveAs(path.join(root, file));
                const bytes = await fs.readFile(path.join(root, file));
                if (bytes.length > 4 * 1024 * 1024) throw new Error('Download exceeds 4 MiB');
                attachments.push(file);
                observations[step.id] = { filename: download.suggestedFilename(), bytes: bytes.length, text: bytes.toString('utf8') };
                break;
              }
              case 'request_example': {
                const code = await page.locator(step.selector).innerText();
                if (step.language === 'node' || step.language === 'javascript') {
                  // Execute the displayed example only inside an empty browser context. All requests are intercepted.
                  const sandbox = await browser.newContext({ serviceWorkers: 'block' });
                  const requests = [];
                  try {
                    await sandbox.route('**/*', async route => {
                      const request = route.request(), url = new URL(request.url());
                      const query = {};
                      for (const [key, value] of url.searchParams) (query[key] ??= []).push(value);
                      let body = request.postData();
                      if (body !== null) {
                        try { body = JSON.parse(body); }
                        catch { errors.push('Request example body is not valid JSON'); }
                      }
                      requests.push({ method: request.method(), path: url.pathname, query, headers: request.headers(), body });
                      await route.fulfill({ status: 200, contentType: 'application/json', body: '{"data":[]}' });
                    });
                    const examplePage = await sandbox.newPage();
                    const timer = setTimeout(() => { void sandbox.close(); }, 5000);
                    try { await examplePage.evaluate(async source => { await new Function(`return (async () => {${source}\n})()` )(); }, code); }
                    finally { clearTimeout(timer); }
                    if (requests.length !== 1) throw new Error('Example must make exactly one request');
                    observations[step.id] = requests[0];
                  } finally { await sandbox.close(); }
                } else {
                  const parser = fileURLToPath(new URL('./request-example.py', import.meta.url));
                  observations[step.id] = JSON.parse(execFileSync('python3', ['-I', parser], { input: JSON.stringify({ language: step.language, code }), encoding: 'utf8', stdio: 'pipe', timeout: 5000, maxBuffer: 1024 * 1024 }));
                }
                break;
              }
              default: throw new Error(`Unsupported step: ${step.action}`);
            }
            observations._execution.push(step);
          }
        }
        recordStructuralAudit(await auditPageStructure(page), designWarnings, errors);
      } catch (error) { errors.push(error.message); }
      finally { await context.close(); }
      const log = { schema_version: 1, target_digest: artifactDigest, verification_digest: manifest.verification_digest, executor: 'pm-studio-browser', case_id: testCase.id, observations, errors, attachments };
      const logfile = relative(`${testCase.id}.observations.json`);
      await fs.writeFile(path.join(root, logfile), JSON.stringify(log, null, 2));
      const actual = evaluateAssertions(testCase, observations);
      results.push({ case_id: testCase.id, actual, evidence: [logfile] });
      // Keep observed values and raw expectations in the local evidence and manifest.
      for (const { id, pointer, operator } of testCase.assertions) {
        if (actual[id] !== testCase.expected[id]) {
          failures.push({ case_id: testCase.id, assertion_id: id, pointer, operator,
            expected: testCase.expected[id], actual: actual[id], evidence: logfile });
        }
      }
      errorsByCase.push({ case_id: testCase.id, errors });
    }
    for (const [file, initial] of Object.entries(initialFileDigests)) {
      if (hash(await fs.readFile(await resolve(file))) !== initial) throw new Error(`Artifact changed during execution: ${file}`);
    }
    const passed = results.every((result, index) => isDeepStrictEqual(result.actual, cases[index].expected) && errorsByCase[index].errors.length === 0);
    const reportfile = relative(`${check}.json`);
    await fs.writeFile(path.join(root, reportfile), JSON.stringify({ schema_version: 2, target_digest: artifactDigest, verification_digest: manifest.verification_digest, executor: 'pm-studio-browser', check, results }, null, 2));
    const report = { target_digest: artifactDigest, executor: 'pm-studio-browser', check, status: passed ? 'passed' : 'failed', evidence: [reportfile], limitations: ['只证明登记步骤和断言；不替代业务完整性与视觉审查'], ...(preview ? { preview: true } : {}) };
    await fs.writeFile(path.join(output, 'submission.json'), JSON.stringify({ id: manifest.id, reports: [report], ...(preview ? { preview: true } : {}) }, null, 2));
    if (prune) await pruneEvidenceRuns({ root, manifest, keep: 2 });
    return { report, errors: errorsByCase, failures, design_warnings: designWarnings, submission: relative('submission.json'), ...(preview ? { preview: true } : {}) };
  } finally {
    if (browser && !sharedBrowser) await browser.close();
    await new Promise(resolve => server.close(resolve));
  }
}

/** `--all`：按 manifest 已登记的浏览器检查项顺序执行，复用同一浏览器，输出可直接回填的 summary.json。 */
export async function runAllBrowserVerifications({ root, manifestPath, playwrightModule, channel = 'chromium', prune = true, preview = false, pages = [], page = null }) {
  root = await fs.realpath(root);
  const manifestAbs = await fs.realpath(path.resolve(root, manifestPath));
  if (!manifestAbs.startsWith(root + path.sep)) throw new Error('Manifest escapes project');
  const manifest = JSON.parse(await fs.readFile(manifestAbs, 'utf8'));
  const checks = registeredBrowserChecks(manifest);
  if (!checks.length) throw new Error('Manifest 没有登记的浏览器检查项（browser_interaction / business_content / accessibility / layout）');
  const { chromium } = createRequire(path.join(root, 'package.json'))(playwrightModule || 'playwright');
  const browser = await chromium.launch({ headless: true, ...(channel === 'chromium' ? {} : { channel }) });
  const items = [];
  try {
    for (const check of checks) {
      const result = await runBrowserVerification({ root, manifestPath, playwrightModule, channel, check, prune, browser, preview, pages, page });
      items.push({
        check: result.report.check,
        status: result.report.status,
        evidence: result.report.evidence,
        report: result.report,
        failed_assertions: result.failures || [],
        design_warnings: result.design_warnings || [],
      });
    }
  } finally {
    await browser.close();
  }
  const summary = {
    schema_version: 1,
    artifact_id: manifest.id,
    generated_at: new Date().toISOString(),
    checks: items,
    reports: items.map(item => item.report),
    failed_assertions: items.flatMap(item => item.failed_assertions.map(failure => ({ check: item.check, ...failure }))),
    design_warnings: items.flatMap(item => item.design_warnings.map(warning => ({ check: item.check, ...warning }))),
    ...(preview ? { preview: true } : {}),
  };
  const summaryPath = path.join(artifactsRootFor(manifest, root), '.evidence', evidenceFilenamePart(manifest.id), 'summary.json');
  await fs.mkdir(path.dirname(summaryPath), { recursive: true });
  await fs.writeFile(summaryPath, JSON.stringify(summary, null, 2));
  return { ...summary, summary_file: path.relative(root, summaryPath).split(path.sep).join('/') };
}

if (process.argv[1] && import.meta.url === pathToFileURL(path.resolve(process.argv[1])).href) {
  try {
    const { values } = parseArgs({ options: { root: { type: 'string' }, manifest: { type: 'string' }, output: { type: 'string' }, check: { type: 'string', default: 'browser_interaction' }, playwright: { type: 'string' }, channel: { type: 'string', default: 'chromium' }, all: { type: 'boolean' }, 'no-prune': { type: 'boolean' }, preview: { type: 'boolean' }, page: { type: 'string', multiple: true } } });
    if (values.all || values.check === 'all') {
      const summary = await runAllBrowserVerifications({ root: values.root, manifestPath: values.manifest, playwrightModule: values.playwright, channel: values.channel, prune: !values['no-prune'], preview: values.preview === true, pages: values.page ?? [] });
      console.log(JSON.stringify(summary, null, 2));
      process.exitCode = summary.checks.every(item => item.status === 'passed') ? 0 : 1;
    } else {
      const result = await runBrowserVerification({ root: values.root, manifestPath: values.manifest, outputDir: values.output, check: values.check, playwrightModule: values.playwright, channel: values.channel, prune: !values['no-prune'], preview: values.preview === true, pages: values.page ?? [] });
      console.log(JSON.stringify(result, null, 2));
      process.exitCode = result.report.status === 'passed' ? 0 : 1;
    }
  } catch (error) { console.error(error.message); process.exitCode = 2; }
}
