#!/usr/bin/env node
// PM Agent (A-side) 架构守卫脚本
// 校验：
// 1. 文件体量硬上限与存量白名单棘轮（非白名单严禁超限，白名单只允许减少不得超过登记上限）
import fs from 'node:fs';
import path from 'node:path';

const ROOT = process.cwd();

// 存量超标文件棘轮白名单（上限为冻结基线行数；只允许减少，禁止上涨）。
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

if (errors.length) {
  console.error('ARCHITECTURE GUARD FAILED:');
  for (const err of errors) console.error('  - ' + err);
  process.exit(1);
}

console.log(
  `ARCHITECTURE GUARD PASS: checked A-side src/, ${Object.keys(RATCHET_WHITELIST).length} ratchet ceilings.`,
);
