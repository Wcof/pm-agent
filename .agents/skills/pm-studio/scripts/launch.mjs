#!/usr/bin/env node
// 受信宿主的最小启动器。配置、评审副本、回执和二进制均由项目外的宿主提供。
// 启动器不执行被接管项目提供的命令，reviewer 只能写项目外 outbox。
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
const argument = (name) => (process.argv.includes(name) ? process.argv[process.argv.indexOf(name) + 1] : '');
const idPattern = /^[A-Za-z0-9._:-]{1,128}$/;
const isOutside = (parent, child) => {
  const relative = path.relative(parent, child);
  return relative === '..' || relative.startsWith(`..${path.sep}`);
};
const digest = (value) => crypto.createHash('sha256').update(value).digest('hex');
const canonicalJson = (value) => {
  if (Array.isArray(value)) return `[${value.map(canonicalJson).join(',')}]`;
  if (value && typeof value === 'object') {
    return `{${Object.keys(value).sort().map((key) => `${JSON.stringify(key)}:${canonicalJson(value[key])}`).join(',')}}`;
  }
  return JSON.stringify(value);
};
const canonicalExternal = (value, label, projectRoot, { executable = false } = {}) => {
  if (!value || !path.isAbsolute(value)) fail('LAUNCHER_UNTRUSTED', `${label} 必须是项目外绝对路径`);
  let resolved;
  try {
    resolved = fs.realpathSync(value);
  } catch {
    fail('LAUNCHER_UNTRUSTED', `${label} 不可读或不存在`);
  }
  if (!isOutside(projectRoot, resolved)) fail('LAUNCHER_UNTRUSTED', `${label} 不可位于项目目录内`);
  if (executable && !fs.statSync(resolved).isFile()) fail('LAUNCHER_UNTRUSTED', `${label} 必须是可信可执行文件`);
  return resolved;
};
const writeJsonExclusive = (file, value) => {
  fs.writeFileSync(file, `${JSON.stringify(value, null, 2)}\n`, { encoding: 'utf8', mode: 0o600, flag: 'wx' });
};

const rootArg = argument('--root');
const name = argument('--name');
const template = argument('--template') || 'continue';
const taskId = argument('--task-id');
const runId = argument('--run-id');
const round = argument('--round') || '1';
if (!rootArg || !name) fail('INVALID_INPUT', '需要 --root 与 --name（明确选择的可信 launcher）');
if (!['review', 'continue'].includes(template)) fail('LAUNCHER_INVALID', '只用固定模板 review / continue');
if (!idPattern.test(taskId) || !idPattern.test(runId) || !/^[12]$/.test(round)) {
  fail('LAUNCHER_INVALID', 'task_id、run_id 与 round 必须是经验证的标识；不接受任意外部文本');
}
let root;
try {
  root = fs.realpathSync(rootArg);
} catch {
  fail('INVALID_INPUT', '--root 必须是已存在的项目目录');
}
const trustedConfigInput = argument('--trusted-config') || process.env.PM_STUDIO_TRUSTED_LAUNCHERS;
if (!trustedConfigInput || !fs.existsSync(trustedConfigInput)) {
  fail('LAUNCHER_NOT_CONFIGURED', '未提供可读的项目外受信启动器配置');
}
const trustedConfig = canonicalExternal(trustedConfigInput, '受信启动器配置', root);
let config;
try {
  config = JSON.parse(fs.readFileSync(trustedConfig, 'utf8'));
} catch {
  fail('LAUNCHER_UNTRUSTED', '受信启动器配置不是可读 JSON');
}
if (config?.schema_version !== 1 || !config.launchers?.[name]) {
  fail('LAUNCHER_NOT_CONFIGURED', '受信启动器配置未声明该名称');
}
const item = config.launchers[name];
if (item.trusted !== true) fail('LAUNCHER_UNTRUSTED', '宿主配置未显式标记 trusted:true');
if (!Array.isArray(item.argv) || !item.argv.length || !item.argv.every((value) => typeof value === 'string')) {
  fail('LAUNCHER_INVALID', 'argv[] 必填字符串数组');
}
if (!['author', 'reviewer'].includes(item.role)) fail('LAUNCHER_INVALID', 'role 必填 author 或 reviewer');
if (!Number.isFinite(item.limits?.max_minutes) || item.limits.max_minutes <= 0) {
  fail('LAUNCHER_INVALID', 'limits.max_minutes 必填');
}
if ((template === 'review' && item.role !== 'reviewer') || (template === 'continue' && item.role !== 'author')) {
  fail('LAUNCHER_INVALID', 'review 只能使用 reviewer，continue 只能使用 author');
}
for (const token of item.argv.join(' ').match(/\{[A-Za-z_][A-Za-z0-9_]*\}/g) || []) {
  if (token !== '{root}' && token !== '{prompt}') fail('LAUNCHER_INVALID', '模板只允许 {root} 与 {prompt} 占位符');
}
const shellChars = /[;&|`$]/;
if (item.argv.some((value) => shellChars.test(value) || /[\r\n]/.test(value))
  || !path.isAbsolute(item.argv[0])
  || ['sh', 'bash', 'zsh', 'cmd', 'cmd.exe'].includes(path.basename(item.argv[0]))) {
  fail('LAUNCHER_INVALID', 'argv[0] 必须为绝对受信程序，且 argv 不允许 shell 元字符或 shell 解释器');
}

let dataRoot = 'pm';
try { dataRoot = JSON.parse(fs.readFileSync(path.join(root, '.pm-studio/project.json'), 'utf8')).data_root || 'pm'; } catch { /* 最小夹具 */ }
if (typeof dataRoot !== 'string' || dataRoot.split(/[\\/]/).some((p) => !p || p === '..' || p === '.')) fail('LAUNCHER_INVALID', '业务目录越界');
canonicalExternal(item.argv[0], '受信程序', root, { executable: true });
for (const part of ['.pm-studio', '.pm-studio/launches', dataRoot]) {
  const location = path.join(root, part);
  if (fs.existsSync(location) && fs.realpathSync(location) !== location) fail('LAUNCHER_INVALID', '受管路径不得经符号链接');
}
const startedMs = Date.now();
const launchId = `launch-${startedMs}-${Math.floor(Math.random() * 1e6).toString(36)}`;
const launches = path.join(root, '.pm-studio/launches');
const recordPath = path.join(launches, `${launchId}.json`);
const lockPath = path.join(launches, 'author.lock');
const reviewRel = `${dataRoot}/artifacts/reviews/${runId}-r${round}.md`;

function snapshot(base = root) {
  const projectPath = path.join(base, '.pm-studio/project.json');
  const roots = [path.join(base, dataRoot), path.join(base, '.pm-studio/runs')];
  const found = new Map();
  const skip = new Set(['.cache', 'node_modules']);
  function walk(directory, prefix) {
    if (!fs.existsSync(directory)) return;
    for (const entry of fs.readdirSync(directory, { withFileTypes: true })) {
      if (skip.has(entry.name)) continue;
      const full = path.join(directory, entry.name);
      const relative = prefix ? `${prefix}/${entry.name}` : entry.name;
      if (entry.isDirectory()) walk(full, relative);
      else if (entry.isFile()) found.set(relative, digest(fs.readFileSync(full)));
    }
  }
  walk(roots[0], dataRoot);
  walk(roots[1], '.pm-studio/runs');
  if (fs.existsSync(projectPath)) found.set('.pm-studio/project.json', digest(fs.readFileSync(projectPath)));
  const entries = [...found.entries()].sort(([left], [right]) => Buffer.compare(Buffer.from(left), Buffer.from(right)));
  return { revision: digest(JSON.stringify(entries)), entries: found };
}

function reviewRevision(base = root) {
  // 完整项目一律复用核心版本算法，失败保留待评审。无项目配置的旧夹具仅核对全量副本。
  if (fs.existsSync(path.join(base, '.pm-studio/project.json'))) {
    const result = spawnSync(binary, ['--root', base, 'review-revision', taskId, runId],
      { cwd: base, shell: false, encoding: 'utf8', maxBuffer: 1024 * 1024 });
    if (result.status === 0) {
      const value = JSON.parse(result.stdout);
      if (value.algorithm === 'project-review-v2' && /^[0-9a-f]{64}$/.test(value.revision)) return value.revision;
    }
    fail('REVIEW_BASELINE_CHANGED', '无法核对当前项目版本或任务身份，请使用同版程序与完整只读副本');
  }
  const excluded = [
    `${dataRoot}/artifacts/reviews/`,
    `${dataRoot}/artifacts/deliveries/`,
    `${dataRoot}/signoffs/`,
    `${dataRoot}/handoffs/`,
  ];
  const entries = [];
  for (const [relative, fileDigest] of snapshot(base).entries) {
    if (!relative.startsWith('.pm-studio/runs/') && !excluded.some((prefix) => relative.startsWith(prefix))) {
      entries.push([relative, fileDigest]);
    }
  }
  const taskPath = path.join(base, '.pm-studio/runs', `${taskId}.json`);
  try {
    const task = JSON.parse(fs.readFileSync(taskPath, 'utf8'));
    if (task.id !== taskId || !task.contract || (task.contract.run_id ?? task.id) !== runId) throw new Error('missing contract');
    entries.push([`.pm-studio/runs/${taskId}.json#contract`, digest(canonicalJson(task.contract))]);
  } catch {
    fail('LAUNCHER_INVALID', 'reviewer 启动前必须有可读的当前任务契约');
  }
  entries.sort(([left], [right]) => Buffer.compare(Buffer.from(left), Buffer.from(right)));
  return digest(JSON.stringify(entries));
}

let reviewRoot = root;
let receiptDir = null;
let outboxDir = null;
let outboxReport = null;
let binary = null;
if (item.role === 'reviewer') {
  if (process.platform !== 'darwin' || !fs.existsSync('/usr/bin/sandbox-exec')) {
    fail('REVIEW_ISOLATION_UNAVAILABLE', '当前宿主没有可验证的 reviewer 写隔离，保留待评审');
  }
  reviewRoot = canonicalExternal(argument('--review-root'), '独立只读评审副本', root);
  receiptDir = canonicalExternal(argument('--receipts') || process.env.PM_STUDIO_REVIEW_RECEIPTS, '宿主私有评审回执目录', root);
  if (!fs.statSync(receiptDir).isDirectory()) fail('LAUNCHER_UNTRUSTED', '宿主私有评审回执目录必须是目录');
  binary = canonicalExternal(argument('--binary') || process.env.PM_STUDIO_BIN, 'PM Studio 二进制', root, { executable: true });
  outboxDir = path.join(receiptDir, `review-staging-${launchId}`);
  try {
    fs.mkdirSync(outboxDir, { recursive: false, mode: 0o700 });
  } catch {
    fail('LAUNCHER_BUSY', '无法创建本次 reviewer 私有 outbox');
  }
  outboxReport = path.join(outboxDir, 'report.md');
}

// 同一委托可由关联任务接续，不能靠重新命名 run_id 重新获得两次评审。
function checkRounds() {
  const directory = path.join(root, '.pm-studio/runs');
  const read = file => JSON.parse(fs.readFileSync(path.join(directory, file), 'utf8'));
  const group = task => task.contract_basis?.[0]?.commission || task.id;
  const current = read(taskId + '.json');
  let used = 0;
  for (const file of fs.readdirSync(directory).filter(f => f.endsWith('.json'))) {
    const task = read(file);
    if (group(task) !== group(current)) continue;
    const id = task.contract.run_id || task.id;
    if (!idPattern.test(id)) fail('LAUNCHER_INVALID', '关联任务身份无效');
    for (const index of [1, 2]) {
      if (fs.existsSync(path.join(root, dataRoot, 'artifacts/reviews', id + '-r' + index + '.md'))) used += 1;
    }
  }
  if (used >= 2) fail('AUTOPILOT_REVIEW_ROUND_LIMIT', '同次委托已使用两轮评审，剩余问题须交人决定');
  if (round === '2' && !fs.existsSync(path.join(root, dataRoot, 'artifacts/reviews', runId + '-r1.md'))) {
    fail('AUTOPILOT_REVIEW_INVALID', '须先完成本轮次的第一份评审');
  }
}

function projectRevision() {
  const result = spawnSync(binary, ['--root', root, 'call', 'project_open', '--input', '{}'],
    { cwd: root, shell: false, encoding: 'utf8', maxBuffer: 4 * 1024 * 1024 });
  if (result.status !== 0) return null;
  try { return JSON.parse(result.stdout).revision || null; } catch { return null; }
}

const before = snapshot();
const reviewBefore = item.role === 'reviewer' ? reviewRevision() : null;
if (reviewBefore && reviewRevision(reviewRoot) !== reviewBefore) fail('REVIEW_BASELINE_CHANGED', '评审副本与当前业务版本不一致');
if (reviewBefore) checkRounds();
const fixedPrompt = template === 'review'
  ? `请以独立评审身份只读核对本轮交付。task_id=${taskId} run_id=${runId} round=${round} reviewed_revision=${reviewBefore} launch_id=${launchId}。先列关键预期与反例，再按 review-report 模板将唯一报告写到 ${outboxReport}。frontmatter 必须精确包含 task_id、run_id、round、reviewed_revision、before_revision、after_revision（后三者均为 ${reviewBefore}）和 isolation_evidence: launch:${launchId}。不得修改评审副本、业务原稿或证据。`
  : `请按已确认范围与决策继续执行本轮任务。task_id=${taskId} run_id=${runId}；不得自行扩大范围、关闭等待决定或代替人工签收。`;
const args = item.argv.map((value) => String(value).split('{root}').join(reviewRoot).split('{prompt}').join(fixedPrompt));
fs.mkdirSync(launches, { recursive: true });
let locked = false;
function acquireAuthorLock() {
  const body = JSON.stringify({ pid: process.pid, launch_id: launchId, started_at: startedMs });
  for (let attempt = 0; attempt < 2; attempt += 1) {
    try {
      const descriptor = fs.openSync(lockPath, 'wx', 0o600);
      fs.writeFileSync(descriptor, body);
      fs.closeSync(descriptor);
      return true;
    } catch (error) {
      if (error?.code !== 'EEXIST') throw error;
      let holder;
      try { holder = JSON.parse(fs.readFileSync(lockPath, 'utf8')); } catch { holder = null; }
      let alive = false;
      if (Number.isInteger(holder?.pid) && holder.pid > 0) {
        try { process.kill(holder.pid, 0); alive = true; } catch { alive = false; }
      }
      if (alive) return false;
      try { fs.rmSync(lockPath, { force: true }); } catch { /* retry */ }
    }
  }
  return false;
}
if (item.role === 'author') {
  if (!acquireAuthorLock()) fail('LAUNCHER_BUSY', '该项目已有 author 运行中的启动器');
  locked = true;
}
const record = {
  kind: 'launch', schema_version: 2, launch_id: launchId, name, role: item.role, template,
  declared_model: item.declared_model || 'unknown', task_id: taskId, run_id: runId,
  round: item.role === 'reviewer' ? Number(round) : null, started_at: new Date(startedMs).toISOString(),
  ended_at: null, exit_code: null, status: 'running', limits: { max_minutes: item.limits.max_minutes },
  prompt_chars: fixedPrompt.length, no_raw_io: true, revision_before: before.revision, revision_after: null,
  changed_paths: [], scope_violation: false, delivery_status: 'pending', isolation: item.role === 'reviewer' ? 'sandbox-exec' : 'not_applicable',
  outbox_report: outboxReport, report_committed: false, receipt_digest: null,
};
fs.writeFileSync(recordPath, JSON.stringify(record, null, 2));

let result;
const maxMs = Math.min(item.limits.max_minutes * 60000, 30 * 60000);
try {
  let command = args[0];
  let commandArgs = args.slice(1);
  let cwd = root;
  let env = process.env;
  if (item.role === 'reviewer') {
    const profilePath = path.join(outboxDir, 'reviewer.sb');
    const sbProfile = [
      '(version 1)',
      '(allow default)',
      '(deny file-write*)',
      `(allow file-write* (subpath ${JSON.stringify(outboxDir)}))`,
      '(allow file-write* (literal "/dev/null"))',
      '',
    ].join('\n');
    fs.writeFileSync(profilePath, sbProfile, { mode: 0o600 });
    command = '/usr/bin/sandbox-exec';
    commandArgs = ['-f', profilePath, ...args];
    cwd = reviewRoot;
    env = { ...process.env, PM_STUDIO_REVIEW_OUTBOX: outboxReport };
  }
  result = spawnSync(command, commandArgs, { cwd, env, shell: false, timeout: maxMs, killSignal: 'SIGTERM', encoding: 'utf8', maxBuffer: 1024 * 1024 });
} finally {
  if (locked) {
    try {
      const current = JSON.parse(fs.readFileSync(lockPath, 'utf8'));
      if (current?.launch_id === launchId) fs.rmSync(lockPath, { force: true });
    } catch { /* best effort */ }
  }
}
const timedOut = result.error?.code === 'ETIMEDOUT';
const status = timedOut ? 'timeout' : result.status === 0 ? 'succeeded' : 'failed';
let deliveryStatus = item.role === 'reviewer' ? 'review_report_missing' : (status === 'succeeded' ? 'business_unchanged' : 'process_failed');
let scopeViolation = false;
let reportCommitted = false;
let reportDigest = null;
let commitError = null;
if (item.role === 'reviewer' && status === 'succeeded' && fs.existsSync(outboxReport)) {
  const stat = fs.lstatSync(outboxReport);
  const reportText = stat.isFile() && stat.nlink === 1 && stat.size <= 1024 * 1024 ? fs.readFileSync(outboxReport, 'utf8') : '';
  reportDigest = digest(reportText);
  const revision = projectRevision();
  const expected = [
    `task_id: ${taskId}`, `run_id: ${runId}`, `round: ${round}`,
    `reviewed_revision: ${reviewBefore}`, `before_revision: ${reviewBefore}`,
    `after_revision: ${reviewBefore}`, `isolation_evidence: launch:${launchId}`,
  ];
  if (!revision || reviewRevision() !== reviewBefore || reviewRevision(reviewRoot) !== reviewBefore) {
    deliveryStatus = 'review_baseline_changed';
  } else if (!reportText.trim() || expected.some((line) => !reportText.split(/\r?\n/).includes(line))) {
    deliveryStatus = 'review_report_invalid';
  } else {
    const changeInput = JSON.stringify({
      operation_id: `review-${launchId}`,
      expected_revision: revision,
      reason: `受信启动器提交独立评审 ${runId} 第 ${round} 轮`,
      records: [], artifacts: [{ path: reviewRel, content: reportText }], auto_apply: true,
    });
    const committed = spawnSync(binary, ['--root', root, 'call', 'changes_prepare', '--input', '-'], { input: changeInput,
      cwd: root, shell: false, encoding: 'utf8', maxBuffer: 1024 * 1024,
    });
    if (committed.status === 0) {
      reportCommitted = true;
      deliveryStatus = 'review_recorded';
    } else {
      deliveryStatus = 'review_commit_rejected';
      commitError = (committed.stderr || committed.stdout || 'changes_prepare failed').trim().slice(0, 1024);
    }
  }
}
const after = snapshot();
const changed = [];
for (const key of new Set([...before.entries.keys(), ...after.entries.keys()])) {
  if (before.entries.get(key) !== after.entries.get(key)) changed.push(key);
}
changed.sort();
if (item.role === 'reviewer' && reviewRevision() !== reviewBefore) {
  deliveryStatus = 'review_baseline_changed';
}
if (item.role === 'reviewer') {
  const receipt = {
    schema_version: 1, kind: 'review-launch-receipt', launch_id: launchId, task_id: taskId, run_id: runId,
    round: Number(round), role: 'reviewer', status, scope_violation: scopeViolation, report_committed: reportCommitted,
    report_digest: reportDigest, delivery_status: deliveryStatus, revision_before: reviewBefore, revision_after: reviewRevision(),
    revision_algorithm: 'project-review-v2', reviewed_revision: reviewBefore, declared_model: item.declared_model || 'unknown',
    trusted_config_digest: digest(fs.readFileSync(trustedConfig)), created_at: new Date().toISOString(),
  };
  try {
    writeJsonExclusive(path.join(receiptDir, `${launchId}.json`), receipt);
    record.receipt_digest = digest(JSON.stringify(receipt));
  } catch {
    deliveryStatus = 'review_receipt_failed';
  }
}
Object.assign(record, {
  ended_at: new Date().toISOString(), exit_code: result.status, status, revision_after: after.revision,
  changed_paths: changed, scope_violation: scopeViolation, delivery_status: deliveryStatus,
  report_committed: reportCommitted, commit_error: commitError,
});
fs.writeFileSync(recordPath, JSON.stringify(record, null, 2));
const ok = status === 'succeeded' && !scopeViolation && (item.role !== 'reviewer' || (deliveryStatus === 'review_recorded' && reportCommitted && Boolean(record.receipt_digest)));
console.log(JSON.stringify({ ok, launch_id: launchId, status, exit_code: result.status, scope_violation: scopeViolation, delivery_status: deliveryStatus, isolation: record.isolation, revision_before: before.revision, revision_after: after.revision, hint: ok ? '' : '进程退出码或证据不全不等于业务交付成功；核对报告、M1 提交、隔离回执与只读边界' }));
process.exit(ok ? 0 : 1);
