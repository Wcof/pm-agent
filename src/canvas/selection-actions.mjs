export function selectionActions({ current, el, paint, panel, pending, request, save, section, stage, status, state }) {
  function parseTranslate(value) {
    if (!value || value === 'none') return { x: 0, y: 0 };
    const [x = 0, y = 0] = String(value).split(' ').map((n) => parseFloat(n) || 0);
    return { x, y };
  }
  function multiPanel() {
    panel('多选对齐');
    const items = state.multiSelection.filter((it) => it.selector || Number.isInteger(it.offset));
    section.append(el('p', '已选择 ' + items.length + ' 个元素 · 一次 ⌘Z 可整组撤回'));
    const row = el('div');
    row.className = 'multi-actions';
    const doAlign = (kind) => {
      if (items.length < 2) return;
      const xs = items.map((it) => it.geometry.x);
      const ys = items.map((it) => it.geometry.y);
      const rights = items.map((it) => it.geometry.x + it.geometry.width);
      const bottoms = items.map((it) => it.geometry.y + it.geometry.height);
      const ops = [];
      for (const it of items) {
        const t = parseTranslate(it.translate);
        let dx = 0,
          dy = 0;
        if (kind === 'left') dx = Math.min(...xs) - it.geometry.x;
        if (kind === 'center') dx = (Math.min(...xs) + Math.max(...rights)) / 2 - (it.geometry.x + it.geometry.width / 2);
        if (kind === 'right') dx = Math.max(...rights) - (it.geometry.x + it.geometry.width);
        if (kind === 'top') dy = Math.min(...ys) - it.geometry.y;
        if (kind === 'middle') dy = (Math.min(...ys) + Math.max(...bottoms)) / 2 - (it.geometry.y + it.geometry.height / 2);
        if (kind === 'bottom') dy = Math.max(...bottoms) - (it.geometry.y + it.geometry.height);
        ops.push({
          action: 'edit',
          ...(it.selector ? { selector: it.selector } : { offset: it.offset, tag: it.tag }),
          style: { translate: Math.round(t.x + dx) + 'px ' + Math.round(t.y + dy) + 'px' },
        });
      }
      save({
        action: 'batch',
        file: current().file,
        hash: state.data.hashes[current().file],
        ops,
        summary: '多选对齐',
        group_id: 'human-' + Date.now().toString(36) + '-' + Math.random().toString(36).slice(2, 8),
      });
    };
    for (const [kind, label] of [['left', '左对齐'], ['center', '水平居中'], ['right', '右对齐'], ['top', '顶对齐'], ['middle', '垂直居中'], ['bottom', '底对齐']]) {
      const b = el('button', label);
      b.onclick = () => doAlign(kind);
      row.append(b);
    }
    section.append(row);
    const distRow = el('div');
    distRow.className = 'multi-actions';
    const doDistribute = (axis) => {
      if (items.length < 3) return status('等距分布至少需要 3 个元素');
      const sorted = [...items].sort((a, b) => (axis === 'h' ? a.geometry.x - b.geometry.x : a.geometry.y - b.geometry.y));
      const size = (it) => (axis === 'h' ? it.geometry.width : it.geometry.height);
      const start = axis === 'h' ? sorted[0].geometry.x : sorted[0].geometry.y;
      const end = axis === 'h'
        ? Math.max(...sorted.map((it) => it.geometry.x + it.geometry.width))
        : Math.max(...sorted.map((it) => it.geometry.y + it.geometry.height));
      const total = sorted.reduce((sum, it) => sum + size(it), 0);
      const gap = (end - start - total) / (sorted.length - 1);
      let cursor = start;
      const ops = sorted.map((it) => {
        const t = parseTranslate(it.translate);
        const delta = cursor - (axis === 'h' ? it.geometry.x : it.geometry.y);
        cursor += size(it) + gap;
        return {
          action: 'edit',
          ...(it.selector ? { selector: it.selector } : { offset: it.offset, tag: it.tag }),
          style: { translate: Math.round(t.x + (axis === 'h' ? delta : 0)) + 'px ' + Math.round(t.y + (axis === 'h' ? 0 : delta)) + 'px' },
        };
      });
      save({
        action: 'batch', file: current().file, hash: state.data.hashes[current().file], ops,
        summary: '等距分布', group_id: 'human-' + Date.now().toString(36) + '-' + Math.random().toString(36).slice(2, 8),
      });
    };
    for (const [axis, label] of [['h', '水平分布'], ['v', '垂直分布']]) {
      const b = el('button', label);
      b.onclick = () => doDistribute(axis);
      distRow.append(b);
    }
    section.append(distRow);
    const group = el('button', '成组');
    group.onclick = () => {
      save({
        action: 'group',
        file: current().file,
        hash: state.data.hashes[current().file],
        targets: items.map((it) => (it.selector ? { selector: it.selector } : { offset: it.offset, tag: it.tag })),
        group_id: 'human-' + Date.now().toString(36) + '-' + Math.random().toString(36).slice(2, 8),
      });
    };
    section.append(group);
    const copy = el('button', '复制所选');
    copy.onclick = () => {
      copiedElements = items.map((it) => ({ html: it.outer, file: current().file }));
      status('已复制 ' + items.length + ' 个元素');
    };
    section.append(copy);
    const swatches = el('div');
    swatches.className = 'properties token-swatches';
    for (const token of (state.data.tokens || []).filter((t) => t.category === 'color').slice(0, 12)) {
      const b = document.createElement('button');
      b.type = 'button';
      b.className = 'token-swatch';
      b.title = token.value;
      const dot = document.createElement('span');
      dot.className = 'token-dot';
      dot.style.background = token.value;
      const nm = document.createElement('span');
      nm.className = 'token-name';
      nm.textContent = token.name;
      b.append(dot, nm);
      b.onclick = () =>
        save({
          action: 'batch',
          file: current().file,
          hash: state.data.hashes[current().file],
          ops: items.map((it) => ({
            action: 'edit',
            ...(it.selector ? { selector: it.selector } : { offset: it.offset, tag: it.tag }),
            style: { color: 'var(' + token.name + ')' },
          })),
          summary: '批量样式 · ' + token.name,
          group_id: 'human-' + Date.now().toString(36) + '-' + Math.random().toString(36).slice(2, 8),
        });
      swatches.append(b);
    }
    section.append(swatches);
  }
  let copiedElements = null;
  async function deleteCurrentElement() {
    const target = state.pendingLayerTarget || state.inspector;
    if (!target || state.saving) return;
    const { cell, offset, tag, selector } = target;
    const file = cell.file;
    const hash = state.data.hashes[file];
    state.clearLayerTarget();
    state.inspector?.cancelDraft?.();
    if (Number.isInteger(offset)) {
      await save({ action: 'delete', file, hash, offset, tag });
    } else if (selector) {
      await save({ action: 'deleteOverride', file, hash, selector });
    } else {
      status('找不到这个元素的稳定选择器，暂时无法删除', true);
    }
  }
  async function deleteMultiElements(file, items) {
    if (!items?.length || state.saving) return;
    const valid = items.filter((it) => Number.isInteger(it.offset) || typeof it.selector === 'string');
    if (!valid.length) return;
    const ordered = [...valid].sort((a, b) => (b.offset ?? -1) - (a.offset ?? -1));
    const ops = ordered.map((it) =>
      Number.isInteger(it.offset)
        ? { action: 'delete', offset: it.offset, tag: it.tag }
        : { action: 'deleteOverride', selector: it.selector },
    );
    state.clearSelection();
    await save({
      action: 'batch',
      file,
      hash: state.data.hashes[file],
      ops,
      summary: '删除 ' + ops.length + ' 个元素',
      group_id: 'human-' + Date.now().toString(36) + '-' + Math.random().toString(36).slice(2, 8),
    });
  }
  async function deleteSelectedBoards() {
    if (!state.data || state.saving) return;
    if (pending()) return status('请先保存或取消当前修改');
    const ids =
      state.view === 'overview' && stage.selectedIds().length
        ? stage.selectedIds()
        : state.view === 'single' || state.boardFocused
          ? [state.active]
          : [];
    if (!ids.length) return;
    if (state.data.boards.length <= ids.length) {
      status('不能删除最后一块画板', true);
      return;
    }
    const res =
      ids.length === 1
        ? await save({ action: 'deleteBoard', id: ids[0] })
        : await save({
            action: 'batch',
            ops: ids.map((id) => ({ action: 'deleteBoard', id })),
            summary: '删除 ' + ids.length + ' 块画板',
            group_id: 'human-' + Date.now().toString(36) + '-' + Math.random().toString(36).slice(2, 8),
          });
    if (!res) return;
    if (!state.data.boards.some((b) => b.id === state.active)) state.selectBoard(state.data.boards[0].id);
    if (state.view === 'overview') {
      state.focusBoard(false);
      stage.select([], true);
    }
    paint();
    status('已删除画板，可按 Ctrl/Command+Z 撤回');
  }
  function copySelection() {
    if (state.view === 'demo' || state.view === 'trial' || !state.inspector) return status('请先选中元素');
    const cell = state.inspector.cell;
    cell.frame.contentWindow?.postMessage({ type: 'copy-request', selector: state.inspector.selector, offset: state.inspector.offset }, state.data.preview);
  }
  function offsetPastedHtml(html) {
    const m = String(html).match(/^<([a-z][\w:-]*)([^>]*)>/i);
    if (!m) return html;
    const attrs = m[2];
    const sm = attrs.match(/\sstyle="([^"]*)"/i);
    if (sm) {
      return html.replace(sm[0], ' style="' + sm[1].replace(/;?\s*$/, '') + ';translate:16px 16px"');
    }
    return html.replace(m[0], '<' + m[1] + attrs + ' style="translate:16px 16px">');
  }
  function pasteSelection() {
    if (!copiedElements?.length) return;
    if (state.view === 'demo' || state.view === 'trial') return;
    const file = current().file;
    state.focusBoard(true);
    const htmls = copiedElements.map((item) => (item.file === file ? offsetPastedHtml(item.html) : item.html));
    if (htmls.length === 1) {
      save({ action: 'insert', file, hash: state.data.hashes[file], html: htmls[0], dedupe_ids: true });
      return;
    }
    save({
      action: 'batch',
      file,
      hash: state.data.hashes[file],
      ops: htmls.map((html) => ({ action: 'insert', file, html, dedupe_ids: true, position: 'append' })),
      summary: '粘贴元素',
    });
  }

  function quickPanel() {
    if (state.view === 'demo' || state.view === 'trial') return;
    panel('快捷元件', state.view !== 'overview');
    section.append(el('p', '0 Token 快捷元件：点击后插入到当前画板中央，可继续拖动或改属性。'));
    const grid = el('div');
    grid.className = 'quick-grid';
    const defs = [
      ['text', '文字'],
      ['box', '矩形'],
      ['card', '卡片'],
      ['button', '按钮'],
      ['input', '输入框'],
      ['badge', '标签'],
      ['divider', '分割线'],
    ];
    const defaults = {
      text: [240, 48, '新文本'],
      box: [240, 120, ''],
      card: [320, 180, ''],
      button: [120, 40, '主要操作'],
      input: [240, 40, '请输入内容'],
      badge: [80, 32, '状态标签'],
      divider: [300, 1, ''],
    };
    for (const [kind, name] of defs) {
      const b = el('button', name);
      b.type = 'button';
      b.className = 'quick-card';
      b.dataset.kind = kind;
      b.onclick = () => addQuick(kind);
      grid.append(b);
    }
    const imageLabel = el('label', '本地图片');
    const imageInput = document.createElement('input');
    imageInput.type = 'file';
    imageInput.accept = 'image/png,image/jpeg,image/webp,image/gif,image/avif';
    imageInput.id = 'quick-image';
    imageInput.onchange = async () => {
      const file = imageInput.files?.[0];
      if (!file) return;
      try {
        const data = await new Promise((resolve, reject) => {
          const fr = new FileReader();
          fr.onload = () => resolve(String(fr.result));
          fr.onerror = () => reject(fr.error);
          fr.readAsDataURL(file);
        });
        const uploaded = await request('upload', { name: file.name, data });
        await addQuick('image', { src: uploaded.path, alt: file.name });
      } catch (error) {
        status(error.message, true);
      }
    };
    imageLabel.append(imageInput);
    grid.append(imageLabel);
    section.append(grid);
  }
  async function addQuick(kind, extra = {}) {
    if (state.view === 'demo' || state.view === 'trial' || state.saving) return;
    state.focusBoard(true);
    const board = current();
    const [width, height, text] = {
      text: [240, 48, '新文本'],
      box: [240, 120, ''],
      card: [320, 180, ''],
      button: [120, 40, '主要操作'],
      input: [240, 40, '请输入内容'],
      badge: [80, 32, '状态标签'],
      divider: [300, 1, ''],
      image: [280, 180, ''],
    }[kind] || [200, 60, ''];
    const x = Math.round(Math.max(0, board.size[0] / 2 - width / 2));
    const y = Math.round(Math.max(0, board.size[1] / 2 - height / 2));
    await save({
      action: 'insert',
      file: current().file,
      hash: state.data.hashes[current().file],
      kind,
      text,
      x,
      y,
      width,
      height,
      ...extra,
    });
    if (kind === 'text') status('已添加文字，可直接输入内容');
  }

  function setClipboard(items) {
    copiedElements = items;
  }
  return { copySelection, deleteCurrentElement, deleteMultiElements, deleteSelectedBoards, multiPanel, pasteSelection, quickPanel, setClipboard };
}
