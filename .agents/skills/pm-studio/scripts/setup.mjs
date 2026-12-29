#!/usr/bin/env node
// 随 Skill 分发的安装器；用户级注册必须显式指定配置目录。
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { isDeepStrictEqual, parseArgs } from 'node:util';
import { createHash, randomUUID } from 'node:crypto';
import { spawn, spawnSync } from 'node:child_process';

const scriptDir = path.dirname(fileURLToPath(import.meta.url));
const allHosts = ['codex', 'claude-code', 'codebuddy', 'workbuddy', 'zcode', 'deepseek-harness', 'atomcode'];
const events = ['UserPromptSubmit', 'Stop'];
let ownedLock, staging;

/**
 * 只读盘点浏览器与评审启动器的真实可用性，配置存在不等于宿主已加载、会话已隔离。
 * 缺失时给出可执行的最小恢复动作，不对未测能力宣称就绪。
 */
function discoverCapabilities(root) {
  const readable = (file) => { try { return fs.statSync(file).isFile(); } catch { return false; } };
  const playwright = [
    process.env.PM_STUDIO_PLAYWRIGHT,
    path.join(root, 'node_modules/playwright'),
    path.join(scriptDir, '..', 'node_modules/playwright'),
  ].filter(Boolean).find((dir) => readable(path.join(dir, 'package.json'))) || null;
  const browser = [
    process.env.PM_STUDIO_BROWSER_PATH,
    '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
    '/Applications/Chromium.app/Contents/MacOS/Chromium',
    '/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge',
    '/usr/bin/google-chrome', '/usr/bin/chromium', '/usr/bin/chromium-browser',
  ].filter(Boolean).find(readable) || null;
  const isolation = process.platform === 'darwin' && readable('/usr/bin/sandbox-exec');
  const trusted = process.env.PM_STUDIO_TRUSTED_LAUNCHERS;
  let configured = false;
  if (trusted && path.isAbsolute(trusted) && readable(trusted)) {
    const rel = path.relative(fs.realpathSync(root), fs.realpathSync(trusted));
    configured = rel.startsWith(`..` + path.sep) || path.isAbsolute(rel);
  }
  return {
    browser: {
      executable: browser, playwright, detected: Boolean(browser && playwright), ready: false,
      recovery: browser && playwright ? '运行随包浏览器实测，文件存在只说明已发现。'
        : '核对 PM_STUDIO_PLAYWRIGHT 和 PM_STUDIO_BROWSER_PATH，再运行浏览器验收。',
    },
    reviewer: {
      configured, ready: false, isolation: isolation ? 'sandbox-exec' : 'unavailable',
      recovery: '核对项目外受信配置 PM_STUDIO_TRUSTED_LAUNCHERS、独立评审副本、宿主回执目录与隔离能力。按 review.md 实测，应审未审保留待评审。',
    },
  };
}

/** 新证据协议不能由旧程序验证；未知主版本也需要先核对兼容性。 */
function requireRuntime(version) {
  const match = /^pm-studio (\d+)\.(\d+)\.(\d+)$/.exec(version);
  const major = Number(match?.[1] ?? 0), minor = Number(match?.[2] ?? 0);
  if (!match || major < 4 || (major === 4 && minor < 2)) {
    throw new Error(`当前程序 ${version} 不满足本 Skill 的 4.2.0 交付协议要求，使用 --source 指向更新源码重建，或 --binary 提供新版程序`);
  }
}

/** setup.lock 是 PID 锁：上次异常退出的死 PID 立即可回收，活进程仍拒绝并发。 */
function acquireSetupLock(lock) {
  for (let attempt = 0; attempt < 3; attempt++) {
    try {
      const descriptor = fs.openSync(lock, 'wx', 0o600);
      try { fs.writeFileSync(descriptor, `${process.pid}\n`); } finally { fs.closeSync(descriptor); }
      return lock;
    } catch (error) {
      if (error.code !== 'EEXIST') throw error;
      let owner = NaN;
      let age = 0;
      try { owner = Number(fs.readFileSync(lock, 'utf8').trim()); age = Date.now() - fs.statSync(lock).mtimeMs; } catch {}
      if (!Number.isInteger(owner) || owner <= 0) {
        if (age > 30000) { try { fs.unlinkSync(lock); } catch {} continue; }
        throw new Error('安装器正在启动，请稍后重试');
      }
      let alive = false;
      try { process.kill(owner, 0); alive = true; } catch (e) { alive = e.code === 'EPERM'; }
      if (alive) throw new Error(`安装器已被另一个进程占用（PID ${owner}）；等待其完成或确认已退出后重试`);
      try { fs.unlinkSync(lock); } catch {}
    }
  }
  throw new Error('无法取得安装锁 setup.lock');
}

/** 外部配置只接受 JSON 对象，缺失文件才使用空对象。 */
function readObject(file) {
  if (!fs.existsSync(file)) return {};
  const value = JSON.parse(fs.readFileSync(file, 'utf8'));
  if (!value || typeof value !== 'object' || Array.isArray(value)) throw new Error(`配置必须是 JSON 对象：${file}`);
  return value;
}

/** 防止配置目录的符号链接将写入导向其他项目。 */
function projectPath(root, relative) {
  let current = root;
  for (const part of relative.split('/')) {
    if (!part || part === '.' || part === '..') throw new Error(`非法项目路径：${relative}`);
    current = path.join(current, part);
    if (fs.lstatSync(current, { throwIfNoEntry: false })?.isSymbolicLink()) throw new Error(`配置路径不能是符号链接：${current}`);
  }
  return current;
}

/** 同目录写入、同步后替换；保留原有文件权限。 */
function writeAtomic(file, content) {
  fs.mkdirSync(path.dirname(file), { recursive: true });
  const temporary = `${file}.${randomUUID()}.tmp`;
  const mode = fs.existsSync(file) ? fs.statSync(file).mode & 0o777 : 0o600;
  const fd = fs.openSync(temporary, 'wx', mode);
  try { fs.writeFileSync(fd, content); fs.fsyncSync(fd); }
  finally { fs.closeSync(fd); }
  try { fs.renameSync(temporary, file); }
  finally { if (fs.existsSync(temporary)) fs.unlinkSync(temporary); }
}

/** 子进程不经 shell，捕获失败且限制输出与执行时间。 */
function run(program, args, cwd, timeout = 30000, extraEnv = {}) {
  const result = spawnSync(program, args, { cwd, encoding: 'utf8', timeout, maxBuffer: 8 * 1024 * 1024, env: { ...process.env, ...extraEnv, PM_STUDIO_PURPOSE: 'setup_probe' } });
  if (result.error || result.status !== 0) throw new Error(`${path.basename(program)} 执行失败：${result.error?.message ?? result.stderr.slice(-3000)}`);
  return result.stdout;
}

const studioHome = process.env.PM_STUDIO_HOME || path.join(os.homedir(), '.pm-studio');

/** 源码目录只有在 Git 工作区干净且 HEAD 可读时才允许复用共享版本缓存。 */
function sourceState(source) {
  const state = { revision: null, clean: false, version: null };
  if (fs.existsSync(path.join(source, '.git'))) {
    try {
      state.revision = run('git', ['-C', source, 'rev-parse', 'HEAD'], source).trim();
      state.clean = run('git', ['-C', source, 'status', '--porcelain'], source).trim() === '';
    } catch {}
  }
  try {
    const text = fs.readFileSync(path.join(source, 'Cargo.toml'), 'utf8');
    const start = text.indexOf('[package]');
    const tail = start < 0 ? '' : text.slice(start + 9);
    const end = tail.search(/\n\[/);
    const section = end < 0 ? tail : tail.slice(0, end);
    if (/^name\s*=\s*"pm-studio"\s*$/m.test(section)) {
      state.version = /^version\s*=\s*"([^"]+)"\s*$/m.exec(section)?.[1] ?? null;
    }
  } catch {}
  return state;
}

function sharedCacheBinary(version, revision) {
  return path.join(studioHome, 'cache', 'bin', `pm-studio-${version}-${revision.slice(0, 12)}`);
}

/** 合并单个命名服务器，已有不同定义必须先由用户解决。 */
function addServer(servers, server, name = 'pm-studio') {
  if (!servers || typeof servers !== 'object' || Array.isArray(servers)) throw new Error('MCP 服务器集合必须是对象');
  if (Object.hasOwn(servers, name) && !isDeepStrictEqual(servers[name], server)) {
    throw new Error(`已有不同的 ${name} MCP 配置；请核对绑定目录后再安装，原配置未覆盖`);
  }
  servers[name] = server;
}

/** 精确追加本工具的 Hook；同命令重复安装不产生第二次执行。 */
function addHooks(target, generated) {
  if (!target || typeof target !== 'object' || Array.isArray(target)) throw new Error('hooks 必须是对象');
  for (const event of events) {
    const groups = target[event] ?? [];
    if (!Array.isArray(groups) || groups.some(group => !Array.isArray(group?.hooks))) throw new Error(`无效 Hook 配置：${event}`);
    const handler = generated[event][0].hooks[0];
    const matches = groups.flatMap(group => group.hooks).filter(item => item.command === handler.command && JSON.stringify(item.args) === JSON.stringify(handler.args));
    if (matches.some(item => JSON.stringify(item) !== JSON.stringify(handler))) throw new Error(`已有不同的 PM Studio ${event} Hook；请核对配置后重试`);
    if (!matches.length) groups.push(generated[event][0]);
    target[event] = groups;
  }
}

const coreToolNames = ['project_open', 'change_impact', 'method_search', 'doc_read', 'doc_edit', 'design_snapshot', 'design_read', 'design_edit', 'pm_tool_search', 'pm_tool_call'];

/** 核对必需能力与唯一性；指定宿主时额外核对历史扩展能力。 */
export function toolNames(tools, channel, standalone = false) {
  if (!Array.isArray(tools) || tools.some(tool => typeof tool?.name !== 'string' || !tool.name.trim())) throw new Error(channel + ' 工具目录无效');
  const names = new Set(tools.map(tool => tool.name));
  if (names.size !== tools.length) throw new Error(channel + ' 工具名重复');
  const required = [...coreToolNames, 'method_read', 'runtime_diagnostics', 'design_generation', 'design_measure',
    'project_adopt_scan', 'project_promote', 'context_search', 'context_read', 'knowledge_health', 'experience_prepare',
    'task_start', 'task_list', 'task_resume', 'task_revise', 'task_checkpoint', 'task_status', 'task_finish', 'changes_prepare',
    'capability_match', 'alignment_check', 'artifact_register', 'artifact_status', 'artifact_check', 'v1_import'];
  if (!standalone) required.push('workbench_home', 'workbench_plugin_manage', 'workbench_plugin_use',
    'workbench_todo', 'workbench_inbox', 'workbench_protocol', 'workbench_requests');
  for (const name of required) {
    if (!names.has(name)) throw new Error(channel + ' 缺少工具 ' + name);
  }
  return names;
}

/** 通过真实 stdio 握手、工具目录及方法调用验证候选程序。 */
async function probeMcp(binary, root, cliNames, standalone) {
  const child = spawn(binary, ['--root', root, 'serve'], { cwd: root, stdio: ['pipe', 'pipe', 'pipe'], env: { ...process.env, PM_STUDIO_PURPOSE: 'setup_probe' } });
  let buffer = '', bytes = 0, sequence = 0, failure;
  const pending = new Map();
  const rejectAll = error => { failure = error; for (const item of pending.values()) item.reject(error); pending.clear(); };
  const timer = setTimeout(() => rejectAll(new Error('MCP 验证超过 20 秒')), 20000);
  child.on('error', rejectAll);
  child.stdin.on('error', rejectAll);
  child.stdout.setEncoding('utf8');
  child.on('exit', () => rejectAll(new Error('MCP 服务在验证完成前退出')));
  child.stderr.on('data', data => { bytes += data.length; if (bytes > 8 * 1024 * 1024) rejectAll(new Error('MCP 输出超过限制')); });
  child.stdout.on('data', data => {
    bytes += data.length;
    if (bytes > 8 * 1024 * 1024) return rejectAll(new Error('MCP 输出超过限制'));
    buffer += data.toString();
    let end;
    while ((end = buffer.indexOf('\n')) >= 0) {
      const line = buffer.slice(0, end); buffer = buffer.slice(end + 1);
      if (!line.trim()) continue;
      try {
        const message = JSON.parse(line), item = pending.get(message.id);
        if (item) { pending.delete(message.id); message.error ? item.reject(new Error(`MCP 协议错误：${JSON.stringify(message.error)}`)) : item.resolve(message.result); }
      } catch (error) { rejectAll(error); }
    }
  });
  const request = (method, params) => new Promise((resolve, reject) => {
    if (failure) return reject(failure);
    const id = ++sequence; pending.set(id, { resolve, reject });
    child.stdin.write(`${JSON.stringify({ jsonrpc: '2.0', id, method, params })}\n`);
  });
  try {
    await request('initialize', { protocolVersion: '2024-11-05', capabilities: {}, clientInfo: { name: 'pm-studio-setup', version: '1' } });
    child.stdin.write(`${JSON.stringify({ jsonrpc: '2.0', method: 'notifications/initialized' })}\n`);
    const listed = await request('tools/list', {});
    if (!Array.isArray(listed.tools) || listed.tools.length !== coreToolNames.length) throw new Error(`MCP 默认工具目录应为 10 个核心工具，实际 ${listed.tools?.length}`);
    const listedNames = new Set(listed.tools.map(tool => tool?.name));
    const legacy = !listedNames.has('method_search') && listedNames.has('workbench_requests');
    if (listedNames.size !== coreToolNames.length || coreToolNames.some(name => !listedNames.has(name) && !(legacy && name === 'method_search'))) throw new Error('MCP 默认工具目录与 10 个核心工具集合不一致');
    const coreBytes = Buffer.byteLength(JSON.stringify(listed.tools));
    if (coreBytes > 7500) throw new Error(`MCP 默认工具目录紧凑 JSON 超过 7,500 B：${coreBytes}`);
    const search = await request('tools/call', { name: 'pm_tool_search', arguments: { query: 'task_finish' } });
    if (search.isError) throw new Error('pm_tool_search 真实探活失败');
    let found;
    try { found = JSON.parse(search.content?.[0]?.text ?? ''); } catch { throw new Error('pm_tool_search 返回不是有效 JSON'); }
    if (!found.tools?.some(tool => tool.name === 'task_finish' && tool.input_schema)) throw new Error('pm_tool_search 未返回 task_finish 及其 input_schema');
    const inventory = await request('tools/call', { name: 'pm_tool_search', arguments: {} });
    if (inventory.isError) throw new Error('pm_tool_search 空查询探活失败');
    let listedInventory;
    try { listedInventory = JSON.parse(inventory.content?.[0]?.text ?? ''); } catch { throw new Error('pm_tool_search 空查询返回不是有效 JSON'); }
    const inventoryNames = new Set(String(listedInventory.names ?? '').split(/\s+/).filter(Boolean));
    if (inventoryNames.size !== cliNames.size || [...cliNames].some(name => !inventoryNames.has(name))) throw new Error('CLI 与 MCP 工具目录不一致');
    if (!standalone) {
      // 关键历史别名探活：确保兼容层未断开。
      const deprecated = await request('tools/call', { name: 'pm_tool_search', arguments: { include_deprecated: true } });
      if (deprecated.isError) throw new Error('pm_tool_search include_deprecated 探活失败');
      const depBody = JSON.parse(deprecated.content?.[0]?.text ?? '{}');
      if (!Array.isArray(depBody.deprecated_aliases) || depBody.deprecated_aliases.length < 18) throw new Error('隐藏兼容别名清单不完整');
    }
    const extra = standalone ? [['task_list', {}]] : [['workbench_plugins', {}], ['workbench_protocol', {}]];
    const query = legacy ? { query: 'workspace', limit: 1 } : { query: 'workspace-setup', limit: 1, include_steps: true };
    let steps;
    for (const [name, arguments_] of [['project_open', {}], ['method_search', query], ['method_read', { id: 'workspace-setup' }], ['method_read', { id: 'prototype-plan', reference: 'canvas.md' }], ['method_read', { id: 'prototype-plan', reference: 'design-reuse.md' }], ...extra]) {
      const response = await request('tools/call', { name, arguments: arguments_ });
      if (response.isError) throw new Error(`MCP 工具调用失败：${name}`);
      if (name === 'method_search' && !legacy) steps = JSON.parse(response.content[0].text).methods[0]?.steps;
      if (!legacy && name === 'method_read' && !arguments_.reference) {
        const full = JSON.parse(response.content[0].text);
        if (!steps?.content || steps.method_id !== arguments_.id || steps.digest !== full.digest || !full.method.body.includes(steps.content)) throw new Error('首选方法的业务步骤与原文不一致');
      }
    }
    const diagnostics = await request('tools/call', { name: 'pm_tool_call', arguments: { name: 'runtime_diagnostics', arguments: {} } });
    if (diagnostics.isError) throw new Error('MCP 运行诊断调用失败');
    const observation = JSON.parse(diagnostics.content[0].text);
    if (observation.schema_version !== 2 || observation.evidence_boundary?.external_tools !== 'model_declared_not_independently_observed') throw new Error('MCP 运行诊断缺少关联与证据边界协议');
    return { toolCount: cliNames.size, coreCount: listed.tools.length, coreBytes, methodSteps: Boolean(steps) };
  } finally {
    clearTimeout(timer); child.stdin.destroy();
    if (child.exitCode === null) child.kill('SIGTERM');
    await new Promise(resolve => {
      if (child.exitCode !== null) return resolve();
      const kill = setTimeout(() => { child.kill('SIGKILL'); resolve(); }, 1000);
      child.once('exit', () => { clearTimeout(kill); resolve(); });
    });
  }
}

async function main() {
  const { values } = parseArgs({ options: {
    root: { type: 'string' }, hosts: { type: 'string' }, source: { type: 'string' }, binary: { type: 'string' },
    'workbuddy-config': { type: 'string' },
    'deepseek-hooks': { type: 'boolean', default: false }, 'deepseek-native': { type: 'boolean' },
    mode: { type: 'string', default: 'project' }, check: { type: 'boolean', default: false }, help: { type: 'boolean' },
  } });
  if (values.help) {
    console.log('node scripts/setup.mjs --root /product --hosts codex,claude-code,codebuddy,workbuddy,zcode,deepseek-harness,atomcode|all|standalone|cli [--source /PMStudio | --binary /pm-studio] [--workbuddy-config /user/.workbuddy] [--deepseek-hooks | --deepseek-native] [--mode project|demo] [--check]');
    return;
  }
  if (!values.root || !values.hosts) throw new Error('必须显式提供 --root 和 --hosts；查看 --help');
  if (!['demo', 'project'].includes(values.mode)) throw new Error('--mode 必须是 demo 或 project');
  if (values.source && values.binary) throw new Error('--source 与 --binary 只能指定一个');
  const root = fs.realpathSync(path.resolve(values.root));
  if (!fs.statSync(root).isDirectory()) throw new Error('项目根必须是目录');
  const standalone = values.hosts === 'standalone' || values.hosts === 'cli';
  const hosts = values.hosts === 'standalone' ? [] : [...new Set(values.hosts === 'all' ? allHosts : values.hosts.split(','))];
  if (hosts.some(host => host !== 'cli' && !allHosts.includes(host))) throw new Error(`独立模式请单独指定 standalone 或 cli。支持的宿主：${allHosts.join(', ')}`);
  if (hosts.includes('cli') && hosts.length !== 1) throw new Error('cli 为独立安装方式，不能与宿主列表组合；all 仍表示七种宿主');
  if (values['workbuddy-config'] && !hosts.includes('workbuddy')) throw new Error('--workbuddy-config 需要选择 workbuddy 宿主');
  if (values['deepseek-hooks'] && values['deepseek-native']) throw new Error('--deepseek-hooks 与 --deepseek-native 只能指定一个');
  if ((values['deepseek-hooks'] || values['deepseek-native']) && !hosts.includes('deepseek-harness')) throw new Error('DeepSeek 选项需要选择 deepseek-harness 宿主');
  const runtime = projectPath(root, '.pm-studio/runtime');
  const binary = projectPath(root, `.pm-studio/runtime/bin/pm-studio${process.platform === 'win32' ? '.exe' : ''}`);
  const hookFile = projectPath(root, '.pm-studio/runtime/hook.mjs');
  const server = { command: binary, args: ['--root', root, 'serve'] };
  const globalServerName = `pm-studio-${createHash('sha256').update(root).digest('hex').slice(0, 8)}`;
  const previous = readObject(projectPath(root, '.pm-studio/setup.json'));
  if (!values['deepseek-native'] && previous.deepseek_hooks === true) values['deepseek-hooks'] = true;
  // 保留此前登记位置；仅显式选项允许写入，--check 可沿回执只读核对。
  const workbuddyDirectory = values['workbuddy-config'] ?? previous.workbuddy_config;
  const workbuddyFile = !standalone && workbuddyDirectory ? projectPath(fs.realpathSync(path.resolve(workbuddyDirectory)), 'mcp.json') : null;
  const plans = new Map();
  const links = new Map();
  const plan = (relative, content) => {
    const file = projectPath(root, relative);
    plans.set(file, { before: fs.existsSync(file) ? fs.readFileSync(file, 'utf8') : null, content });
  };
  const jsonPlan = (relative, content) => plan(relative, `${JSON.stringify(content, null, 2)}\n`);
  const skillRoot = projectPath(root, '.agents/skills/pm-studio');
  const skillFiles = ['SKILL.md', 'references/install.md', 'references/hosts.md', 'references/workflow.md', 'references/workbench.md', 'references/design-baseline.md', 'references/design-reuse.md', 'references/verification.md', 'scripts/setup.mjs', 'scripts/hook.mjs', 'scripts/verify-browser.mjs', 'scripts/verify-editability.mjs', 'scripts/capture-snapshot.mjs', 'scripts/launch.mjs', 'scripts/request-example.py', 'agents/openai.yaml',
    'scripts/deepseek-harness.mjs',
    'references/canvas.md', 'references/canvas-advanced.md', 'references/autopilot.md', 'references/review.md', 'references/reverse.md', 'references/ingest.md', 'references/templates/prd-feature.md', 'references/templates/prd-full.md', 'references/templates/prd-logic.md', 'references/templates/research-external.md', 'references/templates/decision-card.md', 'references/templates/feature-list.md', 'references/templates/business-flow.md', 'references/templates/run-report.md', 'references/templates/review-report.md'];
  // Skill 安装器也能从源码或宿主的独立 Skill 副本运行。
  for (const relative of skillFiles) {
    plan(`.agents/skills/pm-studio/${relative}`, fs.readFileSync(path.join(scriptDir, '..', relative), 'utf8'));
  }
  for (const host of hosts.filter(host => ['claude-code', 'codebuddy', 'workbuddy'].includes(host))) {
    const directory = `.${host === 'claude-code' ? 'claude' : host}`;
    const parent = projectPath(root, `${directory}/skills`);
    const file = path.join(parent, 'pm-studio');
    if (fs.existsSync(file) || fs.lstatSync(file, { throwIfNoEntry: false })) {
      if (fs.realpathSync(file) !== skillRoot) {
        if (fs.lstatSync(file).isSymbolicLink() || !fs.statSync(file).isDirectory() || !fs.existsSync(path.join(file, 'SKILL.md')) || !/^name: pm-studio\s*$/m.test(fs.readFileSync(path.join(file, 'SKILL.md'), 'utf8'))) throw new Error(`已有不同的 Skill 入口，请先核对：${file}`);
        // Skills CLI 的 --copy 会产生宿主独立副本；更新分发文件并保留额外内容。
        for (const relative of skillFiles) plan(`${directory}/skills/pm-studio/${relative}`, fs.readFileSync(path.join(scriptDir, '..', relative), 'utf8'));
      }
    } else links.set(file, path.relative(parent, skillRoot));
    const commandFile = `${directory}/commands/PM.md`;
    const command = `---\ndescription: "启动 PM Studio 产品研讨与交付"\nargument-hint: "Studio [需求]"\n---\n\n读取 ${path.join(skillRoot, 'SKILL.md')} 并启动 PM Studio。用户输入：$ARGUMENTS。开头的 Studio 是产品名称；其后内容是需求。没有需求时询问要解决的产品问题。遵循项目 AGENTS.md 和 Skill 安装、任务协议。\n`;
    const existing = projectPath(root, commandFile);
    if (fs.existsSync(existing) && fs.readFileSync(existing, 'utf8') !== command) throw new Error(`已有不同的 /PM 命令，未覆盖：${existing}`);
    plan(commandFile, command);
  }
  const quote = text => {
    if (process.platform === 'win32') {
      if (/[%!\r\n"]/.test(text)) throw new Error('Windows Hook 路径包含不支持的 shell 字符');
      return `"${text}"`;
    }
    return `'${text.replaceAll("'", "'\\''")}'`;
  };
  const hooks = host => Object.fromEntries(events.map(event => {
    const args = [hookFile, '--root', root, '--binary', binary, '--host', host];
    const handler = host === 'zcode'
      ? { type: 'process', command: process.execPath, args, enabled: true, timeoutMs: 30000 }
      : { type: 'command', command: [process.execPath, ...args].map(quote).join(' '), timeout: 30 };
    return [event, [{ hooks: [handler] }]];
  }));
  if (hosts.some(host => ['claude-code', 'codebuddy', 'atomcode'].includes(host))) {
    const config = readObject(projectPath(root, '.mcp.json'));
    config.mcpServers ??= {}; addServer(config.mcpServers, server); jsonPlan('.mcp.json', config);
  }
  for (const host of hosts) {
    if (host === 'codex') {
      const relative = '.codex/config.toml', file = projectPath(root, relative);
      const before = fs.existsSync(file) ? fs.readFileSync(file, 'utf8') : '';
      const block = `# BEGIN PM STUDIO\n[mcp_servers.pm-studio]\ncommand = ${JSON.stringify(binary)}\nargs = ${JSON.stringify(server.args)}\nstartup_timeout_sec = 20\ntool_timeout_sec = 60\n# END PM STUDIO\n`;
      if (before.includes('# BEGIN PM STUDIO')) {
        if (!before.includes(block) || before.indexOf('# BEGIN PM STUDIO') !== before.lastIndexOf('# BEGIN PM STUDIO')) throw new Error('已有 PM Studio TOML 块不同，请核对后重试');
        plan(relative, before);
      } else {
        if (/pm-studio|^\s*(?:["']?mcp_servers["']?)\s*=/m.test(before)) throw new Error('Codex 已有 PM Studio 或内联 MCP 配置，请先核对，未覆盖原文件');
        plan(relative, `${before}${before && !before.endsWith('\n') ? '\n' : ''}${block}`);
      }
      const config = readObject(projectPath(root, '.codex/hooks.json'));
      config.hooks ??= {}; addHooks(config.hooks, hooks(host)); jsonPlan('.codex/hooks.json', config);
    } else if (['claude-code', 'codebuddy', 'workbuddy'].includes(host)) {
      const relative = `.${host === 'claude-code' ? 'claude' : host}/settings.json`;
      const config = readObject(projectPath(root, relative));
      if (config.disableAllHooks === true) throw new Error(`${relative} 明确禁用了 Hook，请先核对该设置`);
      config.hooks ??= {}; addHooks(config.hooks, hooks(host)); jsonPlan(relative, config);
      if (host === 'workbuddy') {
        jsonPlan('.pm-studio/workbuddy-mcp.json', { mcpServers: { [globalServerName]: server } });
        if (workbuddyFile && (values['workbuddy-config'] || values.check)) {
          const globalConfig = readObject(workbuddyFile);
          globalConfig.mcpServers ??= {}; addServer(globalConfig.mcpServers, server, globalServerName);
          const before = fs.existsSync(workbuddyFile) ? fs.readFileSync(workbuddyFile, 'utf8') : null;
          plans.set(workbuddyFile, { before, content: before !== null && isDeepStrictEqual(JSON.parse(before), globalConfig) ? before : `${JSON.stringify(globalConfig, null, 2)}\n` });
        }
      }
    } else if (host === 'zcode') {
      const config = readObject(projectPath(root, '.zcode/config.json'));
      config.mcp ??= {}; config.mcp.servers ??= {};
      if (!Object.keys(config.mcp.servers).length) {
        const shared = readObject(projectPath(root, '.agents/mcp.json'));
        if (shared.mcpServers !== undefined && (!shared.mcpServers || typeof shared.mcpServers !== 'object' || Array.isArray(shared.mcpServers))) throw new Error('.agents/mcp.json 的 mcpServers 必须是对象');
        config.mcp.servers = { ...shared.mcpServers };
      }
      addServer(config.mcp.servers, server);
      config.hooks ??= {};
      if (config.hooks.enabled === false) throw new Error('ZCode 已明确禁用 Hook，请先核对该设置');
      config.hooks.enabled = true; config.hooks.events ??= {};
      addHooks(config.hooks.events, hooks(host)); jsonPlan('.zcode/config.json', config);
    } else if (host === 'deepseek-harness') {
      const hookConfig = '.pm-studio/runtime/deepseek-hooks.json';
      jsonPlan(hookConfig, { hooks: hooks(host) });
      const bundle = '.pm-studio/runtime/deepseek-desktop';
      const entry = bundle + '/index.mjs';
      plan(entry, fs.readFileSync(path.join(scriptDir, 'deepseek-harness.mjs'), 'utf8'));
      const serverName = globalServerName;
      const managedServer = { transport: 'stdio', ...server, cwd: root, env: { PM_STUDIO_HOST: host } };
      const config = { root, binary, node: process.execPath, serverName };
      const id = serverName + '-hooks';
      const native = { id, name: pathToFileURL(projectPath(root, entry)).href, config };
      const bridge = values['deepseek-hooks'] ? {
        id, name: '@deepseek-ai/dsh-hooks-claude-code',
        config: { configPath: projectPath(root, hookConfig), projectDir: root, defaultTimeoutMs: 30000 },
      } : native;
      // Web 使用管理器。headless 由客户端在第一次模型请求前发现工具。
      jsonPlan('.pm-studio/deepseek.cordis.yml', [
        { id: 'mcp-manager', config: { servers: { [serverName]: managedServer } } }, { insert: [bridge] },
      ]);
      jsonPlan('.pm-studio/deepseek.headless.cordis.yml', [
        { insert: [{ id: serverName, name: '@deepseek-ai/dsh-mcp-client', config: { ...managedServer, serverName, failOnStartupError: true } }] },
        { insert: [bridge] },
      ]);
      // 桌面 profile 归 Electron 管理，由用户按项目显式安装本地组合包。
      const packageName = '@local/' + serverName;
      jsonPlan(bundle + '/package.json', {
        name: packageName, version: '1.0.0', private: true, type: 'module', main: './index.mjs',
        description: 'PM Studio · ' + path.basename(root), dsh: { bundle: { patch: './cordis.patch.yml' } },
      });
      jsonPlan(bundle + '/cordis.patch.yml', [{ insert: [{
        id, name: packageName, inject: ['mcpManager'], config: { ...config, managedServer },
      }] }]);
    }
  }
  plan('.pm-studio/runtime/hook.mjs', fs.readFileSync(path.join(scriptDir, 'hook.mjs'), 'utf8'));
  const ignore = projectPath(root, '.gitignore');
  let ignoreText = fs.existsSync(ignore) ? fs.readFileSync(ignore, 'utf8') : '';
  // 项目配置、任务与业务证据可共享，本机缓存、恢复日志和未交接的编辑状态只留在本机。
  const localState = ['runtime/', 'canvas/', 'setup.json', 'docs/', 'review-cart.json*',
    'workspace.lock', 'transactions/', 'prepared/', 'workbench/', 'handoffs/', 'tmp/', 'adoption.json'];
  if (hosts.includes('deepseek-harness')) localState.push('deepseek.cordis.yml', 'deepseek.headless.cordis.yml');
  for (const entry of [...localState.map(name => '.pm-studio/' + name), '.tmp/']) {
    if (!ignoreText.split(/\r?\n/).includes(entry)) ignoreText += `${ignoreText && !ignoreText.endsWith('\n') ? '\n' : ''}${entry}\n`;
  }
  plan('.gitignore', ignoreText);
  if (standalone) {
    plan('.pm-studio/START.md', `# 独立使用 PM Agent

让 Agent 或 Bot 读取 .agents/skills/pm-studio/SKILL.md。在本项目目录执行以下命令。

    node .agents/skills/pm-studio/scripts/setup.mjs --root . --hosts standalone --check
    .pm-studio/runtime/bin/${path.basename(binary)} --root . call project_open --input '{}'

程序路径及 stdio MCP 启动参数见 setup.json 的 standalone。可直接用 CLI 传入 JSON，或由宿主按参数数组启动子进程。未注册原生 Hook，长任务完成前显式检查，详见 Skill 的 references/workflow.md。探测结果只证明本地程序与协议可用。
`);
  } else {
    const instructions = projectPath(root, 'AGENTS.md');
    const beforeInstructions = fs.existsSync(instructions) ? fs.readFileSync(instructions, 'utf8') : '# 产品项目\n';
    const routing = `<!-- BEGIN PM STUDIO ROUTING -->\n## PM Studio\n\n当用户说“帮我做一个需求”、提出产品需求、PRD、产品原型或产品迭代时，主动读取 ${path.join(skillRoot, 'SKILL.md')} 并按协议执行。用户明确使用其他工作流时遵循用户选择。\n\n用户输入 /PM Studio 时同样启动该 Skill。该写法必须能送达模型；宿主若拦截未知斜杠命令，使用技能菜单中的 PM Studio（Codex：/skills 或 $pm-studio；Claude Code、CodeBuddy、WorkBuddy：/pm-studio 或 /PM Studio）。不要声称所有宿主都有同名原生斜杠命令。\n\n首次开始先报告运行程序、MCP 注册和宿主信任的实际状态，读取 .pm-studio/START.md 的后续动作。安装文件不等于授权或已连接。MCP 尚未可用时按 Skill 的 CLI 协议继续；完成前执行任务及产物检查。\n<!-- END PM STUDIO ROUTING -->`;
    const managed = /<!-- BEGIN PM STUDIO ROUTING -->[\s\S]*?<!-- END PM STUDIO ROUTING -->/g;
    const blocks = beforeInstructions.match(managed) ?? [];
    if (blocks.length > 1 || (!blocks.length && /<!-- (?:BEGIN|END) PM STUDIO ROUTING -->/.test(beforeInstructions))) throw new Error('AGENTS.md 的 PM Studio 路由块损坏');
    plan('AGENTS.md', blocks.length ? beforeInstructions.replace(managed, () => routing) : `${beforeInstructions.trimEnd()}\n\n${routing}\n`);
    // Claude 兼容入口只引用项目规范，不维护第二份规则。
    if (hosts.includes('claude-code')) {
      const file = projectPath(root, 'CLAUDE.md');
      const before = fs.existsSync(file) ? fs.readFileSync(file, 'utf8') : '';
      plan('CLAUDE.md', before.includes('@AGENTS.md') ? before : `${before}${before && !before.endsWith('\n') ? '\n' : ''}@AGENTS.md\n`);
    }
    plan('.pm-studio/START.md', `# 开始使用 PM Studio\n\n在本项目新建会话，发送“帮我做一个需求：……”；已发现的 pm-studio Skill 和 AGENTS.md 路由会引导 Agent 加载能力。也可显式选择 PM Studio：Claude Code、CodeBuddy、WorkBuddy 支持 /pm-studio，安装器另注册 /PM 命令供 /PM Studio 使用；Codex 使用 /skills 选择 PM Studio 或 $pm-studio。其他宿主若拒绝 /PM Studio，请从技能菜单选择或发送“启动 PM Studio”。\n\n程序位于 ${binary}。安装核验：node ${JSON.stringify(path.join(skillRoot, 'scripts/setup.mjs'))} --root ${JSON.stringify(root)} --hosts ${hosts.join(',')} --check。输出中的 verification 仅表示本地程序与 MCP 协议探测通过；activation_ready 在宿主实测前始终为 false。\n\n${hosts.includes('workbuddy') ? `WorkBuddy 桌面读取用户配置目录的 mcp.json；项目 .mcp.json 不会出现在自定义 MCP 管理中。导入本目录 workbuddy-mcp.json，或显式添加 --workbuddy-config "<实际用户配置目录>" 重跑安装。服务名 ${globalServerName} 绑定本项目；先核对目录，再在界面确认信任。Hook／Skill 位于项目 .workbuddy。\n\n` : ''}Claude Code 在 /mcp 审核项目服务；Codex 先打开并信任本项目，再检查 MCP 与 /hooks；ZCode 在当前项目设置审核 MCP／Hook。Hook 不一定有独立授权弹窗，不能以是否弹窗作为验收。\n\n${hosts.includes('deepseek-harness') ? 'DeepSeek Harness 桌面版通过插件管理安装本项目的 .pm-studio/runtime/deepseek-desktop。命令行在项目根目录使用 dsh headless --patch .pm-studio/deepseek.headless.cordis.yml，Web 使用 dsh web --patch .pm-studio/deepseek.cordis.yml。安装及信任步骤见 references/install.md。\n\n' : ''}验收顺序：确认 Skill 在菜单中可见 → 确认 MCP 管理中服务与绑定目录正确 → 按宿主要求由用户信任 → 会话调用 project_open、method_search、method_read → 分别测试自然语言和显式入口 → 用真实会话验证 Hook；直接运行 Hook 的单测不能替代宿主事件验收。详细状态见 setup.json。\n`);
  }
  const startFile = projectPath(root, '.pm-studio/START.md');
  const startPlan = plans.get(startFile);
  if (hosts[0] === 'cli') startPlan.content = `# 开始使用 PM Agent\n\n已安装独立 Skill、本地程序与显式完成检查器，没有生成宿主 MCP、Hook 或信任配置。\n\n程序：${JSON.stringify(binary)}。每次调用显式传 --root ${JSON.stringify(root)}。用 call project_open --input '{}' 打开项目，用 tools 查询契约。\n\n完成检查：node ${JSON.stringify(hookFile)} --root ${JSON.stringify(root)} --binary ${JSON.stringify(binary)} --host cli --task <task-id>\n\n接入任意支持 stdio MCP 的宿主：command=${JSON.stringify(binary)}，args=${JSON.stringify(server.args)}；宿主管理加载和信任。正式人类确认需要支持 MCP elicitation 的可信宿主，CLI 不接受模型自填的确认。\n\n重检：node ${JSON.stringify(path.join(skillRoot, 'scripts/setup.mjs'))} --root ${JSON.stringify(root)} --hosts cli --check\n\n安装探针只证明本地程序与协议可用，尚不证明真实宿主或模型会话通过。\n`;
  if (hosts.includes('atomcode')) startPlan.content += '\nAtomCode：项目 .mcp.json 已登记 pm-studio，Skill 位于 .agents/skills/pm-studio/。退出后在本目录新开 AtomCode 会话，让宿主重新发现项目资产；不修改登录、模型或信任配置。本适配不生成原生 Hook，任务完成前按 Skill 执行显式 CLI 检查。\n';
  startPlan.content += '\n原型统一使用项目内程序的 canvas <原型目录> 命令，单页与总览共享源码。此安装器只接入 PM Studio MCP，不生成外部设计台地址或凭据。\n';
  startPlan.content += `\n运行观测：执行 ${JSON.stringify(binary)} --root ${JSON.stringify(root)} diagnostics。安装回执不是实时会话状态；诊断分别显示 setup_probe、usage、hook_check 和 verification，原生 Hook 与 ExplicitCheck 分开。block_requested 仅代表已请求阻断，不能代替宿主续跑验收。日志仅存项目本地，最多 3 份、每份 2 MiB，不记录提示词、参数正文或密钥。\n`;
  let candidate = binary;
  let sourceRevision = previous.provenance?.source_revision ?? null;
  if (!values.check) {
    fs.mkdirSync(path.dirname(binary), { recursive: true });
    const lock = projectPath(root, '.pm-studio/runtime/setup.lock');
    acquireSetupLock(lock);
    ownedLock = lock;
    // 在同一文件系统内隔离核验，候选失败时不替换已安装程序。
    if (values.binary || values.source || !fs.existsSync(binary)) {
      staging = fs.mkdtempSync(path.join(runtime, 'candidate-'));
      candidate = path.join(staging, 'bin', path.basename(binary));
    }
    if (values.binary) {
      const supplied = fs.realpathSync(path.resolve(values.binary));
      writeAtomic(candidate, fs.readFileSync(supplied));
      fs.chmodSync(candidate, 0o755);
      sourceRevision = null;
    } else if (values.source || !fs.existsSync(binary)) {
      let source = values.source ? fs.realpathSync(path.resolve(values.source)) : projectPath(root, '.pm-studio/runtime/source');
      if (!values.source && !fs.existsSync(source)) run('git', ['clone', '--depth', '1', 'https://github.com/Wcof/pm-agent.git', source], root, 180000);
      if (!values.source) {
        const origin = run('git', ['-C', source, 'remote', 'get-url', 'origin'], root).trim();
        if (!['https://github.com/Wcof/pm-agent.git', 'https://github.com/Wcof/pm-agent'].includes(origin) || run('git', ['-C', source, 'status', '--porcelain'], root).trim()) throw new Error('自动安装目录中的源码来源或工作区状态不符合预期；请核对后显式使用 --source');
      }
      for (const file of ['Cargo.toml', 'Cargo.lock', 'build.rs', 'src', 'methods']) if (!fs.existsSync(path.join(source, file))) throw new Error(`源码缺少 ${file}`);
      if (!/^name\s*=\s*"pm-studio"\s*$/m.test(fs.readFileSync(path.join(source, 'Cargo.toml'), 'utf8'))) throw new Error('源码不是 pm-studio Rust 包');
      const state = sourceState(source);
      sourceRevision = state.revision;
      let cached = null;
      if (state.clean && state.revision && state.version) {
        const pathInCache = sharedCacheBinary(state.version, state.revision);
        try {
          if (fs.existsSync(pathInCache) && run(pathInCache, ['--version'], root).trim() === `pm-studio ${state.version}`) cached = pathInCache;
        } catch {}
      }
      if (cached) {
        writeAtomic(candidate, fs.readFileSync(cached));
        fs.chmodSync(candidate, 0o755);
        console.error('已复用本机同版本同源码修订的共享缓存程序。');
      } else {
        // 只复用仓库既有 target 或本机共享编译目录；绝不把 Rust 目标文件落进项目。
        const targetDir = process.env.CARGO_TARGET_DIR ? path.resolve(process.env.CARGO_TARGET_DIR) : path.join(studioHome, 'cache', 'cargo-target');
        fs.mkdirSync(targetDir, { recursive: true });
        console.error('正在构建 PM Studio 程序（共享编译目录）……');
        run('cargo', ['build', '--locked'], source, 1200000, { CARGO_TARGET_DIR: targetDir });
        const built = path.join(targetDir, 'debug', process.platform === 'win32' ? 'pm-studio.exe' : 'pm-studio');
        if (!fs.existsSync(built)) throw new Error('cargo build 未生成 pm-studio 可执行文件');
        writeAtomic(candidate, fs.readFileSync(built));
        fs.chmodSync(candidate, 0o755);
        if (state.clean && state.revision && state.version) {
          const pathInCache = sharedCacheBinary(state.version, state.revision);
          writeAtomic(pathInCache, fs.readFileSync(built));
          fs.chmodSync(pathInCache, 0o755);
        }
      }
    }
  }
  const version = run(candidate, ['--version'], root).trim();
  requireRuntime(version);
  const tools = JSON.parse(run(candidate, ['tools'], root));
  const cliNames = toolNames(Array.isArray(tools) ? tools : tools?.tools, 'CLI', standalone);
  // 画布源码在程序内，安装时从编译进程序的同一份资源落到项目的 Skill 目录。
  const canvasAssets = JSON.parse(run(candidate, ['studio-assets'], root));
  const canvasNames = Object.keys(canvasAssets).filter((name) => name.startsWith('canvas/'));
  if (canvasNames.some((name) => !/^canvas\/[a-z][a-z0-9-]*\.(?:json|mjs|html|css|js)$/.test(name)))
    throw new Error('画布分发文件名无效');
  if (!canvasNames.includes('canvas/manifest.json') || !canvasNames.includes('canvas/server.mjs'))
    throw new Error('程序缺少内置画布资源');
  for (const name of canvasNames) plan(`.agents/skills/pm-studio/${name}`, canvasAssets[name]);
  if (values.check) {
    const different = [...plans].filter(([, item]) => item.before !== item.content).map(([file]) => file);
    different.push(...links.keys());
    if (different.length) throw new Error(`安装缺失或配置不一致：${different.join(', ')}`);
  }
  if (!fs.existsSync(projectPath(root, '.pm-studio/project.json'))) {
    if (values.check) throw new Error('项目尚未初始化');
    const name = path.basename(root), id = name.replace(/[^a-zA-Z0-9_-]/g, '-').slice(0, 64) || 'product';
    run(candidate, ['--root', root, 'call', 'project_open', '--input', JSON.stringify({ initialize: { schema_version: 1, id, name, mode: values.mode, data_root: 'pm', personal_roots: [] } })], root);
  }
  const probe = await probeMcp(candidate, root, cliNames, standalone);
  const toolCount = probe.toolCount;
  if (!values.check) {
    // 所有配置先验证并形成计划，临近写入再核对并发修改。
    for (const [file, item] of plans) {
      const current = fs.existsSync(file) ? fs.readFileSync(file, 'utf8') : null;
      if (current !== item.before) throw new Error(`配置发生并发修改：${file}`);
    }
    if (candidate !== binary) fs.renameSync(candidate, binary);
    const backupRoot = projectPath(root, `.pm-studio/runtime/backups/${Date.now()}-${randomUUID()}`);
    for (const [file, item] of plans) {
      if (item.before === item.content) continue;
      if (item.before !== null) {
        // 用户级文件备份也必须留在项目备份目录内。
        const relative = file === workbuddyFile ? 'external/workbuddy-mcp.json' : path.relative(root, file);
        writeAtomic(path.join(backupRoot, relative), item.before);
      }
      writeAtomic(file, item.content);
    }
    for (const [file, target] of links) {
      fs.mkdirSync(path.dirname(file), { recursive: true });
      fs.symlinkSync(process.platform === 'win32' ? skillRoot : target, file, process.platform === 'win32' ? 'junction' : 'dir');
    }
    // 旧版把完整 Rust 源码与 target 留在项目里（约 416 MB）。升级成功即回收；构建目录已改到共享缓存。
    fs.rmSync(path.join(root, '.pm-studio/runtime/source'), { recursive: true, force: true });
  }
  const report = { schema_version: 1, root, binary, version, provenance: { source: values.binary ? null : values.source ? path.resolve(values.source) : previous.provenance?.source ?? null, source_revision: sourceRevision, binary_sha256: createHash('sha256').update(fs.readFileSync(binary)).digest('hex') }, verification: { cli: 'passed', mcp: 'passed', tool_count: toolCount, mcp_core_tool_count: probe.coreCount },
    capabilities: discoverCapabilities(root),
    ...(standalone ? { standalone: { ...server, skill: path.join(skillRoot, 'SKILL.md'), hook: 'explicit_cli_required' } } : {}),
    activation_ready: false, workbuddy_config: workbuddyFile ? path.dirname(workbuddyFile) : previous.workbuddy_config ?? null, deepseek_hooks: values['deepseek-hooks'],
    hosts: hosts.map(host => host === 'cli' ? { host, configuration: 'not_required', registration: 'standalone_cli', approval: 'not_required', session: 'not_verified', hook: 'explicit_cli_required', server_name: null, action: '直接使用项目内 CLI；接入任意 MCP 宿主时配置 stdio 和审核信任，正式任务完成前运行显式 CLI 检查' } : ({ host, configuration: 'written',
      registration: host === 'workbuddy' ? (workbuddyFile ? (plans.has(workbuddyFile) ? 'user_registry_written' : 'previous_registry_not_checked') : 'import_required') : host === 'deepseek-harness' ? 'overlay_load_required' : 'project_config_written',
      approval: 'host_review_required', session: 'not_verified',
      hook: host === 'atomcode' ? 'explicit_cli_required' : 'configured_not_observed',
      ...(host === 'deepseek-harness' ? { hook_adapter: values['deepseek-hooks'] ? 'claude-code-bridge' : 'native',
        desktop_bundle: path.join(runtime, 'deepseek-desktop'), desktop_hook_adapter: 'native' } : {}),
      server_name: ['workbuddy', 'deepseek-harness'].includes(host) ? globalServerName : 'pm-studio',
      action: host === 'deepseek-harness'
      ? `桌面安装本地插件 ${path.join(runtime, 'deepseek-desktop')}。Web 用 --patch .pm-studio/deepseek.cordis.yml，headless 用 --patch .pm-studio/deepseek.headless.cordis.yml。新会话中验收 MCP 与 Hook。`
      : host === 'workbuddy' ? `${workbuddyFile ? (plans.has(workbuddyFile) ? '用户 MCP 注册已核对，刷新自定义 MCP 管理并审核信任' : '保留此前登记位置，本次未核对用户 MCP 注册；运行 --check 检查') : '导入 .pm-studio/workbuddy-mcp.json，或显式指定 --workbuddy-config 用户目录完成桌面注册'}；在本项目新建会话刷新 Skill 和 Hook`
      : host === 'codex' ? '从本项目打开新会话并完成项目信任，核对 MCP 与 /hooks；未信任项目的配置可能不加载'
      : host === 'zcode' ? '打开本项目，在项目设置审核 MCP 和 Hook，再 /reload 或新建会话'
      : host === 'atomcode' ? '在本项目新开 AtomCode 会话，核对 .mcp.json 的 pm-studio 与 Skill；原生 Hook 未配置，任务完成前执行显式 CLI 检查'
      : '重新加载本项目，在 /mcp 审核服务并检查 Hook；宿主未必显示独立 Hook 弹窗' })),
    configuration_files: [...plans.keys()], checked_at: new Date().toISOString(),
    runtime_observation: JSON.parse(run(binary, ['--root', root, 'diagnostics'], root)) };
  report.verification.method_steps = probe.methodSteps;
  if (values.check) {
    for (const host of report.hosts) {
      const program = { codex: 'codex', 'claude-code': 'claude' }[host.host];
      if (!program) { host.native_discovery = host.host === 'cli' ? 'not_required' : 'manual_check_required'; continue; }
      const result = spawnSync(program, ['mcp', 'get', 'pm-studio'], { cwd: root, encoding: 'utf8', timeout: 10000, maxBuffer: 1024 * 1024 });
      const output = `${result.stdout ?? ''}\n${result.stderr ?? ''}`;
      host.native_discovery = result.error ? 'cli_unavailable'
        : /Pending approval/i.test(output) ? 'pending_approval'
        : result.status === 0 ? 'discovered'
        : /No MCP server|not found/i.test(output) ? 'not_discovered' : 'check_failed';
      if (host.native_discovery === 'pending_approval') host.approval = 'pending_approval';
      if (host.native_discovery === 'not_discovered') host.action = `原生 ${program} 未发现项目服务。核对打开目录、项目配置层与信任；本地 MCP 探针通过不能消除此缺口。`;
    }
  }
  if (!values.check) writeAtomic(projectPath(root, '.pm-studio/setup.json'), `${JSON.stringify(report, null, 2)}\n`);
  if (standalone) {
    console.error(`独立模式的 CLI 与 stdio MCP 探测通过。未注册宿主或原生 Hook。使用说明见 ${startFile}。`);
  } else {
    console.error(`本地程序与 MCP 协议探测通过（共享 ${toolCount} 个工具；MCP 默认 ${probe.coreCount} 个核心工具 / ${probe.coreBytes} B）。宿主加载、信任与真实会话仍需验收：${path.join(root, '.pm-studio/START.md')}`);
  }
  for (const host of report.hosts) console.error(`${host.host}: ${host.registration}${host.native_discovery ? ` / ${host.native_discovery}` : ''}；${host.action}`);
  console.log(JSON.stringify(report, null, 2));
}

if (import.meta.main) main().catch(error => { console.error(JSON.stringify({ code: 'SETUP_FAILED', message: error.message, action: '解决上述缺口后重跑同一命令；已有配置备份位于项目 .pm-studio/runtime/backups' })); process.exitCode = 1; })
  .finally(() => {
    try { if (staging) fs.rmSync(staging, { recursive: true, force: true }); }
    finally { if (ownedLock) fs.unlinkSync(ownedLock); }
  });
