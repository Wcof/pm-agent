export function selectionReview({ $, button, current, el, embedded, refresh, request, save, stage, status, studio, state }) {
  let selectionBubbleRestoreTimer = 0;
  let requestDialogTargets = null;
  const wakePrompt = (id, summary = '') => {
    const target = String(summary || '按派单说明处理').replace(/\s+/g, ' ').trim().slice(0, 160);
    return `请调用 pm-studio 的 workbench_requests 工具认领并处理派单 ${id}（目标：${target}），完成后回写结果。`;
  };
  function requestTargets() {
    const targets = [];
    const seen = new Set();
    const add = (entry) => {
      if (!entry || !entry.selector) return;
      const key = (entry.file || state.active) + '|' + entry.selector;
      if (seen.has(key)) return;
      seen.add(key);
      targets.push({
        selector: entry.selector,
        ...(Array.isArray(entry.path) ? { path: entry.path } : {}),
        ...(entry.bounds ? { bounds: entry.bounds } : {}),
        ...(entry.snippet ? { snippet: entry.snippet } : {}),
      });
    };
    if (state.inspector) {
      add({
        file: state.inspector.cell?.file || state.active.split('?')[0],
        selector: state.inspector.selector,
        path: state.inspector.path,
        bounds: state.inspector.geometry ? state.inspector.geometry() : null,
        snippet: state.lastPickedSnippet || '',
      });
    }
    for (const item of state.multiSelection) add({ ...item, snippet: item.outer || item.snippet || '' });
    return targets;
  }
  function openRequestDialog(initial = '', preset = null) {
    if (!state.data) return;
    const targets = preset?.targets || requestTargets();
    if (!targets.length) return status('请先选中 1 个以上元素，再按 ⌘I 向 AI 派单', true);
    requestDialogTargets = { targets, file: preset?.file || state.active.split('?')[0], board_id: preset?.board_id || state.active };
    $('request-target').textContent =
      '将向 AI 派单：' + targets.length + ' 个元素 · ' + ($('page').selectedOptions[0]?.textContent || state.active);
    $('request-prompt').value = initial || '';
    $('request-error').textContent = '';
    if (!$('request-dialog').open) $('request-dialog').showModal();
    $('request-prompt').focus();
    $('request-prompt').select();
  }
  $('request-cancel').onclick = () => $('request-dialog').close();
  $('request-form').onsubmit = async (e) => {
    e.preventDefault();
    const prompt = $('request-prompt').value.trim();
    if (!prompt) {
      $('request-error').textContent = '请填写指令内容';
      $('request-prompt').focus();
      return;
    }
    if (!requestDialogTargets) return;
    try {
      let snippet = requestDialogTargets.targets.map((t) => t.snippet || '').filter(Boolean).join('\n');
      const enc = new TextEncoder();
      while (enc.encode(snippet).length > 4096) snippet = snippet.slice(0, -1);
      const created = await request('request', {
        file: requestDialogTargets.file,
        board_id: requestDialogTargets.board_id,
        targets: requestDialogTargets.targets.map(({ snippet: _snippet, ...rest }) => rest),
        prompt,
        snippet,
      });
      $('request-dialog').close();
      status('已向 AI 派单（' + created.id + '）');
      await refresh(true);
    } catch (error) {
      $('request-error').textContent = error.message;
    }
  };
  function openRequestFromNote(n) {
    const board = state.data.boards.find((b) => b.id === n.id);
    if (!board || !n.selector) return status('这条反馈没有锚定到可派单的元素');
    openRequestDialog(n.message, {
      targets: [{ selector: n.selector }],
      file: board.file,
      board_id: board.id,
    });
  }
  const elementNameByTag = {
    a: '链接', button: '按钮', div: '容器', span: '文本', p: '段落',
    h1: '标题', h2: '标题', h3: '标题', h4: '标题', h5: '标题', h6: '标题',
    img: '图片', input: '输入框', textarea: '文本框', select: '下拉框',
    label: '标签', li: '列表项', ul: '列表', ol: '列表', section: '区块',
    article: '卡片', header: '页头', footer: '页脚', nav: '导航', table: '表格', tr: '表格行', td: '单元格',
  };
  function humanElementName(info) {
    const text = String(info?.text || '').replace(/\s+/g, ' ').trim();
    if (text) return text.length > 24 ? text.slice(0, 24) + '…' : text;
    return (elementNameByTag[String(info?.tag || '').toLowerCase()] || '元素') + '元素';
  }
  function selectionCount() {
    return state.multiSelection.length ? state.multiSelection.length : state.inspector ? 1 : 0;
  }
  function bubbleTargetLabel() {
    const board = current()?.title || '当前画板';
    if (state.multiSelection.length > 1) {
      return '「' + humanElementName(state.multiSelection[0]) + '」等 ' + state.multiSelection.length + ' 个元素 · ' + board;
    }
    const info = state.inspector || state.multiSelection[0] || {};
    return '「' + humanElementName(info) + '」 · ' + board;
  }
  function selectionRectBounds() {
    if (!state.data) return null;
    let cell = stage.cells().find((item) => item.id === state.active) || stage.cells()[0];
    if (!cell) return null;
    const frame = cell.frame.getBoundingClientRect();
    const sx = frame.width / (cell.w || frame.width || 1);
    const sy = frame.height / (cell.h || frame.height || 1);
    let left = Infinity, top = Infinity, right = -Infinity, bottom = -Infinity;
    const add = (geometry) => {
      if (!geometry || !Number.isFinite(geometry.x)) return;
      left = Math.min(left, frame.left + geometry.x * sx);
      top = Math.min(top, frame.top + geometry.y * sy);
      right = Math.max(right, frame.left + (geometry.x + geometry.width) * sx);
      bottom = Math.max(bottom, frame.top + (geometry.y + geometry.height) * sy);
    };
    if (state.multiSelection.length) for (const item of state.multiSelection) add(item.geometry);
    else if (state.inspector) add(state.inspector.geometry ? state.inspector.geometry() : null);
    if (!Number.isFinite(left)) return null;
    return { left, top, right, bottom, width: Math.max(1, right - left), height: Math.max(1, bottom - top) };
  }
  function updateSelectionBubble() {
    const bubble = $('selection-bubble');
    if (!bubble) return;
    const count = selectionCount();
    if (!state.data || state.view !== 'single' || !count || state.selectionBubbleDragging) {
      bubble.hidden = true;
      return;
    }
    const rect = selectionRectBounds();
    if (!rect) { bubble.hidden = true; return; }
    bubble.hidden = false;
    bubble.classList.toggle('expanded', state.selectionBubbleExpanded);
    $('selection-bubble-toggle').textContent = count > 1 ? '✨ 让 AI 改这 ' + count + ' 处' : '✨ 让 AI 改这里';
    $('selection-bubble-toggle').setAttribute('aria-expanded', state.selectionBubbleExpanded ? 'true' : 'false');
    $('selection-bubble-form').hidden = !state.selectionBubbleExpanded;
    $('selection-bubble-target').textContent = bubbleTargetLabel();
    $('selection-bubble-lock').hidden = !state.inspector?.locked;
    const width = bubble.offsetWidth || 240;
    const height = bubble.offsetHeight || 42;
    let top = rect.top - height - 10;
    if (top < 8) top = rect.bottom + 10;
    if (top + height > innerHeight - 8) top = Math.max(8, innerHeight - height - 8);
    let left = rect.left + rect.width / 2 - width / 2;
    left = Math.max(8, Math.min(left, innerWidth - width - 8));
    bubble.style.left = Math.round(left) + 'px';
    bubble.style.top = Math.round(top) + 'px';
  }
  function hideSelectionBubbleBriefly() {
    const bubble = $('selection-bubble');
    if (bubble) bubble.hidden = true;
    clearTimeout(selectionBubbleRestoreTimer);
    selectionBubbleRestoreTimer = setTimeout(updateSelectionBubble, 180);
  }
  function expandSelectionBubble() {
    if (!selectionCount()) return false;
    state.expandBubble(true);
    updateSelectionBubble();
    $('selection-bubble-input').focus();
    return true;
  }
  function collapseSelectionBubble() {
    state.expandBubble(false);
    updateSelectionBubble();
  }
  let selectionBubbleDispatch = false;
  $('selection-bubble-toggle').onclick = () => expandSelectionBubble();
  $('selection-bubble-close').onclick = () => collapseSelectionBubble();
  $('selection-bubble-input').onkeydown = (event) => {
    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      collapseSelectionBubble();
    }
  };
  $('selection-bubble-form').onsubmit = async (event) => {
    event.preventDefault();
    if (selectionBubbleDispatch) return;
    const input = $('selection-bubble-input');
    const prompt = input.value.trim();
    if (!prompt) {
      $('selection-bubble-error').textContent = '请填写修改意见';
      input.focus();
      return;
    }
    const targets = requestTargets();
    if (!targets.length) { $('selection-bubble-error').textContent = '请先选中要修改的元素'; return; }
    selectionBubbleDispatch = true;
    try {
      let snippet = targets.map((item) => item.snippet || '').filter(Boolean).join('\n');
      const encoder = new TextEncoder();
      while (encoder.encode(snippet).length > 4096) snippet = snippet.slice(0, -1);
      const created = await request('request', {
        file: state.active.split('?')[0],
        board_id: state.active,
        targets: targets.map(({ snippet: _snippet, ...rest }) => rest),
        prompt,
        snippet,
      });
      const name = state.multiSelection.length > 1
        ? humanElementName(state.multiSelection[0]) + ' 等 ' + state.multiSelection.length + ' 个元素'
        : humanElementName(state.inspector || state.multiSelection[0] || {});
      const phrase = wakePrompt(created.id, '修改「' + (current()?.title || '当前画板') + '」中的「' + name + '」区域');
      let copied = false;
      try { await navigator.clipboard.writeText(phrase); copied = true; } catch { /* 无剪贴板权限时明确提示手动复制 */ }
      $('selection-bubble-error').textContent = '';
      input.value = '';
      state.expandBubble(false);
      status(copied ? '已派发 ' + created.id + '，已复制口令：' + phrase : '已派发 ' + created.id + '，请手动复制口令：' + phrase, !copied);
      await refresh(true);
      updateSelectionBubble();
    } catch (error) {
      $('selection-bubble-error').textContent = error.message;
    } finally {
      selectionBubbleDispatch = false;
    }
  };
  $('selection-bubble-cart').onclick = () => {
    const prompt = $('selection-bubble-input').value.trim();
    if (!prompt) {
      $('selection-bubble-error').textContent = '请填写修改意见后再加入变更篮';
      $('selection-bubble-input').focus();
      return;
    }
    const payload = {
      kind: 'prototype_note',
      title: '画布选区意见：' + bubbleTargetLabel(),
      summary: prompt,
      text: prompt,
      comment: prompt,
      label: bubbleTargetLabel(),
      page: 'designs',
      board: current()?.title || '',
      selector: state.inspector?.selector || state.multiSelection[0]?.selector || '',
      source: 'canvas-selection',
      detail: { targets: requestTargets().map((item) => ({ selector: item.selector })), directory: state.data.directory || '' },
    };
    if (embedded && studio) {
      window.parent.postMessage({ type: 'pm-studio-review-cart', payload }, studio);
      $('selection-bubble-error').textContent = '';
      $('selection-bubble-input').value = '';
      state.expandBubble(false);
      updateSelectionBubble();
      status('已加入评审变更篮');
    } else {
      $('selection-bubble-error').textContent = '请在 Studio 的原型页中使用变更篮';
    }
  };
  async function requestAction(name, id) {
    try {
      await request(name, { id });
      await refresh(true);
    } catch (error) {
      status(error.message, true);
    }
  }
  function renderRequestUi() {
    if (!state.data) return;
    const dock = $('request-dock');
    const activeRequests = (state.data.requests || []).filter((r) => r.status === 'pending' || r.status === 'claimed');
    dock.hidden = !activeRequests.length;
    if (activeRequests.length) {
      const head = el('header'),
        title = el('span', '画布指令 · ' + activeRequests.length);
      head.append(title);
      dock.replaceChildren(head);
      for (const item of activeRequests.slice(0, 8)) {
        const box = el('div');
        box.className = 'request-item';
        box.append(el('strong', (item.status === 'claimed' ? '已认领 · ' : '待认领 · ') + (item.actor || 'human')));
        box.append(el('p', item.prompt));
        const row = el('div');
        row.className = 'request-actions';
        row.append(button('取消指令', () => requestAction('request-cancel', item.id)));
        if (item.status === 'claimed') row.append(button('释放重试', () => requestAction('request-release', item.id)));
        row.append(button('复制指令', async () => {
          try { await navigator.clipboard.writeText(wakePrompt(item.id, item.prompt || '')); status('已复制指令'); }
          catch { status('复制指令失败，请手动选择文本', true); }
        }));
        box.append(row);
        dock.append(box);
      }
    }
    const bar = $('review-bar');
    const checkpoint = (state.data.checkpoints || []).find((c) => !c.undone && !c.dismissed);
    bar.hidden = !checkpoint;
    if (!checkpoint) return;
    bar.replaceChildren();
    const label = el('span', '● ' + (checkpoint.actor_name || 'AI') + ' · ' + (checkpoint.summary || 'AI 更新'));
    const accept = button('采纳', () => save({ action: 'dismissCheckpoint', group_id: checkpoint.group_id }));
    const rollback = button('整轮撤回', () => save({ action: 'undoGroup', group_id: checkpoint.group_id }));
    if (checkpoint.rollback_available === false) {
      rollback.disabled = true;
      rollback.title = checkpoint.rollback_reason || '该轮次不可整轮撤回';
    }
    bar.append(label, accept, rollback);
    if (checkpoint.rollback_available === false) bar.append(el('span', checkpoint.rollback_reason || '不可整轮撤回'));
  }
  return { expandSelectionBubble, hideSelectionBubbleBriefly, openRequestDialog, openRequestFromNote, renderRequestUi, updateSelectionBubble };
}
