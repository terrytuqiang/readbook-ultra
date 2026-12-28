(function () {
  'use strict';
  const $ = (id) => document.getElementById(id);
  const api = (cmd, args) => window.RBApi.invoke(cmd, args || {});
  const listen = (ev, cb) => { try { return window.RBApi.listen(ev, cb); } catch (_) { return function () {}; } };
  const isWin = () => !!(window.RBApi && window.RBApi.isWindows);
  const fixUrl = (u) => (window.RBApi && window.RBApi.fixProtocolUrl) ? window.RBApi.fixProtocolUrl(u) : u;
  const DEFAULTS = {
    uiTheme: 'auto', librarySort: 'recent', animStyle: 'curl', fontSize: 19,
    theme: 'paper', eyeRestMinutes: 20, autoHideToolbar: true,
    libraryLayout: 'grid', fontFamily: 'serif', lineHeight: 1.75, paragraphSpacing: 0.75,
    letterSpacing: 0.02, pageWidth: 760, marginX: 56, fontWeight: 400, columns: 1,
    flowMode: 'page', textIndent: true, verticalWriting: false, useBookStyles: true,
    soundEffect: false, warmth: 12, brightness: 100, imageDim: 0, customBg: '#F7F4EE',
    customFg: '#2C2824', lastHighlightColor: 'yellow'
  };
  const state = {
    view: 'all', query: '', filterFormat: '', filterTag: '', sort: 'recent', layout: 'grid',
    selectedId: null, inReader: false, opening: false, bookmarks: [], bmQuery: '', metaId: null,
    importing: 0, modalToken: 0
  };
  const pending = new Map();
  let readyResolve;
  const readyPromise = new Promise((r) => { readyResolve = r; });

  function esc(s) {
    return String(s == null ? '' : s).replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
  }
  function fmtBytes(n) {
    n = Number(n) || 0;
    if (n < 1024) return n + ' B';
    if (n < 1048576) return (n / 1024).toFixed(1) + ' KB';
    if (n < 1073741824) return (n / 1048576).toFixed(1) + ' MB';
    return (n / 1073741824).toFixed(2) + ' GB';
  }
  function fmtAgo(ts) {
    if (!ts) return '尚未阅读';
    const now = Date.now() / 1000;
    const d = Math.max(0, now - ts);
    if (d < 60) return '刚刚';
    if (d < 3600) return Math.floor(d / 60) + ' 分钟前';
    if (d < 86400) return Math.floor(d / 3600) + ' 小时前';
    if (d < 7 * 86400) return Math.floor(d / 86400) + ' 天前';
    const dt = new Date(ts * 1000);
    return (dt.getMonth() + 1) + '月' + dt.getDate() + '日';
  }
  function icon(name, size) {
    try { if (window.RBIcons && window.RBIcons.icon) return window.RBIcons.icon(name, size || 16); } catch (_) {}
    return '';
  }
  function fmtLabel(b) {
    const p = Math.round((Number(b.progress) || 0) * 100);
    return p >= 95 ? '已读完' : (p > 0 ? '已读 ' + p + '%' : (b.format || '').toUpperCase());
  }
  function bookTags(b) {
    return String(b.tag || '').split(/[,，、]/).map((s) => s.trim()).filter(Boolean);
  }

  function showModal(id) {
    document.querySelectorAll('.modal').forEach((m) => m.classList.add('hidden'));
    const m = $(id);
    const bd = $('modal-backdrop');
    if (bd) bd.classList.remove('hidden');
    if (m) m.classList.remove('hidden');
    state.modalToken++;
  }
  function closeModal(id, result) {
    const m = id ? $(id) : document.querySelector('.modal:not(.hidden)');
    if (m) m.classList.add('hidden');
    const stillOpen = Array.from(document.querySelectorAll('.modal')).some((el) => !el.classList.contains('hidden'));
    const bd = $('modal-backdrop');
    if (!stillOpen && bd) bd.classList.add('hidden');
    state.modalToken++;
    if (result && result.rejecter) { result.rejecter(result.value); return; }
  }
  function rejectAllModals() {
    pending.forEach((fn, key) => { pending.delete(key); fn(); });
  }
  function isModalOpen() {
    return !!document.querySelector('.modal:not(.hidden)') || !($('context-menu') && $('context-menu').classList.contains('hidden'));
  }
  function hideContextMenu() {
    const cm = $('context-menu');
    if (cm) cm.classList.add('hidden');
  }

  const app = {
    books: [],
    settings: Object.assign({}, DEFAULTS),
    pendingJump: null,
    ready() { return readyPromise; },
    escapeHtml: esc,
    formatBytes: fmtBytes,
    formatTimeAgo: fmtAgo,
    isModalOpen,
    async updateSettings(patch, persist) {
      app.settings = Object.assign({}, app.settings, patch || {});
      try { if (window.RBTheme) window.RBTheme.applyChrome(app.settings); } catch (_) {}
      window.dispatchEvent(new CustomEvent('rb-settings-changed', { detail: app.settings }));
      if (persist !== false) {
        try { await api('save_settings', { settings: app.settings }); }
        catch (e) { app.toast('保存设置失败：' + (e.message || e), 'error'); }
      }
      return app.settings;
    },
    toast(message, type, ms) {
      const box = $('toast-container');
      if (!box) return;
      const el = document.createElement('div');
      el.className = 'toast toast-' + (type || 'info');
      el.textContent = String(message == null ? '' : message);
      box.appendChild(el);
      setTimeout(() => {
        el.classList.add('toast-out');
        setTimeout(() => el.remove(), 260);
      }, ms || (type === 'error' ? 5000 : 3200));
    },
    confirm(title, message, okText) {
      return new Promise((resolve) => {
        pending.set('confirm-modal', () => resolve(false));
        $('confirm-title').textContent = title || '确认';
        $('confirm-message').textContent = message || '';
        $('confirm-ok').textContent = okText || '确定';
        showModal('confirm-modal');
        const done = (v) => {
          if (!pending.has('confirm-modal')) return;
          pending.delete('confirm-modal');
          closeModal('confirm-modal');
          resolve(v);
        };
        $('confirm-ok').onclick = () => done(true);
        $('confirm-cancel').onclick = () => done(false);
        setTimeout(() => $('confirm-ok').focus(), 30);
      });
    },
    promptText(title, value, placeholder) {
      return new Promise((resolve) => {
        pending.set('text-prompt-modal', () => resolve(null));
        const input = $('text-prompt-input');
        $('text-prompt-title').textContent = title || '输入';
        input.value = value || '';
        input.placeholder = placeholder || '';
        showModal('text-prompt-modal');
        const done = (v) => {
          if (!pending.has('text-prompt-modal')) return;
          pending.delete('text-prompt-modal');
          closeModal('text-prompt-modal');
          resolve(v);
        };
        $('text-prompt-ok').onclick = () => done(input.value);
        $('text-prompt-cancel').onclick = () => done(null);
        input.onkeydown = (e) => {
          if (e.key === 'Enter') { e.preventDefault(); done(input.value); }
        };
        setTimeout(() => { input.focus(); input.select(); }, 30);
      });
    },
    promptPassword(title) {
      return new Promise((resolve) => {
        pending.set('password-modal', () => resolve(null));
        const input = $('password-input');
        $('password-title').textContent = title || '输入文档密码';
        input.value = '';
        showModal('password-modal');
        const done = (v) => {
          if (!pending.has('password-modal')) return;
          pending.delete('password-modal');
          closeModal('password-modal');
          resolve(v);
        };
        $('password-submit').onclick = () => done(input.value);
        $('password-cancel').onclick = () => done(null);
        input.onkeydown = (e) => {
          if (e.key === 'Enter') { e.preventDefault(); done(input.value); }
        };
        setTimeout(() => input.focus(), 30);
      });
    },
    showInfo(title, html, actions) {
      $('info-title').textContent = title || '提示';
      $('info-body').innerHTML = html || '';
      const box = $('info-actions');
      box.innerHTML = '';
      (actions || []).forEach((a) => {
        const btn = document.createElement('button');
        btn.className = 'btn ' + (a.primary ? 'btn-primary' : 'btn-ghost');
        btn.textContent = a.label;
        btn.onclick = () => a.onClick(btn);
        box.appendChild(btn);
      });
      showModal('info-modal');
    },
  };

  function matchesView(b, v) {
    if (v === 'recent') return (b.lastReadAt || 0) > 0;
    if (v === 'favorites') return !!b.favorite;
    if (v === 'unread') return (b.progress || 0) < 0.02 || !b.lastReadAt;
    if (v === 'finished') return (b.progress || 0) >= 0.95;
    return true;
  }
  function viewTitle(v) {
    return { all: '全部书籍', recent: '最近阅读', favorites: '我的收藏', unread: '未读', finished: '已读完', bookmarks: '全部书签' }[v] || '全部书籍';
  }
  function getFilteredBooks() {
    const q = state.query.trim().toLowerCase();
    let list = app.books.filter((b) => {
      if (state.view !== 'bookmarks' && !matchesView(b, state.view)) return false;
      if (state.filterFormat && String(b.format).toLowerCase() !== state.filterFormat.toLowerCase()) return false;
      if (state.filterTag && !bookTags(b).some((t) => t === state.filterTag)) return false;
      if (q) {
        const hay = (b.title + ' ' + (b.author || '') + ' ' + (b.tag || '') + ' ' + (b.format || '')).toLowerCase();
        if (!hay.includes(q)) return false;
      }
      return true;
    });
    const s = state.sort;
    list.sort((a, b) => {
      if (s === 'title') return String(a.title).localeCompare(String(b.title), 'zh-Hans-CN');
      if (s === 'author') return String(a.author || '').localeCompare(String(b.author || ''), 'zh-Hans-CN');
      if (s === 'format') return String(a.format).localeCompare(String(b.format)) || String(a.title).localeCompare(String(b.title), 'zh-Hans-CN');
      if (s === 'added') return (b.addedAt || 0) - (a.addedAt || 0);
      return ((b.lastReadAt || 0) - (a.lastReadAt || 0)) || ((b.addedAt || 0) - (a.addedAt || 0));
    });
    return list;
  }
  function renderSidebar() {
    document.querySelectorAll('.lib-nav-item[data-lib-view]').forEach((btn) => {
      btn.classList.toggle('active', btn.dataset.libView === state.view);
    });
    const cAll = $('count-all'), cRec = $('count-recent'), cFav = $('count-favorites'),
      cUn = $('count-unread'), cFin = $('count-finished'), cBm = $('count-bookmarks');
    if (cAll) cAll.textContent = app.books.length;
    if (cRec) cRec.textContent = app.books.filter((b) => b.lastReadAt > 0).length;
    if (cFav) cFav.textContent = app.books.filter((b) => b.favorite).length;
    if (cUn) cUn.textContent = app.books.filter((b) => matchesView(b, 'unread')).length;
    if (cFin) cFin.textContent = app.books.filter((b) => matchesView(b, 'finished')).length;
    if (cBm) cBm.textContent = state.bmCount != null ? state.bmCount : (app.books.reduce((s, b) => s + (b.bookmarkCount || 0), 0));

    const fmtMap = new Map();
    const tagMap = new Map();
    app.books.forEach((b) => {
      const f = String(b.format || 'other').toLowerCase();
      fmtMap.set(f, (fmtMap.get(f) || 0) + 1);
      bookTags(b).forEach((t) => tagMap.set(t, (tagMap.get(t) || 0) + 1));
    });
    const fl = $('lib-format-list');
    if (fl) {
      fl.innerHTML = '';
      Array.from(fmtMap.entries()).sort((a, b) => b[1] - a[1]).forEach(([fmt, n]) => {
        const btn = document.createElement('button');
        btn.className = 'filter-chip' + (state.filterFormat === fmt ? ' active' : '');
        btn.innerHTML = '<span class="fc-name">' + esc(fmt.toUpperCase()) + '</span><span class="fc-count">' + n + '</span>';
        btn.onclick = () => {
          state.filterFormat = state.filterFormat === fmt ? '' : fmt;
          renderLibrary();
        };
        fl.appendChild(btn);
      });
    }
    const tl = $('lib-tag-list');
    if (tl) {
      tl.innerHTML = '';
      const tags = Array.from(tagMap.entries()).sort((a, b) => b[1] - a[1]);
      if (!tags.length) {
        tl.innerHTML = '<div class="filter-empty">右键书籍可添加标签</div>';
      } else {
        tags.forEach(([tag, n]) => {
          const btn = document.createElement('button');
          btn.className = 'filter-chip' + (state.filterTag === tag ? ' active' : '');
          btn.innerHTML = '<span class="fc-name">' + esc(tag) + '</span><span class="fc-count">' + n + '</span>';
          btn.onclick = () => {
            state.filterTag = state.filterTag === tag ? '' : tag;
            renderLibrary();
          };
          tl.appendChild(btn);
        });
      }
    }
  }
  function cardHtml(b) {
    const pct = Math.min(100, Math.max(0, Math.round((Number(b.progress) || 0) * 100)));
    const fmt = esc(String(b.format || '').toUpperCase());
    return '<article class="book-card' + (b.id === state.selectedId ? ' selected' : '') + '" data-id="' + b.id + '" tabindex="0">' +
      '<div class="bc-cover-wrap"><img class="bc-cover" loading="eager" decoding="async" src="' + esc(fixUrl(b.coverUrl) || '') + '" alt="' + esc(b.title) + '">' +
      '<span class="bc-format fmt-' + esc(String(b.format || '').toLowerCase()) + '">' + fmt + '</span>' +
      '<button class="bc-fav' + (b.favorite ? ' active' : '') + '" title="' + (b.favorite ? '取消收藏' : '收藏') + '">★</button>' +
      (b.bookmarkCount ? '<span class="bc-bm" title="书签数">' + b.bookmarkCount + '</span>' : '') +
      '</div><div class="bc-info"><div class="bc-title">' + esc(b.title) + '</div>' +
      '<div class="bc-author">' + esc(b.author || '未知作者') + '</div>' +
      '<div class="bc-progress"><div class="bc-progress-fill" style="width:' + pct + '%"></div></div>' +
      '<div class="bc-meta">' + esc(fmtLabel(b)) + (b.lastReadAt ? ' · ' + esc(fmtAgo(b.lastReadAt)) : '') + '</div></div></article>';
  }
  function renderContinue() {
    const sec = $('lib-continue-section');
    const row = $('lib-continue-row');
    const list = app.books.filter((b) => (b.lastReadAt || 0) > 0).sort((a, b) => b.lastReadAt - a.lastReadAt).slice(0, 6);
    const show = (state.view === 'all' || state.view === 'recent') && !state.query.trim() && list.length > 0;
    if (sec) sec.classList.toggle('hidden', !show);
    if (!row || !show) return;
    row.innerHTML = list.map((b) => {
      const pct = Math.min(100, Math.max(0, Math.round((b.progress || 0) * 100)));
      return '<div class="continue-card" data-id="' + b.id + '">' +
        '<img class="cc-cover" loading="eager" decoding="async" src="' + esc(fixUrl(b.coverUrl) || '') + '" alt="">' +
        '<div class="cc-info"><div class="cc-title">' + esc(b.title) + '</div>' +
        '<div class="cc-author">' + esc(b.author || '未知作者') + '</div>' +
        '<div class="cc-bar"><div class="cc-bar-fill" style="width:' + pct + '%"></div></div>' +
        '<div class="cc-foot"><span class="cc-pct">' + pct + '%' + (b.progressLabel ? ' · ' + esc(b.progressLabel) : '') + '</span>' +
        '<button class="btn btn-primary btn-sm cc-go">继续阅读</button></div></div></div>';
    }).join('');
    row.querySelectorAll('.continue-card').forEach((el) => {
      const id = Number(el.dataset.id);
      el.querySelector('.cc-go').onclick = (e) => { e.stopPropagation(); app.openBookById(id); };
      el.ondblclick = () => app.openBookById(id);
    });
  }
  function renderLibrary() {
    renderSidebar();
    renderContinue();
    const isBm = state.view === 'bookmarks';
    $('lib-books-section').classList.toggle('hidden', isBm);
    $('lib-bookmarks-view').classList.toggle('hidden', !isBm);
    if (isBm) { renderBookmarks(); return; }
    const list = getFilteredBooks();
    const box = $('lib-books-container');
    box.className = state.layout === 'list' ? 'book-list' : 'book-grid';
    $('lib-layout-grid').classList.toggle('active', state.layout !== 'list');
    $('lib-layout-list').classList.toggle('active', state.layout === 'list');
    $('lib-section-title').textContent = state.filterFormat ? state.filterFormat.toUpperCase() :
      (state.filterTag ? '标签：' + state.filterTag : viewTitle(state.view));
    $('lib-result-count').textContent = list.length + ' 本';
    box.innerHTML = list.map(cardHtml).join('');
    const empty = $('lib-empty-state');
    const isEmpty = list.length === 0;
    empty.classList.toggle('hidden', !isEmpty);
    box.classList.toggle('hidden', isEmpty);
    const h = empty.querySelector('h2');
    const lead = empty.querySelector('.empty-lead');
    if (isEmpty && app.books.length > 0) {
      if (h) h.textContent = '没有匹配的书籍';
      if (lead) lead.textContent = '试试清空搜索词、切换左侧视图或清除格式/标签筛选。';
    } else {
      if (h) h.textContent = '你的私人书架，轻装上阵';
      if (lead) lead.innerHTML = '把喜欢的书放进来。极速打开、温柔护眼、仿真翻页，<br>' + (isWin() ? '阅读进度和书签永远保存在你自己的电脑上。' : '阅读进度和书签永远保存在你自己的 Mac 上。');
    }
    $('lib-status-text').textContent = '共 ' + app.books.length + ' 本书 · 当前显示 ' + list.length + ' 本 · 本地模式，引用原文件';
    box.querySelectorAll('.book-card').forEach((el) => {
      const id = Number(el.dataset.id);
      el.addEventListener('click', (e) => {
        if (e.target.closest('.bc-fav')) return;
        state.selectedId = id;
        box.querySelectorAll('.book-card.selected').forEach((n) => n.classList.remove('selected'));
        el.classList.add('selected');
      });
      el.addEventListener('dblclick', (e) => {
        if (e.target.closest('.bc-fav')) return;
        app.openBookById(id);
      });
      el.addEventListener('contextmenu', (e) => { e.preventDefault(); openContextMenu(e.clientX, e.clientY, id); });
    });
    box.querySelectorAll('.bc-fav').forEach((btn) => {
      btn.onclick = (e) => {
        e.stopPropagation();
        toggleFavorite(Number(btn.closest('.book-card').dataset.id));
      };
    });
  }
  async function refreshBookmarks() {
    try {
      const all = await api('list_annotations', { bookId: null, kind: 'bookmark' });
      state.bookmarks = Array.isArray(all) ? all.filter((a) => a.kind === 'bookmark') : [];
    } catch (e) { state.bookmarks = []; }
    state.bmCount = state.bookmarks.length;
    if ($('count-bookmarks')) $('count-bookmarks').textContent = state.bmCount;
  }
  function renderBookmarks() {
    const box = $('lib-bookmarks-list');
    const q = (state.bmQuery || '').trim().toLowerCase();
    $('lib-status-text').textContent = '全部书签 · ' + state.bookmarks.length + ' 条';
    if (!state.bookmarks.length) {
      box.innerHTML = '<div class="panel-empty" style="padding:48px;text-align:center;color:#8A8178">还没有书签。阅读时点顶部书签按钮或' + (isWin() ? '按 Ctrl+D 即可添加。' : '按 ⌘D 即可添加。') + '</div>';
      return;
    }
    const items = state.bookmarks.filter((a) => !q || ((a.label || '') + ' ' + (a.quote || '') + ' ' + (a.bookTitle || '')).toLowerCase().includes(q));
    box.innerHTML = items.map((a) => {
      const b = app.books.find((x) => x.id === a.bookId);
      return '<div class="g-bm-item" data-id="' + a.id + '">' +
        '<div class="gbm-book"><span class="gbm-badge">' + esc((a.bookFormat || (b && b.format) || '').toUpperCase()) + '</span>' + esc(a.bookTitle || (b && b.title) || '未命名书籍') + '</div>' +
        '<div class="gbm-label">' + esc(a.label || '书签') + '</div>' +
        (a.quote ? '<blockquote class="gbm-quote">' + esc(a.quote) + '</blockquote>' : '') +
        '<div class="gbm-foot"><span class="gbm-time">' + esc(fmtAgo(a.createdAt)) + '</span>' +
        '<span class="gbm-ops"><button class="btn btn-ghost btn-sm" data-act="del">删除</button>' +
        '<button class="btn btn-primary btn-sm" data-act="open">跳转阅读</button></span></div></div>';
    }).join('') || '<div class="panel-empty" style="padding:40px;text-align:center">没有匹配的书签</div>';
    box.querySelectorAll('.g-bm-item').forEach((el) => {
      const item = state.bookmarks.find((x) => String(x.id) === el.dataset.id);
      if (!item) return;
      el.querySelector('[data-act="open"]').onclick = () => {
        app.pendingJump = { sectionIndex: item.sectionIndex || 0, charOffset: item.charOffset || 0, pageIndex: item.pageIndex || 0, locatorJson: item.locatorJson || '', bookId: item.bookId, annotation: item };
        app.openBookById(item.bookId);
      };
      el.querySelector('[data-act="del"]').onclick = async () => {
        try { await api('delete_annotation', { id: item.id }); await refreshBookmarks(); renderBookmarks(); app.toast('书签已删除', 'success'); }
        catch (e) { app.toast('删除失败：' + (e.message || e), 'error'); }
      };
    });
  }
  async function toggleFavorite(id) {
    const b = app.books.find((x) => x.id === id);
    if (!b) return;
    try {
      const updated = await api('update_book_meta', { id: b.id, title: null, author: null, favorite: !b.favorite, tag: null });
      const i = app.books.findIndex((x) => x.id === id);
      if (updated && i >= 0) app.books[i] = updated; else b.favorite = !b.favorite;
      renderLibrary();
    } catch (e) { app.toast('操作失败：' + (e.message || e), 'error'); }
  }
  function openContextMenu(x, y, id) {
    const b = app.books.find((item) => item.id === id);
    const cm = $('context-menu');
    if (!b || !cm) return;
    state.selectedId = id;
    cm.innerHTML = '';
    const add = (label, fn, cls) => {
      const btn = document.createElement('button');
      btn.className = 'menu-item' + (cls ? ' ' + cls : '');
      btn.textContent = label;
      btn.onclick = () => { hideContextMenu(); fn(); };
      cm.appendChild(btn);
    };
    const sep = () => { const d = document.createElement('div'); d.className = 'menu-sep'; cm.appendChild(d); };
    add(b.progress > 0 ? '继续阅读' : '打开阅读', () => app.openBookById(id));
    add(b.favorite ? '取消收藏' : '加入收藏', () => toggleFavorite(id));
    add('编辑书籍信息…', () => openMetadata(b));
    sep();
    add(isWin() ? '在资源管理器中显示' : '在 Finder 中显示', () => runCmd('reveal_in_finder', { path: b.path }, isWin() ? '已请求在资源管理器中显示' : '已请求 Finder 显示'));
    add('用系统默认应用打开', () => runCmd('open_with_external', { path: b.path }));
    sep();
    add('从书库移除…', async () => {
      const ok = await app.confirm('从书库移除？', '只从 ReadBook 书库中移除「' + b.title + '」的记录，绝不会删除电脑上的原文件。确定继续吗？', '移除记录');
      if (!ok) return;
      try { await api('remove_books', { ids: [id] }); await app.refreshBooks(); app.toast('已从书库移除（原文件保留）', 'success'); }
      catch (e) { app.toast('移除失败：' + (e.message || e), 'error'); }
    }, 'danger');
    cm.classList.remove('hidden');
    const rect = cm.getBoundingClientRect();
    cm.style.left = Math.max(8, Math.min(x, window.innerWidth - rect.width - 10)) + 'px';
    cm.style.top = Math.max(8, Math.min(y, window.innerHeight - rect.height - 10)) + 'px';
  }
  async function runCmd(cmd, args, okMsg) {
    try { await api(cmd, args); if (okMsg) app.toast(okMsg, 'success'); }
    catch (e) { app.toast(e.message || String(e), 'error'); }
  }
  function openMetadata(b) {
    state.metaId = b.id;
    $('meta-cover-img').src = fixUrl(b.coverUrl) || '';
    $('meta-title-input').value = b.title || '';
    $('meta-author-input').value = b.author || '';
    $('meta-tag-input').value = b.tag || '';
    $('meta-file-path').textContent = (b.path || '') + '  ·  ' + fmtBytes(b.fileSize);
    showModal('metadata-modal');
    $('meta-save-btn').onclick = async () => {
      const tags = bookTags({ tag: $('meta-tag-input').value }).join(', ');
      try {
        const updated = await api('update_book_meta', {
          id: state.metaId, title: $('meta-title-input').value.trim() || b.title,
          author: $('meta-author-input').value.trim(), favorite: null, tag: tags
        });
        const i = app.books.findIndex((x) => x.id === state.metaId);
        if (updated && i >= 0) app.books[i] = updated;
        closeModal('metadata-modal');
        renderLibrary();
        app.toast('书籍信息已保存', 'success');
      } catch (e) { app.toast('保存失败：' + (e.message || e), 'error'); }
    };
  }
  app.refreshBooks = async function () {
    try {
      const list = await api('list_books', {});
      app.books = Array.isArray(list) ? list : [];
      refreshBookmarks().then(() => { if (state.view === 'bookmarks') renderBookmarks(); renderSidebar(); });
      renderLibrary();
    } catch (e) { app.toast('读取书库失败：' + (e.message || e), 'error'); }
  };

  app.importPaths = async function (paths) {
    const list = (paths || []).filter(Boolean);
    if (!list.length) return { imported: 0, skipped: 0, failed: [], books: [], firstBookId: null };
    const bar = $('import-progress-bar'), txt = $('import-progress-text'), fill = $('import-progress-fill');
    state.importing++;
    if (bar) bar.classList.remove('hidden');
    if (txt) txt.textContent = '正在导入 ' + list.length + ' 个项目…';
    if (fill) fill.style.width = '2%';
    const un = listen('import-progress', (pl) => {
      const p = pl || {};
      const pct = p.total ? Math.min(100, Math.round((p.current / p.total) * 100)) : 10;
      if (fill) fill.style.width = pct + '%';
      if (txt) txt.textContent = (p.stage || '正在导入') + ' (' + (p.current || 0) + '/' + (p.total || 0) + ') ' + String(p.path || '').split('/').pop();
    });
    try {
      const report = await api('import_paths', { paths: list });
      await app.refreshBooks();
      const imp = report.imported || 0, skip = report.skipped || 0, fail = (report.failed || []).length;
      app.toast('导入完成：成功 ' + imp + ' 本，跳过 ' + skip + ' 本' + (fail ? '，失败 ' + fail + ' 本' : ''), fail ? 'warn' : 'success', 4200);
      if (fail) {
        const rows = (report.failed || []).slice(0, 12).map((f) => '<li style="margin-bottom:6px"><code style="font-size:12px;word-break:break-all">' + esc(f.path) + '</code><br><span style="color:#B86B35">' + esc(String(f.error || '').replace(/^\[[A-Z_]+\]\s*/, '')) + '</span></li>').join('');
        app.showInfo('部分书籍未能导入', '<p>失败 ' + fail + ' 本（不会删除原文件）。常见原因：文件受 DRM 保护、文件损坏或格式暂不支持。</p><ul style="padding-left:20px;line-height:1.5">' + rows + '</ul>' + (fail > 12 ? '<p class="muted-small">…其余 ' + (fail - 12) + ' 条略</p>' : ''), []);
      }
      return report;
    } catch (e) {
      app.toast('导入失败：' + (e.message || e), 'error');
      return { imported: 0, skipped: 0, failed: [{ path: '', error: String(e.message || e) }], books: [], firstBookId: null };
    } finally {
      try { if (typeof un === 'function') un(); } catch (_) {}
      state.importing--;
      if (!state.importing && bar) bar.classList.add('hidden');
    }
  };
  async function pickImportFiles() {
    try { const files = await api('pick_files', {}); if (files && files.length) return await app.importPaths(files); }
    catch (e) { app.toast('选择文件失败：' + (e.message || e), 'error'); }
    return null;
  }
  async function pickImportFolder() {
    try { const folder = await api('pick_folder', {}); if (folder) return await app.importPaths([folder]); }
    catch (e) { app.toast('选择文件夹失败：' + (e.message || e), 'error'); }
    return null;
  }
  async function openDirectFiles() {
    try {
      const files = await api('pick_files', {});
      if (!files || !files.length) return;
      const report = await app.importPaths(files);
      if (report && report.firstBookId != null) {
        await app.openBookById(report.firstBookId);
        if (files.length > 1) app.toast('已打开第一本，其余 ' + (files.length - 1) + ' 本已加入书库', 'info', 4500);
      } else if (report) {
        await app.openBookById(null, { path: files[0] });
      }
    } catch (e) { app.toast('打开失败：' + (e.message || e), 'error'); }
  }
  app.openBookById = async function (id, opts) {
    opts = opts || {};
    if (state.opening) return null;
    state.opening = true;
    try {
      let password = opts.password != null ? opts.password : null;
      let info = null;
      for (;;) {
        try {
          info = await api('open_book', {
            bookId: id != null ? id : null, path: opts.path || null, password: password,
            addToLibrary: opts.addToLibrary != null ? opts.addToLibrary : null
          });
          break;
        } catch (err) {
          const code = err.code || (String(err.message || '').match(/^\[([A-Z_]+)\]/) || [])[1] || '';
          const clean = String(err.message || err).replace(/^\[[A-Z_]+\]\s*/, '');
          if (code === 'LOCKED') {
            password = await app.promptPassword(password ? '密码不正确，请重新输入' : '文档受密码保护，请输入打开密码');
            if (password == null) return null;
            continue;
          }
          if (code === 'DRM') {
            const book = app.books.find((b) => b.id === id) || (opts.path ? { path: opts.path } : null);
            const isKindle = book && /\.(mobi|prc|azw3?|kfx)$/i.test(book.path || '');
            const acts = [];
            if (book && book.path) {
              acts.push({ label: isWin() ? '在资源管理器中显示' : '在 Finder 中显示', onClick: () => { closeModal('info-modal'); runCmd('reveal_in_finder', { path: book.path }); } });
              acts.push({ label: '用系统默认应用打开', primary: true, onClick: () => { closeModal('info-modal'); runCmd('open_with_external', { path: book.path }); } });
            }
            app.showInfo('此书受 DRM 版权保护，无法直接打开',
              '<div class="drm-note" style="line-height:1.75">' +
              '<p><strong>为什么不能直接阅读？</strong></p>' +
              '<p>该文件带有 DRM（数字版权管理）加密保护。为保护内容创作者版权并遵守法律法规，ReadBook Ultra 不破解、不绕过任何 DRM 机制。</p>' +
              '<p><strong>合法阅读建议：</strong></p><ul style="padding-left:20px">' +
              (isKindle
                ? '<li>若这是您从 Amazon 购买的书籍，建议直接使用本机 <strong>Kindle 应用</strong>或 Kindle 设备阅读（' + (isWin() ? '可在资源管理器中找到后用 Kindle 打开' : '可在 Finder 中找到后用 Kindle 打开') + '）。</li>'
                : (isWin() ? '<li>请在系统默认阅读器（如 Kindle 应用）等官方客户端中打开阅读。</li>' : '<li>请在购买平台对应的官方阅读器（如 Apple Books、Kindle 应用等）中打开阅读。</li>')) +
              '<li>使用您自己拥有合法权利、且未加 DRM 保护的 EPUB / MOBI / AZW3 / PDF 版本导入书库。</li></ul>' +
              '<p class="muted-small" style="color:#8A8178;font-size:12px">技术详情：' + esc(clean) + '</p></div>', acts);
            return null;
          }
          if (code === 'NO_CALIBRE') {
            app.showInfo('未检测到本机 Calibre', '<p>此格式需要调用本机已安装的 Calibre（ebook-convert）进行非 DRM 格式转换。请先安装 Calibre，或改用 EPUB 等原生格式。</p><p class="muted-small">' + esc(clean) + '</p>', []);
            return null;
          }
          if (code === 'UNSUPPORTED') {
            app.showInfo('暂无法阅读此文件', '<p>文件可能已损坏、内容为空，或该子格式暂未支持。</p><p class="muted-small">' + esc(clean) + '</p>', []);
            return null;
          }
          app.toast('打开失败：' + clean, 'error', 5000);
          return null;
        }
      }
      state.inReader = true;
      $('library-view').classList.add('hidden');
      $('reader-view').classList.remove('hidden');
      document.body.classList.add('in-reader');
      try { if (window.RBTheme) window.RBTheme.applyChrome(app.settings); } catch (_) {}
      try {
        await window.RBReader.open(info);
      } catch (openErr) {
        try { if (window.RBReader && window.RBReader.close) await window.RBReader.close(); } catch (_) {}
        state.inReader = false;
        document.body.classList.remove('in-reader');
        $('reader-view').classList.add('hidden');
        $('library-view').classList.remove('hidden');
        app.toast('阅读器初始化失败：' + (openErr && openErr.message || openErr), 'error', 5000);
        return null;
      }
      const b = app.books.find((x) => x.id === (info.bookId || id));
      if (b) b.lastReadAt = Math.floor(Date.now() / 1000);
      return info;
    } finally { state.opening = false; }
  };
  app.openBookPath = async function (path, opts) {
    let b = app.books.find((x) => x.path === path);
    if (!b) {
      try {
        const rep = await api('import_paths', { paths: [path] });
        await app.refreshBooks();
        b = app.books.find((x) => x.path === path) || (rep.firstBookId != null ? app.books.find((x) => x.id === rep.firstBookId) : null);
      } catch (_) {}
    }
    return app.openBookById(b ? b.id : null, Object.assign({ path: path }, opts || {}));
  };
  app.backToLibrary = async function () {
    if (!state.inReader && $('reader-view').classList.contains('hidden')) return;
    try { if (window.RBReader && window.RBReader.close) await window.RBReader.close(); } catch (_) {}
    state.inReader = false;
    document.body.classList.remove('in-reader');
    $('reader-view').classList.add('hidden');
    $('library-view').classList.remove('hidden');
    try { if (window.RBTheme) window.RBTheme.applyChrome(app.settings); } catch (_) {}
    await app.refreshBooks();
  };
  function optHtml(val, label, cur) {
    return '<option value="' + esc(val) + '"' + (String(cur) === String(val) ? ' selected' : '') + '>' + esc(label) + '</option>';
  }
  app.openSettingsModal = function () {
    const s = app.settings;
    $('settings-body').innerHTML =
      '<div class="settings-section"><h4>外观与书库</h4>' +
      '<div class="setting-row"><label>界面外观</label><select class="select-full" data-set="uiTheme">' +
      optHtml('auto', '跟随系统', s.uiTheme) + optHtml('light', '浅色（暖纸）', s.uiTheme) + optHtml('dark', '深色', s.uiTheme) + '</select></div>' +
      '<div class="setting-row"><label>默认排序方式</label><select class="select-full" data-set="librarySort">' +
      [['recent', '最近阅读'], ['added', '最近添加'], ['title', '书名'], ['author', '作者'], ['format', '格式']].map(([v, l]) => optHtml(v, l, s.librarySort)).join('') + '</select></div>' +
      '<div class="setting-row"><label>书库布局</label><select class="select-full" data-set="libraryLayout">' +
      optHtml('grid', '封面网格', s.libraryLayout) + optHtml('list', '列表视图', s.libraryLayout) + '</select></div></div>' +
      '<div class="settings-section"><h4>阅读与护眼默认值</h4>' +
      '<div class="setting-row"><label>默认护眼主题</label><select class="select-full" data-set="theme">' +
      [['paper', '纸白'], ['sepia', '暖纸 Sepia'], ['green', '豆绿护眼'], ['cream', '奶油杏'], ['quiet', '静灰 Paper'], ['dark', '夜间墨灰'], ['oled', '纯黑 OLED'], ['auto', '跟随系统']].map(([v, l]) => optHtml(v, l, s.theme)).join('') + '</select></div>' +
      '<div class="setting-row"><label>默认翻页动画</label><select class="select-full" data-set="animStyle">' +
      [['curl', '仿真卷曲（3D 纸页）'], ['slide', '滑动'], ['cover', '覆盖'], ['fade', '淡入淡出'], ['none', '无动画（极速）']].map(([v, l]) => optHtml(v, l, s.animStyle)).join('') + '</select></div>' +
      '<div class="setting-grid-2"><div class="setting-row"><label>默认字号 <output id="cfg-fs-out">' + Number(s.fontSize) + ' px</output></label>' +
      '<input type="range" min="13" max="32" step="1" data-set="fontSize" value="' + Number(s.fontSize) + '"></div>' +
      '<div class="setting-row"><label>20-20-20 护眼提醒</label><select class="select-full" data-set="eyeRestMinutes">' +
      optHtml('0', '关闭', s.eyeRestMinutes) + optHtml('20', '每 20 分钟', s.eyeRestMinutes) + optHtml('30', '每 30 分钟', s.eyeRestMinutes) + optHtml('45', '每 45 分钟', s.eyeRestMinutes) + '</select></div></div>' +
      '<label class="toggle-row"><input type="checkbox" data-set="autoHideToolbar"' + (s.autoHideToolbar ? ' checked' : '') + '><span>自动隐藏阅读顶栏（鼠标移至顶部时显示）</span></label>' +
      '<label class="toggle-row"><input type="checkbox" data-set="textIndent"' + (s.textIndent ? ' checked' : '') + '><span>段落首行缩进</span></label>' +
      '</div>';
    $('settings-body').querySelectorAll('[data-set]').forEach((el) => {
      const key = el.dataset.set;
      const handler = () => {
        let v = el.type === 'checkbox' ? el.checked : el.value;
        if (key === 'fontSize' || key === 'eyeRestMinutes') v = Number(v);
        if (key === 'fontSize') { const o = $('cfg-fs-out'); if (o) o.textContent = v + ' px'; }
        app.updateSettings({ [key]: v });
        if (key === 'librarySort') { state.sort = v; $('lib-sort-select').value = v; renderLibrary(); }
        if (key === 'libraryLayout') { state.layout = v; renderLibrary(); }
      };
      el.addEventListener(el.type === 'range' || el.type === 'checkbox' ? 'input' : 'change', handler);
      if (el.type === 'range') el.addEventListener('change', handler);
    });
    const licSection = document.createElement('div');
    licSection.className = 'settings-section';
    licSection.innerHTML = '<h4>关于与开源许可</h4><p class="muted-small">ReadBook Ultra 开源许可：MIT OR Apache-2.0</p><button type="button" class="btn btn-soft btn-block" id="settings-view-licenses">查看开源许可与第三方组件声明</button>';
    $('settings-body').appendChild(licSection);
    const licBtn = document.getElementById('settings-view-licenses');
    if (licBtn) licBtn.addEventListener('click', () => app.showLicenses());
    showModal('settings-modal');
  };

  app.showLicenses = async function () {
    app.showInfo('开源许可与第三方组件声明', '<p>正在加载许可信息…</p>', []);
    let info = null;
    try { info = await api('get_license_notices', {}); } catch (e) { app.showInfo('开源许可', '<p>读取许可信息失败：' + esc(String(e && e.message || e)) + '</p>', []); return; }
    const mit = esc(info.mitLicense || '');
    const apache = esc(info.apacheLicense || '');
    const third = esc(info.thirdParty || '');
    const preStyle = "white-space:pre-wrap;word-break:break-word;font-size:11.5px;line-height:1.55;background:rgba(127,127,127,.08);padding:12px;border-radius:8px;max-height:32vh;overflow:auto;margin:6px 0 10px";
    const html = "<div>" +
      "<p><strong>ReadBook Ultra v" + esc(info.version || "") + "</strong> · " + esc(info.copyright || "") + "</p>" +
      "<p>本软件源代码采用 <strong>" + esc(info.license || "MIT OR Apache-2.0") + "</strong> 双许可授权，你可以任选其中一种许可证使用、修改和分发。第三方组件与运行库遵循其各自的许可证（见下方完整声明）。</p>" +
      "<p style=\"font-size:12.5px;opacity:.85\">说明：Calibre / LibreOffice 等仅在用户已安装时作为独立外部程序调用，不捆绑、不静态链接其 GPL/MPL 代码；本软件不破解、不绕过任何电子书 DRM。</p>" +
      "<details open><summary style=\"cursor:pointer;font-weight:600;margin:8px 0\">第三方组件许可声明（点击展开/收起）</summary><pre style=\"" + preStyle + "\">" + third + "</pre></details>" +
      "<details><summary style=\"cursor:pointer;font-weight:600;margin:8px 0\">MIT License（项目双许可之一）</summary><pre style=\"" + preStyle + "\">" + mit + "</pre></details>" +
      "<details><summary style=\"cursor:pointer;font-weight:600;margin:8px 0\">Apache License 2.0（项目双许可之二）</summary><pre style=\"" + preStyle + "\">" + apache + "</pre></details>" +
      "</div>";
    app.showInfo('关于与开源许可', html, []);
    setTimeout(() => { const wrap = document.querySelector('#info-body'); if (wrap) { wrap.style.maxHeight = '62vh'; wrap.style.overflowY = 'auto'; } }, 0);
  };

  app.showShortcuts = function () {
    const groups = isWin() ? [
      ['书库通用', [['Ctrl+O', '打开文件直接阅读'], ['Ctrl+Shift+O', '导入书籍到书库'], ['Ctrl+,', '偏好设置'], ['双击 / Enter', '打开选中书籍'], ['右键', '书籍更多操作'], ['Esc', '关闭弹窗 / 菜单']]],
      ['阅读翻页', [['← / →', '上一页 / 下一页'], ['Space / Shift+Space', '下一页 / 上一页'], ['PageUp / PageDown', '上一页 / 下一页'], ['Ctrl+M', '分页 / 连续滚动'], ['Ctrl+Enter / F11', '全屏切换']]],
      ['书签与批注', [['Ctrl+D', '添加 / 移除本页书签'], ['Alt+H', '用上次颜色高亮选区'], ['Ctrl+Shift+B', '书签列表'], ['Ctrl+Shift+N', '批注侧栏']]],
      ['导航与检索', [['Ctrl+F', '书内搜索'], ['Ctrl+G / Ctrl+Shift+G', '下一处 / 上一处'], ['Ctrl+T', '目录抽屉'], ['Ctrl+[ / Ctrl+]', '跳转后退 / 前进'], ['Esc', '关闭阅读弹层 / 返回书库']]]
    ] : [
      ['书库通用', [['⌘ O', '打开文件直接阅读'], ['⌘ ⇧ O', '导入书籍到书库'], ['⌘ ,', '偏好设置'], ['双击 / Enter', '打开选中书籍'], ['右键', '书籍更多操作'], ['Esc', '关闭弹窗 / 菜单']]],
      ['阅读翻页', [['← / →', '上一页 / 下一页'], ['Space / Shift+Space', '下一页 / 上一页'], ['PageUp / PageDown', '上一页 / 下一页'], ['⌃ ⌘ M', '分页 / 连续滚动'], ['⌘ ⏎ / ⌃ ⌘ F', '原生全屏']]],
      ['书签与批注', [['⌘ D', '添加 / 移除本页书签'], ['⌥ H', '用上次颜色高亮选区'], ['⇧ ⌘ B', '书签列表'], ['⇧ ⌘ N', '批注侧栏']]],
      ['导航与检索', [['⌘ F', '书内搜索'], ['⌘ G / ⇧ ⌘ G', '下一处 / 上一处'], ['⌘ T', '目录抽屉'], ['⌘ [ / ⌘ ]', '跳转后退 / 前进'], ['Esc', '关闭阅读弹层 / 返回书库']]]
    ];
    $('shortcuts-body').innerHTML = '<div class="shortcut-grid">' + groups.map((g) =>
      '<div class="shortcut-group"><h4>' + esc(g[0]) + '</h4>' + g[1].map(([k, d]) =>
        '<div class="shortcut-item"><span class="sc-desc">' + esc(d) + '</span><kbd>' + esc(k) + '</kbd></div>').join('') + '</div>'
    ).join('') + '</div>';
    showModal('shortcuts-modal');
  };

  async function exportBookmarksJson() {
    const list = state.bookmarks.filter((a) => {
      const q = (state.bmQuery || '').trim().toLowerCase();
      return !q || ((a.label || '') + ' ' + (a.quote || '') + ' ' + (a.bookTitle || '')).toLowerCase().includes(q);
    });
    if (!list.length) { app.toast('当前没有可导出的书签', 'info'); return; }
    try {
      const path = await api('pick_save_path', { defaultName: 'ReadBook-书签.json' });
      if (!path) return;
      await api('save_text_file', { path, content: JSON.stringify(list, null, 2) });
      app.toast('已导出 ' + list.length + ' 条书签到 JSON', 'success');
    } catch (e) { app.toast('导出失败：' + (e.message || e), 'error'); }
  }
  function dismissModalEl(m) {
    if (!m) return;
    const id = m.id;
    if (pending.has(id)) {
      const fn = pending.get(id);
      pending.delete(id);
      fn();
    }
    m.classList.add('hidden');
    const stillOpen = Array.from(document.querySelectorAll('.modal')).some((el) => !el.classList.contains('hidden'));
    if (!stillOpen && $('modal-backdrop')) $('modal-backdrop').classList.add('hidden');
  }
  function bindEvents() {
    const on = (id, ev, fn) => { const el = $(id); if (el) el.addEventListener(ev, fn); };
    on('lib-sidebar-toggle', 'click', () => {
      const sb = $('lib-sidebar');
      sb.classList.toggle('collapsed');
      sb.style.display = sb.classList.contains('collapsed') ? 'none' : '';
    });
    on('lib-search-input', 'input', (e) => {
      state.query = e.target.value || '';
      $('lib-search-clear').classList.toggle('hidden', !state.query);
      renderLibrary();
    });
    on('lib-search-clear', 'click', () => {
      const inp = $('lib-search-input');
      inp.value = ''; state.query = '';
      $('lib-search-clear').classList.add('hidden');
      renderLibrary();
      inp.focus();
    });
    on('lib-layout-grid', 'click', () => { state.layout = 'grid'; app.updateSettings({ libraryLayout: 'grid' }); renderLibrary(); });
    on('lib-layout-list', 'click', () => { state.layout = 'list'; app.updateSettings({ libraryLayout: 'list' }); renderLibrary(); });
    on('lib-sort-select', 'change', (e) => { state.sort = e.target.value; app.updateSettings({ librarySort: state.sort }); renderLibrary(); });
    on('lib-import-btn', 'click', pickImportFiles);
    on('lib-add-files-bottom', 'click', pickImportFiles);
    on('empty-import-btn', 'click', pickImportFiles);
    on('lib-import-folder-btn', 'click', pickImportFolder);
    on('lib-add-folder-bottom', 'click', pickImportFolder);
    on('empty-folder-btn', 'click', pickImportFolder);
    on('lib-open-btn', 'click', openDirectFiles);
    on('empty-open-btn', 'click', openDirectFiles);
    on('lib-settings-btn', 'click', () => app.openSettingsModal());
    document.querySelectorAll('.lib-nav-item[data-lib-view]').forEach((btn) => {
      btn.addEventListener('click', () => {
        state.view = btn.dataset.libView || 'all';
        state.filterFormat = ''; state.filterTag = '';
        if (state.view === 'bookmarks') refreshBookmarks().then(() => renderLibrary());
        else renderLibrary();
      });
    });
    on('lib-bookmarks-search', 'input', (e) => { state.bmQuery = e.target.value || ''; renderBookmarks(); });
    on('lib-bookmarks-export', 'click', exportBookmarksJson);
    on('settings-close-btn', 'click', () => closeModal('settings-modal'));
    on('shortcuts-close-btn', 'click', () => closeModal('shortcuts-modal'));
    on('open-shortcuts-btn', 'click', () => app.showShortcuts());
    on('info-ok-btn', 'click', () => closeModal('info-modal'));
    on('meta-cancel-btn', 'click', () => closeModal('metadata-modal'));
    on('settings-reset-btn', 'click', async () => {
      await app.updateSettings(Object.assign({}, DEFAULTS));
      state.sort = DEFAULTS.librarySort; state.layout = DEFAULTS.libraryLayout;
      $('lib-sort-select').value = state.sort;
      renderLibrary();
      app.openSettingsModal();
      app.toast('已恢复默认设置（书籍数据不受影响）', 'success');
    });
    document.querySelectorAll('[data-close-modal]').forEach((btn) => {
      btn.addEventListener('click', () => {
        const target = $(btn.getAttribute('data-close-modal')) || btn.closest('.modal');
        dismissModalEl(target);
      });
    });
    document.addEventListener('click', (e) => {
      if (!e.target.closest('#context-menu')) hideContextMenu();
    });
    document.addEventListener('contextmenu', (e) => {
      if (!e.target.closest('.book-card') && !e.target.closest('#context-menu')) hideContextMenu();
    });
    document.addEventListener('keydown', (e) => {
      const w = isWin();
      if (w && (e.key === 'F11' || e.code === 'F11') && $('reader-view') && $('reader-view').classList.contains('hidden')) {
        e.preventDefault();
        if (window.RBReader && window.RBReader.toggleFullscreen) window.RBReader.toggleFullscreen();
        return;
      }
      if (e.key === 'Escape') {
        const cm = $('context-menu');
        if (cm && !cm.classList.contains('hidden')) { hideContextMenu(); e.preventDefault(); return; }
        const openModals = Array.from(document.querySelectorAll('.modal:not(.hidden)'));
        if (openModals.length) { dismissModalEl(openModals[openModals.length - 1]); e.preventDefault(); return; }
        return;
      }
      const libVisible = !$('library-view').classList.contains('hidden') && ($('reader-view').classList.contains('hidden') || state.inReader === false);
      if (!libVisible || isModalOpen()) return;
      const k = (e.key || '').toLowerCase();
      const mod = e.metaKey || (w && e.ctrlKey && !e.altKey);
      const tag = (e.target && e.target.tagName || '').toLowerCase();
      const inField = tag === 'input' || tag === 'textarea' || tag === 'select' || (e.target && e.target.isContentEditable);
      if (inField && !w) return;
      if (mod && (k === 'o' || e.key === ',' || k === '，')) {
        e.preventDefault();
        if (k === 'o' && !e.shiftKey) openDirectFiles();
        else if (k === 'o' && e.shiftKey) pickImportFiles();
        else app.openSettingsModal();
        return;
      }
      if (inField) return;
      if (e.key === 'Enter' && state.selectedId != null) { e.preventDefault(); app.openBookById(state.selectedId); }
    });
  }
  function bindDragDrop() {
    const overlay = $('lib-drop-overlay');
    const showOv = (v) => { if (overlay) overlay.classList.toggle('hidden', !v); };
    listen('tauri://drag-enter', () => showOv(true));
    listen('tauri://drag-leave', () => showOv(false));
    listen('tauri://drag-drop', (pl) => {
      showOv(false);
      const paths = (pl && pl.paths) || [];
      if (paths.length) app.importPaths(paths);
    });
    let dragDepth = 0;
    document.addEventListener('dragover', (e) => { e.preventDefault(); });
    document.addEventListener('dragenter', (e) => {
      if (e.dataTransfer && Array.from(e.dataTransfer.types || []).includes('Files')) { dragDepth++; showOv(true); }
    });
    document.addEventListener('dragleave', () => { dragDepth = Math.max(0, dragDepth - 1); if (!dragDepth) showOv(false); });
    document.addEventListener('drop', (e) => {
      e.preventDefault(); dragDepth = 0; showOv(false);
      const files = e.dataTransfer ? Array.from(e.dataTransfer.files || []) : [];
      const paths = files.map((f) => f.path).filter(Boolean);
      if (paths.length) app.importPaths(paths);
    });
  }
  async function handleExternalPaths(paths) {
    const list = (paths || []).filter(Boolean);
    if (!list.length) return;
    try {
      const rep = await app.importPaths(list);
      if (rep && rep.firstBookId != null) {
        await app.openBookById(rep.firstBookId);
        if (list.length > 1) app.toast('已打开第一本，其余 ' + (list.length - 1) + ' 本已加入书库', 'info', 4500);
      } else if (list.length) {
        await app.openBookPath(list[0]);
        if (list.length > 1) app.toast('其余 ' + (list.length - 1) + ' 个文件已加入书库', 'info', 4500);
      }
    } catch (e) { app.toast('打开文件失败：' + (e.message || e), 'error'); }
  }

  let initPromise = null;
  async function showMainWindow() {
    try { await api('window_action', { action: 'show' }); } catch (_) {}
  }
  function smallPaintDelay(ms) {
    return new Promise((resolve) => setTimeout(resolve, ms || 24));
  }
  async function init() {
    bindEvents();
    bindDragDrop();
    listen('open-paths', (pl) => {
      const paths = Array.isArray(pl) ? pl : (pl && pl.paths) || [];
      handleExternalPaths(paths);
    });
    // Fetch settings and external-open startup paths concurrently.
    const settingsPromise = api('get_settings', {}).then((v) => v, () => null);
    const startInfoPromise = api('app_start_info', {}).then((v) => v, () => null);
    try {
      const saved = await settingsPromise;
      app.settings = Object.assign({}, DEFAULTS, saved || {});
    } catch (_) {
      app.settings = Object.assign({}, DEFAULTS);
    }
    state.sort = app.settings.librarySort || 'recent';
    state.layout = app.settings.libraryLayout || 'grid';
    const sortSel = $('lib-sort-select');
    if (sortSel) {
      const exists = Array.from(sortSel.options).some((o) => o.value === state.sort);
      sortSel.value = exists ? state.sort : 'recent';
    }
    try { if (window.RBTheme) window.RBTheme.applyChrome(app.settings); } catch (_) {}
    if (window.RBApi && window.RBApi.onWindowResize) {
      try { window.RBApi.onWindowResize(() => {}); } catch (_) {}
    }
    try { renderSidebar(); } catch (_) {}

    const start = await startInfoPromise;
    if (start && window.RBApi && window.RBApi.confirmPlatform) {
      try { window.RBApi.confirmPlatform(start); } catch (_) {}
    }
    const openPaths = start && Array.isArray(start.openPaths) ? start.openPaths.filter(Boolean) : [];
    if (openPaths.length) {
      // External / CLI file open: show real app chrome right away while opening reader directly.
      // Note: rAF does NOT fire while window is hidden, so never gate window.show() on rAF.
      const booksPromise = app.refreshBooks().catch(() => {});
      await smallPaintDelay(20);
      await showMainWindow();
      await handleExternalPaths(openPaths).catch(() => {});
      await booksPromise;
      try { renderSidebar(); } catch (_) {}
      if (!state.inReader) { try { renderLibrary(); } catch (_) {} }
      readyResolve(app);
    } else {
      await app.refreshBooks().catch(() => {});
      try { renderSidebar(); } catch (_) {}
      try { renderLibrary(); } catch (_) {}
      readyResolve(app);
      await smallPaintDelay(20);
      await showMainWindow();
    }
    return app;
  }

  window.RBApp = app;
  window.addEventListener('DOMContentLoaded', () => {
    if (!initPromise) {
      initPromise = init().catch((err) => {
        try { window.RBApi && window.RBApi.invoke && window.RBApi.invoke('frontend_log', { level: 'error', message: 'library init: ' + (err && err.stack || err) }); } catch (_) {}
        readyResolve(app);
        showMainWindow();
      });
    }
  });
})();
