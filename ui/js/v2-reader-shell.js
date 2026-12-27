(function () {
  'use strict';

  var mounted = false;
  var coreRef = null;
  var currentPanel = 'toc';
  var thumbsRendered = false;
  var thumbsSig = "";
  var PANELS = ['toc', 'thumbs', 'bookmarks', 'notes', 'search'];
  var search = { query: "", caseSensitive: false, results: [], idx: -1, timer: null, seq: 0 };
  var acc = 0;
  var accTimer = null;
  var lastTrigger = 0;
  var lastMouseY = 999;
  var hideTimer = null;
  var lastMoveTs = 0;

  function R() { return window.RBReader || coreRef || null; }
  function S() { var r = R(); return r && r.state ? r.state : null; }
  function app() { return window.RBApp || {}; }
  function $(id) { return document.getElementById(id); }
  function esc(s) {
    var str = String(s == null ? "" : s);
    var a = app();
    return a.escapeHtml ? a.escapeHtml(str) : str;
  }
  function toast(msg, type, ms) { var a = app(); if (a.toast) a.toast(msg, type, ms); }
  function isHidden(el) { return !el || el.classList.contains('hidden'); }
  function show(el) { if (el) el.classList.remove('hidden'); }
  function hide(el) { if (el) el.classList.add('hidden'); }
  function on(el, ev, fn, opts) { if (el && el.addEventListener) el.addEventListener(ev, fn, opts); }
  function closestRow(target, sel, root) {
    var el = target && target.closest ? target.closest(sel) : null;
    return el && root && root.contains(el) ? el : null;
  }

  function activePanel() {
    for (var i = 0; i < PANELS.length; i++) {
      if (!isHidden($('rd-panel-' + PANELS[i]))) return PANELS[i];
    }
    return currentPanel;
  }

  function syncTabsOnly(name) {
    currentPanel = name;
    var tabs = document.querySelectorAll('#rd-sidebar-tabs .rd-side-tab');
    for (var i = 0; i < tabs.length; i++) {
      if (tabs[i].dataset.rdPanel === name) tabs[i].classList.add('active');
      else tabs[i].classList.remove('active');
    }
  }

  function syncToggleBtns() {
    var open = !isHidden($('rd-sidebar'));
    var cur = activePanel();
    var t = $('rd-toc-toggle');
    var n = $('rd-annotations-btn');
    if (t) t.classList.toggle('active', open && cur === 'toc');
    if (n) n.classList.toggle('active', open && cur === 'notes');
  }

  function switchPanel(name) {
    var sb = $('rd-sidebar');
    if (!sb) return;
    syncTabsOnly(name);
    show(sb);
    for (var i = 0; i < PANELS.length; i++) {
      var el = $('rd-panel-' + PANELS[i]);
      if (PANELS[i] === name) show(el); else hide(el);
    }
    var st = S();
    if (name === 'thumbs') renderThumbs();
    if ((name === 'bookmarks' || name === 'notes') && st && st.marks && st.marks.renderLists) {
      try { st.marks.renderLists(); } catch (e) {}
    }
    if (name === 'search') {
      var sideIn = $('rd-side-search-input');
      if (sideIn && search.query && sideIn.value !== search.query) sideIn.value = search.query;
    }
    syncToggleBtns();
  }

  function flattenTree(list, out, depth, pdfMode) {
    if (!list || !list.length) return;
    for (var i = 0; i < list.length; i++) {
      var item = list[i];
      if (!item) continue;
      var lv = typeof item.level === 'number' && item.level > 0 ? item.level : depth;
      if (pdfMode) {
        out.push({ label: item.label || '', page: Number(item.page) || 0, level: lv });
      } else {
        out.push({ label: item.label || '', sec: Number(item.sectionIndex) || 0, frag: item.fragment || "", level: lv });
      }
      if (item.children && item.children.length) flattenTree(item.children, out, lv + 1, pdfMode);
    }
  }

  function renderToc() {
    var tree = $('rd-toc-tree');
    var empty = $('rd-toc-empty');
    if (!tree) return;
    var st = S();
    var info = st && st.info ? st.info : null;
    var html = "";
    if (info) {
      if (st.isPdf && info.pdf && info.pdf.outline && info.pdf.outline.length) {
        var flatPdf = [];
        flattenTree(info.pdf.outline, flatPdf, 0, true);
        var labels = info.pdf.pageLabels || [];
        for (var i = 0; i < flatPdf.length; i++) {
          var p = flatPdf[i];
          var pl = labels[p.page] != null && labels[p.page] !== "" ? labels[p.page] : (p.page + 1);
          html += "<div class='toc-item' data-page='" + p.page + "' style='padding-left:" + (10 + p.level * 14) + "px'>";
          html += "<span class='toc-label'>" + esc(p.label) + "</span><span class='toc-page'>" + esc(pl) + "</span></div>";
        }
      } else {
        var flat = [];
        flattenTree(info.toc || [], flat, 0, false);
        for (var j = 0; j < flat.length; j++) {
          var it = flat[j];
          html += "<div class='toc-item' data-sec='" + it.sec + "' data-frag='" + esc(it.frag) + "' style='padding-left:" + (10 + it.level * 14) + "px'>";
          html += "<span class='toc-label'>" + esc(it.label) + "</span><span class='toc-page'></span></div>";
        }
      }
      if (!html && info.sections && info.sections.length) {
        var secs = info.sections.slice(0, 400);
        for (var k = 0; k < secs.length; k++) {
          var label = secs[k].label || ('第 ' + (k + 1) + ' 节');
          html += "<div class='toc-item' data-sec='" + k + "' data-frag='' style='padding-left:10px'>";
          html += "<span class='toc-label'>" + esc(label) + "</span><span class='toc-page'></span></div>";
        }
      }
    }
    tree.innerHTML = html;
    if (html) hide(empty); else show(empty);
    onPositionChanged();
  }

  function updateTocActive() {
    var st = S();
    var tree = $('rd-toc-tree');
    if (!st || !tree) return;
    var rows = tree.querySelectorAll('.toc-item');
    var best = null;
    var bestPage = -1;
    for (var i = 0; i < rows.length; i++) {
      rows[i].classList.remove('active');
      var ds = rows[i].dataset;
      if (ds.page !== undefined && ds.page !== "") {
        var pg = Number(ds.page);
        if (pg <= st.curPage && pg >= bestPage) { bestPage = pg; best = rows[i]; }
      } else if (!best && (Number(ds.sec) || 0) === (Number(st.curSec) || 0)) {
        best = rows[i];
      }
    }
    if (best) {
      best.classList.add('active');
      if (!isHidden($('rd-sidebar'))) {
        try { best.scrollIntoView({ block: 'nearest' }); } catch (e) {}
      }
    }
  }

  function updateThumbActive() {
    var st = S();
    var grid = $('rd-thumbs-grid');
    if (!st || !grid || !thumbsRendered) return;
    var items = grid.querySelectorAll('.thumb-item');
    for (var i = 0; i < items.length; i++) {
      var ds = items[i].dataset;
      var hit = (ds.page !== undefined && ds.page !== "")
        ? Number(ds.page) === st.curPage
        : (Number(ds.sec) || 0) === (Number(st.curSec) || 0);
      items[i].classList.toggle('active', hit);
    }
  }

  function onPositionChanged() {
    updateTocActive();
    updateThumbActive();
  }

  function onOpened() {
    closeSearch(true);
    thumbsRendered = false;
    thumbsSig = "";
    var grid = $('rd-thumbs-grid');
    if (grid) grid.innerHTML = "";
    renderToc();
    if (!isHidden($('rd-sidebar'))) switchPanel('toc');
    else {
      syncTabsOnly('toc');
      for (var i = 0; i < PANELS.length; i++) {
        if (PANELS[i] === 'toc') show($('rd-panel-toc'));
        else hide($('rd-panel-' + PANELS[i]));
      }
    }
    syncToggleBtns();
    revealChrome();
  }

  function renderThumbs() {
    var grid = $('rd-thumbs-grid');
    var st = S();
    if (!grid || !st || !st.info) return;
    var info = st.info;
    var sig = String(info.sessionId || "") + ':' + (st.isPdf ? 'pdf' : 'ref');
    if (thumbsRendered && thumbsSig === sig) { updateThumbActive(); return; }
    var html = "";
    if (st.isPdf) {
      var total = (info.pdf && info.pdf.pageCount) ? Number(info.pdf.pageCount) : 0;
      if (!total && info.sections) total = info.sections.length;
      var limit = Math.min(total, 400);
      var sid = encodeURIComponent(info.sessionId || "");
      var rbpdfBase = (window.RBApi && window.RBApi.protocolBase) ? window.RBApi.protocolBase('rbpdf') : ((navigator.userAgent || '').indexOf('Windows') >= 0 ? 'http://rbpdf.localhost' : 'rbpdf://localhost');
      for (var p = 0; p < limit; p++) {
        var src = rbpdfBase + '/' + sid + '/' + p + '?w=240';
        html += "<div class='thumb-item' data-page='" + p + "'><img loading='lazy' decoding='async' src='" + src + "'>";
        html += "<div class='thumb-cap'>第 " + (p + 1) + " 页</div></div>";
      }
      if (total > 400) {
        html += "<div style='grid-column:1/-1;padding:10px;text-align:center;font-size:12px;opacity:.75'>页数较多，可使用页码跳转</div>";
      }
    } else {
      var secs = info.sections || [];
      var n = Math.min(secs.length, 300);
      for (var i = 0; i < n; i++) {
        var num = ('0' + (i + 1)).slice(-2);
        var label = secs[i].label || ('第 ' + (i + 1) + ' 节');
        html += "<div class='thumb-item' data-sec='" + i + "'><div class='thumb-box'>" + num + "</div>";
        html += "<div class='thumb-cap'>" + esc(label) + "</div></div>";
      }
    }
    grid.innerHTML = html;
    thumbsRendered = true;
    thumbsSig = sig;
    updateThumbActive();
  }

  function openSearch() {
    show($('rd-searchbar'));
    setTimeout(function () {
      var inp = $('rd-search-input');
      if (inp) {
        try { inp.focus(); inp.select(); } catch (e) {}
      }
    }, 30);
  }

  function clearSearchMarks() {
    var st = S();
    var r = R();
    if (st && st.marks && st.marks.clearTemp) {
      try { st.marks.clearTemp(); } catch (e) {}
    }
    if (r && r.clearPdfHitRects) {
      try { r.clearPdfHitRects(); } catch (e) {}
    }
  }

  function closeSearch(silent) {
    hide($('rd-searchbar'));
    if (search.timer) { clearTimeout(search.timer); search.timer = null; }
    search.seq++;
    search.results = [];
    search.idx = -1;
    search.query = "";
    var cnt = $('rd-search-count');
    if (cnt) cnt.textContent = '0 / 0';
    var list = $('rd-side-search-list');
    if (list) list.innerHTML = "";
    var mainIn = $('rd-search-input');
    var sideIn = $('rd-side-search-input');
    if (mainIn) mainIn.value = "";
    if (sideIn) sideIn.value = "";
    clearSearchMarks();
  }

  function renderSearchList() {
    var list = $('rd-side-search-list');
    if (!list) return;
    var html = "";
    for (var i = 0; i < search.results.length; i++) {
      var h = search.results[i] || {};
      var title = h.title || ('第 ' + ((Number(h.sectionIndex) || 0) + 1) + ' 章');
      var cls = i === search.idx ? 'sr-item active' : 'sr-item';
      html += "<div class='" + cls + "' data-idx='" + i + "'><div class='sr-title'>" + esc(title) + "</div>";
      html += "<div class='sr-snippet'>" + esc(h.snippet || "") + "</div></div>";
    }
    list.innerHTML = html;
  }

  function doSearch(q) {
    q = String(q || "").trim();
    var cnt = $('rd-search-count');
    if (!q) {
      search.query = "";
      search.results = [];
      search.idx = -1;
      search.seq++;
      if (cnt) cnt.textContent = '0 / 0';
      renderSearchList();
      clearSearchMarks();
      return;
    }
    search.query = q;
    var mainIn = $('rd-search-input');
    var sideIn = $('rd-side-search-input');
    if (mainIn && mainIn.value !== q) mainIn.value = q;
    if (sideIn && sideIn.value !== q) sideIn.value = q;
    var st = S();
    if (!st || !st.info || !window.RBApi || !window.RBApi.invoke) return;
    var mySeq = ++search.seq;
    if (cnt) cnt.textContent = '搜索中…';
    window.RBApi.invoke('search_in_book', {
      sessionId: st.info.sessionId,
      query: q,
      maxResults: 200,
      caseSensitive: search.caseSensitive
    }).then(function (hits) {
      if (mySeq !== search.seq) return;
      hits = hits || [];
      search.results = hits;
      search.idx = hits.length ? 0 : -1;
      renderSearchList();
      if (hits.length > 0) gotoHit(0, false);
      else {
        if (cnt) cnt.textContent = '0 / 0';
        toast('未找到该关键词', 'info', 1800);
      }
    }).catch(function () {
      if (mySeq !== search.seq) return;
      search.results = [];
      search.idx = -1;
      renderSearchList();
      if (cnt) cnt.textContent = '0 / 0';
      toast('搜索失败', 'error', 1800);
    });
  }

  function stepSearch(delta) {
    if (!search.results.length) return;
    var len = search.results.length;
    var idx = (search.idx + delta + len) % len;
    gotoHit(idx, true);
  }

  function pageForOffset(st, offset) {
    try {
      var PC = window.RBPagerCore;
      if (!PC || !PC.pageForCharOffset || !PC.collectTextNodes) return -1;
      var doc = st.stageDoc || null;
      if (!doc) {
        var ifr = document.querySelector('#rd-stage iframe, #rd-stage-area iframe, iframe.reader-frame');
        if (ifr && ifr.contentDocument) doc = ifr.contentDocument;
      }
      if (!doc) return -1;
      var mEl = doc.getElementById('rb-measure-flow');
      var items = mEl ? PC.collectTextNodes(doc, mEl) : st.baseItems;
      var p = PC.pageForCharOffset(doc, items || st.baseItems, st.layout, offset);
      return typeof p === 'number' ? p : -1;
    } catch (e) { return -1; }
  }

  function gotoHit(i, saveHist) {
    var hits = search.results;
    if (!hits || i < 0 || i >= hits.length) return;
    var hit = hits[i] || {};
    var r = R();
    var st = S();
    if (!r || !st) return;
    search.idx = i;
    var cnt = $('rd-search-count');
    if (cnt) cnt.textContent = (i + 1) + ' / ' + hits.length;
    var list = $('rd-side-search-list');
    if (list) {
      var items = list.querySelectorAll('.sr-item');
      for (var k = 0; k < items.length; k++) {
        items[k].classList.toggle('active', Number(items[k].dataset.idx) === i);
      }
    }
    if (st.isPdf) {
      (async function () {
        try {
          var pg = Number(hit.pageIndex) || 0;
          var target = { pageIndex: pg };
          if (saveHist && r.jumpTo) await r.jumpTo(target);
          else if (r.renderLocation) await r.renderLocation(target, { animate: false });
          if (r.setPdfHitRects) r.setPdfHitRects(pg, hit.rects || []);
        } catch (e) {}
      })();
      return;
    }
    (async function () {
      try {
        var approx = Math.max(0, Number(hit.charOffset) || 0);
        var secIdx = Number(hit.sectionIndex) || 0;
        if (saveHist && r.jumpTo) await r.jumpTo({ sectionIndex: secIdx, charOffset: approx });
        else if (r.renderLocation) await r.renderLocation({ sectionIndex: secIdx, charOffset: approx }, { animate: false });
        var found = approx;
        var PC = window.RBPagerCore;
        if (PC && PC.textOf) {
          var txt = PC.textOf(st.baseItems || []);
          var q = search.query;
          if (q) {
            var pos = txt.indexOf(q, Math.max(0, approx - 300));
            if (pos >= 0 && pos <= approx + 500) found = pos;
            else {
              found = txt.indexOf(q);
              if (found < 0) found = approx;
            }
          }
          if (Math.abs(found - approx) > 80 && r.renderLocation) {
            var pg = pageForOffset(st, found);
            if (pg < 0 || pg !== st.curPage) {
              await r.renderLocation({ sectionIndex: secIdx, charOffset: found }, { animate: false });
            }
          }
        }
        if (found >= 0 && st.marks && st.marks.setTempHighlight) {
          st.marks.setTempHighlight(found, found + search.query.length);
        }
      } catch (e) {}
    })();
  }

  function scheduleSearch(q) {
    if (search.timer) clearTimeout(search.timer);
    search.timer = setTimeout(function () {
      search.timer = null;
      doSearch(q);
    }, 260);
  }

  function bindStaticButtons() {
    var a = app();
    on($('rd-back-btn'), 'click', function () { if (a.backToLibrary) a.backToLibrary(); });
    on($('rd-toc-toggle'), 'click', function () {
      if (!isHidden($('rd-sidebar')) && activePanel() === 'toc') { hide($('rd-sidebar')); syncToggleBtns(); }
      else switchPanel('toc');
    });
    on($('rd-annotations-btn'), 'click', function () {
      if (!isHidden($('rd-sidebar')) && activePanel() === 'notes') { hide($('rd-sidebar')); syncToggleBtns(); }
      else switchPanel('notes');
    });
    function toggleBm() {
      var st = S();
      if (st && st.marks && st.marks.toggleBookmark) st.marks.toggleBookmark();
    }
    on($('rd-bookmark-btn'), 'click', toggleBm);
    on($('rd-bookmark-ribbon'), 'click', toggleBm);
    on($('rd-search-toggle'), 'click', function () { openSearch(); });
    on($('rd-search-close'), 'click', function () { closeSearch(); });
    on($('rd-fullscreen-btn'), 'click', function () { var r = R(); if (r && r.toggleFullscreen) r.toggleFullscreen(); });
    on($('rd-sidebar-close'), 'click', function () { hide($('rd-sidebar')); syncToggleBtns(); });
    var tabs = document.querySelectorAll('#rd-sidebar-tabs .rd-side-tab[data-rd-panel]');
    for (var i = 0; i < tabs.length; i++) {
      (function (tab) {
        on(tab, 'click', function () { switchPanel(tab.dataset.rdPanel); });
      })(tabs[i]);
    }
    on($('rd-notes-export-btn'), 'click', function () {
      var st = S();
      if (st && st.marks && st.marks.exportData) st.marks.exportData('md');
    });
  }

  function bindDelegatesAndSearch() {
    var tree = $('rd-toc-tree');
    on(tree, 'click', function (e) {
      var row = closestRow(e.target, '.toc-item', tree);
      var r = R();
      if (!row || !r || !r.jumpTo) return;
      if (row.dataset.page !== undefined && row.dataset.page !== "") {
        r.jumpTo({ pageIndex: Number(row.dataset.page) });
      } else {
        var frag = row.dataset.frag || "";
        r.jumpTo({
          sectionIndex: Number(row.dataset.sec) || 0,
          fragment: frag || undefined,
          charOffset: frag ? undefined : 0
        });
      }
    });
    var grid = $('rd-thumbs-grid');
    on(grid, 'click', function (e) {
      var item = closestRow(e.target, '.thumb-item', grid);
      var r = R();
      if (!item || !r || !r.jumpTo) return;
      if (item.dataset.page !== undefined && item.dataset.page !== "") {
        r.jumpTo({ pageIndex: Number(item.dataset.page) });
      } else {
        r.jumpTo({ sectionIndex: Number(item.dataset.sec) || 0, charOffset: 0 });
      }
    });
    var slist = $('rd-side-search-list');
    on(slist, 'click', function (e) {
      var row = closestRow(e.target, '.sr-item', slist);
      if (row) gotoHit(Number(row.dataset.idx) || 0, true);
    });
    var mainIn = $('rd-search-input');
    on(mainIn, 'input', function () { scheduleSearch(mainIn.value); });
    on(mainIn, 'keydown', function (e) {
      if (e.key === 'Enter') {
        e.preventDefault();
        if (search.timer) { clearTimeout(search.timer); search.timer = null; }
        if (search.results.length) stepSearch(e.shiftKey ? -1 : 1);
        else doSearch(mainIn.value, true);
      }
    });
    var sideIn = $('rd-side-search-input');
    on(sideIn, 'input', function () {
      if (mainIn) mainIn.value = sideIn.value;
      scheduleSearch(sideIn.value);
    });
    on($('rd-search-case'), 'click', function () {
      search.caseSensitive = !search.caseSensitive;
      var btn = $('rd-search-case');
      if (btn) btn.classList.toggle('active', search.caseSensitive);
      var q = mainIn ? mainIn.value : search.query;
      if (String(q || "").trim()) doSearch(q);
    });
    on($('rd-search-prev'), 'click', function () { stepSearch(-1); });
    on($('rd-search-next'), 'click', function () { stepSearch(1); });
  }

  function handleKeydown(e) {
    if (e.defaultPrevented) return;
    var r = R();
    var st = r && r.state;
    var rv = $('reader-view');
    if (!st || !st.active || !rv || rv.classList.contains('hidden')) return;
    var a = app();
    if (a.isModalOpen && a.isModalOpen()) return;
    var k = (e.key || "").toLowerCase();
    if (e.key === 'Escape') {
      if (!isHidden($('rd-footnote-popover'))) { hide($('rd-footnote-popover')); return; }
      if (!isHidden($('rd-selection-toolbar'))) { hide($('rd-selection-toolbar')); return; }
      if (window.RBReaderControls && window.RBReaderControls.closePopovers && window.RBReaderControls.closePopovers()) return;
      if (!isHidden($('rd-searchbar'))) { closeSearch(); return; }
      if (!isHidden($('rd-notes-drawer'))) { hide($('rd-notes-drawer')); return; }
      if (!isHidden($('rd-sidebar'))) { hide($('rd-sidebar')); syncToggleBtns(); return; }
      var root = $('reader-root');
      if (root && root.classList.contains('chrome-hidden')) { root.classList.remove('chrome-hidden'); return; }
      if (a.backToLibrary) a.backToLibrary();
      return;
    }
    var isWin = !!(window.RBApi && window.RBApi.isWindows);
    if (isWin && (e.key === 'F11' || e.code === 'F11')) {
      e.preventDefault();
      if (r.toggleFullscreen) r.toggleFullscreen();
      return;
    }
    var targetDoc = (e.target && e.target.nodeType === 9) ? e.target : (e.target && e.target.ownerDocument ? e.target.ownerDocument : document);
    var ae = targetDoc.activeElement || document.activeElement;
    var tag = ae && ae.tagName ? ae.tagName.toUpperCase() : '';
    function clickId(id) { var el = $(id); if (el) el.click(); }
    function setFont(delta) {
      var cur = (a.settings && a.settings.fontSize) || 19;
      var next = Math.min(32, Math.max(13, cur + delta));
      if (a.updateSettings) a.updateSettings({ fontSize: next });
    }
    if (e.metaKey || e.ctrlKey) {
      // Windows AltGr 组合键（ctrl+alt）不触发阅读快捷键
      if (isWin && e.altKey) return;
      if (k === 'd') { e.preventDefault(); if (st.marks && st.marks.toggleBookmark) st.marks.toggleBookmark(); }
      else if (k === 't') { e.preventDefault(); switchPanel(e.shiftKey ? 'thumbs' : 'toc'); }
      else if (k === 'b' && e.shiftKey) { e.preventDefault(); switchPanel('bookmarks'); }
      else if (k === 'n' && e.shiftKey) { e.preventDefault(); switchPanel('notes'); }
      else if (k === 'f') { e.preventDefault(); openSearch(); }
      else if (k === 'g') { e.preventDefault(); stepSearch(e.shiftKey ? -1 : 1); }
      else if (e.key === '[' || e.code === 'BracketLeft') { e.preventDefault(); if (r.goHistory) r.goHistory(-1); }
      else if (e.key === ']' || e.code === 'BracketRight') { e.preventDefault(); if (r.goHistory) r.goHistory(1); }
      else if (e.key === ',') { e.preventDefault(); clickId('rd-style-btn'); }
      else if (e.key === '=' || e.key === '+') { e.preventDefault(); if (st.isPdf) clickId('rd-pdf-zoom-in'); else setFont(1); }
      else if (e.key === '-') { e.preventDefault(); if (st.isPdf) clickId('rd-pdf-zoom-out'); else setFont(-1); }
      else if (e.key === '0') { e.preventDefault(); if (st.isPdf) clickId('rd-pdf-fit-page'); else if (a.updateSettings) a.updateSettings({ fontSize: 19 }); }
      else if (e.key === 'Enter') { e.preventDefault(); if (r.toggleFullscreen) r.toggleFullscreen(); }
      else if (k === 'm' && (e.ctrlKey || isWin)) {
        e.preventDefault();
        if (a.updateSettings) a.updateSettings({ flowMode: (a.settings && a.settings.flowMode === 'scroll') ? 'page' : 'scroll' });
      }
      else if (k === 'o' && isWin) { e.preventDefault(); clickId('lib-open-btn'); }
      else if (isWin && (k === 'p' || k === 's' || k === 'u')) { e.preventDefault(); }
      return;
    }
    if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT' || (ae && ae.isContentEditable)) return;
    var rtl = !!(st.info && st.info.rtl);
    if (e.altKey && !e.metaKey && !e.ctrlKey && (k === 'h' || e.code === 'KeyH')) {
      e.preventDefault();
      if (st.marks && st.marks.applyHighlight) st.marks.applyHighlight((a.settings && a.settings.lastHighlightColor) || 'yellow', false);
      return;
    }
    if (e.metaKey || e.ctrlKey || e.altKey) return;
    if (e.key === 'ArrowRight') { e.preventDefault(); rtl ? r.prevPage() : r.nextPage(); }
    else if (e.key === 'ArrowLeft') { e.preventDefault(); rtl ? r.nextPage() : r.prevPage(); }
    else if (e.key === ' ') { e.preventDefault(); if (e.shiftKey) r.prevPage(); else r.nextPage(); }
    else if (e.key === 'PageDown') { e.preventDefault(); r.nextPage(); }
    else if (e.key === 'PageUp') { e.preventDefault(); r.prevPage(); }
    else if (e.key === 'Home') {
      e.preventDefault();
      if (r.jumpTo) r.jumpTo(st.isPdf ? { pageIndex: 0 } : { sectionIndex: st.curSec, charOffset: 0 });
    } else if (e.key === 'End') {
      e.preventDefault();
      if (!r.jumpTo) return;
      if (st.isPdf) r.jumpTo({ pageIndex: Math.max(0, ((st.info.pdf && st.info.pdf.pageCount) || 1) - 1) });
      else r.jumpTo({ sectionIndex: st.curSec, pageIndex: Math.max(0, (st.pagesInSec || 1) - 1) });
    }
  }

  function handleWheel(e) {
    var st = S();
    var r = R();
    var a = app();
    if (!st || !st.active || !r) return;
    if (!st.isPdf && a.settings && (a.settings.flowMode === 'scroll' || a.settings.verticalWriting)) return;
    if (st.isPdf && st.pdf && st.pdf.layout === 'scroll') return;
    if (Math.abs(e.deltaX) > 28 && Math.abs(e.deltaX) > Math.abs(e.deltaY) * 1.6) {
      acc += e.deltaX;
      if (accTimer) clearTimeout(accTimer);
      accTimer = setTimeout(function () { acc = 0; accTimer = null; }, 150);
      var now = Date.now();
      if (Math.abs(acc) > 90 && now - lastTrigger > 600) {
        var forward = acc > 0;
        if (st.info && st.info.rtl) forward = !forward;
        acc = 0;
        lastTrigger = now;
        if (forward) r.nextPage(); else r.prevPage();
      }
    }
  }

  function hasVisiblePopups() {
    var pops = document.querySelectorAll('.reader-popover');
    for (var i = 0; i < pops.length; i++) if (!isHidden(pops[i])) return true;
    if (!isHidden($('rd-searchbar'))) return true;
    if (!isHidden($('rd-notes-drawer'))) return true;
    if (!isHidden($('rd-sidebar'))) return true;
    return false;
  }

  function maybeHideChrome() {
    hideTimer = null;
    var st = S();
    var a = app();
    if (!st || !st.active || !a.settings || !a.settings.autoHideToolbar) return;
    if (lastMouseY <= 56 || hasVisiblePopups()) return;
    var root = $('reader-root');
    if (root) root.classList.add('chrome-hidden');
  }

  function revealChrome() {
    var root = $('reader-root');
    if (root) root.classList.remove('chrome-hidden');
    if (hideTimer) clearTimeout(hideTimer);
    hideTimer = setTimeout(maybeHideChrome, 2400);
  }

  function mountOnce(core) {
    if (core) coreRef = core;
    if (mounted) return;
    mounted = true;
    bindStaticButtons();
    bindDelegatesAndSearch();
    on(window, 'keydown', handleKeydown);
    on(window, 'keydown', revealChrome);
    on(document, 'mousemove', function (e) {
      lastMouseY = e.clientY;
      var now = Date.now();
      if (now - lastMoveTs >= 80) { lastMoveTs = now; revealChrome(); }
    }, { passive: true });
    on($('rd-stage-area'), 'wheel', handleWheel, { passive: true });
  }

  window.RBReaderShell = {
    mountOnce: mountOnce,
    handleKeydown: handleKeydown,
    onOpened: onOpened,
    onPositionChanged: onPositionChanged,
    openSearch: openSearch,
    closeSearch: closeSearch,
    switchPanel: switchPanel,
    renderToc: renderToc,
    renderThumbs: renderThumbs,
    doSearch: doSearch
  };
})();
