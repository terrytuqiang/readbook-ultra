(function () {
  'use strict';
  const COLORS = ['yellow', 'green', 'blue', 'pink'];
  const COLOR_CN = { yellow: '黄', green: '绿', blue: '蓝', pink: '粉' };
  const COLOR_FULL = { yellow: '黄色', green: '绿色', blue: '蓝色', pink: '粉色' };
  const HL_BG = { yellow: 'rgba(255,206,40,0.38)', green: 'rgba(92,201,126,0.34)', blue: 'rgba(86,168,242,0.34)', pink: 'rgba(244,128,182,0.36)' };
  const SPAN_BG = { yellow: 'rgba(255,206,40,0.45)', green: 'rgba(92,201,126,0.40)', blue: 'rgba(86,168,242,0.40)', pink: 'rgba(244,128,182,0.42)' };
  const $ = (id) => document.getElementById(id);
  const api = (cmd, args) => window.RBApi.invoke(cmd, args);
  const normColor = (c) => (COLORS.indexOf(c) >= 0 ? c : 'yellow');
  const esc = (s) => {
    const v = s == null ? '' : String(s);
    if (window.RBApp && RBApp.escapeHtml) return RBApp.escapeHtml(v);
    return v.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');
  };

  class RBMarks {
    constructor(hooks) {
      this.hooks = hooks || {};
      this.items = [];
      this.colorFilter = 'all';
      this.editingId = null;
      this.editColor = 'yellow';
      this.pendingSel = null;
      this.tempSpan = null;
      this._autoTimer = null;
      this._noteEdited = false;
      this._bindUi();
    }

    _bindUi() {
      const bmAdd = $('rd-bm-add-btn');
      if (bmAdd) bmAdd.addEventListener('click', () => { this.toggleBookmark(); });
      const filter = $('rd-notes-filter');
      if (filter) filter.addEventListener('click', (e) => {
        const b = e.target && e.target.closest ? e.target.closest('[data-color]') : null;
        if (!b) return;
        this.colorFilter = b.dataset.color || 'all';
        filter.querySelectorAll('.cf-btn').forEach((x) => {
          x.classList.toggle('active', x.dataset.color ? x.dataset.color === this.colorFilter : x === b);
        });
        this.renderLists();
      });
      ['rd-bookmarks-list', 'rd-notes-list', 'rd-notes-drawer-list'].forEach((id) => {
        const box = $(id);
        if (box) box.addEventListener('click', (e) => { this._onListClick(e); });
      });
      const tb = $('rd-selection-toolbar');
      if (tb) {
        tb.addEventListener('mousedown', (e) => { e.preventDefault(); });
        tb.addEventListener('click', (e) => {
          const t = e.target;
          if (!t || !t.closest) return;
          const cb = t.closest('.hl-color[data-color]');
          if (cb) { this.applyHighlight(cb.dataset.color, false); return; }
          if (t.closest('#sel-underline-btn')) { this.applyHighlight(null, true); return; }
          if (t.closest('#sel-note-btn')) { this.createNoteFromSelection(); return; }
          if (t.closest('#sel-copy-btn')) { this._copySelection(); return; }
          if (t.closest('#sel-close-btn')) { this._hideToolbar(); }
        });
      }
      this._bindDrawer();
    }

    _bindDrawer() {
      const closeBtn = $('rd-notes-drawer-close');
      if (closeBtn) closeBtn.addEventListener('click', () => { const d = $('rd-notes-drawer'); if (d) d.classList.add('hidden'); });
      const colors = $('rd-note-colors');
      if (colors) colors.addEventListener('click', (e) => {
        const b = e.target && e.target.closest ? e.target.closest('.note-color[data-color]') : null;
        if (!b) return;
        this.editColor = b.dataset.color || 'yellow';
        colors.querySelectorAll('.note-color').forEach((x) => x.classList.toggle('active', x.dataset.color === this.editColor));
      });
      const saveBtn = $('rd-note-save'), delBtn = $('rd-note-delete'), ta = $('rd-note-text');
      if (saveBtn) saveBtn.addEventListener('click', () => { this.saveEditor(); });
      if (delBtn) delBtn.addEventListener('click', () => { this.deleteEditing(); });
      if (ta) ta.addEventListener('input', () => {
        this._noteEdited = true;
        if (this._autoTimer) clearTimeout(this._autoTimer);
        this._autoTimer = setTimeout(() => { this._autoSaveNote(); }, 900);
      });
    }

    async _autoSaveNote() {
      const box = $('rd-note-text'), item = this.editingId ? this._findItem(this.editingId) : null;
      if (!box || !item || (document.activeElement !== box && !this._noteEdited)) return;
      try {
        const labelEl = $('rd-note-label');
        const next = Object.assign({}, item, { note: box.value, label: labelEl ? labelEl.value : item.label, color: this.editColor || item.color || 'yellow' });
        const saved = (await api('upsert_annotation', { item: next })) || next;
        this._replaceItem(item.id, saved); this._noteEdited = false;
        this.renderLists(); this.renderHighlights(); this._notifyChanged();
      } catch (_) {}
    }

    _state() { try { return (this.hooks.state && this.hooks.state()) || {}; } catch (_) { return {}; } }
    _doc() { try { return (this.hooks.doc && this.hooks.doc()) || null; } catch (_) { return null; } }
    _items() { try { return (this.hooks.items && this.hooks.items()) || []; } catch (_) { return []; } }
    _findItem(id) { return this.items.find((x) => x && String(x.id) === String(id)) || null; }
    _replaceItem(id, obj) { this.items = this.items.map((x) => (x && String(x.id) === String(id) ? obj : x)); }
    _notifyChanged() { try { if (this.hooks.onChanged) this.hooks.onChanged(); } catch (_) {} }
    _jump(t) { try { if (this.hooks.jump) this.hooks.jump(t); } catch (_) {} }
    _toast(msg, type, ms) { if (window.RBApp && RBApp.toast) RBApp.toast(msg, type, ms); }
    _hideToolbar() { const tb = $('rd-selection-toolbar'); if (tb) tb.classList.add('hidden'); }

    async _onListClick(e) {
      const t = e.target;
      if (!t || !t.closest) return;
      const btn = t.closest('[data-act]'), row = t.closest('.bm-item,.note-item');
      if (!btn) { if (row) { const it = this._findItem(row.dataset.id); if (it) this._jump(this._targetOf(it)); } return; }
      const item = this._findItem(btn.dataset.id || (row && row.dataset.id));
      if (!item) return;
      const act = btn.dataset.act;
      try {
        if (act === 'jump') { this._jump(this._targetOf(item)); }
        else if (act === 'rename' && window.RBApp && RBApp.promptText) {
          const val = await RBApp.promptText('重命名', item.label || '');
          if (val !== null && val !== undefined) {
            const next = Object.assign({}, item, { label: String(val) });
            this._replaceItem(item.id, (await api('upsert_annotation', { item: next })) || next);
            this.renderLists();
          }
        } else if (act === 'del') {
          await api('delete_annotation', { id: item.id });
          this.items = this.items.filter((x) => String(x.id) !== String(item.id));
          if (this.editingId !== null && String(this.editingId) === String(item.id)) { this.editingId = null; const ed = $('rd-note-editor'); if (ed) ed.classList.add('hidden'); }
          this.renderLists(); this.renderHighlights(); this._notifyChanged();
        } else if (act === 'edit') { this.openNoteEditor(item); }
      } catch (err) { this._toast('操作失败：' + ((err && err.message) || err)); }
    }

    async _copySelection() {
      const text = this.pendingSel ? this.pendingSel.text : '';
      if (text) {
        try {
          if (!navigator.clipboard || !navigator.clipboard.writeText) throw new Error('no clipboard');
          await navigator.clipboard.writeText(text);
        } catch (_) {
          const ta = document.createElement('textarea');
          ta.value = text; ta.style.position = 'fixed'; ta.style.left = '-9999px'; ta.style.top = '0';
          document.body.appendChild(ta); ta.focus(); ta.select();
          try { document.execCommand('copy'); } catch (__) {}
          if (ta.parentNode) ta.parentNode.removeChild(ta);
        }
      }
      this._hideToolbar(); this._toast('已复制');
    }

    async loadBook() {
      const s = this._state(); this.editingId = null; this.pendingSel = null; this._noteEdited = false;
      if (this._autoTimer) clearTimeout(this._autoTimer);
      try { this.items = (await api('list_annotations', { bookId: s.bookId, kind: null })) || []; } catch (_) { this.items = []; }
      ['rd-note-editor', 'rd-notes-drawer', 'rd-selection-toolbar'].forEach((id) => { const el = $(id); if (el) el.classList.add('hidden'); });
      this.renderLists(); this._notifyChanged(); this.renderHighlights();
    }

    isBookmarked() {
      const s = this._state(); let startChar = 0, endChar = -1;
      try { const r = this.hooks.getPageCharRange && this.hooks.getPageCharRange(); if (r && r.length >= 2) { startChar = Number(r[0]); endChar = Number(r[1]); } } catch (_) {}
      for (const it of this.items) {
        if (!it || it.kind !== 'bookmark' || Number(it.sectionIndex) !== Number(s.sectionIndex)) continue;
        if (it.pageIndex != null && s.pageIndex != null && Number(it.pageIndex) === Number(s.pageIndex)) return it;
        let loc = null; try { loc = it.locatorJson ? JSON.parse(it.locatorJson) : null; } catch (_) {}
        const co = loc && loc.charOffset != null ? Number(loc.charOffset) : Number(it.charOffset);
        if (Number.isFinite(co) && Number.isFinite(startChar) && co >= startChar && (endChar < 0 || co < endChar)) return it;
      }
      return null;
    }

    async toggleBookmark() {
      const old = this.isBookmarked();
      try {
        if (old) {
          await api('delete_annotation', { id: old.id });
          this.items = this.items.filter((x) => String(x.id) !== String(old.id));
          this.renderLists(); this._notifyChanged(); this._toast('已移除书签'); return;
        }
        const s = this._state();
        let startChar = 0; try { const r = this.hooks.getPageCharRange && this.hooks.getPageCharRange(); if (r && r[0] != null) startChar = Number(r[0]) || 0; } catch (_) {}
        let quote = ''; try { quote = (window.RBPagerCore.textOf(this.hooks.items()) || '').slice(startChar, startChar + 90); } catch (_) {}
        let percent = 0; try { percent = Number(this.hooks.getProgressPercent && this.hooks.getProgressPercent()) || 0; } catch (_) {}
        const sectionIndex = s.sectionIndex != null ? s.sectionIndex : 0, pageIndex = s.pageIndex != null ? s.pageIndex : 0;
        const label = ((s.chapterTitle || ('第 ' + (pageIndex + 1) + ' 页')) + '').slice(0, 60);
        const locatorJson = JSON.stringify({ sectionIndex, charOffset: startChar, pageIndex, percent });
        const item = { id: null, bookId: s.bookId, kind: 'bookmark', sectionIndex, charOffset: startChar, pageIndex, label, quote, note: '', color: 'yellow', locatorJson };
        this.items.push((await api('upsert_annotation', { item })) || item);
        this.renderLists(); this._notifyChanged(); this._toast('已添加书签', 'success', 1500);
      } catch (err) { this._toast('书签操作失败：' + ((err && err.message) || err)); }
    }

    attachIframe(doc) {
      if (!doc || !doc.addEventListener) return;
      doc.addEventListener('mouseup', () => { setTimeout(() => { this._checkSelection(doc); }, 25); });
      doc.addEventListener('click', (e) => {
        const t = e.target && e.target.closest ? e.target.closest('.rb-hl-span[data-ann-id]') : null;
        if (!t) return;
        const item = this._findItem(t.dataset.annId);
        if (item) this.openNoteEditor(item);
      });
    }

    openNoteEditor(item) {
      if (!item) return;
      if (this._autoTimer) clearTimeout(this._autoTimer);
      this.editingId = item.id; this.editColor = item.color || 'yellow'; this._noteEdited = false;
      const drawer = $('rd-notes-drawer'), ed = $('rd-note-editor');
      if (drawer) drawer.classList.remove('hidden');
      if (ed) ed.classList.remove('hidden');
      const q = $('rd-note-quote'), l = $('rd-note-label'), t = $('rd-note-text');
      if (q) q.textContent = item.quote || item.label || '';
      if (l) l.value = item.label || '';
      if (t) t.value = item.note || '';
      const colors = $('rd-note-colors');
      if (colors) colors.querySelectorAll('.note-color').forEach((x) => x.classList.toggle('active', x.dataset.color === this.editColor));
      this.renderLists();
    }

    showNotesDrawer() {
      const drawer = $('rd-notes-drawer'); if (drawer) drawer.classList.remove('hidden');
      this.renderLists();
    }

    _targetOf(item) {
      let loc = null; try { loc = item.locatorJson ? JSON.parse(item.locatorJson) : null; } catch (_) {}
      const sectionIndex = loc && loc.sectionIndex != null ? loc.sectionIndex : item.sectionIndex;
      const charOffset = loc && loc.charOffset != null ? loc.charOffset : item.charOffset;
      const pageIndex = loc && loc.pageIndex != null ? loc.pageIndex : item.pageIndex;
      return { sectionIndex, charOffset, pageIndex, locatorJson: item.locatorJson };
    }

    _lastColor() { return (window.RBApp && RBApp.settings && RBApp.settings.lastHighlightColor) || 'yellow'; }
    _clearSel() { const d = this._doc(); try { if (d && d.defaultView) d.defaultView.getSelection().removeAllRanges(); } catch (_) {} }

    _checkSelection(doc) {
      const win = doc && doc.defaultView, sel = win && win.getSelection && win.getSelection();
      if (!sel || sel.rangeCount === 0 || sel.isCollapsed) { this.pendingSel = null; this._hideToolbar(); return; }
      const text = (sel.toString() || '').trim();
      if (!text || text.length > 5000) { this.pendingSel = null; this._hideToolbar(); return; }
      const range = sel.getRangeAt(0), anc = range.commonAncestorContainer, root = anc.nodeType === 1 ? anc : anc.parentNode;
      if (!root || (root.closest && root.closest('style,script,.rb-ui'))) return;
      const P = window.RBPagerCore, items = this._items();
      let textAll = '', startChar = NaN, endChar = NaN;
      try { textAll = (P && P.textOf(items)) || ''; } catch (_) {}
      try { if (items.length && P && P.charOffsetAtPoint) { startChar = P.charOffsetAtPoint(items, range.startContainer, range.startOffset); endChar = P.charOffsetAtPoint(items, range.endContainer, range.endOffset); } } catch (_) {}
      if (startChar > endChar) { const t = startChar; startChar = endChar; endChar = t; }
      if (!Number.isFinite(startChar) || !Number.isFinite(endChar) || startChar < 0 || endChar <= startChar) { const i = textAll.indexOf(text); startChar = i >= 0 ? i : Math.max(0, startChar || 0); endChar = startChar + text.length; }
      const prefix = textAll.slice(Math.max(0, startChar - 24), startChar), suffix = textAll.slice(endChar, endChar + 24); let rect = range.getBoundingClientRect();
      const _firstRects = range.getClientRects ? range.getClientRects() : []; if (_firstRects && _firstRects.length) { rect = _firstRects[0]; }
      const fr = $('rd-frame'), ir = fr ? fr.getBoundingClientRect() : { left: 0, top: 0 }, tb = $('rd-selection-toolbar');
      this.pendingSel = { text, startChar, endChar, prefix, suffix, sectionIndex: this._state().sectionIndex };
      if (!tb) return;
      const last = this._lastColor();
      tb.querySelectorAll('.hl-color').forEach((x) => x.classList.toggle('last-used', x.dataset.color === last));
      tb.classList.remove('hidden');
      const tw = tb.offsetWidth || 300, th = tb.offsetHeight || 38, vw = window.innerWidth || 800, vh = window.innerHeight || 600;
      let top = ir.top + rect.top - th - 10; if (top < 64) top = ir.top + rect.bottom + 10; top = Math.max(64, Math.min(top, vh - th - 54));
      tb.style.left = Math.round(Math.max(12, Math.min(ir.left + rect.left + rect.width / 2 - tw / 2, vw - tw - 12))) + 'px';
      tb.style.top = Math.round(Math.max(8, top)) + 'px';
    }

    _selectionItem(kind, c, underline) {
      const ps = this.pendingSel, s = this._state(), sectionIndex = ps.sectionIndex != null ? ps.sectionIndex : (s.sectionIndex != null ? s.sectionIndex : 0);
      const charOffset = Number(ps.startChar) || 0, endCharOffset = Number(ps.endChar) || 0, pageIndex = s.pageIndex != null ? s.pageIndex : 0;
      const prefix = ps.prefix || '', suffix = ps.suffix || '', quote = (ps.text || '').slice(0, 120), isUnderline = !!underline;
      const locatorJson = JSON.stringify({ sectionIndex, charOffset, endCharOffset, prefix, suffix, underline: isUnderline, quote });
      const label = kind === 'note' ? '笔记' : '高亮', note = '';
      return { id: null, bookId: s.bookId, kind, sectionIndex, charOffset, pageIndex, label, quote: (ps.text || '').slice(0, 200), note, color: c, locatorJson };
    }

    async applyHighlight(color, underline) {
      if (!this.pendingSel) { this._hideToolbar(); return; }
      const c = color || this._lastColor(), item = this._selectionItem('highlight', c, underline);
      try { this.items.push((await api('upsert_annotation', { item })) || item); } catch (_) { this._toast('保存高亮失败'); return; }
      if (color !== null) { try { if (window.RBApp && RBApp.updateSettings) await RBApp.updateSettings({ lastHighlightColor: c }, true); } catch (_) {} }
      this._hideToolbar(); this._clearSel(); this.pendingSel = null; this.renderLists(); this.renderHighlights(); this._notifyChanged();
    }

    async createNoteFromSelection() {
      if (!this.pendingSel) { this._hideToolbar(); return; }
      const item = this._selectionItem('note', this._lastColor(), false);
      let saved = null;
      try { saved = (await api('upsert_annotation', { item })) || item; } catch (_) { this._toast('保存笔记失败'); return; }
      this.items.push(saved); this._hideToolbar(); this._clearSel(); this.pendingSel = null;
      this.renderLists(); this.renderHighlights(); this._notifyChanged(); this.openNoteEditor(saved);
    }

    async saveEditor() {
      const item = this.editingId != null ? this._findItem(this.editingId) : null; if (!item) return;
      if (this._autoTimer) clearTimeout(this._autoTimer); this._noteEdited = false;
      const n = $('rd-note-text'), l = $('rd-note-label'), next = Object.assign({}, item, { note: n ? n.value : item.note || '', label: l ? l.value : item.label || '', color: this.editColor || item.color || 'yellow' });
      try { const s = (await api('upsert_annotation', { item: next })) || next; this._replaceItem(item.id, s); } catch (_) { this._toast('保存失败'); return; }
      this.renderLists(); this.renderHighlights(); this._notifyChanged(); this._toast('笔记已保存', 'success', 1600);
    }

    async deleteEditing() {
      if (this.editingId == null) return;
      const id = this.editingId;
      try { await api('delete_annotation', { id }); } catch (_) { this._toast('删除失败'); return; }
      if (this._autoTimer) clearTimeout(this._autoTimer);
      this.items = this.items.filter((x) => String(x.id) !== String(id)); this.editingId = null; this._noteEdited = false;
      const ed = $('rd-note-editor'); if (ed) ed.classList.add('hidden');
      this.renderLists(); this.renderHighlights(); this._notifyChanged();
    }

    renderLists() {
      const btn=(a,i,t)=> `<button class="bm-btn" data-act="${a}" data-id="${i}">${t}</button>`,put=(id,h)=> { const e=$(id);if(e) e.innerHTML=h;};
      const card=(x)=> { const c=normColor(x.color),id=esc(x.id);return `<div class="note-item c-${c}" data-id="${id}"><div class="nt-quote">${esc(x.quote || '（无摘录）')}</div>${x.note ? `<div class="nt-body">${esc(x.note)}</div>` : ''}<div class="nt-meta">${COLOR_CN[c]} · ${x.kind === 'note' ? '笔记' : '高亮'}</div><div class="bm-actions">${btn('edit', id, '编辑')}${btn('jump', id, '跳转')}${btn('del', id, '删除')}</div></div>`;};
      const bm=this.items.filter((x)=> x && x.kind === 'bookmark').sort((a,b)=> (a.sectionIndex - b.sectionIndex) || (a.charOffset - b.charOffset));
      const bmEmpty = (window.RBApi && window.RBApi.isWindows) ? '<div class="panel-empty">暂无书签<br>按 Ctrl+D 或点击页角丝带收藏本页</div>' : '<div class="panel-empty">暂无书签<br>按 Ctrl/⌘+D 或点击页角丝带收藏本页</div>';
      put('rd-bookmarks-list',bm.map((x)=> { const id=esc(x.id),q=x.quote ? `<div class="bm-quote">${esc(x.quote)}</div>` : '';return `<div class="bm-item" data-id="${id}"><div class="bm-title">${esc(x.label)}</div>${q}<div class="bm-meta">第 ${(x.pageIndex || 0) + 1} 页</div><div class="bm-actions">${btn('jump', id, '跳转')}${btn('rename', id, '重命名')}${btn('del', id, '删除')}</div></div>`;}).join('') || bmEmpty);
      const add=$('rd-bm-add-btn');if(add) add.textContent=this.isBookmarked() ? '✓ 本页已加书签（点击移除）' : '＋ 收藏本页';
      const ok=(x)=> x && x.kind !== 'bookmark',ns=this.items.filter((x)=> ok(x) && (this.colorFilter === 'all' || x.color === this.colorFilter)),em='<div class="panel-empty">暂无批注<br>选中文字即可高亮或添加笔记</div>';
      put('rd-notes-list',ns.map(card).join('') || em);put('rd-notes-drawer-list',this.items.filter(ok).map(card).join('') || em);
    }

        renderHighlights() {
      const d = this._doc(), s = this._state(), w = d && d.defaultView;
      // Clear any legacy CSS Custom Highlight entries so overlay rectangles never double-paint.
      try {
        const H = w && w.CSS && w.CSS.highlights;
        if (H) for (const k of Array.from(H.keys())) if (/^rb-(hl|search)-/.test(k)) H.delete(k);
        const st = d.getElementById('rb-hl-style');
        if (st) st.textContent = '';
      } catch (_) {}
      try { d.querySelectorAll('.rb-hl-overlay-item').forEach((e) => e.remove()); } catch (_) {}
      let can = false;
      try { can = !!(this.hooks.canHighlight && this.hooks.canHighlight()); } catch (_) { can = false; }
      if (!d || !can) return;
      const baseFlow = d.getElementById('rb-base-flow') || d.querySelector('.rb-base-flow');
      if (!baseFlow) return;
      const clip = baseFlow.closest('.rb-clip') || baseFlow.parentElement;
      if (!clip || !clip.getBoundingClientRect) return;
      const clipRect = clip.getBoundingClientRect(), cw = clipRect.width, ch = clipRect.height;
      if (!cw || !ch) return;
      const P = window.RBPagerCore, it = this._items();
      const BG = {
        yellow: 'rgba(255,207,43,0.42)',
        green: 'rgba(79,193,114,0.34)',
        blue: 'rgba(69,155,236,0.32)',
        pink: 'rgba(238,114,174,0.35)'
      };
      const paint = (a, b, css) => {
        if (!P || !P.rangeForSpan || !(b > a)) return;
        let rg = null;
        try { rg = P.rangeForSpan(d, it, a, b); } catch (_) { rg = null; }
        if (!rg) return;
        let rects = [];
        try { rects = Array.from(rg.getClientRects() || []); } catch (_) { return; }
        for (let i = 0; i < rects.length; i++) {
          const r = rects[i];
          if (r.width < 0.5 || r.height < 0.5) continue;
          const x = r.left - clipRect.left, y = r.top - clipRect.top;
          if (x + r.width <= 1 || x >= cw - 1 || y + r.height <= 1 || y >= ch - 1) continue;
          const el = d.createElement('div');
          el.className = 'rb-hl-overlay-item';
          el.style.cssText = 'position:absolute;pointer-events:none;z-index:2;border-radius:2px;' + css +
            ';left:' + x.toFixed(2) + 'px;top:' + y.toFixed(2) + 'px;width:' + r.width.toFixed(2) + 'px;height:' + r.height.toFixed(2) + 'px;';
          clip.appendChild(el);
        }
      };
      let allText = '';
      try { allText = (P && P.textOf(it)) || ''; } catch (_) {}
      for (const x of this.items || []) {
        if (!x || x.kind === 'bookmark' || +x.sectionIndex !== +s.sectionIndex) continue;
        let o = {};
        try { o = JSON.parse(x.locatorJson || '{}') || {}; } catch (_) {}
        let a = +(o.charOffset != null ? o.charOffset : x.charOffset);
        let b = o.endCharOffset != null ? +o.endCharOffset : NaN;
        const q = o.quote || x.quote || '';
        if (!isFinite(a)) continue;
        if (!isFinite(b) && q) { const f = Math.max(0, a - 400), j = allText.slice(f, a + 400).indexOf(q); a = j >= 0 ? f + j : a; b = a + q.length; }
        a = Math.max(0, Math.min(Math.floor(a) || 0, allText.length));
        b = Math.min(allText.length, Math.floor(b));
        if (b <= a) continue;
        const underline = !!o.underline || x.kind === 'underline';
        const bg = BG[normColor(x.color)] || BG.yellow;
        paint(a, b, underline ? 'background-color:transparent;border-bottom:2px solid #d26a4c;' : 'background-color:' + bg + ';');
      }
      const ts = this.tempSpan;
      if (ts && ts.startChar >= 0 && ts.endChar > ts.startChar) {
        paint(ts.startChar, ts.endChar, 'background-color:rgba(255,152,24,0.50);');
      }
    }

    setTempHighlight(startChar,endChar) { this.tempSpan=(startChar >= 0 && endChar > startChar) ? { startChar,endChar } : null;this.renderHighlights();}
    clearTemp() { this.tempSpan=null;this.renderHighlights();}

    async exportData(format) {
      if(!this.items.length) { this._toast('当前没有可导出的书签或批注');return;}
      const t=this._state().bookTitle || '',ext=format === 'json' ? 'json' : 'md';
      const content=ext === 'json' ? JSON.stringify({ bookTitle: t,exportedAt: new Date().toISOString(),items: this.items },null,2) : '# 《'+(t || '书籍')+'》书签与笔记\n\n'+this.items.map((x)=> [(x.kind === 'bookmark' ? '## 🔖 '+(x.label || '') : '## '+(COLOR_FULL[x.color] || '黄色')+' '+(x.kind === 'note' ? '笔记' : '高亮')),x.quote ? '> '+x.quote : '',x.note || '','第 '+((x.pageIndex || 0)+1)+' 页'].filter(Boolean).join('\n\n')).join('\n\n');
      const defaultName=(t || 'book').replace(/[^\w\u4e00-\u9fa5]/g,'_')+'.'+ext;
      try{ const p=await api('pick_save_path',{ defaultName });if(p) { await api('save_text_file',{ path: p,content });this._toast('导出成功','success');} } catch(_){}
    }
  }

  window.RBMarks=RBMarks;
})();
