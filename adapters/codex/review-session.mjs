// 只由授权宿主调用 read_thread，不从磁盘读取对话。父会话只需活动元数据。
async function readPage(readThread, threadId, child, itemCursor) {
  const result = await readThread({
    threadId, hostId: 'local', includeTurns: true, includeOutputs: false,
    itemLimit: 100, turnLimit: child ? 2 : 1, maxOutputCharsPerItem: child ? 20000 : 0,
    ...(itemCursor ? { itemCursor } : {}),
  });
  if (result.isError || result.content.length !== 1) throw new Error('SESSION_UNAVAILABLE');
  return JSON.parse(result.content[0].text);
}

async function readTurn(readThread, threadId, child) {
  const { thread, turns, page } = await readPage(readThread, threadId, child);
  if (thread.id !== threadId || thread.hostId !== 'local' || thread.kind !== 'codex' ||
      turns.length !== 1 || (child && (page?.hasMore !== false || turns[0].nextItemCursor))) throw new Error('SESSION_INCOMPLETE');
  return { thread, turn: turns[0] };
}

// 启动记录可能落在上一页，只允许同一父线程的同一轮次回查一次。
async function linkedEvents(readThread, parentId, parentTurn, agentPath) {
  const { turn } = await readTurn(readThread, parentId, false);
  if (turn.id !== parentTurn) throw new Error('SESSION_NOT_LINKED');
  const matches = item => item.type === 'subAgentActivity' && item.agentPath === agentPath;
  const events = turn.items.filter(matches);
  if (events.length < 2 && turn.nextItemCursor) {
    const previous = await readPage(readThread, parentId, false, turn.nextItemCursor);
    if (previous.threadId !== parentId || previous.turnId !== parentTurn ||
        previous.nextItemCursor === turn.nextItemCursor) throw new Error('SESSION_INCOMPLETE');
    events.unshift(...previous.items.filter(matches));
  }
  const [start, end] = events;
  if (events.length !== 2 || start.kind !== 'started' || end.kind !== 'completed' ||
      !start.id || !end.id || !start.agentThreadId || start.agentThreadId === parentId ||
      start.agentThreadId !== end.agentThreadId) throw new Error('SESSION_NOT_LINKED');
  return { start, end };
}

function finalReply(turn, launchId) {
  const messages = turn.items.filter(item => item.type !== 'reasoning');
  const [final] = messages;
  if (messages.length !== 1 || final.type !== 'agentMessage' || final.phase !== 'final_answer' ||
      !final.id || typeof final.text !== 'string' || !final.text.trim() || final.text.length >= 19990 ||
      !final.text.endsWith('<!-- ' + launchId + ' -->')) throw new Error('SESSION_RESULT_INVALID');
  return final;
}

// 只返回这次单轮、纯文字评审的原文与关联字段，绝不转存父会话或工具输出。
export async function collectCodexReview(readThread, { parentId, parentTurn, launchId, model }) {
  if (!/^launch-\d{13}-[a-z0-9]+$/.test(launchId) || !parentId || !parentTurn || !model) {
    throw new Error('INVALID_LAUNCH');
  }
  const agentPath = '/root/review_' + launchId.slice(7).replace('-', '_');
  const { start, end } = await linkedEvents(readThread, parentId, parentTurn, agentPath);
  const { thread, turn } = await readTurn(readThread, start.agentThreadId, true);
  const earliest = Math.floor(Number(launchId.split('-')[1]) / 1000);
  if (turn.status !== 'completed' || turn.error || !turn.id || thread.model !== model ||
      ![thread.createdAt, turn.startedAt, turn.completedAt].every(Number.isSafeInteger) ||
      thread.createdAt < earliest || turn.startedAt < thread.createdAt || turn.completedAt < turn.startedAt) {
    throw new Error('SESSION_STALE_OR_FAILED');
  }
  const final = finalReply(turn, launchId);
  return {
    origin: {
      parentId, parentTurn, agentPath, launchId, threadId: thread.id, turnId: turn.id,
      model: thread.model, startEvent: start.id, endEvent: end.id, messageId: final.id,
      createdAt: thread.createdAt, startedAt: turn.startedAt, completedAt: turn.completedAt,
    },
    report: final.text,
  };
}
