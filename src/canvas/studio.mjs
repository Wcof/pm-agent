import { showExport } from './export-panel.mjs';
import { inspectElement } from './inspector.mjs';
import { viewport, urlFor } from './viewport.mjs';
import { selectionReview } from './selection-review.mjs';
import { selectionActions } from './selection-actions.mjs';
const $ = (id) => document.getElementById(id);
const UPDATE_PULSE_MS = 2800;
const aside = document.querySelector('aside'),
  section = aside.querySelector('section');
const params = new URLSearchParams(location.hash.slice(1));
const studio = params.get('studio');
const embedded =
  window.parent !== window &&
  /^http:\/\/127\.0\.0\.1:[1-9]\d{0,4}$/.test(studio) &&
  Number(studio.split(':').at(-1)) <= 65535;
if (embedded) {
  document.body.classList.add('embedded');
  document.querySelector('.actions').before($('view-tools'));
  $('stage').setAttribute('aria-description', '拖动排列，双击画板或选中后按回车键编辑');
}
const icons = {
  search: 'M17 10a7 7 0 1 1-14 0 7 7 0 1 1 14 0M15 15l6 6',
  grid: 'M3 3h7v7H3zM14 3h7v7h-7zM3 14h7v7H3zM14 14h7v7h-7z',
  page: 'M4 4h16v16H4zM4 9h16',
  play: 'M6 3l15 9-15 9z',
  trial: 'M2 12s4-7 10-7 10 7 10 7-4 7-10 7S2 12 2 12zM12 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6z',
  external: 'M13 3h8v8M21 3L11 13M10 5H4v15h15v-6',
  download: 'M12 3v12m-5-5 5 5 5-5M4 16v5h16v-5',
  pages: 'M3 7h13v14H3zM8 3h13v14',
  left: 'M15 6l-6 6 6 6',
  right: 'M9 6l6 6-6 6',
  arrange: 'M3 4h7v16H3zM14 4h7v7h-7zM14 15h7v5h-7z',
  refresh: 'M20 9a8.5 8.5 0 1 0 0 6M20 3v6h-6',
  history: 'M3 10a9 9 0 1 1 2 8M3 4v6h6m3-3v6l3 2',
  undo: 'M4 10h10a6 6 0 0 1 6 6v3M9 5l-5 5 5 5',
  redo: 'M20 10H10a6 6 0 0 0-6 6v3M15 5l5 5-5 5',
  pointer: 'M4 3l16 9-7 1-3 7zM13 13l7 7',
  hand: 'M7 11V6a2 2 0 014 0v5-7a2 2 0 014 0v7-5a2 2 0 014 0v8l-2 6H9l-6-8a2 2 0 013-2l1 1',
  frame: 'M8 2v20M16 2v20M2 8h20M2 16h20',
  pick: 'M3 8V3h5m8 0h5v5m0 8v5h-5m-8 0H3v-5M8 8h8v8H8z',
  square: 'M4 4h16v16H4z',
  type: 'M5 5h14M12 5v14M9 19h6',
  layers: 'M12 3l9 5-9 5-9-5zM3 13l9 5 9-5M3 17l9 5 9-5',
  pen: 'M4 16L17 3l4 4L8 20l-5 1zM14 6l4 4',
  theme: 'M12 3a9 9 0 1 0 0 18c5 0-1-6 4-6 8 0 6-12-4-12ZM7 12h1m1-4h1m4 0h1m2 3h1',
  check: 'M20 10a8 8 0 1 1-5-5M9 11l3 3 9-10',
  message: 'M3 4h18v14H9l-6 4zM8 9h8m-8 4h5',
  minus: 'M5 12h14',
  plus: 'M5 12h14M12 5v14',
  fit: 'M3 9V4h5m8 0h5v5m0 6v5h-5m-8 0H3v-5',
  close: 'M6 6l12 12M18 6 6 18',
};
for (const btn of document.querySelectorAll('[data-icon]')) {
  const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
  svg.setAttribute('viewBox', '0 0 24 24');
  svg.setAttribute('class', 'icon');
  svg.setAttribute('aria-hidden', 'true');
  const path = document.createElementNS(svg.namespaceURI, 'path');
  path.setAttribute('d', icons[btn.dataset.icon]);
  svg.append(path);
  btn.prepend(svg);
}
function el(tag, text = '') {
  const element = document.createElement(tag);
  element.textContent = text;
  return element;
}
function button(text, action, primary = false) {
  const b = el('button', text);
  b.onclick = action;
  if (primary) b.className = 'primary';
  return b;
}
let data,
  inspector,
  active,
  view = 'overview',
  mode = 'pick',
  saving = false,
  notePending = false,
  timer,
  checking = false,
  epoch = 0;
const collapsedGroups = new Set();
const mobile = window.matchMedia('(max-width: 900px)');
let sidebarCollapsed = false,
  mobileOpen = false,
  boardFocused = false;
const pending = () => Boolean(saving || notePending || inspector?.changed());
let reported, initialFingerprint, pendingSelect = null;
let generationRuns = [], dismissedGeneration = new Map(), userActivityAt = 0;
let updatedLayerTimers = new Map();
let followingAgentId = null, followedTargetKey = null, cursorsHidden = false;
let eventSource = null, sseConnected = false;
let refreshing = false, polling = false, pollTimer, lastSnapshotAt = 0;
let layerPanel = null;
let layerPayload = null;
let multiSelection = [];
let layerDrag = null;
let pendingLayerTarget = null;
let boardClickTimer = null;
let lastPickedSnippet = '';
const collapsedLayers = new Set();
let elementDockOpen = true;
let leaveAction = null;
let toolsIdleTimer = 0;
let selectionBubbleExpanded = false;
let selectionBubbleDragging = false;
// 演示/试用悬浮胶囊：无鼠标移动 2.5 秒后淡出，任何移动立即唤醒。
function scheduleToolsIdle() {
  clearTimeout(toolsIdleTimer);
  document.body.classList.remove('tools-idle');
  if (view === 'demo' || view === 'trial')
    toolsIdleTimer = setTimeout(() => document.body.classList.add('tools-idle'), 2500);
}
window.addEventListener('mousemove', scheduleToolsIdle, { passive: true });
window.addEventListener('pointerdown', scheduleToolsIdle, { passive: true });
// 父页只需知道能否离开当前原型。源文件、标注和预览消息均留在画布内。
function syncStudio(error) {
  $('save-state').textContent = error ? '同步失败' : saving ? '保存中…' : inspector?.changed() ? '尚未保存' : '已同步';
  $('save-state').dataset.state = error ? 'error' : pending() ? 'pending' : 'saved';
  if (!embedded || (!data && !error)) return;
  const message = {
    type: 'pm-studio-canvas',
    view,
    dirty: pending(),
    changed: !!data && data.fingerprint !== initialFingerprint,
  };
  if (error) message.error = error;
  if (
    reported?.view === view &&
    reported.dirty === message.dirty &&
    reported.changed === message.changed &&
    reported.error === error
  )
    return;
  reported = message;
  window.parent.postMessage(message, studio);
}
const current = () => data.boards.find((b) => b.id === active);
function resetOtherFrames(keepCell = null) {
  if (!data) return;
  for (const c of stage.cells()) {
    if (c !== keepCell && c.frame.dataset.ready) {
      c.frame.contentWindow?.postMessage({ type: 'reset' }, data.preview);
    }
  }
}
function syncLayerSelection(selectedPath = null) {
  const key = Array.isArray(selectedPath) ? selectedPath.join('.') : null;
  for (const row of document.querySelectorAll('#element-layers .layer-row')) {
    if (key && row.dataset.path === key) {
      row.setAttribute('aria-current', 'true');
      row.scrollIntoView?.({ block: 'nearest' });
    } else {
      row.removeAttribute('aria-current');
    }
  }
}
const stage = viewport($('stage'), {
  select: (id) => {
    if (inspector || !aside.hidden) panel(undefined, false);
    multiSelection = [];
    resetOtherFrames();
    active = id;
    $('page').value = id;
    boardFocused = true;
    elementDockOpen = true;
    markActive();
    syncElementDock();
  },
  deselect: () => {
    if (inspector || !aside.hidden) panel(undefined, false);
    multiSelection = [];
    resetOtherFrames();
    boardFocused = false;
    markActive();
    syncElementDock();
  },
  open: (id) => changeView('single', id),
  move: (positions) => save({ action: 'layout', positions }),
  mark: note,
  cancel: () => stage.notes(data.notes),
  userCamera: () => stopFollowing(),
  notePin: (id, n) => { active = id; $('page').value = id; feedback(); },
});
function status(message, error = false, duration = 2500, kind = '') {
  clearTimeout(timer);
  $('status').hidden = false;
  $('status').textContent = message;
  $('status').classList.toggle('error', error);
  if (kind) $('status').dataset.kind = kind;
  else delete $('status').dataset.kind;
  if (!error)
    timer = setTimeout(() => {
      $('status').hidden = true;
      delete $('status').dataset.kind;
    }, duration);
}
function panel(title, resizeCamera = true) {
  const prevWidth = $('stage').clientWidth;
  const resize = aside.hidden === Boolean(title);
  inspector?.reset();
  inspector = null;
  $('device').disabled = $('page').disabled = false;
  checking = false;
  notePending = false;
  aside.hidden = !title;
  document.body.classList.toggle('panel', !!title);
  aside.querySelector('h2').textContent = title || '';
  section.replaceChildren();
  const widthChanged = $('stage').clientWidth !== prevWidth;
  if (
    resizeCamera &&
    data &&
    view !== 'demo' &&
    view !== 'trial' &&
    (view !== 'overview' ? !embedded || resize : widthChanged)
  )
    stage.fit();
  syncStudio();
  updateSelectionBubble();
}
function setMode(next) {
  mode = next;
  $('select').querySelector('span').textContent = view === 'overview' ? '画板' : '交互';
  $('select').title = view === 'overview' ? '整块拖动画板，按住 Shift 框选' : '操作原型交互';
  for (const id of ['select', 'pick', 'hand', 'rect', 'text', 'mark'])
    $(id).setAttribute('aria-pressed', id === next);
  stage.mode(view === 'demo' || view === 'trial' || (next === 'select' && view !== 'overview') ? 'play' : next);
}
function close(resizeCamera = true) {
  panel(undefined, resizeCamera);
  multiSelection = [];
  pendingLayerTarget = null;
  resetOtherFrames();
  syncLayerSelection(null);
  stage.notes(data.notes);
  setMode(view === 'demo' || view === 'trial' ? 'select' : 'pick');
  selectionBubbleExpanded = false;
  updateSelectionBubble();
}
function askLeave(action) {
  if (saving) return status('正在保存，请稍后重试');
  leaveAction = action;
  $('leave-confirm').showModal();
}
function discardPending() {
  pendingSelect = null;
  close();
  status('已撤回未保存的修改');
  syncStudio();
}
const { expandSelectionBubble, hideSelectionBubbleBriefly, openRequestDialog, openRequestFromNote, renderRequestUi, updateSelectionBubble } = selectionReview({
  $, button, current, el, embedded, refresh, request, save, stage, status, studio,
  state: {
    get data() { return data; },
    get active() { return active; },
    get view() { return view; },
    get inspector() { return inspector; },
    get lastPickedSnippet() { return lastPickedSnippet; },
    get multiSelection() { return multiSelection; },
    get selectionBubbleExpanded() { return selectionBubbleExpanded; },
    expandBubble(value) { selectionBubbleExpanded = value; },
    get selectionBubbleDragging() { return selectionBubbleDragging; },
  },
});
window.addEventListener('scroll', hideSelectionBubbleBriefly, true);

function update() {
  const humanHistory = data.history.filter((row) => (row.owner || 'human') === 'human');
  $('undo').disabled = !humanHistory.some((row) => !row.undone);
  $('redo').disabled = !humanHistory.some((row) => row.undone);
  $('badge').textContent = data.notes.filter((n) => !n.resolved).length || '';
  $('title').textContent = data.title;
  document.title = data.title + ' · PM Studio';
  $('count').textContent = data.boards.length + ' 块';
  document.body.dataset.view = view;
  if (embedded) {
    $('overview').querySelector('span').textContent =
      view === 'overview' ? '全部画板 · ' + data.boards.length : '返回总览';
    $('overview').title = view === 'overview' ? '适合全部画板' : '返回总览（Esc）';
  }
  $('page').replaceChildren(...data.boards.map((b, i) => new Option(i + 1 + '　' + b.title, b.id)));
  if (!current()) active = data.boards[0].id;
  $('page').value = active;
  renderLayers();
  renderRequestUi();
}
function layerNode(tag, className, text = '') {
  const element = document.createElement(tag);
  element.className = className;
  element.textContent = text;
  return element;
}
function markActive() {
  const focused = view === 'single' || boardFocused;
  for (const item of document.querySelectorAll('.layer-board')) {
    if (focused && item.dataset.id === active) item.setAttribute('aria-current', 'true');
    else item.removeAttribute('aria-current');
  }
  const delBtn = $('home-delete-board');
  if (view === 'overview' && !boardFocused) {
    $('selection-name').textContent = '全部画板（' + (data?.boards.length || 0) + '）';
    $('selection-size').textContent = data?.title || '';
    $('selection-help').textContent = '直接在任意画板内点击或拖拽元素即可修改；拖动画板标题栏调整画板排布。';
    if (delBtn) delBtn.hidden = true;
    return;
  }
  const board = current();
  if (board) {
    $('selection-name').textContent = board.title;
    $('selection-size').textContent = board.size[0] + ' × ' + board.size[1];
    $('selection-help').textContent = '直接在画板内点击或拖拽元素即可修改，双击文字改字，按 Backspace / Delete 删除。';
    if (delBtn) {
      delBtn.hidden = false;
      delBtn.disabled = data.boards.length <= 1;
    }
  }
}
function renderLayers() {
  if (!data) return;
  $('layer-count').textContent = data.boards.length + ' 块';
  const groups = new Map();
  data.boards.forEach((board, index) => {
    const name = board.group || '画板';
    if (!groups.has(name)) groups.set(name, []);
    groups.get(name).push({ ...board, index: index + 1 });
  });
  const fragment = document.createDocumentFragment();
  for (const [name, boards] of groups) {
    const collapsed = collapsedGroups.has(name);
    const group = layerNode('div', 'layer-group');
    const head = layerNode('button', 'layer-group-head');
    head.type = 'button';
    head.setAttribute('aria-expanded', String(!collapsed));
    const chevron = layerNode('span', 'chevron', collapsed ? '▸' : '▾');
    chevron.setAttribute('aria-hidden', 'true');
    head.append(
      chevron,
      layerNode('strong', '', name),
      layerNode('span', 'layer-count', String(boards.length)),
    );
    head.onclick = () => {
      if (collapsedGroups.has(name)) collapsedGroups.delete(name);
      else collapsedGroups.add(name);
      renderLayers();
    };
    group.append(head);
    const list = layerNode('div', 'layer-boards');
    list.hidden = collapsed;
    for (const board of boards) {
      const item = layerNode('button', 'layer-board');
      item.type = 'button';
      item.dataset.id = board.id;
      item.title = board.title + ' · ' + board.size.join(' × ');
      if (board.id === active) item.setAttribute('aria-current', 'true');
      const updateDot = layerNode('span', 'board-update-dot', '');
      updateDot.hidden = true;
      updateDot.setAttribute('aria-hidden', 'true');
      item.append(
        layerNode('em', '', String(board.index).padStart(2, '0')),
        layerNode('span', 'layer-board-title', board.title),
        layerNode('span', 'board-agent-dots', ''),
        updateDot,
      );
      item.onclick = () => {
        clearTimeout(boardClickTimer);
        if (view === 'overview' && $('device').value !== 'compare') {
          if (pending()) return askLeave(() => choose(board.id));
          if (inspector) panel(undefined, false);
          active = board.id;
          $('page').value = board.id;
          stage.select([board.id], true);
          stage.fit(board.id);
          boardClickTimer = setTimeout(() => {
            boardClickTimer = null;
            boardFocused = true;
            elementDockOpen = true;
            markActive();
            syncElementDock();
          }, 220);
        } else {
          choose(board.id);
        }
        $('stage').focus();
        if (mobile.matches) {
          mobileOpen = false;
          syncLayers();
        }
      };
      item.ondblclick = () => {
        clearTimeout(boardClickTimer);
        boardClickTimer = null;
        changeView('single', board.id);
        if (mobile.matches) {
          mobileOpen = false;
          syncLayers();
        }
      };
      list.append(item);
    }
    group.append(list);
    fragment.append(group);
  }
  $('layer-groups').replaceChildren(fragment);
  markActive();
  syncUpdatedLayerMarks();
}
function syncLayers() {
  document.body.classList.toggle('layers-collapsed', !mobile.matches && sidebarCollapsed);
  document.body.classList.toggle('layers-mobile-open', mobile.matches && mobileOpen);
  $('sidebar-toggle').setAttribute('aria-pressed', String(mobile.matches ? mobileOpen : !sidebarCollapsed));
  if (data) syncElementDock();
}
function toggleLayers() {
  if (mobile.matches) mobileOpen = !mobileOpen;
  else sidebarCollapsed = !sidebarCollapsed;
  syncLayers();
  if (view === 'overview' && !stage.busy()) stage.fit();
}
function paint(reload = false, changedFiles = null) {
  update();
  document.body.classList.toggle('presenting', view === 'demo');
  document.body.classList.toggle('trying', view === 'trial');
  document.body.classList.toggle('single-board', data.boards.length === 1);
  $('trial-title').textContent = '试用 · ' + current().title;
  $('slide').textContent = $('page').selectedIndex + 1 + ' / ' + data.boards.length + '　' + current().title;
  for (const v of ['overview', 'single', 'demo', 'trial']) $(v).setAttribute('aria-pressed', v === view);
  $('arrange').disabled = view !== 'overview' || $('device').value !== 'original';
  stage.render(data, active, view, $('device').value, reload, changedFiles);
  stage.notes(data.notes);
  syncGeneration();
  setMode(mode);
  syncElementDock();
  syncStudio();
  scheduleToolsIdle();
}
function changeView(next, id = active) {
  if (pending()) return askLeave(() => changeView(next, id));
  pendingSelect = null;
  if (embedded && view === 'overview' && next !== view) stage.remember();
  active = id;
  view = next;
  if (next === 'overview') boardFocused = false;
  else if (next === 'single') {
    boardFocused = true;
    elementDockOpen = true;
  }
  close();
  if ($('device').value === 'compare') $('device').value = 'original';
  paint();
  if (view === 'demo' || view === 'trial') {
    $('status').hidden = true;
    $('stage').focus();
  }
}
function unfocusBoard() {
  if (pending()) return askLeave(unfocusBoard);
  if (view !== 'overview') {
    changeView('overview', active);
    return;
  }
  close(false);
  boardFocused = false;
  stage.select([], true);
  markActive();
  syncElementDock();
}
function restartTrial() {
  if (view !== 'trial') return;
  active = data.boards[0].id;
  $('page').value = active;
  paint(true);
  status('已从入口重新开始试用');
}
function newBoard() {
  if (pending()) return;
  panel();
  let index = 1;
  while (data.boards.some((board) => board.title === '新画板 ' + index)) index++;
  $('board-name').value = '新画板 ' + index;
  $('board-width').value = 1920;
  $('board-height').value = 1080;
  $('board-error').textContent = '';
  $('board-dialog').showModal();
  $('board-name').focus();
  $('board-name').select();
}
async function createBoard(event) {
  event.preventDefault();
  const title = $('board-name').value.trim();
  const width = Number($('board-width').value);
  const height = Number($('board-height').value);
  if (!title) {
    $('board-error').textContent = '请填写画板名称';
    $('board-name').focus();
    return;
  }
  if (
    !Number.isInteger(width) ||
    width < 100 ||
    width > 8000 ||
    !Number.isInteger(height) ||
    height < 100 ||
    height > 8000
  ) {
    $('board-error').textContent = '请输入 100 至 8000 之间的整数画板尺寸';
    return;
  }
  const response = await save({ action: 'addBoard', title, width, height });
  if (!response?.created) {
    $('board-error').textContent = $('status').textContent || '创建画板失败';
    return;
  }
  $('board-dialog').close();
  changeView('single', response.created.id);
  status('已创建画板「' + response.created.title + '」，可用矩形或文字工具开始绘制');
}
async function request(name, input) {
  const maxRetries = name === 'save' ? 4 : 0;
  let delay = 380;
  for (let attempt = 0; ; attempt++) {
    const res = await fetch('/' + name, {
      signal: AbortSignal.timeout(name === 'export' ? 180000 : 30000),
      ...(input
        ? {
            method: 'POST',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify(input),
          }
        : {}),
    });
    if (res.ok) return name === 'export' ? res.blob() : res.json();
    const errBody = await res.json().catch(() => ({ error: '请求失败' }));
    if (res.status === 409 && errBody.code === 'WORKSPACE_BUSY' && attempt < maxRetries) {
      $('save-state').textContent = '正在排队保存…';
      status(`正在排队保存（重试 ${attempt + 1}/${maxRetries}）…`);
      await new Promise((resolve) => setTimeout(resolve, delay));
      delay *= 2;
      continue;
    }
    throw Error(errBody.error || '请求失败');
  }
}
// 只有宿主明确报告或 CRUD 隐式写入的活动才显示多 Agent 光标；文件变化仅决定刷新范围。
function stopFollowing() {
  if (!followingAgentId) return;
  followingAgentId = null;
  followedTargetKey = null;
  syncGeneration();
}
function targetFileOf(run) {
  return run.targets?.[0]?.file || run.files.find((f) => /\.html?$/i.test(f)) || run.files[0] || null;
}
function renderAgentsBar(activeRuns) {
  const bar = $('agents-bar');
  if (!bar) return;
  if (!activeRuns.length) {
    bar.hidden = true;
    bar.replaceChildren();
    return;
  }
  bar.hidden = false;
  const nodes = activeRuns.map((run) => {
    const chip = document.createElement('button');
    chip.type = 'button';
    chip.className = 'agent-chip';
    chip.dataset.runId = run.id;
    chip.style.setProperty('--agent-color', run.actor.color);
    chip.setAttribute('aria-pressed', String(followingAgentId === run.id));
    chip.title = `${run.actor.name} · ${run.label || '正在绘制'}（点击跟随视角）`;
    const dot = document.createElement('span');
    dot.className = 'agent-chip-dot';
    const name = document.createElement('span');
    name.textContent = run.actor.name;
    chip.append(dot, name);
    chip.onclick = (event) => {
      event.stopPropagation();
      if (followingAgentId === run.id) {
        stopFollowing();
        status('已退出跟随');
      } else {
        followingAgentId = run.id;
        followedTargetKey = null;
        if (view !== 'overview') changeView('overview');
        const file = targetFileOf(run);
        if (file && stage.focusBoard(file)) followedTargetKey = run.id + ':' + file;
        renderAgentsBar(activeRuns);
        status('正在跟随 · ' + run.actor.name + '（拖动或缩放画布退出）');
      }
    };
    return chip;
  });
  const eye = document.createElement('button');
  eye.type = 'button';
  eye.id = 'toggle-cursors';
  eye.className = 'agent-eye-btn';
  eye.setAttribute('aria-pressed', String(cursorsHidden));
  eye.title = cursorsHidden ? '显示 AI 光标' : '隐藏 AI 光标';
  eye.textContent = cursorsHidden ? '显示光标' : '隐藏光标';
  eye.onclick = (event) => {
    event.stopPropagation();
    cursorsHidden = !cursorsHidden;
    stage.setCursorsHidden(cursorsHidden);
    renderAgentsBar(activeRuns);
  };
  bar.replaceChildren(...nodes, eye);
}
function syncLayerDots(activeRuns) {
  for (const item of document.querySelectorAll('.layer-board')) {
    const holder = item.querySelector('.board-agent-dots');
    if (!holder) continue;
    const id = item.dataset.id;
    const file = id.split('?')[0];
    const hits = activeRuns.filter((run) =>
      run.files.some((f) => f === file || !/\.html?$/i.test(f)),
    );
    holder.replaceChildren(
      ...hits.slice(0, 4).map((run) => {
        const dot = document.createElement('span');
        dot.className = 'board-agent-dot';
        dot.style.setProperty('--agent-color', run.actor.color);
        dot.title = `${run.actor.name} · ${run.label || '正在绘制'}`;
        return dot;
      }),
    );
  }
}
function syncUpdatedLayerMarks() {
  for (const item of document.querySelectorAll('.layer-board')) {
    const active = updatedLayerTimers.has(item.dataset.id);
    item.classList.toggle('updated-pulse', active);
    const dot = item.querySelector('.board-update-dot');
    if (dot) dot.hidden = !active;
  }
}
function markUpdatedLayers(ids) {
  for (const id of ids) {
    clearTimeout(updatedLayerTimers.get(id));
    updatedLayerTimers.set(
      id,
      setTimeout(() => {
        updatedLayerTimers.delete(id);
        syncUpdatedLayerMarks();
      }, UPDATE_PULSE_MS),
    );
  }
  syncUpdatedLayerMarks();
}
function activeGenerationRuns(runs = generationRuns) {
  return runs.filter((run) => {
    const ttl = Number.isSafeInteger(run.ttl_ms) ? run.ttl_ms : 60_000;
    return (
      ['begin', 'update'].includes(run.phase) &&
      Date.now() - run.at <= ttl &&
      run.at > (dismissedGeneration.get(run.id) || 0)
    );
  });
}
function externalUpdateNotice(files, boards) {
  const names = [...new Set(files.map((file) => file.split('/').pop()).filter(Boolean))];
  const first = names.find((file) => /\.html?$/i.test(file)) || names[0] || '画板';
  return boards.length > 1
    ? `已同步外部更新：${first} 等 ${boards.length} 块画板`
    : `已同步外部更新：${first}（1 块画板）`;
}
function syncGeneration(runs = generationRuns) {
  generationRuns = runs;
  const ids = new Set(runs.map((run) => run.id));
  for (const id of dismissedGeneration.keys()) if (!ids.has(id)) dismissedGeneration.delete(id);
  const activeRuns = activeGenerationRuns(runs);
  if (followingAgentId && !activeRuns.some((run) => run.id === followingAgentId)) {
    followingAgentId = null;
    followedTargetKey = null;
  }
  const visible = !document.hidden && !stage.busy() && !['demo', 'trial'].includes(view);
  stage.setDimmedBoard(inspector ? inspector.cell.id : null);
  stage.setCursorsHidden(cursorsHidden || !visible);
  renderAgentsBar(visible ? activeRuns : []);
  syncLayerDots(visible ? activeRuns : []);
  stage.generations(visible ? activeRuns : []);
  if (visible && followingAgentId) {
    const followed = activeRuns.find((run) => run.id === followingAgentId);
    const file = followed && targetFileOf(followed);
    const key = followed && file ? followed.id + ':' + file : null;
    if (key && key !== followedTargetKey && stage.focusBoard(file)) followedTargetKey = key;
  }
}
function showExternalChanges(changedFiles) {
  // paint() 已把当前可见的 begin/update generation 落到 .generating；
  // 有活跃多 Agent 动效的画板优先，不叠加外部更新脉冲。
  const activeRuns = activeGenerationRuns();
  const externalFiles = changedFiles.filter(
    (file) =>
      !activeRuns.some((run) =>
        run.files.some((name) => name === file || !/\.html?$/i.test(name)),
      ),
  );
  if (externalFiles.length) {
    const boards = stage.pulseUpdated(externalFiles);
    if (boards.length) {
      markUpdatedLayers(boards.map((board) => board.id));
      status(
        externalUpdateNotice(externalFiles, boards),
        false,
        UPDATE_PULSE_MS,
        'external-update',
      );
    }
  }
}
function rememberSelection(changedFiles) {
  if (
    changedFiles?.length &&
    inspector &&
    !inspector.changed() &&
    changedFiles.includes(inspector.cell.file)
  ) {
    pendingSelect = {
      file: inspector.cell.file,
      selector: inspector.selector ?? null,
      path: inspector.path ?? null,
      offset: inspector.offset ?? null,
      id: active,
    };
  }
}
async function refresh(force = false) {
  if (refreshing || saving || stage.busy() || $('comparison').open) return;
  refreshing = true;
  const ticket = ++epoch;
  try {
    const fresh = await request('state');
    if (ticket !== epoch || stage.busy()) return;
    lastSnapshotAt = Date.now();
    if (!force && data?.revision === fresh.revision && data.fingerprint === fresh.fingerprint) {
      syncGeneration(fresh.generation);
      return;
    }
    if (!force && pending())
      return status('原稿已更新。请保留草稿并刷新后再编辑', true);
    const changedFiles = data ? [...new Set([...Object.keys(data.hashes), ...Object.keys(fresh.hashes)])]
      .filter((file) => data.hashes[file] !== fresh.hashes[file]) : null;
    if (!force) rememberSelection(changedFiles);
    initialFingerprint ??= fresh.fingerprint;
    data = fresh;
    generationRuns = fresh.generation;
    close(force);
    paint(force, changedFiles);
    $('status').hidden = true;
    if (!force && changedFiles?.length && !['demo', 'trial'].includes(view)) {
      showExternalChanges(changedFiles);
    }
  } catch (e) {
    status('无法更新画布，' + e.message, true);
    if (!data) syncStudio('画布加载失败，请重试');
  } finally {
    refreshing = false;
  }
}
function reloadFileFrames(file) {
  for (const cell of stage.cells()) {
    if (cell.file !== file) continue;
    cell.frame.dataset.ready = '';
    cell.frame.src = cell.frame.dataset.href;
  }
}
function restoreEditSelection(input, response) {
  update();
  pendingSelect = {
    file: input.file,
    selector: input.selectAfterPath ? null : (response.result?.selector ?? input.selector ?? null),
    path: input.selectAfterPath ?? input.path ?? null,
    offset: response.result?.offset ?? input.offset,
    id: active,
  };
  reloadFileFrames(input.file);
}
function repaintAfterSave(input, prevHashes, prevBoardCount) {
  const preserveOverviewCamera =
    view === 'overview' &&
    prevHashes &&
    prevBoardCount === data.boards.length &&
    !['reset', 'addBoard', 'deleteBoard'].includes(input.action);
  const changedFiles = preserveOverviewCamera
    ? [...new Set([...Object.keys(prevHashes), ...Object.keys(data.hashes)])].filter(
        (file) => prevHashes[file] !== data.hashes[file],
      )
    : null;
  close(!preserveOverviewCamera);
  if (['note', 'resolve'].includes(input.action)) {
    update();
    feedback();
  } else paint(false, changedFiles?.length ? changedFiles : null);
  status('已保存到当前项目');
}
async function save(input) {
  if (saving) {
    status('正在保存，请稍后重试', true);
    return null;
  }
  saving = true;
  syncStudio();
  epoch++;
  try {
    const prevHashes = data ? { ...data.hashes } : null;
    const prevBoardCount = data ? data.boards.length : 0;
    const useGlobalScope = ['reset', 'restore'].includes(input.action);
    const fileHashes =
      !useGlobalScope && input.file
        ? { [input.file]: input.hash ?? data.hashes[input.file] }
        : undefined;
    const response = await request('save', {
      ...input,
      ...(useGlobalScope
        ? { revision: data.revision, fingerprint: data.fingerprint }
        : {
            scope: 'file',
            ...(fileHashes ? { file_hashes: fileHashes } : {}),
            revision: data.revision,
            fingerprint: data.fingerprint,
          }),
    });
    data = response;
    if (input.inPlace === true) {
      const offsets = response.offsets || {};
      for (const cell of stage.cells()) {
        if (cell.file !== input.file || !cell.frame.dataset.ready) continue;
        cell.frame.contentWindow?.postMessage({ type: 'syncOffsets', offsets }, data.preview);
      }
      update();
      status('已保存到当前项目');
      return response;
    }
    if ((input.action === 'insert' || input.action === 'duplicate') && data.inserted)
      pendingSelect = {
        ...data.inserted,
        selector: data.result?.selector ?? null,
        id: active,
        typing: input.editText === true,
      };
    if (input.action === 'layout') {
      update();
      return response;
    }
    if ((input.action === 'edit' || input.action === 'override') && input.autosave) {
      restoreEditSelection(input, response);
      return response;
    }
    repaintAfterSave(input, prevHashes, prevBoardCount);
    return response;
  } catch (e) {
    if (input.inPlace === true) reloadFileFrames(input.file);
    if (input.action === 'layout') paint();
    status(e.message + '。可按 Ctrl/Command+Z 撤回，或切换页面后确认不保存离开。', true);
    return null;
  } finally {
    saving = false;
    syncStudio();
  }
}
function choose(id) {
  if (pending()) return askLeave(() => choose(id));
  if (inspector) panel(undefined, false);
  active = id;
  boardFocused = true;
  elementDockOpen = true;
  $('page').value = id;
  if (view === 'overview' && $('device').value !== 'compare') {
    stage.select([id]);
    stage.fit(id);
    syncElementDock();
  } else paint();
}
function note(id, points = [], initial = '', selector = null) {
  panel('添加标注');
  const input = el('textarea');
  input.maxLength = 2000;
  input.placeholder = '描述这里需要改进的地方';
  input.value = initial;
  input.oninput = () => {
    notePending = !!points.length || !!input.value.trim();
    $('page').disabled = $('device').disabled = notePending;
    syncStudio();
  };
  input.oninput();
  section.append(
    el('strong', data.boards.find((b) => b.id === id).title),
    input,
    button('保存反馈', () => save({ action: 'note', id, points, message: input.value, ...(selector ? { selector } : {}) }), true),
  );
  input.focus();
}
function startTool(tool) {
  if (view === 'demo' || view === 'trial') changeView('overview', active);
  panel(undefined, false);
  stage.notes(data.notes);
  setMode(tool);
  status(
    tool === 'rect'
      ? '在画板上拖动画出矩形，单击创建默认矩形'
      : '在画板上拖动或单击添加文字，随后直接输入',
  );
}
function elementLayers() {
  if (pending()) return status('请先保存或取消当前修改');
  const hiddenSidebar = mobile.matches ? !mobileOpen : sidebarCollapsed;
  const focused = view === 'single' || (view === 'overview' && boardFocused);
  if (hiddenSidebar) {
    if (mobile.matches) mobileOpen = true;
    else sidebarCollapsed = false;
    if (!focused) boardFocused = true;
    elementDockOpen = true;
    syncLayers();
    return;
  }
  if (!focused) {
    boardFocused = true;
    elementDockOpen = true;
    stage.select([active], true);
    markActive();
  } else {
    elementDockOpen = !elementDockOpen;
  }
  syncElementDock();
}
function syncElementDock() {
  const dock = $('element-dock');
  const visibleSidebar = mobile.matches ? mobileOpen : !sidebarCollapsed;
  const focused = view === 'single' || (view === 'overview' && boardFocused);
  const show =
    focused &&
    !document.body.classList.contains('presenting') &&
    !document.body.classList.contains('trying') &&
    elementDockOpen;
  $('layerlist')?.setAttribute('aria-expanded', String(show && visibleSidebar));
  $('boards-head').hidden = show;
  $('layer-groups').hidden = show;
  if (!show) {
    dock.hidden = true;
    document.body.classList.remove('has-element-layers');
    layerPanel = null;
    return;
  }
  const board = current();
  $('focused-board-title').textContent = board?.title || '图层';
  $('focused-board-title').title = board ? board.title + ' · 图层与元素' : '图层与元素';
  const cell = stage.cells().find((c) => c.id === active);
  const changed = layerPanel?.cell !== cell;
  layerPanel = { cell };
  dock.hidden = false;
  document.body.classList.toggle('has-element-layers', show);
  if (changed) $('element-layers').replaceChildren(el('p', '正在读取当前画板的元素层级…'));
  if (cell?.frame.dataset.ready) cell.frame.contentWindow?.postMessage({ type: 'layers' }, data.preview);
}
function layerGlyph(tag) {
  if (/^h[1-6]$/.test(tag)) return 'H';
  if (['img', 'svg', 'canvas', 'video'].includes(tag)) return '▧';
  if (tag === 'table') return '▦';
  return ['p', 'span', 'label', 'strong', 'em', 'small', 'a'].includes(tag) ? 'T' : '◇';
}
function renderElementLayers(payload) {
  if (!layerPanel) return;
  layerPayload = payload;
  const host = $('element-layers');
  $('element-count').textContent = payload.total + ' 个元素' + (payload.truncated ? ' · 前 400' : '');
  host.replaceChildren();
  const tree = el('div');
  tree.className = 'layer-tree';
  const query = $('layer-search').value.trim().toLowerCase();
  const hiddenParents = [];
  for (const item of payload.items) {
    const key = item.path.join('.');
    while (hiddenParents.length && !key.startsWith(hiddenParents.at(-1) + '.')) hiddenParents.pop();
    if (!query && hiddenParents.length) continue;
    if (query && ![item.name, item.tag].join(' ').toLowerCase().includes(query)) continue;
    const container = el('div');
    container.className = 'layer-entry';
    container.style.setProperty('--depth', Math.min(item.depth, 18));
    const fold = button(item.children ? collapsedLayers.has(key) ? '›' : '⌄' : '', () => {
      if (collapsedLayers.has(key)) collapsedLayers.delete(key); else collapsedLayers.add(key);
      renderElementLayers(payload);
    });
    fold.className = 'layer-fold';
    fold.setAttribute('aria-label', (collapsedLayers.has(key) ? '展开 ' : '折叠 ') + item.name);
    fold.disabled = !item.children;
    if (item.children) fold.setAttribute('aria-expanded', String(!collapsedLayers.has(key)));
    const row = document.createElement('button');
    row.type = 'button';
    row.className = 'layer-row';
    row.dataset.path = key;
    if (item.selected || (inspector?.path && inspector.path.join('.') === key)) row.setAttribute('aria-current', 'true');
    row.title = item.technical || item.tag;
    const tag = el('span', layerGlyph(item.tag));
    tag.className = 'layer-tag';
    const name = el('span', item.name);
    name.className = 'layer-name';
    row.append(tag, name);
    row.classList.toggle('layer-hidden', item.hidden);
    row.onclick = () => {
      setMode('pick');
      pendingLayerTarget = {
        cell: layerPanel.cell,
        offset: item.offset,
        tag: item.tag,
        selector: item.selector,
        path: item.path,
      };
      syncLayerSelection(item.path);
      layerPanel.cell.frame.contentWindow?.postMessage({ type: 'select', path: item.path }, data.preview);
      $('stage').focus();
    };
    row.onmouseenter = () => {
      layerPanel.cell.frame.contentWindow?.postMessage({ type: 'hover', path: item.path }, data.preview);
    };
    row.onmouseleave = () => {
      layerPanel.cell.frame.contentWindow?.postMessage({ type: 'hover', path: null }, data.preview);
    };
    row.draggable = true;
    row.ondragstart = (ev) => {
      layerDrag = item;
      ev.dataTransfer?.setData('text/plain', item.path.join('.'));
    };
    row.ondragover = (ev) => ev.preventDefault();
    row.ondrop = (ev) => {
      ev.preventDefault();
      if (!layerDrag || layerDrag === item || !layerPanel) return;
      save({
        action: 'reorder',
        file: layerPanel.cell.file,
        hash: data.hashes[layerPanel.cell.file],
        target: { path: layerDrag.path },
        before_target: { path: item.path },
      });
      layerDrag = null;
    };
    const toggle = (style) => {
      if (pending()) return status('请等待自动保存完成');
      const cell = layerPanel.cell;
      // 先原地改 DOM 与图层状态，再后台写盘；不重载 iframe。
      cell.frame.contentWindow?.postMessage({ type: 'patchStyle', path: item.path, style }, data.preview);
      save({ action: Number.isInteger(item.offset) ? 'edit' : 'override', file: cell.file, hash: data.hashes[cell.file],
        ...(Number.isInteger(item.offset) ? { offset: item.offset, tag: item.tag, template: item.template } : { selector: item.selector }), style, inPlace: true });
    };
    const visible = button(item.hidden ? '显示' : '隐藏', () => toggle({ visibility: item.hidden ? 'visible' : 'hidden' }));
    visible.className = 'layer-state';
    visible.setAttribute('aria-label', (item.hidden ? '显示 ' : '隐藏 ') + item.name);
    const lock = button(item.locked ? '解锁' : '锁定', () => toggle({ '--pm-locked': item.locked ? '0' : '1' }));
    lock.className = 'layer-state';
    lock.setAttribute('aria-label', (item.locked ? '解锁 ' : '锁定 ') + item.name);
    container.append(fold, row, visible, lock);
    tree.append(container);
    if (!query && collapsedLayers.has(key)) hiddenParents.push(key);
  }
  if (!tree.childElementCount) tree.append(el('p', '没有匹配的图层'));
  host.append(tree);
}
function feedback() {
  panel('设计反馈');
  section.append(button('给当前画板添加反馈', () => note(active)));
  if (!data.notes.length) {
    section.append(el('p', '还没有反馈。选择标注工具，在画板上圈出要调整的位置。'));
    return;
  }
  const pending = data.notes.filter((n) => !n.resolved).length;
  section.append(el('strong', '待处理 ' + pending + ' 条'));
  const done = el('details');
  done.append(el('summary', '已处理 ' + (data.notes.length - pending) + ' 条'));
  for (const n of data.notes.toReversed()) {
    const item = el('article'),
      row = data.boards.find((b) => b.id === n.id);
    item.append(el('strong', row?.title || n.id), el('p', n.message));
    if (row) item.append(button('定位画板', () => choose(row.id)));
    else item.append(el('p', '原画板已移除，反馈仍保留在项目中。'));
    if (n.selector) item.append(button('转为 AI 指令', () => openRequestFromNote(n)));
    item.append(
      button(n.resolved ? '重新打开' : '标为已处理', () => save({ action: 'resolve', key: n.key })),
    );
    (n.resolved ? done : section).append(item);
  }
  if (pending < data.notes.length) section.append(done);
}
const { copySelection, deleteCurrentElement, deleteMultiElements, deleteSelectedBoards, multiPanel, pasteSelection, quickPanel, setClipboard } = selectionActions({
  current, el, paint, panel, pending, request, save, section, stage, status,
  state: {
    get active() { return active; },
    selectBoard(id) { active = id; },
    get boardFocused() { return boardFocused; },
    focusBoard(value) { boardFocused = value; },
    get data() { return data; },
    get inspector() { return inspector; },
    get multiSelection() { return multiSelection; },
    clearSelection() { multiSelection = []; },
    get pendingLayerTarget() { return pendingLayerTarget; },
    clearLayerTarget() { pendingLayerTarget = null; },
    get saving() { return saving; },
    get view() { return view; },
  },
});

function theme() {
  panel('整套主题');
  section.append(el('p', '修改样式表或页面中的设计变量（颜色、字号、圆角、间距、字体、阴影），引用的画板同步更新。'));
  if (!data.tokens.length)
    section.append(el('p', '未找到页面或样式表中定义的 :root 设计变量。'));
  let file;
  for (const token of data.tokens) {
    if (file !== token.file) {
      file = token.file;
      section.append(el('strong', file));
    }
    const label = el('label', token.name),
      input = el('input');
    const isColor = !token.category || token.category === 'color';
    input.type = isColor ? 'color' : 'text';
    input.value = token.value;
    label.title = `${token.file} · ${token.category || 'color'}`;
    input.onchange = () =>
      save({
        action: isColor ? 'color' : 'editToken',
        file: token.file,
        hash: data.hashes[token.file],
        offset: token.offset,
        name: token.name,
        value: input.value,
      });
    label.append(input);
    section.append(label);
  }
}
async function compare(index) {
  const revision = data.revision;
  try {
    const change = await request('compare', { index, revision });
    if (revision !== data.revision) throw Error('版本已变化，请刷新画布');
    const row =
      data.boards.find((b) => b.id === active && b.file === change.file) ||
      data.boards.find((b) => b.file === change.file) ||
      current();
    const dialog = $('comparison'),
      pair = $('pair');
    dialog.querySelector('h2').textContent =
      '版本 ' + (index + 1) + ' · ' + change.file + '　仅对照本次编辑的文件';
    pair.replaceChildren();
    for (const [side, label] of [
      ['before', '修改前'],
      ['after', '修改后'],
    ]) {
      const pane = el('article'),
        clip = el('div'),
        frame = el('iframe');
      const [w, h] = row.size;
      frame.title = label;
      frame.width = w;
      frame.height = h;
      frame.src = urlFor(row, data.preview).replace(
        data.preview,
        data.preview + '/__compare/' + change.key + '/' + side,
      );
      clip.append(frame);
      const restore = button('恢复到' + label, () => {
        dialog.close();
        if (revision !== data.revision) return status('版本已变化，请刷新后重试', true);
        save({ action: 'restore', index, side });
      });
      pane.append(el('strong', label), clip, restore);
      pair.append(pane);
      const observer = new ResizeObserver(() => {
        const ratio = Math.min(clip.clientWidth / w, clip.clientHeight / h, 1);
        frame.style.transform = 'translate(-50%,-50%) scale(' + ratio + ')';
      });
      observer.observe(clip);
      dialog.addEventListener(
        'close',
        () => {
          observer.disconnect();
          pane.remove();
        },
        { once: true },
      );
    }
    dialog.showModal();
  } catch (e) {
    status(e.message, true);
  }
}
function history() {
  panel('版本记录');
  if (!data.history.length) section.append(el('p', '编辑文字、样式或主题后会自动保留最近版本。'));
  data.history.forEach((entry, i) => {
    const item = el('article');
    item.append(
      el('strong', i + 1 + ' · ' + entry.file),
      el('p', new Date(entry.at).toLocaleString('zh-CN')),
    );
    item.append(button('对照与恢复', () => compare(i)));
    if (data.cursor === i + 1) item.append(button('撤销这次修改', () => $('undo').click()));
    if (data.cursor === i) item.append(button('重做这次修改', () => $('redo').click()));
    section.prepend(item);
  });
}
function check() {
  panel('版面检查');
  checking = true;
  section.append(el('p', '检查当前已载入的画板。内容正确性和视觉质量仍需人工复核。'));
  for (const cell of stage.cells()) {
    cell.result = el('article', cell.title + ' · 等待页面载入');
    section.append(cell.result);
    if (cell.frame.dataset.ready) cell.frame.contentWindow.postMessage({ type: 'check' }, data.preview);
  }
}
window.addEventListener('message', (e) => {
  if (!data || !e.data || e.origin !== data.preview) return;
  const cell = stage.cells().find((c) => c.frame.contentWindow === e.source);
  if (!cell) return;
  if (e.data.type === 'drag-state') {
    selectionBubbleDragging = Boolean(e.data.active);
    updateSelectionBubble();
    return;
  }
  if (e.data.type === 'ops' && Array.isArray(e.data.ops)) {
    if (saving) return;
    save({
      action: 'batch',
      file: cell.file,
      hash: data.hashes[cell.file],
      ops: e.data.ops,
      summary: e.data.summary || '批量编辑',
      group_id: 'human-' + Date.now().toString(36) + '-' + Math.random().toString(36).slice(2, 8),
    });
    return;
  }
  if (e.data.type === 'reorder' && e.data.target) {
    if (saving) return;
    const { type, ...payload } = e.data;
    save({ action: 'reorder', file: cell.file, hash: data.hashes[cell.file], ...payload });
    return;
  }
  if (e.data.type === 'multi') {
    active = cell.id;
    $('page').value = active;
    boardFocused = true;
    resetOtherFrames(cell);
    stage.select([cell.id], true);
    markActive();
    syncElementDock();
    multiSelection = Array.isArray(e.data.items) ? e.data.items : [];
    if (multiSelection.length > 1) multiPanel();
    updateSelectionBubble();
    return;
  }
  if (e.data.type === 'wheel') {
    const rect = cell.frame.getBoundingClientRect();
    stage.wheel({
      deltaX: e.data.deltaX,
      deltaY: e.data.deltaY,
      clientX: rect.left + e.data.clientX * stage.scale(),
      clientY: rect.top + e.data.clientY * stage.scale(),
      shiftKey: Boolean(e.data.shiftKey),
    });
    hideSelectionBubbleBriefly();
    return;
  }
  if (e.data.type === 'board-select') {
    if (inspector?.changed()) {
      inspector.flush();
      return;
    }
    if (inspector || !aside.hidden) panel(undefined, false);
    multiSelection = [];
    resetOtherFrames(cell);
    active = cell.id;
    $('page').value = active;
    boardFocused = true;
    elementDockOpen = true;
    stage.select([cell.id], true);
    markActive();
    syncElementDock();
    syncLayerSelection(null);
    return;
  }
  if (e.data.type === 'open-board' && view === 'overview') {
    changeView('single', cell.id);
    return;
  }
  if (e.data.type === 'delete-multi' && Array.isArray(e.data.items) && view !== 'demo' && view !== 'trial') {
    deleteMultiElements(cell.file, e.data.items);
    return;
  }
  if (e.data.type === 'delete-board' && view !== 'demo' && view !== 'trial') {
    active = cell.id;
    $('page').value = active;
    boardFocused = true;
    deleteSelectedBoards();
    return;
  }
  if (e.data.type === 'copy-result' && Array.isArray(e.data.items)) {
    setClipboard(e.data.items);
    status('已复制 ' + e.data.items.length + ' 个元素');
    return;
  }
  if (e.data.type === 'paste-request') {
    pasteSelection();
    return;
  }
  if (e.data.type === 'ready' && view === 'trial' && typeof e.data.file === 'string') {
    const match =
      data.boards.find(
        (b) => b.id === e.data.file + (e.data.state ? '?state=' + e.data.state : ''),
      ) || data.boards.find((b) => b.file === e.data.file && !b.state);
    if (match && match.id !== active) {
      active = match.id;
      $('page').value = active;
      update();
      $('trial-title').textContent = '试用 · ' + current().title;
    }
  }
  if (e.data.type === 'undoDraft') {
    if (pending() && !saving) discardPending();
    return;
  }
  if (e.data.type === 'shortcut' && e.data.key === 'request') {
    if (!expandSelectionBubble()) openRequestDialog();
    return;
  }
  if (e.data.type === 'shortcut' && ['pick','hand','frame','rect','text','notes','layerlist','fit','undo','redo'].includes(e.data.key)) {
    $(e.data.key).click();
    return;
  }
  if (e.data.type === 'pan' && typeof e.data.active === 'boolean') { stage.pan(e.data.active); return; }
  if (e.data.type === 'layers' && layerPanel?.cell === cell) return renderElementLayers(e.data);
  if (e.data.type === 'ready') {
    cell.frame.dataset.ready = '1';
    e.source.postMessage(
      { type: 'mode', mode: mode === 'select' && view !== 'overview' ? 'play' : mode, scale: stage.scale() },
      data.preview,
    );
  }
  if (
    e.data.type === 'ready' &&
    pendingSelect &&
    cell.file === pendingSelect.file &&
    (!pendingSelect.id || cell.id === pendingSelect.id)
  ) {
    e.source.postMessage(
      {
        type: 'select',
        ...(pendingSelect.selector ? { selector: pendingSelect.selector } : {}),
        ...(pendingSelect.path ? { path: pendingSelect.path } : {}),
        ...(Number.isInteger(pendingSelect.offset) ? { offset: pendingSelect.offset } : {}),
        typing: pendingSelect.typing === true,
      },
      data.preview,
    );
    pendingSelect = null;
  }
  if (e.data.type === 'ready' && layerPanel?.cell === cell)
    e.source.postMessage({ type: 'layers' }, data.preview);
  if (e.data.type === 'ready') { syncGeneration(); stage.notes(data.notes); e.source.postMessage({ type: 'link-rects' }, data.preview); }
  if (e.data.type === 'link-rects') stage.setElementLinkRects(cell.id, e.data.items);
  if (e.data.type === 'selector-rects') stage.setSelectorRects(cell.id, e.data.rects);
  if (e.data.type === 'generation-rects') stage.setGenerationRects(cell.id, e.data.runId, e.data.rects);
  if (e.data.type === 'generation-interaction') dismissGeneration(cell.file);
  if (e.data.type === 'commands' && view !== 'demo' && view !== 'trial') commands();
  if (e.data.type === 'pending') {
    if (inspector?.flush) inspector.flush(e.data.targetPath ?? e.data.target);
    else status('请先保存或取消当前修改');
  }
  if (e.data.type === 'draw' && view !== 'demo' && view !== 'trial' && (mode === 'rect' || mode === 'text')) {
    if (saving) return;
    active = cell.id;
    $('page').value = active;
    boardFocused = true;
    const kind = mode === 'rect' ? 'box' : 'text';
    let x = Math.round(e.data.x),
      y = Math.round(e.data.y),
      width = Math.round(e.data.width),
      height = Math.round(e.data.height);
    if (width < 4 || height < 4) {
      width = kind === 'text' ? 240 : 160;
      height = kind === 'text' ? 48 : 100;
    }
    x = Math.max(0, Math.min(cell.w - 1, x));
    y = Math.max(0, Math.min(cell.h - 1, y));
    width = Math.max(1, Math.min(cell.w - x, width));
    height = Math.max(1, Math.min(cell.h - y, height));
    save({
      action: 'insert',
      file: cell.file,
      hash: data.hashes[cell.file],
      kind,
      text: kind === 'text' ? '文本' : '',
      x,
      y,
      width,
      height,
      editText: kind === 'text',
    });
    return;
  }
  if (e.data.type === 'delete' && Number.isInteger(e.data.offset) && view !== 'demo' && view !== 'trial') {
    if (saving) return;
    save({
      action: 'delete',
      file: cell.file,
      hash: data.hashes[cell.file],
      offset: e.data.offset,
      tag: e.data.tag,
    });
    return;
  }
  if (e.data.type === 'deleteOverride' && typeof e.data.selector === 'string' && view !== 'demo' && view !== 'trial') {
    if (saving) return;
    save({
      action: 'deleteOverride',
      file: cell.file,
      hash: data.hashes[cell.file],
      selector: e.data.selector,
    });
    return;
  }
  if (e.data.type === 'duplicate' && Number.isInteger(e.data.offset) && view !== 'demo' && view !== 'trial') {
    if (saving) return;
    active = cell.id;
    $('page').value = active;
    boardFocused = true;
    save({
      action: 'duplicate',
      file: cell.file,
      hash: data.hashes[cell.file],
      offset: e.data.offset,
      tag: e.data.tag,
    });
    return;
  }
  if (e.data.type === 'notice') status(e.data.message);
  if (e.data.type === 'element' && mode === 'pick' && view !== 'demo' && view !== 'trial') {
    if (saving) return;
    pendingLayerTarget = null;
    const key = Number.isInteger(e.data.offset)
      ? 'offset:' + e.data.offset
      : 'selector:' + e.data.selector;
    if (inspector?.cell === cell && inspector.key === key) {
      inspector.update(e.data);
      updateSelectionBubble();
      return;
    }
    if (inspector?.changed()) {
      e.source.postMessage({ type: 'reset' }, data.preview);
      return status('请先保存或取消当前修改');
    }
    resetOtherFrames(cell);
    active = cell.id;
    $('page').value = active;
    boardFocused = true;
    elementDockOpen = true;
    stage.select([cell.id], true);
    markActive();
    panel('编辑元素', view !== 'overview');
    lastPickedSnippet = typeof e.data.outer === 'string' ? e.data.outer : '';
    inspector = inspectElement(cell, e.data, { section, el, button, save, close, note, status, syncStudio, tokens: data.tokens || [] });
    selectionBubbleExpanded = false;
    updateSelectionBubble();
    syncElementDock();
    syncLayerSelection(e.data.path);
    syncStudio();
  }
  if (e.data.type === 'escape') {
    if (mode === 'rect' || mode === 'text' || mode === 'mark') {
      setMode('pick');
      status('已取消工具');
    } else if (!aside.hidden || inspector || multiSelection.length) {
      close(false);
    } else if (view !== 'overview') {
      changeView('overview');
    } else if (boardFocused) {
      unfocusBoard();
    }
  }
  if (checking && e.data.type === 'ready') e.source.postMessage({ type: 'check' }, data.preview);
  if (checking && e.data.type === 'issues' && cell.result) {
    const issues = e.data.issues;
    cell.result.replaceChildren(
      el('strong', cell.title + ' · ' + cell.w + ' × ' + cell.h),
      el('p', issues.length ? issues.join('，') : '未发现横向溢出、裁切或控件命名问题'),
    );
  }
});
function commands() {
  if (pending()) return status('请先保存或取消当前修改');
  const dialog = $('palette'),
    query = $('query'),
    results = $('results');
  const entries = data.boards.map((row) => [row.title, () => changeView('single', row.id)]);
  for (const id of [
    'overview',
    'single',
    'demo',
    'trial',
    'new-board',
    'select',
    'pick',
    'rect',
    'text',
    'layerlist',
    'mark',
    'theme',
    'check',
    'notes',
    'export',
    'history',
    'undo',
    'redo',
    'arrange',
    'fit',
    'refresh',
    'external',
  ]) {
    const control = $(id);
    if (!control.disabled)
      entries.push([control.getAttribute('aria-label') || control.textContent, () => control.click()]);
  }
  query.value = '';
  query.oninput = () => {
    const hits = entries.filter(([title]) => title.toLowerCase().includes(query.value.trim().toLowerCase()));
    results.replaceChildren(
      ...hits.map(([title, action]) =>
        button(title, () => {
          dialog.close();
          action();
        }),
      ),
    );
    if (!hits.length) results.append(el('p', '没有匹配的画板或命令'));
    results.scrollTop = 0;
  };
  dialog.onkeydown = (e) => {
    if (e.target === query && e.key === 'Enter') {
      e.preventDefault();
      results.querySelector('button')?.click();
    }
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      (e.target === query
        ? results.querySelector('button')
        : (e.key === 'ArrowDown' ? e.target.nextElementSibling : e.target.previousElementSibling) || query
      )?.focus();
    }
  };
  query.oninput();
  dialog.showModal();
  query.focus();
}
const actions = {
  hand: () => { panel(undefined, false); setMode('hand'); },
  frame: newBoard,
  'home-preview': () => $('trial').click(),
  'home-delete-board': deleteSelectedBoards,
  'home-theme': () => $('theme').click(),
  'home-notes': () => $('notes').click(),
  'home-history': () => $('history').click(),
  commands,
  'sidebar-toggle': toggleLayers,
  'back-to-boards': unfocusBoard,
  leave: () => changeView('overview'),
  'back-slide': () => $('prev').click(),
  'forward-slide': () => $('next').click(),
  'close-compare': () => $('comparison').close(),
  overview: () => changeView('overview'),
  single: () => changeView('single'),
  demo: () => changeView('demo'),
  trial: () => changeView('trial'),
  'trial-restart': restartTrial,
  'trial-exit': () => changeView('overview'),
  'new-board': newBoard,
  external: () => window.open(urlFor(current(), data.preview), '_blank', 'noopener'),
  select: () => {
    panel(undefined, false);
    stage.notes(data.notes);
    setMode('select');
  },
  pick: () => {
    panel(undefined, false);
    stage.notes(data.notes);
    setMode('pick');
    status('直接点击或拖拽元素修改，拖画板标题栏移动画板');
  },
  rect: () => startTool('rect'),
  text: () => startTool('text'),
  layerlist: elementLayers,
  'element-dock-close': () => {
    elementDockOpen = false;
    if (view === 'overview') {
      boardFocused = false;
      stage.select([], true);
      markActive();
    }
    syncElementDock();
  },
  mark: () => {
    close();
    setMode('mark');
    status('在画板上拖动画笔，松开后添加意见');
  },
  check,
  theme,
  history,
  notes: feedback,
  export: () => {
    panel('导出');
    showExport({
      data,
      row: current(),
      cell: stage.cells().find((c) => c.id === active),
      section,
      el,
      button,
      request,
      status,
    });
  },
  close,
  pages: () => {
    panel('全部画板');
    for (const b of data.boards) section.append(button(b.title, () => choose(b.id)));
  },
  prev: () => choose(data.boards.at($('page').selectedIndex - 1).id),
  next: () => choose(data.boards[($('page').selectedIndex + 1) % data.boards.length].id),
  arrange: () => save({ action: 'reset' }),
  quick: () => quickPanel(),
  undo: () => save({ action: 'undo' }),
  redo: () => save({ action: 'redo' }),
  refresh: () => refresh(true),
  minus: () => stage.zoom(stage.scale() / 1.25),
  plus: () => stage.zoom(stage.scale() * 1.25),
  zoom: () => stage.zoom(1),
  fit: () => stage.fit(),
};
const leaveActions = new Set(['overview', 'single', 'demo', 'trial', 'trial-exit', 'new-board', 'leave', 'prev', 'next']);
for (const [id, action] of Object.entries(actions))
  $(id).onclick = () => {
    if (pending() && !['close', 'plus', 'minus', 'fit', 'zoom'].includes(id)) {
      if (leaveActions.has(id)) return askLeave(action);
      return status('请先保存或取消当前修改');
    }
    if (data || id === 'refresh') action();
  };
$('page').onchange = () => choose($('page').value);
$('layer-search').oninput = () => { if (layerPayload) renderElementLayers(layerPayload); };
$('leave-cancel').onclick = () => {
  leaveAction = null;
  $('leave-confirm').close();
};
$('leave-discard').onclick = () => {
  const action = leaveAction;
  leaveAction = null;
  $('leave-confirm').close();
  discardPending();
  action?.();
};
$('leave-confirm').addEventListener('cancel', () => (leaveAction = null));
$('board-form').onsubmit = createBoard;
$('board-cancel').onclick = () => $('board-dialog').close();
window.addEventListener('beforeunload', (event) => {
  if (pending()) event.preventDefault();
});
mobile.addEventListener?.('change', () => {
  syncLayers();
  if (data && view === 'overview' && !stage.busy()) stage.fit();
});
syncLayers();
$('device').onchange = () => {
  close();
  paint();
};
const isEditingField = (target) =>
  target instanceof HTMLElement &&
  (target.matches('input,textarea,select,[contenteditable]') || target.isContentEditable);
window.onkeydown = (e) => {
  if (!data || document.querySelector('dialog[open]')) return;
  const editingField = isEditingField(e.target);
  if ((e.metaKey || e.ctrlKey) && !e.shiftKey && e.key.toLowerCase() === 'i') {
    if (!editingField) {
      e.preventDefault();
      if (!expandSelectionBubble()) openRequestDialog();
      return;
    }
  }
  if ((e.metaKey || e.ctrlKey) && !e.shiftKey && e.key.toLowerCase() === 'c' && !editingField && view !== 'demo' && view !== 'trial' && inspector) {
    e.preventDefault();
    copySelection();
    return;
  }
  if ((e.metaKey || e.ctrlKey) && !e.shiftKey && e.key.toLowerCase() === 'v' && !editingField && view !== 'demo' && view !== 'trial') {
    e.preventDefault();
    pasteSelection();
    return;
  }
  if (
    (e.metaKey || e.ctrlKey) &&
    !e.shiftKey &&
    e.key.toLowerCase() === 'z' &&
    pending() &&
    !saving
  ) {
    e.preventDefault();
    discardPending();
    return;
  }
  if (view !== 'demo' && view !== 'trial' && (e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') {
    e.preventDefault();
    commands();
    return;
  }
  if (e.key === 'Escape') {
    if (mode === 'rect' || mode === 'text' || mode === 'mark') {
      setMode('pick');
      status('已取消工具');
    } else if (!aside.hidden || inspector || multiSelection.length) {
      close(false);
    } else if (view !== 'overview') {
      changeView('overview');
    } else if (boardFocused) {
      unfocusBoard();
    }
    return;
  }
  if (view === 'demo') {
    if (e.key === 'ArrowLeft') $('prev').click();
    if (e.key === 'ArrowRight') $('next').click();
    return;
  }
  if (view === 'trial') return;
  if (editingField || !e.isComposing === false) return;
  if (!e.metaKey && !e.ctrlKey && !e.altKey && (e.key === 'Backspace' || e.key === 'Delete')) {
    if (multiSelection.length > 0) {
      e.preventDefault();
      deleteMultiElements(current().file, multiSelection);
      return;
    }
    if (inspector || pendingLayerTarget) {
      e.preventDefault();
      deleteCurrentElement();
      return;
    }
    if (view === 'single' || boardFocused || stage.selectedIds().length > 0) {
      e.preventDefault();
      deleteSelectedBoards();
      return;
    }
  }
  if ((e.metaKey || e.ctrlKey) && !e.shiftKey && e.key.toLowerCase() === 'd' && inspector) {
    e.preventDefault();
    if (Number.isInteger(inspector.offset)) {
      save({
        action: 'duplicate',
        file: inspector.cell.file,
        hash: data.hashes[inspector.cell.file],
        offset: inspector.offset,
        tag: inspector.tag,
      });
    } else {
      status('脚本生成的元素暂不支持复制');
    }
    return;
  }
  const onButton = e.target instanceof HTMLElement && e.target.matches('button');
  if (onButton && (e.key === 'Enter' || e.code === 'Space')) return;
  const cmd = e.metaKey || e.ctrlKey;
  const key = cmd
    ? {
        z: e.shiftKey ? 'redo' : 'undo',
        1: 'fit',
        0: 'zoom',
        '=': 'plus',
        '-': 'minus',
      }[e.key.toLowerCase()]
    : {
        v: 'pick',
        h: 'hand',
        f: 'frame',
        c: 'notes',
        e: 'pick',
        r: 'rect',
        t: 'text',
        l: 'layerlist',
        m: 'mark',
        1: e.shiftKey ? 'fit' : undefined,
        2: e.shiftKey ? 'single' : undefined,
        ArrowLeft: 'prev',
        ArrowRight: 'next',
        Enter: 'single',
      }[e.key];
  if (key) {
    e.preventDefault();
    $(key).click();
  }
  if (e.code === 'Space') {
    e.preventDefault();
    stage.pan(true);
  }
};
window.onkeyup = (e) => {
  if (e.code === 'Space') stage.pan(false);
};
window.addEventListener('blur', () => stage.pan(false));
// 精细化退让：滚轮缩放、画布平移和点击顶栏在线 Agent 不清除多光标；
// 仅在画板内直接交互时退让该画板的当前批次，不影响其他画板的 Agent。
function dismissGeneration(scopeFile = null) {
  userActivityAt = Date.now();
  for (const run of generationRuns) {
    if (!scopeFile || run.files.some((f) => f === scopeFile || !/\.html?$/i.test(f))) {
      dismissedGeneration.set(run.id, run.at);
    }
  }
  syncGeneration();
}
async function handleActivity(activity) {
  syncGeneration(activity.generation || []);
  const changed =
    data &&
    Object.entries(activity.hashes || {}).some(([file, hash]) =>
      hash === null ? Object.hasOwn(data.hashes, file) : data.hashes[file] !== hash,
    );
  const newBoardLanded =
    data &&
    (activity.generation || []).some(
      (run) =>
        ['end', 'update'].includes(run.phase) &&
        run.files.some((f) => /\.html?$/i.test(f) && !Object.hasOwn(data.hashes, f)),
    );
  if (changed || newBoardLanded) await refresh();
}
function disconnectEvents() {
  if (eventSource) {
    eventSource.close();
    eventSource = null;
  }
  sseConnected = false;
}
function connectEvents() {
  if (eventSource || document.hidden || typeof EventSource === 'undefined') return;
  try {
    eventSource = new EventSource('/events');
    eventSource.onopen = () => {
      sseConnected = true;
    };
    eventSource.addEventListener('activity', (event) => {
      try {
        handleActivity(JSON.parse(event.data));
      } catch {
        /* ignore malformed event */
      }
    });
    eventSource.onerror = () => {
      sseConnected = false;
    };
  } catch {
    sseConnected = false;
  }
}
async function poll() {
  if (polling) return;
  polling = true;
  try {
    if (!document.hidden) {
      const activity = await request('activity');
      await handleActivity(activity);
      if (Date.now() - lastSnapshotAt >= 1800) await refresh();
    }
  } catch (error) {
    syncGeneration([]);
    status('绘制状态暂不可用，' + error.message, true);
  } finally {
    polling = false;
    if (!document.hidden) pollTimer = setTimeout(poll, sseConnected ? 2000 : 650);
  }
}
document.addEventListener('visibilitychange', () => {
  clearTimeout(pollTimer);
  if (document.hidden) {
    disconnectEvents();
    stage.clearGeneration();
  } else {
    connectEvents();
    poll();
  }
});
window.addEventListener('pagehide', () => {
  clearTimeout(pollTimer);
  disconnectEvents();
  stage.clearGeneration();
});
await refresh(true);
const initialBoard = params.get('board');
if (data?.boards.some((board) => board.id === initialBoard)) changeView('single', initialBoard);
connectEvents();
pollTimer = setTimeout(poll, 1200);
setInterval(updateSelectionBubble, 250);
