// 由宿主侧 launch.mjs 以 reviewer 身份启动。没有本次专用管道时不接受文件或标准输入。
import fs from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';

// 从启动器给出的固定字段构造会话关联信息，不向评审者传递项目路径或命令。
export function bindingFor(prompt, parentId, parentTurn, model) {
  const fields = /task_id=([\w.:-]+) run_id=([\w.:-]+) round=([12]) reviewed_revision=([0-9a-f]{64}) launch_id=(launch-\d{13}-[a-z0-9]+)。/.exec(prompt);
  if (!fields || !parentId || !parentTurn || !model) throw new Error('INVALID_LAUNCH');
  const [, task, run, round, revision, launchId] = fields;
  const name = 'review_' + launchId.slice(7).replace('-', '_');
  return { parentId, parentTurn, model, launchId, name, task, run, round, revision };
}

// 宿主直接从独立会话取回原文。任何缺失、错配或额外声明都拒绝，不替评审者补字段。
export function checkReply(binding, { origin, report }) {
  const { name, launchId, task, run, round, revision } = binding;
  const earliest = Math.floor(Number(launchId.split('-')[1]) / 1000);
  if (!origin || !['parentId', 'parentTurn', 'model', 'launchId'].every(key => binding[key] === origin[key]) ||
      origin.agentPath !== '/root/' + name || origin.threadId === binding.parentId ||
      !['threadId', 'turnId', 'startEvent', 'endEvent', 'messageId'].every(key => typeof origin[key] === 'string' && origin[key]) ||
      ![origin.createdAt, origin.startedAt, origin.completedAt].every(Number.isSafeInteger) ||
      origin.createdAt < earliest || origin.startedAt < origin.createdAt || origin.completedAt < origin.startedAt ||
      origin.completedAt > Math.floor(Date.now() / 1000) + 1) throw new Error('SESSION_NOT_LINKED');
  if (typeof report !== 'string' || report.length >= 19990 || !report.endsWith('<!-- ' + launchId + ' -->')) {
    throw new Error('SESSION_RESULT_INVALID');
  }
  const expected = {
    doc_type: 'review-report', template: 'review-report', task_id: task, run_id: run, round,
    reviewer: 'codex:' + name, reviewed_revision: revision, before_revision: revision,
    after_revision: revision, isolation_evidence: 'launch:' + launchId,
  };
  const lines = report.split(/\r?\n/);
  const keys = Object.keys(expected);
  const header = lines.slice(1, 1 + keys.length);
  if (lines[0] !== '---' || lines[keys.length + 1] !== '---' ||
      !keys.every(key => header.includes(key + ': ' + expected[key]))) throw new Error('REPORT_METADATA_INVALID');
  return report;
}

function receive(pipe) {
  const directory = path.dirname(pipe);
  const owner = fs.statSync(directory);
  const item = fs.lstatSync(pipe);
  if (!path.isAbsolute(pipe) || fs.realpathSync(directory) !== directory || !item.isFIFO() ||
      [owner, item].some(st => st.uid !== process.getuid() || (st.mode & 0o077))) throw new Error('PRIVATE_PIPE_REQUIRED');
  const fd = fs.openSync(pipe, fs.constants.O_RDONLY | fs.constants.O_NOFOLLOW);
  try {
    const opened = fs.fstatSync(fd);
    if (!opened.isFIFO() || opened.ino !== item.ino || opened.dev !== item.dev) throw new Error('PIPE_CHANGED');
    const buffer = Buffer.alloc(128 * 1024);
    let size = 0;
    while (size < buffer.length) {
      const n = fs.readSync(fd, buffer, size, buffer.length - size, null);
      if (!n) return JSON.parse(buffer.toString('utf8', 0, size));
      size += n;
    }
    throw new Error('SESSION_TOO_LARGE');
  } finally {
    fs.closeSync(fd);
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [pipe, parentId, parentTurn, model, prompt] = process.argv.slice(2);
  const binding = bindingFor(prompt, parentId, parentTurn, model);
  const file = process.env.PM_STUDIO_REVIEW_OUTBOX;
  if (!file || !path.isAbsolute(file) || path.basename(file) !== 'report.md' ||
      path.basename(path.dirname(file)) !== 'review-staging-' + binding.launchId) throw new Error('INVALID_OUTBOX');
  const exclusive = { mode: 0o600, flag: 'wx' };
  fs.writeFileSync(path.join(path.dirname(file), 'binding.json'), JSON.stringify(binding), exclusive);
  const reply = receive(pipe);
  const report = checkReply(binding, reply);
  fs.writeFileSync(path.join(path.dirname(file), 'origin.json'), JSON.stringify(reply.origin), exclusive);
  fs.writeFileSync(file, report, exclusive);
}
