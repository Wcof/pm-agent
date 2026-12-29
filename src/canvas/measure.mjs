// design_measure：用本机 Playwright 在真实 Chrome 中做一次有界的空间测量。
// 只读；不修改原型文件。所有外部网络请求都会被 page.route 阻断。
import http from 'node:http';
import fs from 'node:fs';
import path from 'node:path';
import { createRequire } from 'node:module';

const TYPES = {
  '.html': 'text/html; charset=utf-8',
  '.htm': 'text/html; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.mjs': 'text/javascript; charset=utf-8',
  '.json': 'application/json; charset=utf-8',
  '.png': 'image/png',
  '.jpg': 'image/jpeg',
  '.jpeg': 'image/jpeg',
  '.gif': 'image/gif',
  '.webp': 'image/webp',
  '.avif': 'image/avif',
  '.svg': 'image/svg+xml',
  '.woff': 'font/woff',
  '.woff2': 'font/woff2',
  '.ttf': 'font/ttf',
  '.mp4': 'video/mp4',
  '.webm': 'video/webm',
};

function makeError(code, message) {
  const error = new Error(message);
  error.code = code;
  return error;
}

export async function measure(payload, { timeoutMs = 15000 } = {}) {
  const { root, directory, file, state = null, viewport = null, selectors = null, screenshotPath = null } = payload;
  const base = path.join(root, directory);
  const textOf = (x) => (x || '').replace(/\s+/g, ' ').trim().slice(0, 120);

  let server = null;
  let browser = null;
  let page = null;
  const hard = new Promise((_, reject) => {
    const timer = setTimeout(() => reject(makeError('MEASURE_TIMEOUT', `design_measure 超过 ${timeoutMs}ms 未完成`)), timeoutMs);
    timer.unref?.();
  });

  const work = (async () => {
    server = http.createServer((req, res) => {
      try {
        const pathname = decodeURIComponent(new URL(req.url, 'http://127.0.0.1').pathname.slice(1));
        const target = path.normalize(path.join(base, pathname));
        if (target !== base && !target.startsWith(base + path.sep)) {
          res.writeHead(404).end();
          return;
        }
        const data = fs.readFileSync(target);
        res.setHeader('Content-Type', TYPES[path.extname(target).toLowerCase()] || 'application/octet-stream');
        res.setHeader('Cache-Control', 'no-store');
        res.end(data);
      } catch {
        res.writeHead(404).end();
      }
    });
    await new Promise((resolve, reject) => {
      const failed = error => reject(['EPERM', 'EACCES'].includes(error.code)
        ? makeError('MEASURE_UNAVAILABLE', '当前环境不允许监听本机预览端口：' + error.message)
        : error);
      server.once('error', failed);
      server.listen(0, '127.0.0.1', () => {
        server.off('error', failed);
        resolve();
      });
    });
    const origin = 'http://127.0.0.1:' + server.address().port;

    let pw;
    try {
      pw = createRequire(path.join(root, 'package.json'))(process.env.PM_STUDIO_PLAYWRIGHT || 'playwright');
    } catch (error) {
      throw makeError(
        'MEASURE_UNAVAILABLE',
        '本机未安装 Playwright，无法使用 design_measure；请安装 Playwright 或设置 PM_STUDIO_PLAYWRIGHT 为模块绝对路径（' + error.message + '）',
      );
    }
    const channel = process.env.PM_STUDIO_BROWSER || 'chromium';
    browser = await pw.chromium.launch({ headless: true, ...(channel === 'chromium' ? {} : { channel }) });
    page = await browser.newPage({ viewport: { width: viewport?.[0] || 1920, height: viewport?.[1] || 1080 } });
    page.setDefaultTimeout(Math.max(1000, timeoutMs - 2000));
    await page.route('**/*', (route) => {
      try {
        const url = new URL(route.request().url());
        if (url.origin === origin || url.protocol === 'data:' || url.protocol === 'blob:') return route.continue();
        return route.abort();
      } catch {
        return route.abort();
      }
    });

    const url = origin + '/' + encodeURIComponent(file) + (state ? '?state=' + encodeURIComponent(state) : '');
    await page.goto(url, { waitUntil: 'load' });

    const raw = await page.evaluate((selectorList) => {
      const round = (n) => Math.round(n * 10) / 10;
      const selectorOf = (node) => {
        if (!(node instanceof Element) || !node.closest('body') || ['html', 'body'].includes(node.localName)) return null;
        const parts = [];
        for (let item = node; item && item !== document.body; item = item.parentElement) {
          if (item.id && /^[a-zA-Z][\w-]*$/.test(item.id) && document.querySelectorAll('#' + CSS.escape(item.id)).length === 1) {
            parts.unshift('#' + item.id);
            return parts.join(' > ');
          }
          const parent = item.parentElement;
          if (!parent) return null;
          const same = [...parent.children].filter((child) => child.localName === item.localName);
          parts.unshift(item.localName + ':nth-of-type(' + (same.indexOf(item) + 1) + ')');
        }
        return ['body', ...parts].join(' > ');
      };
      const nameOf = (node) => {
        const v = node.getAttribute('aria-label') || node.getAttribute('alt') || node.getAttribute('placeholder') || node.getAttribute('title');
        if (v && v.trim()) return v.trim().slice(0, 80);
        const t = (node.innerText || node.textContent || '').replace(/\s+/g, ' ').trim();
        return t ? t.slice(0, 80) : '';
      };
      const styleOf = (node) => {
        const s = getComputedStyle(node);
        return {
          display: s.display,
          position: s.position,
          visibility: s.visibility,
          opacity: s.opacity,
          color: s.color,
          backgroundColor: s.backgroundColor,
          fontSize: s.fontSize,
          fontWeight: s.fontWeight,
          borderRadius: s.borderRadius,
          padding: s.padding,
          border: s.border,
          boxShadow: s.boxShadow,
          gap: s.gap,
          overflow: s.overflow,
          textAlign: s.textAlign,
        };
      };
      const all = [...document.querySelectorAll('body *')].filter(
        (el) => !['SCRIPT', 'STYLE', 'TEMPLATE', 'NOSCRIPT', 'LINK', 'META'].includes(el.tagName),
      );
      const pool = selectorList && selectorList.length
        ? selectorList.flatMap((sel) => [...document.querySelectorAll(sel)])
        : all;
      const seen = new Set();
      const elements = [];
      for (const el of pool) {
        if (seen.has(el) || elements.length >= 400) break;
        seen.add(el);
        const r = el.getBoundingClientRect();
        const s = getComputedStyle(el);
        const style = styleOf(el);
        const visible = s.display !== 'none' && s.visibility !== 'hidden' && Number(s.opacity) > 0 && (r.width > 0 || r.height > 0);
        const clippedByAncestor = (() => {
          let p = el.parentElement;
          while (p && p !== document.body) {
            const ps = getComputedStyle(p);
            if (['hidden', 'clip', 'auto', 'scroll'].includes(ps.overflowX) || ['hidden', 'clip', 'auto', 'scroll'].includes(ps.overflowY)) {
              const pr = p.getBoundingClientRect();
              if (r.left < pr.left - 1 || r.right > pr.right + 1 || r.top < pr.top - 1 || r.bottom > pr.bottom + 1) return true;
            }
            p = p.parentElement;
          }
          return false;
        })();
        elements.push({
          selector: selectorOf(el),
          tag: el.localName,
          name: nameOf(el),
          text: (el.innerText || el.textContent || '').replace(/\s+/g, ' ').trim().slice(0, 200),
          rect: { x: round(r.x), y: round(r.y), width: round(r.width), height: round(r.height) },
          computed: style,
          visible,
          clipped: clippedByAncestor || r.left < -1 || r.top < -1 || r.right > innerWidth + 1 || r.bottom > innerHeight + 1,
        });
      }

      const issues = [];
      const docEl = document.documentElement;
      const scrollWidth = Math.max(docEl.scrollWidth, document.body?.scrollWidth || 0);
      const scrollHeight = Math.max(docEl.scrollHeight, document.body?.scrollHeight || 0);
      const horizontalOverflow = scrollWidth > innerWidth + 1;
      if (horizontalOverflow) {
        issues.push({ code: 'HORIZONTAL_OVERFLOW', message: `页面横向溢出：scrollWidth ${scrollWidth} > viewport ${innerWidth}` });
      }
      const visibleEls = all.filter((el) => {
        const s = getComputedStyle(el);
        const r = el.getBoundingClientRect();
        return s.display !== 'none' && s.visibility !== 'hidden' && Number(s.opacity) > 0 && r.width > 1 && r.height > 1;
      });
      for (const el of visibleEls) {
        const s = getComputedStyle(el);
        const r = el.getBoundingClientRect();
        if (r.left < -1 || r.top < -1 || r.right > innerWidth + 1 || r.bottom > innerHeight + 1) {
          if (!['HTML', 'BODY'].includes(el.tagName))
            issues.push({ code: 'OUT_OF_BOUNDS', selector: selectorOf(el), message: `${nameOf(el) || el.localName} 越出视口` });
        }
        if (
          el.scrollWidth > el.clientWidth + 2 &&
          ['hidden', 'clip'].includes(s.overflowX) &&
          s.textOverflow !== 'ellipsis'
        ) {
          issues.push({ code: 'CLIPPED', selector: selectorOf(el), message: `${nameOf(el) || el.localName} 可能被裁切` });
        }
        if (el.matches('button,a,input,select,textarea') && !nameOf(el) && !el.labels?.length && !el.getAttribute('aria-label') && !el.getAttribute('aria-labelledby') && !el.title) {
          issues.push({ code: 'UNNAMED_CONTROL', selector: selectorOf(el), message: '控件缺少可访问名称' });
        }
        if (el.childElementCount === 0 && el.textContent.trim() && parseFloat(s.fontSize) < 11) {
          issues.push({ code: 'SMALL_FONT', selector: selectorOf(el), message: `${nameOf(el) || el.localName} 字号 ${s.fontSize} < 11px` });
        }
      }
      for (const parent of [document.body, ...document.querySelectorAll('body *')]) {
        if (!parent || !parent.children) continue;
        const kids = [...parent.children].filter((el) => {
          if (el.closest('svg')) return false;
          const s = getComputedStyle(el);
          const r = el.getBoundingClientRect();
          return s.display !== 'none' && s.visibility !== 'hidden' && r.width > 1 && r.height > 1;
        });
        for (let i = 0; i < kids.length && i < 120; i++)
          for (let j = i + 1; j < kids.length && j < 120; j++) {
            const a = kids[i].getBoundingClientRect(), b = kids[j].getBoundingClientRect();
            const ix = Math.min(a.right, b.right) - Math.max(a.left, b.left);
            const iy = Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top);
            if (ix > 4 && iy > 4 && ix * iy > 16) {
              issues.push({ code: 'SIBLING_OVERLAP', selector: selectorOf(kids[i]), message: `${nameOf(kids[i]) || kids[i].localName} 与 ${nameOf(kids[j]) || kids[j].localName} 重叠` });
            }
          }
      }
      // 设计体检：只提示可计算的轻量信号，不增删已有几何字段，也不冒充审美判断。
      const designWarnings = [];
      let contentBottom = 0;
      for (const el of visibleEls) {
        if (['HTML', 'BODY'].includes(el.tagName)) continue;
        const hasText = (el.textContent || '').trim().length > 0;
        const media = ['IMG', 'SVG', 'CANVAS', 'VIDEO', 'INPUT', 'SELECT', 'TEXTAREA', 'BUTTON'].includes(el.tagName);
        if (el.children.length === 0 && (hasText || media)) {
          const r = el.getBoundingClientRect();
          contentBottom = Math.max(contentBottom, Math.min(r.bottom, innerHeight));
        }
      }
      const blankRatio = (innerHeight - contentBottom) / innerHeight;
      if (blankRatio > 0.35) {
        designWarnings.push({
          code: 'EMPTY_VIEWPORT_RATIO',
          message: `主内容区底部留白占视口 ${Math.round(blankRatio * 100)}%，超过 35%`,
          ratio: Math.round(blankRatio * 1000) / 1000,
        });
      }
      const pageScrollable = scrollHeight > innerHeight + 1;
      const clippedBottom = [];
      for (const el of visibleEls) {
        if (['HTML', 'BODY'].includes(el.tagName)) continue;
        const r = el.getBoundingClientRect();
        if (r.bottom <= innerHeight + 1) continue;
        let blocked = !pageScrollable;
        for (let p = el.parentElement; p && p !== document.body; p = p.parentElement) {
          const ps = getComputedStyle(p);
          if (['hidden', 'clip'].includes(ps.overflowY)) {
            blocked = true;
            break;
          }
        }
        if (blocked && clippedBottom.length < 20) clippedBottom.push(selectorOf(el));
      }
      if (clippedBottom.length) {
        designWarnings.push({
          code: 'BOTTOM_CLIPPED_ELEMENT',
          message: '关键卡片或图形底部超出首屏且容器不可滚动裁切',
          selectors: clippedBottom,
        });
      }
      const pageText = (document.body?.innerText || '').replace(/\s+/g, ' ');
      const leaks = ['对应 FR-', '对应FR-', '数据来源：mock', '数据来源: mock', '本原型不引用任何外部图片', '待确认：', '待确认:', '流程演示', '来源标识：', '来源标识:', '评审关注：', '评审关注:', '评审原型', '规则基线：', '规则基线:', '示例读数', '仅作占位演示', '当前会话内示例', '本页状态、进度与信号均为示例', 'P1 预留']
        .filter((text) => pageText.includes(text));
      const leakSelectors = ['.flow-bar', '.review-strip', '[data-trace-ref="flow-demo"]'].filter((selector) => document.querySelector(selector));
      if (leaks.length || leakSelectors.length) {
        designWarnings.push({
          code: 'DEBUG_ANNOTATION_LEAK',
          message: '页面可见文本或结构泄漏工程／演示批注：' + [...leaks, ...leakSelectors].join('、'),
          matches: [...leaks, ...leakSelectors],
        });
      }
      const demoMatches = pageText.match(/(示例数据|（示例）|\(示例\)|占位演示|假定方案|mock)/gi) || [];
      if (demoMatches.length >= 3) {
        designWarnings.push({
          code: 'DEMO_COPY_DENSITY',
          message: `单页“示例 / 占位”文案出现 ${demoMatches.length} 次，超出真实感要求`,
          count: demoMatches.length,
          samples: [...new Set(demoMatches.map((item) => item.toLowerCase()))].slice(0, 5),
        });
      }
      const primaryNavItems = [...document.querySelectorAll('aside nav a, .sidebar nav a')]
        .map((node) => (node.innerText || node.textContent || '').replace(/\s+/g, ' ').trim())
        .filter(Boolean);
      const subpageItems = primaryNavItems.filter((text) => /^(新建|创建|编辑)/.test(text) || /详情$/.test(text));
      if (subpageItems.length) {
        designWarnings.push({
          code: 'SUBPAGE_IN_PRIMARY_NAV',
          message: '新建 / 详情 / 操作子页不应与一级模块平铺在左侧主导航：' + subpageItems.join('、'),
          items: subpageItems,
        });
      }
      const activeNodes = [
        ...document.querySelectorAll('nav .active, nav [aria-current], header .active, header [aria-current], aside .active, aside [aria-current], [role="tab"][aria-selected="true"]'),
      ];
      const actives = activeNodes
        .map((node) => (node.innerText || node.textContent || '').replace(/\s+/g, ' ').trim())
        .filter(Boolean)
        .slice(0, 4);
      const headingText = [...document.querySelectorAll('h1,h2')]
        .map((node) => (node.innerText || node.textContent || '').replace(/\s+/g, ' ').trim())
        .filter(Boolean)
        .join(' ');
      if (actives.length && headingText) {
        const context = document.title + ' ' + headingText;
        if (!actives.some((text) => context.includes(text) || text.includes(headingText))) {
          designWarnings.push({
            code: 'STALE_NAV_ACTIVE',
            message: '主导航高亮项与当前页面标题不匹配：' + actives.join(' / '),
            active: actives,
          });
        }
      }
      const isHiddenFromRendering = (node) => {
        for (let item = node; item && item !== document.documentElement; item = item.parentElement) {
          const s = getComputedStyle(item);
          if (s.display === 'none' || s.visibility === 'hidden') return true;
        }
        return false;
      };
      const brokenImages = [];
      for (const img of document.images) {
        if (isHiddenFromRendering(img)) continue;
        const src = img.getAttribute('src') || '';
        if (!img.complete || img.naturalWidth === 0 || src === '') {
          brokenImages.push({ src, alt: img.getAttribute('alt') || '', id: img.id || '', selector: selectorOf(img) });
        }
      }
      if (brokenImages.length) {
        designWarnings.push({
          code: 'BROKEN_IMAGE',
          message: `可见图片加载失败或 src 为空：${brokenImages.length} 张`,
          count: brokenImages.length,
          images: brokenImages.slice(0, 20),
        });
      }
      const idCounts = new Map();
      for (const node of document.querySelectorAll('[id]')) {
        if (node.id) idCounts.set(node.id, (idCounts.get(node.id) || 0) + 1);
      }
      const duplicateIds = [...idCounts].filter(([, count]) => count >= 2).sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]));
      if (duplicateIds.length) {
        designWarnings.push({
          code: 'DUPLICATE_DOM_ID',
          message: `同一 DOM id 重复出现：${duplicateIds.slice(0, 10).map(([id, count]) => id + '×' + count).join('、')}`,
          count: duplicateIds.length,
          ids: duplicateIds.slice(0, 10).map(([id]) => id),
        });
      }
      const pageContainers = [...new Set(document.querySelectorAll('section.page, [data-page]'))];
      const hiddenPages = pageContainers.filter((node) => {
        const style = getComputedStyle(node);
        return style.display === 'none' || !node.classList.contains('active');
      });
      if (hiddenPages.length >= 3) {
        designWarnings.push({
          code: 'PSEUDO_MULTI_PAGE_SPA',
          message: `同一 HTML 内有 ${hiddenPages.length} 个隐藏的跨页容器（display:none 或非 .active）：请拆出为真的独立静态页面`,
          count: hiddenPages.length,
          selectors: hiddenPages.slice(0, 10).map(selectorOf),
        });
      }
      const hiddenAssetImages = [...document.images].filter((img) => isHiddenFromRendering(img) && (img.getAttribute('src') || '').trim());
      if (hiddenAssetImages.length) {
        designWarnings.push({
          code: 'HIDDEN_ASSET_IMG',
          message: `检测到 ${hiddenAssetImages.length} 个 display:none 且带 src 的隐藏图片：可能用于绕过资产扫描`,
          count: hiddenAssetImages.length,
          images: hiddenAssetImages.slice(0, 10).map((img) => ({ src: img.getAttribute('src'), id: img.id || '', selector: selectorOf(img) })),
        });
      }
      return {
        viewport: { width: innerWidth, height: innerHeight },
        scroll_size: { width: scrollWidth, height: scrollHeight },
        horizontal_overflow: horizontalOverflow,
        elements,
        issues: issues.slice(0, 200),
        design_warnings: designWarnings.slice(0, 50),
        title: document.title,
      };
    }, selectors || null);

    let screenshot = null;
    if (screenshotPath) {
      fs.mkdirSync(path.dirname(screenshotPath), { recursive: true });
      await page.screenshot({ path: screenshotPath, fullPage: false });
      screenshot = { path: screenshotPath, bytes: fs.statSync(screenshotPath).size };
    }
    return { ...raw, ...(screenshot ? { screenshot } : {}) };
  })();

  try {
    return await Promise.race([work, hard]);
  } finally {
    try { await page?.close(); } catch {}
    try { await browser?.close(); } catch {}
    try { server?.close(); } catch {}
  }
}
