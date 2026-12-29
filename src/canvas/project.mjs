import fs from 'node:fs';
import path from 'node:path';
import { randomUUID } from 'node:crypto';
import {
  boardHasLockedElements,
  codedError,
  colors,
  deleteElement,
  deleteOverride,
  deleteRule,
  duplicateElement,
  editColor,
  editElement,
  editOverride,
  editRule,
  editToken,
  extractRuleIds,
  extractTokens,
  getElementFields,
  groupElements,
  hasLockedId,
  insertElement,
  parseInlineStyleMap,
  reorderElement,
  reparentElement,
  resolveTarget,
  scanElements,
  sourceTree,
  ungroupElement,
  validateFragment,
} from './source.mjs';
import {
  asset,
  catalog,
  digest,
  directory,
  discover,
  ensure,
  limit,
  obj,
  point,
  read,
  readGeneration,
  validateState,
  validPoints,
} from './catalog.mjs';

import { LOCK_BUDGET_MS, acquireLockAsync, acquireLockSync, atomic, releaseLockFile } from './storage.mjs';
import { openCheckpoints } from './checkpoints.mjs';
import { openRequests } from './requests.mjs';

const MAX_OWNER_HISTORY = 40;
const MAX_HISTORY_BYTES = 16 * 1024 * 1024;
function boardHtml(title, bodyHtml = '') {
  const esc = (value) =>
    value.replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;');
  if (bodyHtml) validateFragment(bodyHtml);
  return [
    '<!doctype html>',
    '<html lang="zh-CN">',
    '  <head>',
    '    <meta charset="utf-8" />',
    '    <meta name="viewport" content="width=device-width, initial-scale=1" />',
    '    <title>' + esc(title) + '</title>',
    '    <style>html,body{margin:0;width:100%;height:100%;background:#fff}</style>',
    '  </head>',
    '  <body>' + (bodyHtml ? '\n' + bodyHtml + '\n  ' : '') + '</body>',
    '</html>',
    '',
  ].join('\n');
}

function readOrInitConfig(root, current) {
  const configPath = path.join(root, 'canvas.json');
  const hadConfig = fs.existsSync(configPath);
  const beforeConfig = hadConfig ? fs.readFileSync(configPath, 'utf8') : null;
  const config = hadConfig
    ? JSON.parse(beforeConfig)
    : {
        version: 1,
        pages: Object.keys(current.hashes)
          .filter((name) => !name.includes('/') && /\.html?$/i.test(name))
          .map((name) => ({ file: name })),
      };
  config.pages = [...(config.pages ?? [])];
  if (Array.isArray(config.links)) config.links = [...config.links];
  return { configPath, hadConfig, beforeConfig, config };
}

function linksInvolvingFile(links, file) {
  if (!Array.isArray(links)) return [];
  return links
    .filter(
      (pair) =>
        Array.isArray(pair) &&
        pair.length === 2 &&
        pair.some((id) => id === file || (typeof id === 'string' && id.startsWith(file + '?'))),
    )
    .map((pair) => [pair[0], pair[1]]);
}

function restoredBoardLinks(root, config, file, restoreLinks) {
  const baseLinks = (config.links || []).filter(
    (pair) =>
      Array.isArray(pair) &&
      pair.length === 2 &&
      !pair.some((id) => id === file || (typeof id === 'string' && id.startsWith(file + '?'))),
  );
  const validBoardIds = new Set();
  for (const p of config.pages) {
    if (p.states && Object.keys(p.states).length) {
      for (const st of Object.keys(p.states)) validBoardIds.add(`${p.file}?state=${st}`);
    } else {
      validBoardIds.add(p.file);
    }
  }
  for (const name of fs.readdirSync(root)) {
    if (/\.html?$/i.test(name) && !config.pages.some((p) => p.file === name)) validBoardIds.add(name);
  }
  for (const pair of restoreLinks) {
    if (
      Array.isArray(pair) &&
      pair.length === 2 &&
      validBoardIds.has(pair[0]) &&
      validBoardIds.has(pair[1]) &&
      !baseLinks.some((ex) => ex[0] === pair[0] && ex[1] === pair[1])
    ) {
      baseLinks.push([pair[0], pair[1]]);
    }
  }
  return baseLinks;
}

function mergeBoardEntryIntoDiskConfig(root, file, targetPage, restoreLinks = []) {
  // 条目级恢复发生在文件已被增删的中间态，不能先做整份清单的 discover 校验。
  const hashList = {};
  for (const name of fs.readdirSync(root)) {
    if (!name.startsWith('.') && /\.html?$/i.test(name)) hashList[name] = '';
  }
  const current = { hashes: hashList };
  const configPath = path.join(root, 'canvas.json');
  const hadConfig = fs.existsSync(configPath);
  if (!hadConfig && targetPage === null && !restoreLinks.length) return;
  const { config } = readOrInitConfig(root, current);
  const idx = config.pages.findIndex((p) => p.file === file);
  if (targetPage === null) {
    if (idx >= 0) config.pages.splice(idx, 1);
  } else if (idx >= 0) {
    config.pages[idx] = structuredClone(targetPage);
  } else {
    config.pages.push(structuredClone(targetPage));
  }
  // Keep only pages whose HTML files actually exist on disk
  config.pages = config.pages.filter((p) => p && typeof p.file === 'string' && fs.existsSync(path.join(root, p.file)));
  if (Array.isArray(config.links) || restoreLinks.length) {
    config.links = restoredBoardLinks(root, config, file, restoreLinks);
  }
  atomic(configPath, JSON.stringify(config, null, 2) + '\n');
}

// 人工或 AI 新增的独立画板就是目录顶层的一份新 HTML 原稿，在锁内重读最新 canvas.json 按条目合并。
function addBoard(root, current, body) {
  const title = typeof body.title === 'string' ? body.title.trim() : '';
  ensure(title.length >= 1 && title.length <= 120, '请填写 1 至 120 个字符的画板名称');
  const width = body.width ?? 1920,
    height = body.height ?? 1080;
  ensure(
    Number.isInteger(width) &&
      width >= 100 &&
      width <= 8000 &&
      Number.isInteger(height) &&
      height >= 100 &&
      height <= 8000,
    '请输入 100 至 8000 之间的整数画板尺寸',
  );
  let file;
  if (typeof body.file === 'string' && body.file.trim()) {
    file = body.file.trim();
    ensure(/^[a-zA-Z0-9][a-zA-Z0-9._-]{0,80}\.html?$/i.test(file), '画板文件名仅支持顶层 HTML 普通文件名');
    ensure(!fs.existsSync(path.join(root, file)), '目标画板文件已存在：' + file);
  } else {
    let index = 1;
    while (fs.existsSync(path.join(root, 'board-' + index + '.html'))) index++;
    file = 'board-' + index + '.html';
  }
  const group =
    typeof body.group === 'string' && body.group.trim()
      ? body.group.trim().slice(0, 80)
      : undefined;
  const bodyHtml = typeof body.body_html === 'string' ? body.body_html.trim() : '';
  const { configPath, hadConfig, beforeConfig, config } = readOrInitConfig(root, current);
  const entry = { file, title, size: [width, height], ...(group ? { group } : {}) };
  config.pages = config.pages.filter((p) => p.file !== file);
  config.pages.push(entry);
  const createdHtml = boardHtml(title, bodyHtml);
  fs.writeFileSync(path.join(root, file), createdHtml, { flag: 'wx' });
  try {
    atomic(configPath, JSON.stringify(config, null, 2) + '\n');
  } catch (error) {
    fs.unlinkSync(path.join(root, file));
    throw error;
  }
  return {
    created: { id: file, file, title, size: [width, height], ...(group ? { group } : {}) },
    fileChange: { file, before: null, after: createdHtml },
    boardEntry: {
      file,
      had_config_before: hadConfig,
      before_page: null,
      after_page: structuredClone(entry),
      before_links: [],
      after_links: [],
    },
    affected: { action: 'create', files: [file], targets: [] },
    undo() {
      if (hadConfig) atomic(configPath, beforeConfig);
      else fs.rmSync(configPath, { force: true });
      fs.rmSync(path.join(root, file), { force: true });
    },
  };
}

function applyBoardFields(page, config, body) {
  let touched = false;
  if (body.title !== undefined) {
    ensure(typeof body.title === 'string' && body.title.trim().length >= 1 && body.title.trim().length <= 120, '无效的画板名称');
    page.title = body.title.trim();
    touched = true;
  }
  if (body.size !== undefined || body.width !== undefined || body.height !== undefined) {
    const size = Array.isArray(body.size)
      ? body.size
      : [body.width ?? page.size?.[0] ?? 1920, body.height ?? page.size?.[1] ?? 1080];
    ensure(
      Array.isArray(size) &&
        size.length === 2 &&
        size.every((n) => Number.isInteger(n) && n >= 100 && n <= 8000),
      '请输入 100 至 8000 之间的整数画板尺寸',
    );
    page.size = size;
    touched = true;
  }
  if (body.group !== undefined) {
    ensure(typeof body.group === 'string' && body.group.trim().length >= 1 && body.group.trim().length <= 80, '无效的分组名');
    page.group = body.group.trim();
    touched = true;
  }
  if (body.states !== undefined) {
    ensure(obj(body.states), '无效的状态映射');
    for (const [k, v] of Object.entries(body.states)) {
      ensure(/^[\w-]{1,64}$/.test(k) && typeof v === 'string' && v.trim().length >= 1 && v.trim().length <= 120, '无效的状态定义');
    }
    if (Object.keys(body.states).length) page.states = body.states;
    else delete page.states;
    touched = true;
  }
  if (body.links !== undefined) {
    ensure(Array.isArray(body.links), '无效的流程连线');
    config.links = body.links;
    touched = true;
  }
  ensure(touched, '尚未提供需要更新的画板字段');
}

function updateBoard(root, current, body) {
  const file =
    typeof body.file === 'string' && body.file.trim()
      ? body.file.trim()
      : typeof body.id === 'string'
        ? body.id.split('?')[0]
        : '';
  ensure(
    file && !file.includes('/') && Object.hasOwn(current.hashes, file) && /\.html?$/i.test(file),
    '找不到要更新的画板文件',
  );
  const { configPath, hadConfig, beforeConfig, config } = readOrInitConfig(root, current);
  const existingPage = config.pages.find((p) => p.file === file);
  const beforePage = existingPage ? structuredClone(existingPage) : { file };
  const beforeLinks = linksInvolvingFile(config.links, file);
  let page = existingPage;
  if (!page) {
    page = { file };
    config.pages.push(page);
  }
  applyBoardFields(page, config, body);
  atomic(configPath, JSON.stringify(config, null, 2) + '\n');
  try {
    discover(root, extractTokens);
  } catch (error) {
    if (hadConfig) atomic(configPath, beforeConfig);
    else fs.rmSync(configPath, { force: true });
    throw error;
  }
  const afterLinks = linksInvolvingFile(config.links, file);
  return {
    updated: { id: file, file, ...page },
    boardEntry: {
      file,
      had_config_before: hadConfig,
      before_page: beforePage,
      after_page: structuredClone(page),
      before_links: beforeLinks,
      after_links: afterLinks,
    },
    affected: { action: 'layout', files: [file], targets: [] },
    undo() {
      if (hadConfig) atomic(configPath, beforeConfig);
      else fs.rmSync(configPath, { force: true });
    },
  };
}

function deleteBoard(root, current, body, { allowLocked = false } = {}) {
  const rawId = typeof body.id === 'string' ? body.id.trim() : '';
  const hasExplicitFile = typeof body.file === 'string' && body.file.trim().length > 0;
  if (!hasExplicitFile && rawId.includes('?')) {
    const [stateFile, query = ''] = rawId.split('?');
    const stateKey = new URLSearchParams(query).get('state');
    const topHtml = Object.keys(current.hashes).filter((name) => !name.includes('/') && /\.html?$/i.test(name));
    ensure(topHtml.includes(stateFile), '找不到要删除的画板文件');
    const { configPath, hadConfig, beforeConfig, config } = readOrInitConfig(root, current);
    const page = config.pages.find((p) => p.file === stateFile);
    if (page?.states && obj(page.states) && stateKey && Object.hasOwn(page.states, stateKey) && Object.keys(page.states).length > 1) {
      ensure(current.boards.length > 1, '不能删除最后一块画板');
      const target = asset(root, stateFile);
      const backupHtml = read(target);
      if (!allowLocked && boardHasLockedElements(backupHtml)) {
        throw codedError('ELEMENT_LOCKED', '画板内包含已锁定的元素，禁止删除画板');
      }
      const beforePage = structuredClone(page);
      const beforeLinks = linksInvolvingFile(config.links, stateFile);
      delete page.states[stateKey];
      const afterPage = structuredClone(page);
      if (Array.isArray(config.links)) {
        config.links = config.links.filter(
          (pair) => Array.isArray(pair) && pair.length === 2 && pair[0] !== rawId && pair[1] !== rawId,
        );
      }
      const afterLinks = linksInvolvingFile(config.links, stateFile);
      try {
        atomic(configPath, JSON.stringify(config, null, 2) + '\n');
        discover(root, extractTokens);
      } catch (error) {
        if (hadConfig) atomic(configPath, beforeConfig);
        else fs.rmSync(configPath, { force: true });
        throw error;
      }
      return {
        deleted: { id: rawId, file: stateFile },
        fileChange: { file: stateFile, before: backupHtml, after: backupHtml },
        boardEntry: {
          file: stateFile,
          had_config_before: hadConfig,
          before_page: beforePage,
          after_page: afterPage,
          before_links: beforeLinks,
          after_links: afterLinks,
        },
        affected: { action: 'delete', files: [stateFile], targets: [] },
        undo() {
          if (hadConfig) atomic(configPath, beforeConfig);
          else fs.rmSync(configPath, { force: true });
        },
      };
    }
  }
  const file = hasExplicitFile ? body.file.trim() : rawId ? rawId.split('?')[0] : '';
  const topHtml = Object.keys(current.hashes).filter((name) => !name.includes('/') && /\.html?$/i.test(name));
  ensure(topHtml.includes(file), '找不到要删除的画板文件');
  ensure(topHtml.length > 1, '不能删除最后一块画板');
  const target = asset(root, file);
  const backupHtml = read(target);
  if (!allowLocked && boardHasLockedElements(backupHtml)) {
    throw codedError('ELEMENT_LOCKED', '画板内包含已锁定的元素，禁止删除画板');
  }
  const { configPath, hadConfig, beforeConfig, config } = readOrInitConfig(root, current);
  const beforePage = config.pages.find((p) => p.file === file)
    ? structuredClone(config.pages.find((p) => p.file === file))
    : null;
  const beforeLinks = linksInvolvingFile(config.links, file);
  config.pages = config.pages.filter((p) => p.file !== file);
  if (Array.isArray(config.links)) {
    config.links = config.links.filter(
      (pair) =>
        Array.isArray(pair) &&
        pair.length === 2 &&
        pair.every((id) => id !== file && !id.startsWith(file + '?')),
    );
  }
  fs.unlinkSync(target);
  try {
    if (hadConfig) atomic(configPath, JSON.stringify(config, null, 2) + '\n');
    discover(root, extractTokens);
  } catch (error) {
    atomic(target, backupHtml);
    if (hadConfig) atomic(configPath, beforeConfig);
    throw error;
  }
  return {
    deleted: { id: file, file },
    fileChange: { file, before: backupHtml, after: null },
    boardEntry: {
      file,
      had_config_before: hadConfig,
      before_page: beforePage,
      after_page: null,
      before_links: beforeLinks,
      after_links: [],
    },
    affected: { action: 'delete', files: [file], targets: [] },
    undo() {
      atomic(target, backupHtml);
      if (hadConfig) atomic(configPath, beforeConfig);
    },
  };
}

function metadata(data, body, boards) {
  const has = (id) => boards.some((b) => b.id === id);
  if (body.action === 'layout') {
    ensure(obj(body.positions));
    for (const [id, pos] of Object.entries(body.positions)) {
      ensure(has(id) && point(pos.x) && point(pos.y));
      data.layout[id] = { x: Math.round(pos.x), y: Math.round(pos.y) };
    }
    return {
      action: 'layout',
      files: [...new Set(Object.keys(body.positions).map((id) => id.split('?')[0]))],
      targets: [],
    };
  } else if (body.action === 'reset') {
    data.layout = {};
    return { action: 'layout', files: [], targets: [] };
  } else if (body.action === 'note') {
    const { id, message, points = [], selector } = body;
    ensure(
      has(id) &&
        typeof message === 'string' &&
        message.trim() &&
        message.length <= 2000 &&
        data.notes.length < 500,
    );
    ensure(validPoints(points));
    if (selector !== undefined && selector !== null) {
      ensure(typeof selector === 'string' && selector.trim().length > 0 && selector.length <= 512, '无效的元素标注选择器');
    }
    data.notes.push({
      key: randomUUID(),
      id,
      message: message.trim(),
      points,
      ...(selector ? { selector: selector.trim() } : {}),
      at: new Date().toISOString(),
      resolved: false,
    });
    return { action: 'update', files: [id.split('?')[0]], targets: [] };
  } else if (body.action === 'resolve') {
    const note = data.notes.find((n) => n.key === body.key);
    ensure(note);
    note.resolved = !note.resolved;
    return { action: 'update', files: [note.id.split('?')[0]], targets: [] };
  } else throw Error('不支持的画布操作');
}

function historyEntry(data, index) {
  ensure(Number.isInteger(index) && index >= 0 && index < data.history.length, '找不到指定的版本');
  return data.history[index];
}

function syncDerivedCursor(data) {
  data.cursor = data.history.filter((h) => !h.undone).length;
}

function pushHistory(data, entryInput) {
  const owner = entryInput.owner === 'ai' ? 'ai' : 'human';
  // 只清理当前 owner 自己的重做栈（undone === true），绝不破坏另一方的重做栈
  data.history = data.history.filter((h) => !((h.owner || 'human') === owner && h.undone === true));

  const record = {
    id: randomUUID(),
    file: entryInput.file,
    before: entryInput.before,
    after: entryInput.after,
    at: new Date().toISOString(),
    owner,
    actor_id: entryInput.actor_id || null,
    group_id: entryInput.group_id || null,
    summary: entryInput.summary ? String(entryInput.summary).slice(0, 140) : null,
    undone: false,
    ...(entryInput.op_meta ? { op_meta: entryInput.op_meta } : {}),
  };
  data.history.push(record);

  // 按 owner 独立 40 条配额淘汰，AI 多页生成绝不挤掉人工记录
  while (data.history.filter((h) => (h.owner || 'human') === owner).length > MAX_OWNER_HISTORY) {
    const idx = data.history.findIndex((h) => (h.owner || 'human') === owner);
    if (idx < 0) break;
    data.history.splice(idx, 1);
  }

  // 总字节上限 16 MiB：优先淘汰带检查点的最旧 AI 记录 → 最旧 AI 记录 → 全局最旧记录
  while (Buffer.byteLength(JSON.stringify(data.history)) > MAX_HISTORY_BYTES) {
    ensure(data.history.length > 1, '本次修改超过版本存储上限');
    let victim = data.history.findIndex((h) => h.owner === 'ai' && h.group_id);
    if (victim < 0) victim = data.history.findIndex((h) => h.owner === 'ai');
    if (victim < 0) victim = 0;
    data.history.splice(victim, 1);
  }

  syncDerivedCursor(data);
  return record;
}

function buildElementTouchedMeta(beforeHtml, afterHtml, resolvedBefore, body) {
  if (resolvedBefore.template) return null;
  const beforeStyle = parseInlineStyleMap(resolvedBefore.tag);
  const afterNodes = scanElements(afterHtml, false);
  const resolvedAfter = afterNodes.find((n) => !n.template && n.start === resolvedBefore.start && n.name === resolvedBefore.name);
  if (!resolvedAfter) return null;
  const afterStyle = parseInlineStyleMap(resolvedAfter.tag);
  const touched = {};
  if (body.text !== undefined) {
    touched.text = { before: resolvedBefore.text, after: resolvedAfter.text };
  }
  if (body.style && Object.keys(body.style).length > 0) {
    touched.style = {};
    for (const k of Object.keys(body.style)) {
      const kLower = k.toLowerCase();
      touched.style[kLower] = {
        before: beforeStyle.get(kLower) ?? null,
        after: afterStyle.get(kLower) ?? null,
      };
    }
  }
  if (body.attrs && Object.keys(body.attrs).length > 0) {
    touched.attrs = {};
    for (const k of Object.keys(body.attrs)) {
      const kLower = k.toLowerCase();
      touched.attrs[kLower] = {
        before: resolvedBefore.attrs[kLower] ?? null,
        after: resolvedAfter.attrs[kLower] ?? null,
      };
    }
  }
  return {
    kind: 'element',
    selector: resolvedAfter.selector || resolvedBefore.selector,
    tag: resolvedBefore.name,
    touched,
  };
}

function checkRuleLockAcrossProject(root, current, selector, allowLocked) {
  if (allowLocked) return;
  const ids = extractRuleIds(selector);
  if (!ids.length) return;
  const topHtmls = Object.keys(current.hashes).filter((name) => !name.includes('/') && /\.html?$/i.test(name));
  for (const htmlFile of topHtmls) {
    const htmlText = read(asset(root, htmlFile));
    for (const id of ids) {
      if (hasLockedId(htmlText, id)) {
        throw codedError('ELEMENT_LOCKED', `规则选择器命中了已锁定元素 #${id}（${htmlFile}），禁止修改`);
      }
    }
  }
}

function applySingleFileOp(before, file, body, { root, current, allowLocked = false } = {}) {
  const { action } = body;
  if (action === 'color') {
    return {
      after: editColor(before, { ...body, file }),
      result: { action, file },
      target: null,
      intent: 'edit_style',
    };
  }
  if (action === 'editToken') {
    return {
      after: editToken(before, { ...body, file }),
      result: { action, file, name: body.name },
      target: null,
      intent: 'edit_style',
    };
  }
  if (action === 'editRule') {
    checkRuleLockAcrossProject(root, current, body.selector, allowLocked);
    return {
      after: editRule(before, { ...body, file }),
      result: { action, file, selector: body.selector },
      target: null,
      intent: 'edit_style',
    };
  }
  if (action === 'deleteRule') {
    checkRuleLockAcrossProject(root, current, body.selector, allowLocked);
    return {
      after: deleteRule(before, { ...body, file }),
      result: { action, file, selector: body.selector },
      target: null,
      intent: 'edit_style',
    };
  }
  ensure(/\.html?$/i.test(file), '操作与源码类型不匹配');
  if (action === 'edit') {
    const resolved = resolveTarget(before, body, { allowTemplate: body.template === true });
    const after = editElement(before, body, { allowLocked });
    const opMeta = body.inner_html === undefined ? buildElementTouchedMeta(before, after, resolved, body) : null;
    const intent =
      body.text !== undefined
        ? 'edit_text'
        : body.inner_html !== undefined
          ? 'create'
          : 'edit_style';
    return {
      after,
      opMeta,
      result: { action, file, offset: resolved.start, selector: resolved.selector, tag: resolved.name },
      target: resolved.selector
        ? { file, selector: resolved.selector }
        : { file, offset: resolved.start },
      intent,
    };
  }
  if (action === 'insert') {
    const res = insertElement(before, body, { allowLocked });
    return {
      after: res.html,
      inserted: res.offset,
      result: { action, file, offset: res.offset, selector: res.selector, tag: res.tag },
      target: res.selector ? { file, selector: res.selector } : { file, offset: res.offset },
      intent: 'create',
    };
  }
  if (action === 'override') {
    return {
      after: editOverride(before, body, { allowLocked }),
      result: { action, file, selector: body.selector },
      target: body.selector ? { file, selector: body.selector } : null,
      intent: 'edit_style',
    };
  }
  if (action === 'delete') {
    const resolved = resolveTarget(before, body, { allowTemplate: false });
    return {
      after: deleteElement(before, body, { allowLocked }),
      result: { action, file, offset: resolved.start, selector: resolved.selector, tag: resolved.name },
      target: null,
      intent: 'delete',
    };
  }
  if (action === 'deleteOverride') {
    return {
      after: deleteOverride(before, body, { allowLocked }),
      result: { action, file, selector: body.selector },
      target: null,
      intent: 'delete',
    };
  }
  if (action === 'duplicate') {
    const res = duplicateElement(before, body, { allowLocked });
    return {
      after: res.html,
      inserted: res.offset,
      result: { action, file, offset: res.offset, selector: res.selector, tag: res.tag },
      target: res.selector ? { file, selector: res.selector } : { file, offset: res.offset },
      intent: 'create',
    };
  }
  if (action === 'reorder') {
    const res = reorderElement(before, body, { allowLocked });
    return {
      after: res.html,
      inserted: res.offset,
      result: { action, file, offset: res.offset, selector: res.selector, tag: res.tag },
      target: res.selector ? { file, selector: res.selector } : { file, offset: res.offset },
      intent: 'layout',
    };
  }
  if (action === 'reparent') {
    const res = reparentElement(before, body, { allowLocked });
    return {
      after: res.html,
      inserted: res.offset,
      result: { action, file, offset: res.offset, selector: res.selector, tag: res.tag },
      target: res.selector ? { file, selector: res.selector } : { file, offset: res.offset },
      intent: 'layout',
    };
  }
  if (action === 'group') {
    const res = groupElements(before, body, { allowLocked });
    return {
      after: res.html,
      inserted: res.offset,
      result: { action, file, offset: res.offset, selector: res.selector, tag: res.tag },
      target: res.selector ? { file, selector: res.selector } : { file, offset: res.offset },
      intent: 'layout',
    };
  }
  if (action === 'ungroup') {
    const res = ungroupElement(before, body, { allowLocked });
    return {
      after: res.html,
      result: { action, file, offset: res.offset, ungrouped_count: res.ungrouped_count },
      target: null,
      intent: 'layout',
    };
  }
  throw Error('操作与源码类型不匹配');
}

// 同一画板的人机并发：仅按稳定 selector 重定位并逐项核对 before_fields，决不用 path 重放。
function checkEditedFields(changes, baseline, readField, kind) {
  if (!obj(changes) || !Object.keys(changes).length) return;
  if (!obj(baseline)) throw codedError('EDIT_CONFLICT', '缺少' + kind + '基线字段，无法安全合并');
  for (const rawKey of Object.keys(changes)) {
    const key = rawKey.toLowerCase();
    const label = kind === '样式' ? '样式属性' : kind;
    if (!Object.hasOwn(baseline, key)) {
      throw codedError('EDIT_CONFLICT', '缺少' + label + ' ' + key + ' 的原值，无法安全重放');
    }
    if ((readField(key) ?? null) !== (baseline[key] ?? null)) {
      throw codedError('EDIT_CONFLICT', '目标元素的' + kind + ' ' + key + ' 已被其他操作修改，未覆盖最新原稿');
    }
  }
}

function tryRebaseHumanEdit(currentHtml, file, body, allowLocked) {
  if (typeof body.selector !== 'string' || !body.selector.trim() || !obj(body.before_fields)) {
    throw codedError('EDIT_CONFLICT', '原稿已变化，请重新选择元素');
  }
  if (body.inner_html !== undefined) {
    throw codedError('EDIT_CONFLICT', '结构性替换与并发修改冲突，请刷新后重试');
  }
  let fields;
  try {
    fields = getElementFields(currentHtml, { selector: body.selector, tag: body.tag });
  } catch {
    throw codedError('EDIT_CONFLICT', '目标元素已被修改、删除或选择器不再唯一，请重新选择');
  }
  if (!allowLocked && fields.locked) {
    throw codedError('ELEMENT_LOCKED', '目标元素已锁定，禁止修改');
  }
  const bf = body.before_fields;
  if (body.text !== undefined) {
    if (!Object.hasOwn(bf, 'text') || fields.text !== bf.text) {
      throw codedError('EDIT_CONFLICT', '目标元素的文字已被其他操作修改，未覆盖最新原稿');
    }
  }
  checkEditedFields(body.style, bf.style, (key) => fields.styleMap.get(key), '样式');
  checkEditedFields(body.attrs, bf.attrs, (key) => fields.attrs[key], '属性');
  const rebasedBody = {
    action: 'edit',
    offset: fields.offset,
    tag: fields.tag,
    ...(body.text !== undefined ? { text: body.text, before: fields.text ?? undefined } : {}),
    ...(body.style ? { style: body.style } : {}),
    ...(body.attrs ? { attrs: body.attrs } : {}),
  };
  const after = editElement(currentHtml, rebasedBody, { allowLocked });
  const opMeta = buildElementTouchedMeta(currentHtml, after, fields.node, rebasedBody);
  const intent = body.text !== undefined ? 'edit_text' : 'edit_style';
  return {
    after,
    opMeta,
    rebased: true,
    result: { action: 'edit', file, offset: fields.offset, selector: fields.selector, tag: fields.tag, rebased: true },
    target: { file, selector: fields.selector },
    intent,
  };
}

// 同页反向/正向撤销重放：当整文件摘要因另一方修改其他区块而变化时，仅恢复触及字段。
function tryRebaseHistoryReplay(currentHtml, entry, direction, allowLocked) {
  const meta = entry.op_meta;
  if (!meta || meta.kind !== 'element' || typeof meta.selector !== 'string' || !obj(meta.touched)) {
    throw codedError('UNDO_CONFLICT', `文件已变化（${entry.file}），请重新选取元素`);
  }
  let fields;
  try {
    fields = getElementFields(currentHtml, { selector: meta.selector, tag: meta.tag });
  } catch {
    throw codedError('UNDO_CONFLICT', `文件已变化（${entry.file}），目标元素无法唯一定位`);
  }
  if (!allowLocked && fields.locked) {
    throw codedError('ELEMENT_LOCKED', `目标元素已锁定（${entry.file}），无法撤销或重做`);
  }
  const expectSide = direction === 'undo' ? 'after' : 'before';
  const applySide = direction === 'undo' ? 'before' : 'after';
  const patch = { offset: fields.offset, tag: fields.tag };
  if (meta.touched.text) {
    if (fields.text !== meta.touched.text[expectSide] || typeof meta.touched.text[applySide] !== 'string') {
      throw codedError('UNDO_CONFLICT', `文件已变化（${entry.file}），目标文字已被其他修改覆盖`);
    }
    patch.text = meta.touched.text[applySide];
    patch.before = fields.text;
  }
  if (meta.touched.style) {
    patch.style = {};
    for (const [k, pair] of Object.entries(meta.touched.style)) {
      const currentVal = fields.styleMap.get(k) ?? null;
      if (currentVal !== (pair[expectSide] ?? null)) {
        throw codedError('UNDO_CONFLICT', `文件已变化（${entry.file}），目标样式 ${k} 已被其他修改覆盖`);
      }
      patch.style[k] = pair[applySide] ?? null;
    }
  }
  if (meta.touched.attrs) {
    patch.attrs = {};
    for (const [k, pair] of Object.entries(meta.touched.attrs)) {
      const currentVal = fields.attrs[k] ?? null;
      if (currentVal !== (pair[expectSide] ?? null)) {
        throw codedError('UNDO_CONFLICT', `文件已变化（${entry.file}），目标属性 ${k} 已被其他修改覆盖`);
      }
      patch.attrs[k] = pair[applySide] ?? null;
    }
  }
  return editElement(currentHtml, patch, { allowLocked });
}

// 单步重放和整轮撤回共用落盘与恢复流程，各自在调用前完成冲突校验。
function applyReplay(root, workingFiles, boardEntryOps, originalDisk) {
  // 落盘阶段
  const configPath = path.join(root, 'canvas.json');
  const hadConfig = fs.existsSync(configPath);
  const beforeConfig = hadConfig ? fs.readFileSync(configPath, 'utf8') : null;
  try {
    for (const [file, nextText] of workingFiles) {
      const fullPath = path.join(root, file);
      if (nextText === null) {
        fs.rmSync(fullPath, { force: true });
      } else {
        atomic(fullPath, nextText);
      }
    }
    for (const bOp of boardEntryOps) {
      mergeBoardEntryIntoDiskConfig(root, bOp.file, bOp.page, bOp.links);
    }
    discover(root, extractTokens);
  } catch (err) {
    for (const [file, prevText] of originalDisk) {
      const fullPath = path.join(root, file);
      if (prevText === null) fs.rmSync(fullPath, { force: true });
      else atomic(fullPath, prevText);
    }
    if (hadConfig) atomic(configPath, beforeConfig);
    else fs.rmSync(configPath, { force: true });
    throw err;
  }
}

function replayEntries(history, isUndo, owner, actorId) {
  const own = history.filter((entry) => (entry.owner || 'human') === owner &&
    !(owner === 'ai' && actorId && entry.actor_id && entry.actor_id !== actorId));
  const lastActive = own.findLastIndex((entry) => !entry.undone);
  const anchor = own[isUndo ? lastActive : lastActive + 1];
  ensure(anchor, isUndo ? '没有可撤销的修改记录' : '没有可重做的修改记录');
  if (!anchor.group_id || owner !== 'human') return [anchor];
  const candidates = isUndo ? own.toReversed() : own.slice(lastActive + 1);
  return candidates.filter((entry) => Boolean(entry.undone) !== isUndo && entry.group_id === anchor.group_id);
}

function executeOwnerReplay(root, data, body, owner, actorId, allowLocked) {
  const isUndo = body.action === 'undo';
  const entries = replayEntries(data.history, isUndo, owner, actorId);

  // 先在内存中规划所有文件的变更，校验全部通过后再落盘
  const workingFiles = new Map(); // file -> string | null
  const originalDisk = new Map(); // file -> string | null
  const boardEntryOps = [];
  const affectedFiles = new Set();

  function getWorkingContent(file) {
    if (workingFiles.has(file)) return workingFiles.get(file);
    const fullPath = path.join(root, file);
    const exists = fs.existsSync(fullPath);
    const content = exists ? read(asset(root, file)) : null;
    originalDisk.set(file, content);
    workingFiles.set(file, content);
    return content;
  }

  for (const entry of entries) {
    const file = entry.file;
    const expectedContent = isUndo ? entry.after : entry.before;
    const targetContent = isUndo ? entry.before : entry.after;
    const currentText = getWorkingContent(file);

    if (expectedContent === null) {
      if (currentText !== null) {
        throw codedError('UNDO_CONFLICT', `文件已变化（${file} 已存在），无法安全${isUndo ? '撤销' : '重做'}`);
      }
      workingFiles.set(file, targetContent);
    } else if (targetContent === null) {
      if (currentText === null || digest(currentText) !== digest(expectedContent)) {
        throw codedError('UNDO_CONFLICT', `文件已变化（${file}），无法安全${isUndo ? '撤销' : '重做'}`);
      }
      const topHtmlCount = fs
        .readdirSync(root)
        .filter((n) => /\.html?$/i.test(n) && workingFiles.get(n) !== null).length;
      ensure(topHtmlCount > 1, '不能删除最后一块画板');
      if (!allowLocked && boardHasLockedElements(currentText)) {
        throw codedError('ELEMENT_LOCKED', `画板内包含已锁定的元素（${file}），无法删除`);
      }
      workingFiles.set(file, null);
    } else {
      if (currentText === null) {
        throw codedError('UNDO_CONFLICT', `文件已变化（${file} 已被删除），无法安全${isUndo ? '撤销' : '重做'}`);
      }
      if (digest(currentText) === digest(expectedContent)) {
        workingFiles.set(file, targetContent);
      } else {
        const rebased = tryRebaseHistoryReplay(currentText, entry, isUndo ? 'undo' : 'redo', allowLocked);
        workingFiles.set(file, rebased);
      }
    }

    if (entry.op_meta?.board_entry) {
      const be = entry.op_meta.board_entry;
      boardEntryOps.push({
        file,
        page: isUndo ? be.before_page : be.after_page,
        links: isUndo ? be.before_links || [] : be.after_links || [],
      });
    }
    affectedFiles.add(file);
  }

  applyReplay(root, workingFiles, boardEntryOps, originalDisk);

  for (const entry of entries) entry.undone = isUndo;
  syncDerivedCursor(data);
  return {
    affected: {
      action: 'update',
      files: [...affectedFiles],
      targets: [],
    },
  };
}

// 零构建跨页组件同步（syncComponent）
function runSyncComponent(root, data, body, current, { owner, actorId, groupId, allowLocked }) {
  const name = typeof body.name === 'string' ? body.name.trim() : '';
  ensure(/^[a-zA-Z0-9][a-zA-Z0-9_-]{0,63}$/.test(name), '组件名仅支持 1 至 64 位字母、数字、连字符和下划线');
  ensure(typeof body.html === 'string', '请提供组件的 HTML 原稿');
  validateFragment(body.html);
  let componentHtml = body.html.trim();
  const compNodes = scanElements(componentHtml, false);
  const roots = compNodes.filter((n) => !n.template && n.parent === null);
  ensure(roots.length === 1 && roots[0].start === 0 && roots[0].closeEnd === componentHtml.length, '组件 HTML 必须为单一根元素');
  if (roots[0].attrs['data-pm-component'] !== name) {
    componentHtml = editElement(
      componentHtml,
      { offset: 0, tag: roots[0].name, attrs: { 'data-pm-component': name } },
      { allowLocked: true },
    );
  }
  ensure(Buffer.byteLength(componentHtml) <= limit, '组件文件过大');

  const compRel = `components/${name}.html`;
  const compTarget = path.join(root, 'components', `${name}.html`);
  if (fs.existsSync(path.join(root, 'components'))) {
    ensure(fs.lstatSync(path.join(root, 'components')).isDirectory(), 'components 目录不能为符号链接');
  }
  const beforeComp = fs.existsSync(compTarget) ? read(asset(root, compRel)) : null;

  const fileWrites = [];
  if (beforeComp !== componentHtml) {
    fileWrites.push({ file: compRel, target: compTarget, before: beforeComp, after: componentHtml });
  }

  const skippedLocked = [];
  let updatedInstances = 0;
  const topHtmls = Object.keys(current.hashes)
    .filter((f) => !f.includes('/') && /\.html?$/i.test(f))
    .sort();

  for (const file of topHtmls) {
    const target = asset(root, file);
    const before = read(target);
    const scanned = scanElements(before, false);
    const hits = scanned
      .filter((n) => !n.template && !n.unclosed && n.attrs['data-pm-component'] === name)
      .sort((a, b) => b.start - a.start);
    if (!hits.length) continue;

    let draft = before;
    let fileChanged = false;
    for (const inst of hits) {
      const fields = getElementFields(before, { offset: inst.start, tag: inst.name });
      if (!allowLocked && (fields.locked || fields.hasLockedDescendant)) {
        skippedLocked.push({ file, selector: inst.selector });
        continue;
      }
      let instanceHtml = componentHtml;
      if (inst.attrs.id && !roots[0].attrs.id) {
        instanceHtml = editElement(
          instanceHtml,
          { offset: 0, tag: roots[0].name, attrs: { id: inst.attrs.id } },
          { allowLocked: true },
        );
      }
      draft = draft.slice(0, inst.start) + instanceHtml + draft.slice(inst.closeEnd);
      updatedInstances++;
      fileChanged = true;
    }
    if (fileChanged && draft !== before) {
      ensure(Buffer.byteLength(draft) <= limit, `同步组件后 ${file} 超过容量上限`);
      fileWrites.push({ file, target, before, after: draft });
    }
  }

  for (const w of fileWrites) {
    if (/^components\//i.test(w.file)) continue; // history[] 仅登记顶层/常规 html 与 css，或统一登记 html
    pushHistory(data, {
      file: w.file,
      before: w.before,
      after: w.after,
      owner,
      actor_id: actorId,
      group_id: groupId,
      summary: `同步组件 ${name}`,
    });
  }
  if (fileWrites.some((w) => w.file === compRel)) {
    pushHistory(data, {
      file: compRel,
      before: beforeComp,
      after: componentHtml,
      owner,
      actor_id: actorId,
      group_id: groupId,
      summary: `更新组件 ${name}`,
    });
  }

  return {
    fileWrites,
    synced: {
      name,
      component: compRel,
      updated_files: fileWrites.map((w) => w.file),
      updated_instances: updatedInstances,
      skipped_locked: skippedLocked,
    },
    affected: {
      action: 'update',
      files: fileWrites.map((w) => w.file),
      targets: [],
    },
  };
}

// 原子批量事务：允许 Agent 或多选面板在单次调用内顺序执行最多 32 条跨画板/跨元素 CRUD。
function rollbackBoards(rollbacks) {
  for (const undo of rollbacks.toReversed()) {
    try {
      undo();
    } catch {
      // 仍要尝试恢复同一批次中更早的画板，调用者会抛出原始错误。
    }
  }
}

function runBatch(root, data, body, current, { owner, actorId, groupId, allowLocked, scope, fileHashes }) {
  ensure(Array.isArray(body.ops) && body.ops.length >= 1 && body.ops.length <= 32, 'batch 需要 1 至 32 条 ops');
  const drafts = new Map();
  const originals = new Map();
  const diskTargets = new Map();
  const createdInBatch = new Set();
  const boardRollbacks = [];
  const checkpointFileChanges = [];
  const checkpointBoardEntries = [];
  const results = [];
  const affectedFiles = new Set();
  const affectedTargets = [];
  let lastIntent = 'update';
  let latestSnapshot = current;

  function loadDraft(file) {
    if (drafts.has(file)) return drafts.get(file);
    ensure(Object.hasOwn(latestSnapshot.hashes, file) && /\.(html?|css)$/i.test(file), '找不到目标文件：' + file);
    const target = asset(root, file);
    const text = read(target);
    const actualHash = digest(text);
    ensure(actualHash === latestSnapshot.hashes[file], '文件已变化，请刷新后重试');
    if (scope === 'file' && obj(fileHashes) && Object.hasOwn(fileHashes, file)) {
      ensure(fileHashes[file] === actualHash, `原稿 ${file} 已变化，请重新读取后再编辑`);
    }
    drafts.set(file, text);
    originals.set(file, text);
    diskTargets.set(file, target);
    return text;
  }

  const singleActionsInBatch = new Set([
    'edit',
    'override',
    'insert',
    'delete',
    'deleteOverride',
    'duplicate',
    'color',
    'editToken',
    'editRule',
    'deleteRule',
    'reorder',
    'reparent',
    'group',
    'ungroup',
  ]);

  function applyStep(raw, i) {
    ensure(obj(raw) && typeof raw.action === 'string', `batch 第 ${i + 1} 步缺少有效 action`);
    const op = { ...raw, file: raw.file ?? body.file };
    if (op.action === 'addBoard') {
      const added = addBoard(root, latestSnapshot, op);
      boardRollbacks.push(added.undo);
      latestSnapshot = discover(root, extractTokens);
      const createdFile = added.created.file;
      const createdText = read(asset(root, createdFile));
      createdInBatch.add(createdFile);
      drafts.set(createdFile, createdText);
      originals.set(createdFile, null);
      diskTargets.set(createdFile, asset(root, createdFile));
      checkpointBoardEntries.push(added.boardEntry);
      affectedFiles.add(createdFile);
      lastIntent = 'create';
      results.push({ action: 'addBoard', ...added.created });
      return;
    }
    if (op.action === 'updateBoard') {
      const updated = updateBoard(root, latestSnapshot, op);
      boardRollbacks.push(updated.undo);
      latestSnapshot = discover(root, extractTokens);
      checkpointBoardEntries.push(updated.boardEntry);
      affectedFiles.add(updated.updated.file);
      lastIntent = 'layout';
      results.push({ action: 'updateBoard', ...updated.updated });
      return;
    }
    if (op.action === 'deleteBoard') {
      ensure(!drafts.has(op.file), '同一 batch 中不能先改写再删除同一画板');
      const deleted = deleteBoard(root, latestSnapshot, op, { allowLocked });
      boardRollbacks.push(deleted.undo);
      latestSnapshot = discover(root, extractTokens);
      checkpointFileChanges.push(deleted.fileChange);
      checkpointBoardEntries.push(deleted.boardEntry);
      affectedFiles.add(deleted.deleted.file);
      lastIntent = 'delete';
      results.push({ action: 'deleteBoard', ...deleted.deleted });
      return;
    }
    if (['layout', 'reset', 'note', 'resolve'].includes(op.action)) {
      const meta = metadata(data, op, latestSnapshot.boards);
      for (const f of meta.files) affectedFiles.add(f);
      lastIntent = meta.action;
      results.push({ action: op.action });
      return;
    }
    if (singleActionsInBatch.has(op.action)) {
      const file = op.file;
      ensure(typeof file === 'string' && file.length > 0, `batch 第 ${i + 1} 步缺少 file`);
      const before = loadDraft(file);
      const applied = applySingleFileOp(before, file, op, {
        root,
        current: latestSnapshot,
        allowLocked,
      });
      ensure(Buffer.byteLength(applied.after) <= limit, '批量编辑后文件超过 3 MiB 上限');
      drafts.set(file, applied.after);
      affectedFiles.add(file);
      if (applied.target) affectedTargets.push(applied.target);
      lastIntent = applied.intent;
      results.push(applied.result);
    } else {
      throw Error('batch 不支持动作：' + op.action);
    }
  }

  try {
    for (const [index, op] of body.ops.entries()) applyStep(op, index);
    return finishBatch();
  } catch (error) {
    rollbackBoards(boardRollbacks);
    throw error;
  }

  function finishBatch() {
    const fileWrites = [];
    for (const [file, after] of drafts) {
      const before = originals.get(file);
      if (after === before) continue;
      const onDiskBefore = createdInBatch.has(file) ? read(diskTargets.get(file)) : before;
      if (after !== onDiskBefore) {
        fileWrites.push({ file, target: diskTargets.get(file), before: onDiskBefore, after });
      }
      checkpointFileChanges.push({ file, before, after });
    }
    const ordered = checkpointFileChanges.filter((item) => item.after !== null && drafts.has(item.file));
    ordered.push(...checkpointFileChanges.filter((item) => item.after === null || !drafts.has(item.file)));
    for (const change of ordered) {
      const boardEntry = checkpointBoardEntries.find((board) => board.file === change.file);
      pushHistory(data, {
        ...change,
        owner,
        actor_id: actorId,
        group_id: groupId,
        summary: body.summary || body.actor?.label || null,
        ...(boardEntry ? { op_meta: { kind: 'board', board_entry: boardEntry } } : {}),
      });
    }

    return {
      fileWrites,
      boardRollbacks,
      checkpointFileChanges,
      checkpointBoardEntries,
      results,
      affected: {
        action: lastIntent,
        files: [...affectedFiles],
        targets: affectedTargets.slice(-16),
      },
    };
  }
}

export function openProject(project, relative) {
  const { base, root, location, filename, load } = catalog(project, relative);
  const generationDir = path.join(base, location, 'generation');
  const checkpointsDir = path.join(base, location, 'checkpoints');
  const { readRequestsState, requestsDispatch, createRequest, requestCounts, withEditLease } =
    openRequests({ base, root, location, load });
  const {
    listCheckpointsSummary, validateCheckpointOwnershipBeforeRun, recordCheckpoint,
    executeDismissCheckpoint, executeUndoGroup,
  } = openCheckpoints({ base, root, checkpointsDir, applyReplay, syncDerivedCursor });

  function snapshot() {
    const { revision, layout, notes, cursor, history } = load();
    const discovered = discover(root, extractTokens);
    // v4.2 WP6：证据目录（.evidence / .check-* / .v2-* / .z-*）永远不是画布页面或资源。
    for (const file of Object.keys(discovered.hashes)) {
      if (file.split('/').some((part) => part.startsWith('.') || part === 'node_modules')) delete discovered.hashes[file];
    }
    return {
      ...discovered,
      directory: relative,
      revision,
      layout,
      notes,
      cursor,
      history: history.map(({ id, file, at, owner, actor_id, group_id, summary, undone }) => ({
        file,
        at,
        ...(id ? { id } : {}),
        ...(owner ? { owner } : {}),
        ...(actor_id ? { actor_id } : {}),
        ...(group_id ? { group_id } : {}),
        ...(summary ? { summary } : {}),
        ...(undone ? { undone: true } : {}),
      })),
      checkpoints: listCheckpointsSummary(),
      generation: readGeneration(base, relative),
      requests: readRequestsState().requests.map((r) => ({ ...r })),
    };
  }

  function changeSingleFile(rootDir, data, body, current, { owner, actorId, groupId, allowLocked, scope, fileHashes }) {
    const { action } = body;
    const restore = action === 'restore';
    const previous = restore ? historyEntry(data, body.index) : null;
    const file = previous?.file ?? body.file;
    ensure(Object.hasOwn(current.hashes, file) && /\.(html?|css)$/i.test(file), '找不到对应版本文件');
    const target = asset(rootDir, file),
      before = read(target);
    const actualDiskHash = digest(before);
    ensure(current.hashes[file] === actualDiskHash, '文件已变化，请重新选取元素');

    const clientExpectedHash =
      body.hash ?? (scope === 'file' && obj(fileHashes) ? fileHashes[file] : undefined);

    let after,
      inserted,
      opResult,
      opMeta = null,
      rebased = false,
      affectedTarget = null,
      intent = 'update';

    if (restore) {
      ensure(previous.before !== null && previous.after !== null, '画板级增删记录请使用撤销或重做');
      const latest = data.history.filter((h) => !h.undone).findLast((entry) => entry.file === file);
      const baseline = latest?.after ?? data.history.find((entry) => entry.file === file)?.before;
      ensure(before === baseline, '文件已由外部修改，已保留当前原稿');
      ensure(body.side === 'before' || body.side === 'after');
      after = previous[body.side];
    } else if (clientExpectedHash !== undefined && clientExpectedHash !== actualDiskHash) {
      if (owner === 'human' && action === 'edit') {
        const reb = tryRebaseHumanEdit(before, file, body, allowLocked);
        after = reb.after;
        opMeta = reb.opMeta;
        rebased = true;
        opResult = reb.result;
        affectedTarget = reb.target;
        intent = reb.intent;
      } else {
        ensure(false, '原稿已变化，请重新选择元素');
      }
    } else {
      // Legacy callers without scope: 'file' still pass body.hash on single-file edits
      if (scope !== 'file') ensure(body.hash === actualDiskHash, '原稿已变化，请重新选择元素');
      const applied = applySingleFileOp(before, file, body, {
        root: rootDir,
        current,
        allowLocked,
      });
      after = applied.after;
      inserted = applied.inserted;
      opMeta = applied.opMeta || null;
      opResult = applied.result;
      affectedTarget = applied.target;
      intent = applied.intent;
    }

    ensure(after !== before && Buffer.byteLength(after) <= limit, '没有变化或文件过大');
    pushHistory(data, {
      file,
      before,
      after,
      owner,
      actor_id: actorId,
      group_id: groupId,
      summary: body.summary || body.actor?.label || null,
      op_meta: opMeta,
    });
    return {
      target,
      file,
      before,
      after,
      inserted,
      rebased,
      result: opResult,
      affected: {
        action: intent,
        files: [file],
        targets: affectedTarget ? [affectedTarget] : [],
      },
    };
  }

  function isBrowserUnlockToggle(body) {
    if (body._browser_unlock !== true) return false;
    if (!['edit', 'override'].includes(body.action)) return false;
    if (!obj(body.style)) return false;
    const keys = Object.keys(body.style);
    return keys.length === 1 && keys[0] === '--pm-locked' && (body.style['--pm-locked'] === '0' || body.style['--pm-locked'] === '1');
  }

  const singleFileActions = new Set([
    'edit',
    'override',
    'delete',
    'deleteOverride',
    'duplicate',
    'color',
    'editToken',
    'editRule',
    'deleteRule',
    'restore',
    'insert',
    'reorder',
    'reparent',
    'group',
    'ungroup',
  ]);

  function saveContext(data, current, body) {
    const owner = body.owner === 'ai' ? 'ai' : 'human';
    const actorId =
      owner === 'ai'
        ? (typeof body.actor?.id === 'string' && body.actor.id.trim()) || 'ai-default'
        : null;
    const allowLocked = body.force_locked === true || isBrowserUnlockToggle(body);
    const scope = body.scope === 'file' ? 'file' : 'global';
    const fileHashes = obj(body.file_hashes) ? body.file_hashes : null;

    if (scope === 'global') {
      ensure(
        body.revision === data.revision && body.fingerprint === current.fingerprint,
        '已有其他修改，请刷新后重试',
      );
    }

    const checkpointEligible =
      owner === 'ai' &&
      !['undo', 'redo', 'undoGroup', 'restore', 'layout', 'reset', 'note', 'resolve'].includes(body.action) &&
      (Boolean(body.group_id) || ['batch', 'syncComponent', 'addBoard', 'deleteBoard'].includes(body.action));

    const groupId = checkpointEligible
      ? body.group_id || 'grp-' + randomUUID().replace(/-/g, '').slice(0, 12)
      : body.group_id || null;

    if (groupId && body.action !== 'undoGroup') {
      validateCheckpointOwnershipBeforeRun(groupId, owner, actorId);
    }

    return { owner, actorId, groupId, allowLocked, scope, fileHashes, checkpointEligible };
  }

  function prepareOperation(data, current, body, context) {
    const { owner, actorId, groupId, allowLocked } = context;
    switch (body.action) {
      case 'undo':
      case 'redo':
        return { replayOp: executeOwnerReplay(root, data, body, owner, body.actor?.id || null, allowLocked) };
      case 'undoGroup':
        return { undoGroupOp: executeUndoGroup(data, body, allowLocked) };
      case 'batch':
        return { batchOp: runBatch(root, data, body, current, context) };
      case 'syncComponent':
        return { syncOp: runSyncComponent(root, data, body, current, context) };
      case 'updateBoard':
        return { boardOp: updateBoard(root, current, body) };
      case 'addBoard':
      case 'deleteBoard': {
        const adding = body.action === 'addBoard';
        const boardOp = adding ? addBoard(root, current, body) : deleteBoard(root, current, body, { allowLocked });
        pushHistory(data, {
          ...boardOp.fileChange,
          owner,
          actor_id: actorId,
          group_id: groupId,
          summary: adding
            ? `新增画板 ${boardOp.created.title}`
            : `删除画板 ${boardOp.deleted.id || boardOp.deleted.file}`,
          op_meta: { kind: 'board', board_entry: boardOp.boardEntry },
        });
        return { boardOp };
      }
      default:
        if (singleFileActions.has(body.action)) return { update: changeSingleFile(root, data, body, current, context) };
        return { metaAffected: metadata(data, body, current.boards) };
    }
  }

  function commitOperation(data, { update, batchOp, syncOp, boardOp }) {
    const writes = update ? [update] : batchOp?.fileWrites ?? syncOp?.fileWrites ?? [];
    const written = [];
    try {
      data.revision++;
      syncDerivedCursor(data);
      const serialized = JSON.stringify(validateState(data));
      ensure(Buffer.byteLength(serialized) <= 40 * 1024 * 1024, '标注与版本已达容量上限');
      for (const item of writes) {
        if (item.before !== null) ensure(read(item.target) === item.before, '文件已变化，请刷新后重试');
        atomic(item.target, item.after);
        written.push(item);
      }
      atomic(filename, serialized);
    } catch (error) {
      for (const item of written.toReversed()) {
        if (item.before === null) {
          fs.rmSync(item.target, { force: true });
        } else if (fs.existsSync(item.target) && read(item.target) === item.after) {
          atomic(item.target, item.before);
        }
      }
      boardOp?.undo();
      if (batchOp) rollbackBoards(batchOp.boardRollbacks);
      throw error;
    }
  }

  function saveCheckpoint(body, { checkpointEligible, groupId }, { update, boardOp, batchOp, syncOp }) {
    if (!checkpointEligible || !groupId) return null;
    const files = [...(batchOp?.checkpointFileChanges ?? [])];
    const boards = [...(batchOp?.checkpointBoardEntries ?? [])];
    if (boardOp?.fileChange) files.push(boardOp.fileChange);
    if (boardOp?.boardEntry) boards.push(boardOp.boardEntry);
    for (const { file, before, after } of update ? [update] : syncOp?.fileWrites ?? []) {
      files.push({ file, before, after });
    }
    if (!files.length && !boards.length) return null;
    return recordCheckpoint(groupId, body.actor, body.summary || body.actor?.label || null, files, boards);
  }

  function saveResult({ update, boardOp, batchOp, syncOp, replayOp, undoGroupOp, metaAffected }, checkpointInfo) {
    const result = snapshot();
    if (update?.inserted !== undefined) result.inserted = { file: update.file, offset: update.inserted };
    if (update?.rebased) result.rebased = true;
    if (update?.result) result.result = update.result;
    if (update?.file) {
      const offsets = {};
      for (const node of scanElements(update.after, true)) {
        if (Array.isArray(node.path)) offsets[node.path.join('.')] = node.start;
      }
      result.offsets = offsets;
    }
    if (boardOp?.created) result.created = boardOp.created;
    if (boardOp?.updated) result.updated = boardOp.updated;
    if (boardOp?.deleted) result.deleted = boardOp.deleted;
    if (batchOp) result.results = batchOp.results;
    if (syncOp) result.synced = syncOp.synced;
    if (undoGroupOp) result.undone_group = undoGroupOp.undone_group;
    if (checkpointInfo) {
      result.group_id = checkpointInfo.group_id;
      result.rollback_available = checkpointInfo.rollback_available;
      if (checkpointInfo.rollback_reason) result.rollback_reason = checkpointInfo.rollback_reason;
    }
    const affected =
      update?.affected ||
      boardOp?.affected ||
      batchOp?.affected ||
      syncOp?.affected ||
      replayOp?.affected ||
      undoGroupOp?.affected ||
      metaAffected;
    if (affected?.files?.length) result.affected = affected;
    return result;
  }

  function saveLockedSection(body) {
    const data = load(),
      current = discover(root, extractTokens);
    const context = saveContext(data, current, body);
    // dismissCheckpoint 纯设计审阅态（点击「采纳」），不改原稿，不改 M4 验收态
    if (body.action === 'dismissCheckpoint') {
      executeDismissCheckpoint(body);
      return snapshot();
    }

    const operation = prepareOperation(data, current, body, context);
    commitOperation(data, operation);
    return saveResult(operation, saveCheckpoint(body, context, operation));
  }

  function save(body) {
    const home = directory(base, location, true);
    const lockPath = path.join(home, 'writing.lock');
    const token = acquireLockSync(lockPath, body._lock_budget_ms ?? LOCK_BUDGET_MS);
    try {
      return withEditLease(body, saveLockedSection);
    } finally {
      releaseLockFile(lockPath, token);
    }
  }

  async function saveAsync(body) {
    const home = directory(base, location, true);
    const lockPath = path.join(home, 'writing.lock');
    const token = await acquireLockAsync(lockPath, body._lock_budget_ms ?? LOCK_BUDGET_MS);
    try {
      return withEditLease(body, saveLockedSection);
    } finally {
      releaseLockFile(lockPath, token);
    }
  }

  function elements({ file, query, cursor, limit: pageLimit, selector, id, ref, max_depth, include_html }) {
    const state = snapshot();
    ensure(
      typeof file === 'string' && Object.hasOwn(state.hashes, file) && /\.html?$/i.test(file),
      '请选择原型内的 HTML 文件',
    );
    return {
      schema_version: 1,
      file,
      hash: state.hashes[file],
      revision: state.revision,
      fingerprint: state.fingerprint,
      ...sourceTree(read(asset(root, file)), {
        query,
        cursor,
        limit: pageLimit,
        selector,
        id,
        ref,
        maxDepth: max_depth,
        includeHtml: include_html === true,
      }),
    };
  }

  function compare({ revision, index }) {
    const data = load();
    ensure(revision === data.revision, '版本已变化，请刷新画布');
    const entry = historyEntry(data, index);
    ensure(entry.before !== null && entry.after !== null, '画板新建或删除记录不支持双栏对照');
    return entry;
  }

  function activity() {
    const runs = readGeneration(base, relative);
    const hashes = {};
    for (const run of runs) {
      for (const file of run.files) {
        if (String(file).split('/').some((part) => part.startsWith('.') || part === 'node_modules')) continue;
        if (Object.hasOwn(hashes, file)) continue;
        try {
          const target = asset(root, file);
          ensure(fs.statSync(target).size <= 64 * 1024 * 1024, '绘制文件过大');
          hashes[file] = digest(fs.readFileSync(target));
        } catch {
          hashes[file] = null;
        }
      }
    }
    return { generation: runs, hashes };
  }

  return {
    root,
    location,
    generationDir,
    checkpointsDir,
    snapshot,
    activity,
    elements,
    save,
    saveAsync,
    compare,
    notes: () => load().notes,
    requests: requestsDispatch,
    createRequest,
    requestCounts,
  };
}
