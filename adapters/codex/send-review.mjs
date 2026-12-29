// 仅由可信宿主调用。评审内容来自本轮会话读取接口，不能从项目文件或参数补录。
import fs from 'node:fs';
import path from 'node:path';
import { createHash } from 'node:crypto';
import { isDeepStrictEqual } from 'node:util';
import { setTimeout as delay } from 'node:timers/promises';
import { collectCodexReview } from './review-session.mjs';
import { checkReply } from './review-channel.mjs';

function privateEntry(file, type) {
  const info = fs.lstatSync(file);
  if (!path.isAbsolute(file) || fs.realpathSync(file) !== file || !info[type]() ||
      info.uid !== process.getuid() || (info.mode & 0o077)) throw new Error('PRIVATE_PIPE_REQUIRED');
  return info;
}

function verifyBinding(receipts, binding) {
  if (!/^launch-\d{13}-[a-z0-9]+$/.test(binding.launchId)) throw new Error('INVALID_LAUNCH');
  privateEntry(receipts, 'isDirectory');
  const dir = path.join(receipts, 'review-staging-' + binding.launchId);
  privateEntry(dir, 'isDirectory');
  const file = path.join(dir, 'binding.json');
  const info = privateEntry(file, 'isFile');
  if (info.nlink !== 1 || info.size > 4096 ||
      !isDeepStrictEqual(JSON.parse(fs.readFileSync(file, 'utf8')), binding)) throw new Error('BINDING_CHANGED');
}

// 无接收者时立即失败。对端停止读取或中途关闭管道不能卡住宿主。
async function sendPacket(pipe, expected, packet) {
  const fd = fs.openSync(pipe, fs.constants.O_WRONLY | fs.constants.O_NOFOLLOW | fs.constants.O_NONBLOCK);
  try {
    const opened = fs.fstatSync(fd);
    if (!opened.isFIFO() || opened.ino !== expected.ino || opened.dev !== expected.dev) throw new Error('PIPE_CHANGED');
    const expires = Date.now() + 4000;
    let offset = 0;
    while (offset < packet.length) {
      if (Date.now() >= expires) throw new Error('PIPE_TIMEOUT');
      try {
        offset += fs.writeSync(fd, packet, offset, Math.min(4096, packet.length - offset));
      } catch (error) {
        if (error.code !== 'EAGAIN') throw error;
        await delay(10);
      }
    }
  } finally {
    fs.closeSync(fd);
  }
}

export async function sendCodexReview(readThread, { receipts, pipe, binding }) {
  const expected = { ...binding };
  verifyBinding(receipts, expected);
  privateEntry(path.dirname(pipe), 'isDirectory');
  const channel = privateEntry(pipe, 'isFIFO');
  const result = await collectCodexReview(readThread, expected);
  const report = checkReply(expected, result);
  verifyBinding(receipts, expected);
  const packet = Buffer.from(JSON.stringify(result));
  if (packet.length >= 128 * 1024) throw new Error('SESSION_TOO_LARGE');
  await sendPacket(pipe, channel, packet);
  return { origin: result.origin, reportDigest: createHash('sha256').update(report).digest('hex') };
}
