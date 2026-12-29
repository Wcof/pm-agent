// 使用合成事件验证适配器拒绝路径。实际身份必须另由已授权宿主读取。
import assert from 'node:assert/strict';
import test from 'node:test';
import { spawn, spawnSync } from 'node:child_process';
import { once } from 'node:events';
import { setTimeout as delay } from 'node:timers/promises';
import { createHash } from 'node:crypto';
import { sendCodexReview } from '../adapters/codex/send-review.mjs';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { bindingFor, checkReply } from '../adapters/codex/review-channel.mjs';
import { collectCodexReview } from '../adapters/codex/review-session.mjs';

const launchId = 'launch-1700000000000-abc';
const name = 'review_1700000000000_abc';
const sha = 'a'.repeat(64);
const model = 'test-model';
const prompt = 'task_id=task run_id=run round=1 reviewed_revision=' + sha + ' launch_id=' + launchId + '。';
const binding = bindingFor(prompt, 'parent', 'turn-0', model);
const report = [
  '---', 'doc_type: review-report', 'template: review-report', 'task_id: task', 'run_id: run',
  'round: 1', 'reviewer: codex:' + name, 'reviewed_revision: ' + sha, 'before_revision: ' + sha,
  'after_revision: ' + sha, 'isolation_evidence: launch:' + launchId, '---',
  '仅供单元测试的回传文本，不是正式评审。', '<!-- ' + launchId + ' -->',
].join('\n');
function sessions() {
  const context = { kind: 'codex', hostId: 'local', model };
  const event = { type: 'subAgentActivity', agentThreadId: 'child', agentPath: '/root/' + name };
  return {
    parent: {
      thread: { ...context, id: 'parent' }, turns: [{ id: 'turn-0', items: [
        { ...event, kind: 'started', id: 'call' }, { ...event, kind: 'completed', id: 'complete' },
      ] }],
    },
    child: {
      thread: { ...context, id: 'child', createdAt: 1700000001 }, page: { hasMore: false },
      turns: [{ id: 'turn-1', status: 'completed', startedAt: 1700000002, completedAt: 1700000003, items: [
        { type: 'reasoning', summary: '不可存储' },
        { type: 'agentMessage', id: 'msg', text: report, phase: 'final_answer' },
      ] }],
    },
  };
}
function read(source) {
  return collectCodexReview(async ({ threadId, maxOutputCharsPerItem, includeOutputs }) => {
    assert.equal(includeOutputs, false);
    if (threadId === 'parent') assert.equal(maxOutputCharsPerItem, 0);
    return { content: [{ text: JSON.stringify(source[threadId]) }] };
  }, binding);
}

test('本次子会话唯一最终原文逐字传递，不带父会话和推理内容', async () => {
  const reply = await read(sessions());
  assert.equal(checkReply(binding, reply), report);
  assert.equal(reply.origin.threadId, 'child');
  assert.equal(JSON.stringify(reply).includes('不可存储'), false);
});

test('不同父轮次、无完整启动和完成事件、会话复用、模型不符、含工具调用均拒绝', async () => {
  for (const change of [
    s => { s.parent.turns[0].id = 'other'; }, s => { s.parent.turns[0].items.pop(); },
    s => { s.parent.turns[0].items[1].agentThreadId = 'another'; },
    s => { s.child.thread.id = 'parent'; }, s => { s.child.thread.model = 'other'; },
    s => { s.child.thread.createdAt -= 5; }, s => { s.child.turns[0].status = 'failed'; },
    s => { s.child.turns.push({}); }, s => { s.child.page.hasMore = true; },
    s => { s.child.turns[0].nextItemCursor = 'more'; },
    s => { s.child.turns[0].items.unshift({ type: 'commandExecution' }); },
    s => { s.child.turns[0].items[1].phase = 'commentary'; },
    s => { s.child.turns[0].items[1].text = report.slice(0, -8); },
  ]) {
    const data = sessions();
    change(data);
    await assert.rejects(read(data), /SESSION_/);
  }
});

test('父轮活动跨页时只再查同轮前一页，错身份、复用游标或事件不全均拒绝', async () => {
  async function collect(patch) {
    const data = sessions();
    const [start] = data.parent.turns[0].items.splice(0, 1);
    data.parent.turns[0].nextItemCursor = 'older';
    const page = { threadId: 'parent', turnId: 'turn-0', items: [start], ...patch };
    const calls = [];
    const result = await collectCodexReview(async args => {
      assert.equal(args.includeOutputs, false);
      if (args.threadId === 'parent') assert.equal(args.maxOutputCharsPerItem, 0);
      if (args.itemCursor) assert.equal(args.threadId, 'parent');
      calls.push(args.itemCursor || args.threadId);
      assert.ok(calls.length <= 3);
      return { content: [{ text: JSON.stringify(args.itemCursor ? page : data[args.threadId]) }] };
    }, binding);
    assert.deepEqual(calls, ['parent', 'older', 'child']);
    return checkReply(binding, result);
  }
  assert.equal(await collect({}), report);
  for (const patch of [{ threadId: 'other' }, { turnId: 'other' }, { nextItemCursor: 'older' },
    { items: [], nextItemCursor: 'more' }]) await assert.rejects(collect(patch), /SESSION_/);
});

test('跨任务、错轮、旧版、替换身份、重复声明和截断均拒绝', async () => {
  const reply = await read(sessions());
  for (const [before, after] of [
    ['task_id: task', 'task_id: other'], ['run_id: run', 'run_id: other'], ['round: 1', 'round: 2'],
    [sha, 'b'.repeat(64)], [name, 'someone'], ['round: 1', 'round: 1\nround: 2'], [launchId, 'old'],
  ]) assert.throws(() => checkReply(binding, { ...reply, report: report.replace(before, after) }), /INVALID/);
  for (const key of ['parentId', 'parentTurn', 'threadId', 'launchId', 'turnId', 'messageId', 'model']) {
    assert.throws(() => checkReply(binding, { ...reply, origin: { ...reply.origin, [key]: '' } }), /NOT_LINKED/);
  }
  assert.throws(() => bindingFor(prompt.replace('round=1', 'round=3'), 'parent', 'turn', model));
});

test('即使内容看似完整，也不接受普通文件回填', async t => {
  const root = path.resolve('.tmp/codex-review-tests');
  fs.mkdirSync(root, { recursive: true, mode: 0o700 });
  const dir = fs.mkdtempSync(path.join(root, 'test-'));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  const staging = path.join(dir, 'review-staging-' + launchId);
  fs.mkdirSync(staging);
  const target = path.join(staging, 'report.md');
  const file = path.join(dir, 'answer.json');
  fs.writeFileSync(file, JSON.stringify(await read(sessions())), { mode: 0o600 });
  const adapter = fileURLToPath(new URL('../adapters/codex/review-channel.mjs', import.meta.url));
  const result = spawnSync(process.execPath, [adapter, file, 'parent', 'turn-0', model, prompt], {
    env: { PM_STUDIO_REVIEW_OUTBOX: target }, encoding: 'utf8', timeout: 3000,
  });
  assert.notEqual(result.status, 0);
  assert.match(result.stderr, /PRIVATE_PIPE_REQUIRED/);
  assert.equal(fs.existsSync(target), false);
});

function channel(t) {
  const root = path.resolve('.tmp/codex-review-tests');
  fs.mkdirSync(root, { recursive: true, mode: 0o700 });
  const dir = fs.mkdtempSync(path.join(root, 'channel-'));
  const staging = path.join(dir, 'review-staging-' + launchId);
  const pipe = path.join(dir, 'host.pipe');
  fs.mkdirSync(staging, { mode: 0o700 });
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  assert.equal(spawnSync('mkfifo', ['-m', '600', pipe]).status, 0);
  return { staging, file: path.join(staging, 'binding.json'), options: { receipts: dir, pipe, binding } };
}

const readThread = async ({ threadId }) => ({ content: [{ text: JSON.stringify(sessions()[threadId]) }] });

test('宿主读取本次真实管道的接收进程所写关联，合成会话原文逐字落入唯一报告', async t => {
  const { staging, file, options } = channel(t);
  const adapter = fileURLToPath(new URL('../adapters/codex/review-channel.mjs', import.meta.url));
  const target = path.join(staging, 'report.md');
  const child = spawn(process.execPath, [adapter, options.pipe, 'parent', 'turn-0', model, prompt], {
    env: { PM_STUDIO_REVIEW_OUTBOX: target }, stdio: ['ignore', 'ignore', 'inherit'], timeout: 6000,
  });
  const closed = once(child, 'close');
  t.after(() => { if (child.exitCode == null && !child.signalCode) child.kill(); });
  for (let i = 0; i < 100 && !fs.existsSync(file); i++) await delay(20);
  assert.deepEqual(JSON.parse(fs.readFileSync(file, 'utf8')), binding);
  const result = await sendCodexReview(readThread, options);
  assert.deepEqual(await closed, [0, null]);
  assert.equal(fs.readFileSync(target, 'utf8'), report);
  assert.deepEqual(JSON.parse(fs.readFileSync(path.join(staging, 'origin.json'), 'utf8')), result.origin);
  assert.equal(result.reportDigest, createHash('sha256').update(report).digest('hex'));
  assert.equal(Object.hasOwn(result, 'report'), false);
});

test('宿主拒绝关联替换、普通文件、非私有管道、缺接收进程和无效会话', async t => {
  const { file, options } = channel(t);
  const save = value => fs.writeFileSync(file, JSON.stringify(value), { mode: 0o600 });
  const noRead = () => assert.fail('应在读取会话前拒绝');
  save({ ...binding, run: 'other' });
  await assert.rejects(sendCodexReview(noRead, options), /BINDING_CHANGED/);
  save(binding);
  await assert.rejects(sendCodexReview(noRead, { ...options, pipe: file }), /PRIVATE_PIPE_REQUIRED/);
  fs.chmodSync(options.pipe, 0o640);
  await assert.rejects(sendCodexReview(noRead, options), /PRIVATE_PIPE_REQUIRED/);
  fs.chmodSync(options.pipe, 0o600);
  await assert.rejects(sendCodexReview(async () => ({ isError: true }), options), /SESSION_UNAVAILABLE/);
  await assert.rejects(sendCodexReview(readThread, options), /ENXIO/);
  await assert.rejects(sendCodexReview(async args => {
    save({ ...binding, parentTurn: 'other' });
    return readThread(args);
  }, options), /BINDING_CHANGED/);
});
