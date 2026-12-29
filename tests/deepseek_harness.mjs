// 由 tests/setup.rs 在新安装的项目上执行，使用真实 Hook 与 CLI，只替换 Cordis 事件来源。
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';

const root = fs.realpathSync(process.argv[2]);
const read = file => JSON.parse(fs.readFileSync(path.join(root, file), 'utf8'));
const bundle = '.pm-studio/runtime/deepseek-desktop';
const manifest = read(bundle + '/package.json');
const [desktop] = read(path.join(bundle, manifest.dsh.bundle.patch))[0].insert;
const web = read('.pm-studio/deepseek.cordis.yml');
const ignored = fs.readFileSync(path.join(root, '.gitignore'), 'utf8').split(/\r?\n/);
for (const file of ['.pm-studio/deepseek.cordis.yml', '.pm-studio/deepseek.headless.cordis.yml']) {
  assert.equal(ignored.filter(line => line === file).length, 1, file);
}
const { serverName, binary, managedServer } = desktop.config;
const url = pathToFileURL(path.join(root, bundle, manifest.main)).href;
assert.equal(desktop.name, manifest.name);
assert.equal(web[1].insert[0].name, url);
assert.deepEqual(web[0].config.servers[serverName], managedServer);
const plugin = await import(url);
const listeners = new Map();
const registrations = [];
let guard;
const ctx = {
  tools: { guard(fn) { guard = fn; } },
  workingDirectory: { get: session => session.cwd, host: session => session.remote },
  mcpManager: { register: (...args) => registrations.push(args) },
  on: (event, fn) => listeners.set(event, fn),
};
plugin.apply(ctx, desktop.config);
assert.deepEqual(registrations, [[serverName, managedServer]]);
const steered = [];
const agent = { session: { id: 'test-harness', header: {}, cwd: root }, steer: message => steered.push(message) };
const event = { agent, signal: new AbortController().signal, turn: 1 };
const submit = listeners.get('agent/pre-step');
const stop = listeners.get('agent/turn-stopping');
const user = { source: { kind: 'user' } };
const enter = async (message = user) => submit({ ...event, messages: [message] }, async () => ({ kind: 'enter', messages: [message] }));
const name = 'mcp__' + serverName + '__project_open';
const nested = path.join(root, 'nested');
fs.mkdirSync(path.join(nested, '.pm-studio'), { recursive: true });
fs.writeFileSync(path.join(nested, '.pm-studio/project.json'), '{}');
for (const cwd of [path.dirname(root), nested, path.join(root, 'missing')]) {
  agent.session.cwd = cwd;
  assert.ok(guard({ name, agent }));
  assert.equal(guard({ name: 'unrelated', agent }), undefined);
  assert.deepEqual((await enter()).messages, [user]);
}
agent.session.cwd = path.join(root, 'pm');
agent.session.remote = {};
assert.ok(guard({ name, agent }));
assert.deepEqual((await enter()).messages, [user]);
delete agent.session.remote;
assert.equal(guard({ name, agent }), undefined);
agent.session.header.origin = 'subagent';
assert.deepEqual((await enter()).messages, [user]);
delete agent.session.header.origin;
assert.equal((await submit({ ...event, messages: [user] }, async () => ({ kind: 'reject' }))).kind, 'reject');
assert.deepEqual((await enter({ source: { kind: 'pm-studio' } })).messages.length, 1);
await stop(event);
assert.equal(steered.length, 0);
const first = await enter();
assert.equal(first.messages[0], user);
assert.equal(first.messages[1].source.kind, 'pm-studio');
assert.match(first.messages[1].content[0].text, /PM Studio/);

function call(tool, input = {}) {
  return JSON.parse(execFileSync(binary, ['--root', root, 'call', tool, '--input', '-'], { input: JSON.stringify(input), encoding: 'utf8' }));
}
function write(tool, input) {
  call(tool, { operation_id: 'dsh-' + tool, expected_revision: call('project_open').revision, input });
}
const contract = { goal: '隔离验收', interaction: 'discuss', scope: 'project', strategy: 'model_first',
  artifacts: [], acceptance: ['人工确认'], authorization_basis: '测试项目' };
write('task_start', { id: 'dsh-probe', contract });
// 从同一项目的子目录切回根目录时，完成检查仍归属本轮。
agent.session.cwd = root;
await stop({ ...event, turn: 2 });
assert.equal(steered.length, 0);
await stop(event);
assert.equal(steered.length, 1);
assert.equal(steered[0].source.kind, 'pm-studio');
assert.match(steered[0].content[0].text, /dsh-probe.*尚未完成/);
assert.deepEqual((await enter(steered[0])).messages, [steered[0]]);
write('task_status', { id: 'dsh-probe', task_revision: 1, status: 'waiting_input', reason: '等待人工确认' });
await stop(event);
assert.equal(steered.length, 1);
event.turn++;
await enter();
call('task_start', { operation_id: 'dsh-limit', expected_revision: call('project_open').revision, input: { id: 'dsh-limit', contract } });
for (let i = 0; i < 3; i++) await stop(event);
await assert.rejects(stop(event), /自动重试结束/);
assert.equal(steered.length, 4);

// 在子进程返回前切换目录，旧项目的上下文和续跑消息都应失效。
const switching = { ...agent, session: { id: 'switching', header: {}, cwd: root } };
const switchingEvent = { ...event, agent: switching, messages: [user] };
const admit = async () => ({ kind: 'enter', messages: [user] });
const pendingSubmit = submit(switchingEvent, admit);
await Promise.resolve(); // pre-step 已从 next() 返回并启动了 Hook。
switching.session.cwd = nested;
assert.deepEqual((await pendingSubmit).messages, [user]);

switching.session.cwd = root;
switchingEvent.turn++;
await submit(switchingEvent, admit);
call('task_start', { operation_id: 'dsh-switch', expected_revision: call('project_open').revision, input: { id: 'dsh-switch', contract } });
const pendingStop = stop(switchingEvent);
switching.session.cwd = nested;
await pendingStop;
assert.equal(steered.length, 4);
switching.session.cwd = root;
await stop(switchingEvent);
assert.equal(steered.length, 4);

// 目录相同但会话已换，旧会话的 Hook 也不能向新会话返回消息。
switchingEvent.turn++;
const oldSession = submit(switchingEvent, admit);
await Promise.resolve();
switching.session = { id: 'replacement', header: {}, cwd: root };
assert.deepEqual((await oldSession).messages, [user]);

// 下游中间件还在处理旧轮次时，新轮次先进入。旧的结果不能改写新基线。
let release;
const delayed = submit(switchingEvent, () => new Promise(resolve => { release = resolve; }));
switchingEvent.turn++;
const fresh = await submit(switchingEvent, admit);
assert.equal(fresh.messages[1].source.kind, 'pm-studio');
release(await admit());
assert.deepEqual((await delayed).messages, [user]);
call('task_start', { operation_id: 'dsh-fresh', expected_revision: call('project_open').revision, input: { id: 'dsh-fresh', contract } });
await stop(switchingEvent);
assert.equal(steered.length, 5);
assert.match(steered.at(-1).content[0].text, /dsh-fresh.*尚未完成/);
