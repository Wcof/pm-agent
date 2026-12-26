#!/usr/bin/env node
// v5.2 DSH-08：最小启动器。argv 数组直接 spawn、不经 shell、只接受显式选择且 trusted 的 launcher。
// 启动记录在 .pm-studio/launches/<launch_id>.json，不进入任务集合与业务修订。
// 提示词由随包固定模板 + 经验证的 task_id/run_id/round 组装，绝不直接执行外部输入正文。
import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { spawnSync } from 'node:child_process';

function report(payload, code = 0) {
  console.log(JSON.stringify(payload));
  process.exit(code);
}
function fail(code, hint, extra = {}) {
  report({ ok: false, code, hint, ...extra }, 1);
}
const arg = (name) => (process.argv.includes(name) ? process.argv[process.argv.indexOf(name) + 1] : '');
const root = arg('--root');
const name = arg('--name');
const template = arg('--template') || 'continue';
const taskId = arg('--task-id');
const runId = arg('--run-id');
const round = arg('--round') || '1';
if (!root || !name) fail('INVALID_INPUT', '需要 --root 与 --name（明确选择的可信 launcher）');
if (!['review', 'continue'].includes(template)) fail('LAUNCHER_INVALID', '只用固定模板 review / continue');
const idPattern = /^[A-Za-z0-9._:-]{1,128}$/;
if (!idPattern.test(taskId) || !idPattern.test(runId) || !/^[1-9][0-9]?$/.test(round)) {
  fail('LAUNCHER_INVALID', 'task_id、run_id 与 round 必须是经验证的标识；不接受任意外部文本');
}

const file = path.join(root, '.pm-studio/launchers.json');
let config;
try {
  config = JSON.parse(fs.readFileSync(file, 'utf8'));
} catch {
  fail('LAUNCHER_NOT_CONFIGURED', '未配置 .pm-studio/launchers.json；可手工复制继续指令：按当前任务与 run_id 继续，并遵守只读/签收边界');
}
if (config?.schema_version !== 1 || !config.launchers?.[name]) {
  fail('LAUNCHER_NOT_CONFIGURED', '未配置该名称的 launcher；可手工复制继续指令，不执行未知项目命令');
}
const item = config.launchers[name];
if (item.trusted !== true) {
  fail('LAUNCHER_UNTRUSTED', 'launchers.json 该名称未显式标记 trusted:true；默认只给复制继续指令');
}
if (!Array.isArray(item.argv) || !item.argv.length || !item.argv.every((v) => typeof v === 'string')) {
  fail('LAUNCHER_INVALID', 'argv[] 必填字符串数组');
}
if (!['author', 'reviewer'].includes(item.role)) fail('LAUNCHER_INVALID', 'role 必填 author 或 reviewer');
if (!Number.isFinite(item.limits?.max_minutes) || item.limits.max_minutes <= 0) {
  fail('LAUNCHER_INVALID', 'limits.max_minutes 必填');
}
for (const token of item.argv.join(' ').match(/\{[A-Za-z_][A-Za-z0-9_]*\}/g) || []) {
  if (token !== '{root}' && token !== '{prompt}') {
    fail('LAUNCHER_INVALID', '模板只允许 {root} 与 {prompt} 占位符');
  }
}
// 参数数组直接启动，禁止 shell 元字符；不自动执行发现的项目脚本。
const shellChars = /[;&|`$]/;
if (item.argv.some((value) => shellChars.test(value) || /[\r\n]/.test(value))
  || /\s/.test(item.argv[0])
  || ['sh', 'bash', 'zsh', 'cmd', 'cmd.exe'].includes(path.basename(item.argv[0]))) {
  fail('LAUNCHER_INVALID', 'argv 不允许 shell 元字符、命令拼接或 shell 解释器');
}

const fixedPrompt = template === 'review'
  ? `请以独立评审身份只读核对本轮交付。task_id=${taskId} run_id=${runId} round=${round}；先列关键预期与反例，再按 template: review-report 写 artifacts/reviews/${runId}-r${round}.md；不得修改业务原稿或证据。`
  : `请按已确认范围与决策继续执行本轮任务。task_id=${taskId} run_id=${runId}；不得自行扩大范围、关闭等待决定或代替人工签收。`;
const args = item.argv.map((value) =>
  String(value).split('{root}').join(root).split('{prompt}').join(fixedPrompt),
);

// 与 Rust workspace.revision() 同口径的业务版本快照（不含启动记录本身）。
function snapshot() {
  const projectPath = path.join(root, '.pm-studio/project.json');
  let dataRoot = 'pm';
  try {
    dataRoot = JSON.parse(fs.readFileSync(projectPath, 'utf8')).data_root || 'pm';
  } catch {
    /* 最小夹具可无 project.json */
  }
  const roots = [path.join(root, dataRoot), path.join(root, '.pm-studio/runs')];
  const found = new Map();
  const skip = new Set(['.cache', 'node_modules']);
  function walk(dir, prefix) {
    if (!fs.existsSync(dir)) return;
    for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
      if (skip.has(entry.name)) continue;
      const full = path.join(dir, entry.name);
      const rel = prefix ? `${prefix}/${entry.name}` : entry.name;
      if (entry.isDirectory()) walk(full, rel);
      else if (entry.isFile()) found.set(rel, crypto.createHash('sha256').update(fs.readFileSync(full)).digest('hex'));
    }
  }
  walk(roots[0], dataRoot);
  walk(roots[1], '.pm-studio/runs');
  if (fs.existsSync(projectPath)) {
    found.set('.pm-studio/project.json', crypto.createHash('sha256').update(fs.readFileSync(projectPath)).digest('hex'));
  }
  const sorted = [...found.entries()].sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0));
  const revision = crypto.createHash('sha256').update(JSON.stringify(sorted)).digest('hex');
  return { revision, entries: found };
}

const before = snapshot();
const launches = path.join(root, '.pm-studio/launches');
fs.mkdirSync(launches, { recursive: true });
const startedMs = Date.now();
const launchId = `launch-${startedMs}-${Math.floor(Math.random() * 1e6).toString(36)}`;
const recordPath = path.join(launches, `${launchId}.json`);
const lockPath = path.join(launches, 'author.lock');
let locked = false;

function acquireAuthorLock() {
  const body = JSON.stringify({ pid: process.pid, launch_id: launchId, started_at: startedMs });
  for (let attempt = 0; attempt < 2; attempt += 1) {
    try {
      const fd = fs.openSync(lockPath, 'wx', 0o600);
      fs.writeFileSync(fd, body);
      fs.closeSync(fd);
      return true;
    } catch (error) {
      if (error?.code !== 'EEXIST') throw error;
      let holder = null;
      try {
        holder = JSON.parse(fs.readFileSync(lockPath, 'utf8'));
      } catch {
        holder = null;
      }
      let alive = false;
      if (holder && Number.isInteger(holder.pid) && holder.pid > 0) {
        try {
          process.kill(holder.pid, 0);
          alive = true;
        } catch {
          alive = false;
        }
      }
      if (alive) return false;
      try {
        fs.rmSync(lockPath, { force: true });
      } catch {
        /* retry */
      }
    }
  }
  return false;
}
if (item.role === 'author') {
  if (!acquireAuthorLock()) {
    fail('LAUNCHER_BUSY', '该项目已有 author 运行中的启动器（互斥）；已有运行显示状态，不重复启动');
  }
  locked = true;
}

const record = {
  kind: 'launch',
  schema_version: 1,
  launch_id: launchId,
  name,
  role: item.role,
  template,
  declared_model: item.declared_model || 'unknown',
  task_id: taskId,
  run_id: runId,
  round: item.role === 'reviewer' ? Number(round) : null,
  started_at: new Date(startedMs).toISOString(),
  ended_at: null,
  exit_code: null,
  status: 'running',
  limits: { max_minutes: item.limits.max_minutes },
  prompt_chars: fixedPrompt.length,
  no_raw_io: true,
  revision_before: before.revision,
  revision_after: null,
  changed_paths: [],
  scope_violation: false,
  delivery_status: 'pending',
};
fs.writeFileSync(recordPath, JSON.stringify(record, null, 2));

const maxMs = Math.min(item.limits.max_minutes * 60000, 30 * 60000);
let result;
try {
  result = spawnSync(args[0], args.slice(1), {
    cwd: root,
    shell: false,
    timeout: maxMs,
    killSignal: 'SIGTERM',
    encoding: 'utf8',
    maxBuffer: 1024 * 1024,
  });
} finally {
  if (locked) {
    // 只清理属于本次启动的锁，避免误删其他进程新获取的互斥锁。
    try {
      const current = JSON.parse(fs.readFileSync(lockPath, 'utf8'));
      if (current?.launch_id === launchId) fs.rmSync(lockPath, { force: true });
    } catch {
      /* best effort */
    }
  }
}
const timedOut = result.error?.code === 'ETIMEDOUT';
const status = timedOut ? 'timeout' : result.status === 0 ? 'succeeded' : 'failed';
const after = snapshot();
const changed = [];
for (const key of new Set([...before.entries.keys(), ...after.entries.keys()])) {
  if (before.entries.get(key) !== after.entries.get(key)) changed.push(key);
}
changed.sort();
const scopeViolation = item.role === 'reviewer' && changed.length > 0;
Object.assign(record, {
  ended_at: new Date().toISOString(),
  exit_code: result.status,
  status,
  revision_after: after.revision,
  changed_paths: changed,
  scope_violation: scopeViolation,
  delivery_status: scopeViolation
    ? 'scope_violation'
    : item.role === 'reviewer'
      ? (changed.some((p) => p.includes(`/reviews/${runId}-r${round}.md`)) ? 'review_recorded' : 'review_report_missing')
      : (changed.length > 0 ? 'business_changed' : 'business_unchanged'),
});
fs.writeFileSync(recordPath, JSON.stringify(record, null, 2));
console.log(JSON.stringify({
  ok: status === 'succeeded' && !scopeViolation,
  launch_id: launchId,
  status,
  exit_code: result.status,
  scope_violation: scopeViolation,
  delivery_status: record.delivery_status,
  revision_before: before.revision,
  revision_after: after.revision,
  hint: status === 'succeeded' && !scopeViolation ? '' : '进程退出码不等于业务交付成功；核对报告、修订与只读边界',
}));
process.exit(status === 'succeeded' && !scopeViolation ? 0 : 1);
