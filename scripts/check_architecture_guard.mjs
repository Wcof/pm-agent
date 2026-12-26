#!/usr/bin/env node
// PM Studio v5.0 架构守卫脚本
// 校验：
// 1. 文件体量硬上限与存量白名单棘轮（非白名单严禁超限，白名单只允许减少不得超过登记上限）
// 2. 浏览器下发资产（src/studio/server.mjs assets 表）0 处 node:* 导入
// 3. L1 关键禁词扫描（面向人的默认界面文案不得裸露内部工具名/路径）
import fs from 'node:fs';
import path from 'node:path';

const ROOT = process.cwd();

// 存量超标文件棘轮白名单（上限为 WP4 冻结基线行数；只允许减少，禁止上涨）。
const RATCHET_WHITELIST = {
  'src/canvas/bridge.js': 1450,
  'src/canvas/project.mjs': 1632,
  'src/canvas/source.mjs': 1666,
  'src/canvas/studio.css': 1604,
  'src/canvas/studio.mjs': 1901,
  'src/canvas/viewport.mjs': 845,
  'src/delivery.rs': 1102,
  'src/delivery/verification.rs': 1318,
  'src/design.rs': 1512,
  'src/memory.rs': 1246,
  'src/observability.rs': 834,
  'src/studio/app.mjs': 879,
  'src/studio/projects.mjs': 776,
  'src/workbench/requests.rs': 1227,
  'src/workflow.rs': 943,
  'src/workspace.rs': 1088,
};

function walk(dir) {
  const out = [];
  for (const ent of fs.readdirSync(dir, { withFileTypes: true })) {
    const p = path.join(dir, ent.name);
    if (ent.isDirectory()) out.push(...walk(p));
    else out.push(p);
  }
  return out;
}

function hardLimitFor(rel) {
  if (rel.endsWith('.rs')) {
    if (
      rel.startsWith('src/api/') ||
      rel === 'src/studio.rs' ||
      rel === 'src/main.rs' ||
      rel === 'src/mcp.rs' ||
      rel === 'src/studio_worker.rs'
    ) {
      return 600;
    }
    return 800;
  }
  if (rel.endsWith('.mjs') || rel.endsWith('.js')) return 700;
  if (rel.endsWith('.css')) return 900;
  return null;
}

const errors = [];

// 1. 文件体量与棘轮检查
for (const abs of walk(path.join(ROOT, 'src')).sort()) {
  const rel = path.relative(ROOT, abs).replace(/\\/g, '/');
  const limit = hardLimitFor(rel);
  if (!limit) continue;
  const lines = fs.readFileSync(abs, 'utf8').split(/\r?\n/).length;
  if (Object.hasOwn(RATCHET_WHITELIST, rel)) {
    const ceiling = RATCHET_WHITELIST[rel];
    if (lines > ceiling) {
      errors.push(`[RATCHET] ${rel}: ${lines} lines > whitelist ceiling ${ceiling}`);
    }
  } else if (lines > limit) {
    errors.push(`[SIZE] ${rel}: ${lines} lines > hard limit ${limit}`);
  }
}

// 2. 浏览器下发资产 0 处 node:* 导入检查
const serverText = fs.readFileSync(path.join(ROOT, 'src/studio/server.mjs'), 'utf8');
const assetsBlock = serverText.match(/const assets\s*=\s*\{([\s\S]*?)\};/)?.[1] || '';
const browserAssets = [...assetsBlock.matchAll(/"\/([^"]+\.(?:mjs|js))"/g)].map((m) =>
  path.join('src/studio', m[1]),
);
if (browserAssets.length === 0) {
  errors.push('[ISOLATION] failed to parse browser assets from src/studio/server.mjs');
}
for (const rel of browserAssets) {
  const abs = path.join(ROOT, rel);
  if (!fs.existsSync(abs)) {
    errors.push(`[ISOLATION] missing browser asset: ${rel}`);
    continue;
  }
  const text = fs.readFileSync(abs, 'utf8');
  // 忽略单行注释，避免把“严禁导入 node:*”说明误判为导入。
  const code = text
    .split(/\r?\n/)
    .filter((l) => !l.trim().startsWith('//'))
    .join('\n');
  if (/\b(?:from|import\s*\()\s*['"]node:/.test(code)) {
    errors.push(`[ISOLATION] browser asset imports node:* module: ${rel}`);
  }
}

// 3. L1 关键禁词扫描（非注释、非只读指令模板处避免向人类暴露内部标识）
const l1Targets = [
  'src/studio/review_cart.mjs',
  'src/studio/verify_view.mjs',
  'src/studio/verify_cards.mjs',
  'src/studio/verify_signoff.mjs',
  'src/studio/prd_view.mjs',
  'src/studio/prd_sections.mjs',
];
const forbiddenTokens = ['Prompt Token', 'context_search 可检索', 'action=claim'];
for (const rel of l1Targets) {
  const abs = path.join(ROOT, rel);
  if (!fs.existsSync(abs)) continue;
  const text = fs.readFileSync(abs, 'utf8');
  for (const token of forbiddenTokens) {
    if (text.includes(token)) {
      errors.push(`[L1] ${rel} contains forbidden L1 term: ${token}`);
    }
  }
}

if (errors.length) {
  console.error('ARCHITECTURE GUARD FAILED:');
  for (const err of errors) console.error('  - ' + err);
  process.exit(1);
}

console.log(
  `ARCHITECTURE GUARD PASS: checked src/, ${browserAssets.length} browser assets (0 node:* imports), ${Object.keys(RATCHET_WHITELIST).length} ratchet ceilings, ${l1Targets.length} L1 UI modules.`,
);
