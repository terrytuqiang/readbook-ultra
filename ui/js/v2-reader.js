(function () {
  'use strict';
  const S = { active: false };
  const $ = (id) => document.getElementById(id);
  const clamp = (v, a, b) => Math.max(a, Math.min(b, v));
  const invoke = (cmd, args) => window.RBApi.invoke(cmd, args || {});
  const logErr = (e) => { try { window.RBApi.log('error', String(e && e.message || e)); } catch (_) {} };
  const fixCoverUrl = (u) => (window.RBApi && window.RBApi.fixProtocolUrl) ? window.RBApi.fixProtocolUrl(u) : u;
  const PC = () => window.RBPagerCore;
  const settings = () => { const s = window.RBApp.settings || {}; const f = String((S.info && S.info.format) || "").toLowerCase(); return (f === "md" || f === "markdown") ? Object.assign({}, s, { isMarkdown: true }) : s; };
  const palette = () => window.RBTheme.palette(settings());
  const pageCountPdf = () => (S.info && S.info.pdf && S.info.pdf.pageCount) || (S.info && S.info.pageCount) || (S.info && S.info.sections ? S.info.sections.length : 1) || 1;
  const secList = () => (S.info && S.info.sections) || [];
  let boundUi = false, boundWin = false, resizeTimer = 0, lastEdgeToast = 0;
  function computeLayoutNow() {
    const host = $('rd-content-host');
    const hw = host && host.clientWidth ? host.clientWidth : window.innerWidth - 200;
    const hh = host && host.clientHeight ? host.clientHeight : window.innerHeight - 120;
    return PC().computeLayout(hw, hh, settings());
  }
  function pdfLayoutNow() {
    const l = Object.assign({}, computeLayoutNow());
    l.colW = l.clipW; l.strideCol = l.clipW; l.stridePage = l.clipW; l.colGap = 0; l.pageCols = 1;
    return l;
  }
  function makeLayoutKey(l) {
    const s = settings();
    const parts = [s.fontFamily, s.customFontFamily, s.fontSize, s.lineHeight, s.paragraphSpacing, s.letterSpacing, s.pageWidth, s.marginX, s.marginY, s.fontWeight, s.textAlign, s.textIndent, s.columns, s.verticalWriting, s.useBookStyles, l.colW, l.colGap, l.pageH];
    return parts.map(String).join('|');
  }
  function makeSig(l) {
    const s = settings();
    return [s.fontFamily, s.customFontFamily, s.fontSize, s.lineHeight, s.paragraphSpacing, s.letterSpacing, s.pageWidth, s.marginX, s.marginY, s.fontWeight, s.textAlign, s.textIndent, s.columns, s.flowMode, s.verticalWriting, l.colW, l.pageH].map(String).join('|');
  }
  function ensureSection(idx) {
    const list = secList();
    const i = clamp(Number(idx) || 0, 0, Math.max(0, list.length - 1));
    if (S.cache.has(i)) {
      const p = S.cache.get(i);
      S.cache.delete(i); S.cache.set(i, p);
      return p;
    }
    const p = invoke('get_section', { sessionId: S.info.sessionId, sectionIndex: i }).catch((e) => { S.cache.delete(i); throw e; });
    S.cache.set(i, p);
    while (S.cache.size > 6) {
      let victim = null;
      for (const k of S.cache.keys()) { if (k !== i) { victim = k; break; } }
      if (victim === null) break;
      S.cache.delete(victim);
    }
    return p;
  }
  function rebuildItems() {
    if (!S.st || !S.st.doc) return;
    S.baseItems = PC().collectTextNodes(S.st.doc, S.st.baseFlow);
    S.measureItems = PC().collectTextNodes(S.st.doc, S.st.measureFlow);
  }
  function updatePageCharRange() {
    if (!S.st || !S.st.doc || S.isPdf || S.isFxl || !S.measureItems || !S.measureItems.length) return;
    const start = PC().charOffsetForPage(S.st.doc, S.measureItems, S.layout, S.curPage);
    const end = S.curPage + 1 < S.pagesInSec ? PC().charOffsetForPage(S.st.doc, S.measureItems, S.layout, S.curPage + 1) : PC().textOf(S.measureItems).length;
    S.pageCharRange = [start, Math.max(start, end)];
    S.curPageStartChar = start;
  }
  function secWeight(i) {
    const list = secList();
    const sec = list[i] || {};
    const cached = S.pageCounts && S.pageCounts.get(i);
    if (cached > 0) return cached;
    let cpp = 1100;
    if (i === S.curSec && S.pagesInSec > 0) {
      const chars = Number(sec.charCount) || (S.measureItems ? PC().textOf(S.measureItems).length : 0);
      if (chars > 0) cpp = Math.max(200, chars / S.pagesInSec);
    }
    const w = Number(sec.weight) || Number(sec.charCount) || 1100;
    return Math.max(1, Math.round(w / cpp));
  }
  function progressEst() {
    const n = secList().length || 1;
    let before = 0, total = 0, all = true;
    for (let i = 0; i < n; i++) {
      const w = secWeight(i);
      if (i < S.curSec) before += w;
      total += w;
      if (!(S.pageCounts && S.pageCounts.get(i) > 0)) all = false;
    }
    const wCur = secWeight(clamp(S.curSec, 0, n - 1));
    return { before, total: Math.max(1, total), wCur, all };
  }
  function spreadStart(p) { return p === 0 ? 0 : (p % 2 === 1 ? p : p - 1); }
  function targetFromGlobalPage(g) {
    const n = secList().length || 1;
    let acc = 0, sec = n - 1;
    for (let i = 0; i < n; i++) { const w = secWeight(i); if (g < acc + w || i === n - 1) { sec = i; break; } acc += w; }
    return { sectionIndex: sec, pageIndex: clamp(Math.floor(g - acc), 0, Math.max(0, secWeight(sec) - 1)) };
  }
  function locationFromPercent(v) {
    const r = clamp(Number(v) || 0, 0, 1);
    if (S.isPdf) return { pageIndex: Math.round(r * Math.max(0, pageCountPdf() - 1)) };
    const e = progressEst();
    return targetFromGlobalPage(r * Math.max(0, e.total - 1));
  }
  function pushHistory() {
    if (!S.history) return;
    const item = S.isPdf ? { pageIndex: S.curPage } : { sectionIndex: S.curSec, charOffset: S.curPageStartChar || 0, pageIndex: S.curPage };
    S.history = S.history.slice(0, S.histPos + 1);
    S.history.push(item);
    if (S.history.length > 100) S.history.shift();
    S.histPos = S.history.length - 1;
  }
  async function goHistory(delta) {
    try {
      const h = S.histPos + delta;
      if (!S.active || h < 0 || h >= S.history.length) return;
      S.histPos = h;
      await renderLocation(S.history[h], { animate: false });
    } catch (e) { logErr(e); }
  }
  async function jumpTo(target) {
    try { pushHistory(); await renderLocation(target, { animate: false }); } catch (e) { logErr(e); }
  }
  async function toggleFullscreen() {
    try { const f = await invoke('toggle_fullscreen', {}); document.body.classList.toggle('is-fullscreen', !!f); return f; }
    catch (e) { logErr(e); return false; }
  }
  function destroyPdfScroll() {
    if (S.pdfScrollCtl) { try { S.pdfScrollCtl.destroy(); } catch (_) {} S.pdfScrollCtl = null; }
    const frame = $('rd-frame');
    if (frame) { frame.style.display = ''; frame.style.visibility = ''; }
  }
  function injectDocStyle(id, css) {
    if (!S.st || !S.st.doc || S.st.doc.getElementById(id)) return;
    const st = S.st.doc.createElement('style');
    st.id = id; st.textContent = css;
    (S.st.doc.head || S.st.doc.documentElement).appendChild(st);
  }
  function charOffsetOfFragment(root, frag) {
    if (!root || !frag) return null;
    const nodes = root.querySelectorAll('[id],[name]');
    for (let i = 0; i < nodes.length; i++) {
      const el = nodes[i];
      if (el.getAttribute('id') === frag || el.getAttribute('name') === frag) {
        const r = root.ownerDocument.createRange();
        r.selectNodeContents(root); r.setEndBefore(el);
        const off = r.toString().length;
        r.detach();
        return off;
      }
    }
    return null;
  }
  async function renderLocation(target, opts) {
    target = target || {};
    opts = Object.assign({ animate: false, dir: 1 }, opts || {});
    const tok = ++S.renderToken;
    if (!S.active || !S.st) return;
    if (S.isPdf) {
      await showPdf(target.pageIndex != null ? Number(target.pageIndex) : 0, opts);
      return;
    }
    destroyPdfScroll();
    const list = secList();
    const maxSec = Math.max(0, list.length - 1);
    if (S.isFxl) {
      const secIdx = clamp(Number(target.sectionIndex) || 0, 0, maxSec);
      const sec = await ensureSection(secIdx);
      if (tok !== S.renderToken || !S.active) return;
      if (!S.st.doc || S.mountedMode !== 'fxl') {
        S.layout = computeLayoutNow();
        await S.st.mount({ bodyHtml: sec.bodyHtml, cssText: sec.cssText || '', settings: settings(), palette: palette(), layout: S.layout, vertical: false });
        if (tok !== S.renderToken || !S.active) return;
        injectDocStyle('rb-fxl-style', '.rb-flow{width:100%!important;height:100%!important;column-width:auto!important;column-count:1!important;column-gap:0!important;display:flex!important;align-items:center;justify-content:center}');
        S.st.doc.body.classList.remove('rb-scroll-mode');
        S.st.doc.body.classList.remove('rb-pdf-fixed');
        S.mountedMode = 'fxl';
        if (S.marks) S.marks.attachIframe(S.st.doc);
        bindIframeLinks();
      }
      S.st.setBase(sec.bodyHtml, 0);
      S.curSec = secIdx; S.curPage = secIdx; S.pagesInSec = Math.max(1, list.length);
      S.curPageStartChar = 0; S.pageCharRange = [0, Number(sec.charCount) || 0];
      afterPosition(true);
      return;
    }
    if (settings().flowMode === 'scroll' || settings().verticalWriting) {
      await showScrollSection(clamp(Number(target.sectionIndex) || 0, 0, maxSec), target);
      return;
    }
    const idx = clamp(Number(target.sectionIndex) || 0, 0, maxSec);
    const sec = await ensureSection(idx);
    if (tok !== S.renderToken || !S.active) return;
    S.layout = computeLayoutNow();
    if (!S.st.doc || S.mountedMode !== 'page') {
      await S.st.mount({ bodyHtml: sec.bodyHtml, cssText: sec.cssText || '', settings: settings(), palette: palette(), layout: S.layout, vertical: false });
      if (tok !== S.renderToken || !S.active) return;
      S.mountedMode = 'page';
      S.st.doc.body.classList.remove('rb-scroll-mode', 'rb-pdf-fixed');
      if (S.marks) S.marks.attachIframe(S.st.doc);
      bindIframeLinks();
    }
    S.st.measureFlow.innerHTML = sec.bodyHtml;
    S.pagesInSec = Math.max(1, S.st.measurePages());
    S.pageCounts.set(idx, S.pagesInSec);
    rebuildItems();
    const totalChars = PC().textOf(S.measureItems).length;
    let p = 0;
    if (target.fragment) {
      const charOff = charOffsetOfFragment(S.st.measureFlow, target.fragment);
      if (charOff != null) p = PC().pageForCharOffset(S.st.doc, S.measureItems, S.layout, charOff);
      else p = Number(target.pageIndex) || 0;
    } else if (typeof target.charOffset === 'number') {
      const charOff = clamp(target.charOffset, 0, totalChars);
      p = PC().pageForCharOffset(S.st.doc, S.measureItems, S.layout, charOff);
    } else p = Number(target.pageIndex) || 0;
    p = clamp(p, 0, Math.max(0, S.pagesInSec - 1));
    S.curSec = idx; S.curPage = p;
    S.st.setBase(sec.bodyHtml, p * S.layout.stridePage);
    rebuildItems();
    updatePageCharRange();
    S.layoutKey = makeLayoutKey(S.layout);
    S.lastSig = makeSig(S.layout);
    try { if (S.marks) S.marks.renderHighlights(); } catch (_) {}
    afterPosition(true);
  }
  async function relayoutPage(keepChar) {
    if (!S.st || !S.st.doc || S.mountedMode !== 'page') return;
    const tok = S.renderToken;
    const sec = await ensureSection(S.curSec);
    if (tok !== S.renderToken || !S.active || S.mountedMode !== 'page') return;
    S.layout = computeLayoutNow();
    S.st.applySettings(settings(), palette(), S.layout);
    S.st.measureFlow.innerHTML = sec.bodyHtml;
    S.pagesInSec = Math.max(1, S.st.measurePages());
    S.pageCounts.clear();
    S.pageCounts.set(S.curSec, S.pagesInSec);
    rebuildItems();
    const total = PC().textOf(S.measureItems).length;
    const p = PC().pageForCharOffset(S.st.doc, S.measureItems, S.layout, clamp(keepChar, 0, total));
    S.curPage = clamp(p, 0, Math.max(0, S.pagesInSec - 1));
    S.st.setBase(sec.bodyHtml, S.curPage * S.layout.stridePage);
    rebuildItems();
    updatePageCharRange();
    S.layoutKey = makeLayoutKey(S.layout);
    S.lastSig = makeSig(S.layout);
    afterPosition(true);
  }
  async function doFlip(dir, startProgress) {
    try {
      if (!S.active) return;
      dir = dir < 0 ? -1 : 1;
      if (window.RBReaderControls) window.RBReaderControls.notifyActivity();
      const root = $('reader-root');
      if (root) root.classList.remove('chrome-hidden');
      if (S.isPdf) {
        const pc = pageCountPdf();
        if (S.pdf.layout === 'scroll') {
          const target = clamp(S.curPage + dir, 0, pc - 1);
          if (S.pdfScrollCtl) S.pdfScrollCtl.scrollTo(target);
          S.curPage = target;
          afterPosition(true);
          return;
        }
        let target = S.curPage + dir;
        if (S.pdf.layout === 'spread') {
          target = dir > 0 ? (S.curPage === 0 ? Math.min(1, pc - 1) : Math.min(pc - 1, spreadStart(S.curPage) + 2)) : (S.curPage <= 1 ? 0 : Math.max(0, spreadStart(S.curPage) - 2));
        }
        if (target < 0 || target >= pc || target === S.curPage) return;
        await showPdf(target, { animate: true, dir, startProgress: startProgress || 0 });
        return;
      }
      if (S.isFxl) {
        const t = S.curSec + dir;
        if (t >= 0 && t < secList().length) await renderLocation({ sectionIndex: t }, { animate: true, dir });
        return;
      }
      if (settings().flowMode === 'scroll' || settings().verticalWriting) {
        const view = S.st && S.st.doc ? S.st.doc.getElementById('rb-scroll-view') : null;
        if (!view) return;
        if (dir > 0 && view.scrollHeight - view.scrollTop - view.clientHeight < view.clientHeight * 0.6 && S.scrollLastIdx < secList().length - 1) {
          const nextIdx = await appendNextScrollChunk();
          if (nextIdx != null && S.active) {
            const ch = view.querySelector('.rb-scroll-chunk[data-sec="' + nextIdx + '"]');
            if (ch) view.scrollTo({ top: Math.max(0, ch.offsetTop), behavior: 'smooth' });
          }
          return;
        }
        if (dir < 0 && view.scrollTop <= 10 && S.curSec > 0) {
          await renderLocation({ sectionIndex: S.curSec - 1, charOffset: 0 }, { animate: false });
          return;
        }
        view.scrollBy({ top: view.clientHeight * 0.85 * dir, behavior: 'smooth' });
        return;
      }
      if (!S.st || !S.st.doc || S.mountedMode !== 'page') return;
      const tok = ++S.renderToken;
      const tp = S.curPage + dir;
      const s = settings();
      if (tp >= 0 && tp < S.pagesInSec) {
        const sec = await ensureSection(S.curSec);
        if (tok !== S.renderToken || !S.active) return;
        const fromOff = S.curPage * S.layout.stridePage;
        S.curPage = tp;
        await S.st.animateTurn({ dir, fromHtml: sec.bodyHtml, fromOffsetPx: fromOff, toHtml: sec.bodyHtml, toOffsetPx: tp * S.layout.stridePage, style: s.animStyle, duration: s.animDuration, startProgress: startProgress || 0, sound: s.soundEffect });
        if (tok !== S.renderToken || !S.active) return;
        updatePageCharRange();
        afterPosition(true);
        return;
      }
      const nextIdx = S.curSec + dir;
      if (nextIdx < 0 || nextIdx >= secList().length) {
        const now = Date.now();
        if (now - lastEdgeToast > 2000) {
          lastEdgeToast = now;
          window.RBApp.toast(dir > 0 ? '已经是本书最后一页' : '已经是本书开头', 'info', 2000);
        }
        return;
      }
      const pair = await Promise.all([ensureSection(nextIdx), ensureSection(S.curSec)]);
      if (tok !== S.renderToken || !S.active) return;
      const nextSec = pair[0], oldSec = pair[1];
      S.st.measureFlow.innerHTML = nextSec.bodyHtml;
      const nextPages = Math.max(1, S.st.measurePages());
      const newP = dir > 0 ? 0 : Math.max(0, nextPages - 1);
      const fromOff = S.curPage * S.layout.stridePage;
      S.curSec = nextIdx; S.curPage = newP; S.pagesInSec = nextPages;
      S.pageCounts.set(nextIdx, nextPages);
      await S.st.animateTurn({ dir, fromHtml: oldSec.bodyHtml, fromOffsetPx: fromOff, toHtml: nextSec.bodyHtml, toOffsetPx: newP * S.layout.stridePage, style: s.animStyle, duration: s.animDuration, startProgress: startProgress || 0, sound: s.soundEffect });
      if (tok !== S.renderToken || !S.active) return;
      rebuildItems();
      updatePageCharRange();
      try { if (S.marks) S.marks.renderHighlights(); } catch (_) {}
      afterPosition(true);
    } catch (e) { logErr(e); }
  }
  function scrollChunkHtml(i, sec) {
    return "<div class='rb-scroll-chunk' data-sec='" + i + "' style='width:min(760px,92%);margin:0 auto;padding:28px 0;font-size:inherit;line-height:inherit;'><div class='rb-scroll-inner'>" + sec.bodyHtml + "</div><div class='rb-scroll-nav'><button type='button' class='rb-sbtn' data-go='-1' data-sec='" + i + "'>上一章</button><button type='button' class='rb-sbtn' data-go='1' data-sec='" + i + "'>下一章</button></div></div>";
  }
  async function appendNextScrollChunk() {
    if (!S.st || !S.st.doc || S.mountedMode !== 'scroll') return null;
    const view = S.st.doc.getElementById('rb-scroll-view');
    const nextIdx = (S.scrollLastIdx != null ? S.scrollLastIdx : S.curSec) + 1;
    if (!view || nextIdx >= secList().length) return null;
    S.scrollLastIdx = nextIdx;
    const sec = await ensureSection(nextIdx);
    if (!S.active || S.mountedMode !== 'scroll') return null;
    view.insertAdjacentHTML('beforeend', scrollChunkHtml(nextIdx, sec));
    return nextIdx;
  }
  async function onScrollTick(view) {
    if (!S.active || S.mountedMode !== 'scroll' || !view.isConnected) return;
    try {
      if (view.scrollHeight - view.scrollTop - view.clientHeight < 900 && (S.scrollLastIdx || 0) < secList().length - 1) await appendNextScrollChunk();
      const vrect = view.getBoundingClientRect();
      const probeY = vrect.top + Math.min(view.clientHeight * 0.35, 180);
      const chunks = view.querySelectorAll('.rb-scroll-chunk');
      let cur = chunks.length ? chunks[chunks.length - 1] : null;
      for (let i = 0; i < chunks.length; i++) {
        const r = chunks[i].getBoundingClientRect();
        if (r.top <= probeY && r.bottom >= probeY) { cur = chunks[i]; break; }
      }
      if (!cur) return;
      const si = clamp(Number(cur.getAttribute('data-sec')) || 0, 0, Math.max(0, secList().length - 1));
      const h = Math.max(1, cur.scrollHeight || cur.offsetHeight);
      const ratio = clamp((probeY - cur.getBoundingClientRect().top) / h, 0, 1);
      const chars = Number(secList()[si] && secList()[si].charCount) || 1100;
      S.curSec = si;
      S.curPageStartChar = Math.round(ratio * chars);
      S.pageCharRange = [S.curPageStartChar, S.curPageStartChar];
      updateProgressLabelsOnly();
    } catch (e) { logErr(e); }
  }
  function bindScrollView() {
    const view = S.st && S.st.doc ? S.st.doc.getElementById('rb-scroll-view') : null;
    if (!view || view._rbScrollBound) return;
    view._rbScrollBound = true;
    view.addEventListener('scroll', () => { clearTimeout(S.scrollTimer); S.scrollTimer = setTimeout(() => onScrollTick(view), 150); }, { passive: true });
    view.addEventListener('click', (e) => {
      const btn = e.target && e.target.closest ? e.target.closest('.rb-sbtn') : null;
      if (!btn || !S.active) return;
      const base = Number(btn.getAttribute('data-sec')); const go = Number(btn.getAttribute('data-go'));
      const next = clamp((isFinite(base) ? base : S.curSec) + (go < 0 ? -1 : 1), 0, Math.max(0, secList().length - 1));
      renderLocation({ sectionIndex: next, charOffset: 0 }, { animate: false }).catch(logErr);
    });
  }
  async function showScrollSection(idx, target) {
    target = target || {};
    const tok = S.renderToken;
    idx = clamp(Number(idx) || 0, 0, Math.max(0, secList().length - 1));
    const sec = await ensureSection(idx);
    if (tok !== S.renderToken || !S.active) return;
    S.layout = computeLayoutNow();
    if (!S.st.doc || S.mountedMode !== 'scroll') {
      await S.st.mount({ bodyHtml: sec.bodyHtml, cssText: sec.cssText || '', settings: settings(), palette: palette(), layout: S.layout, vertical: false });
      if (tok !== S.renderToken || !S.active) return;
      S.mountedMode = 'scroll';
      S.st.doc.body.classList.add('rb-scroll-mode'); S.st.doc.body.classList.remove('rb-pdf-fixed');
      if (S.marks) S.marks.attachIframe(S.st.doc);
      bindIframeLinks(); bindScrollView();
    } else S.st.applySettings(settings(), palette(), S.layout);
    bindScrollView();
    const view = S.st.doc.getElementById('rb-scroll-view');
    if (!view) return;
    view.innerHTML = scrollChunkHtml(idx, sec);
    S.scrollLastIdx = idx; S.curSec = idx; S.pagesInSec = Math.max(1, secList().length);
    let charOff = 0;
    if (target.fragment) { const f = charOffsetOfFragment(view, target.fragment); if (f != null) charOff = f; }
    else if (typeof target.charOffset === 'number') charOff = Math.max(0, target.charOffset);
    const chunk = view.querySelector('.rb-scroll-chunk');
    const chars = Math.max(1, Number(sec.charCount) || (chunk ? chunk.innerText.length : 0) || 1);
    const ratio = clamp(charOff / chars, 0, 1);
    view.scrollTop = chunk ? Math.max(0, chunk.offsetTop + ratio * Math.max(chunk.scrollHeight, chunk.offsetHeight) - view.clientHeight * 0.25) : 0;
    S.curPageStartChar = charOff; S.pageCharRange = [charOff, charOff];
    S.lastSig = makeSig(S.layout); S.layoutKey = makeLayoutKey(S.layout);
    afterPosition(true);
  }
  function pdfCalcSize(p) {
    const sizes = S.info && S.info.pdf && S.info.pdf.pageSizes || [];
    const pair = sizes[p] || [595, 842];
    const host = $('rd-content-host');
    const aw = Math.max(100, (host ? host.clientWidth : window.innerWidth) - 80);
    const ah = Math.max(100, (host ? host.clientHeight : window.innerHeight) - 56);
    const res = window.RBPdfView.calcSize(pair, aw, ah, S.pdf.fit, S.pdf.customScale, S.pdf.rotation, S.pdf.trim);
    S.pdf.zoomPct = res.pct;
    return res;
  }
  function pdfSheetHtml(p) {
    const sid = S.info.sessionId, pc = pageCountPdf(), trim = S.pdf.trim, rotation = S.pdf.rotation;
    if (S.pdf.layout === 'spread') {
      const arr = p === 0 ? [0] : [spreadStart(p), spreadStart(p) + 1].filter((q) => q < pc);
      const size = pdfCalcSize(arr[0]);
      return window.RBPdfView.createSpreadHtml(S.info, sid, arr, size, { trim, rotation });
    }
    return window.RBPdfView.pageHtml(S.info, sid, p, pdfCalcSize(p), { trim, rotation });
  }
  function drawPdfHits() {
    const doc = S.st && S.st.doc;
    if (!doc) return;
    doc.querySelectorAll('.pdf-hit-rect').forEach((el) => el.remove());
    if (S.hitRectPage !== S.curPage || !Array.isArray(S.hitRects) || !S.hitRects.length) return;
    const boxes = Array.from(doc.querySelectorAll('.rb-pdf-box'));
    if (!boxes.length) return;
    let box = boxes.find((b) => Number(b.getAttribute('data-page')) === S.hitRectPage) || boxes[0];
    const pct = (n) => (Math.abs(n) <= 1 ? n * 100 : n) + '%';
    S.hitRects.forEach((r) => {
      const a = Array.isArray(r) ? r : (r && r.rect ? r.rect : [r.x, r.y, r.w, r.h]);
      if (!a || a.length < 4) return;
      const d = doc.createElement('div'); d.className = 'pdf-hit-rect';
      d.style.cssText = 'position:absolute;pointer-events:none;background:rgba(255,220,0,.35);outline:1px solid rgba(230,170,0,.8);left:' + pct(a[0]) + ';top:' + pct(a[1]) + ';width:' + pct(a[2]) + ';height:' + pct(a[3]) + ';';
      box.appendChild(d);
    });
  }
  function setPdfHitRects(pageIndex, rects) { S.hitRectPage = Number(pageIndex); S.hitRects = rects || []; drawPdfHits(); }
  function clearPdfHitRects() { S.hitRectPage = -1; S.hitRects = []; drawPdfHits(); }
  const PDF_FIXED_CSS = '.rb-pdf-fixed .rb-flow{width:100%!important;height:100%!important;column-width:auto!important;column-count:1!important;display:flex!important;align-items:center;justify-content:center}';
  async function showPdf(pageIdx, opts) {
    try {
      opts = Object.assign({ animate: false, dir: 1, startProgress: 0 }, opts || {});
      const tok = ++S.renderToken, pc = pageCountPdf();
      S.curPage = clamp(Number(pageIdx) || 0, 0, Math.max(0, pc - 1));
      if (S.pdf.layout === 'scroll') {
        if (!S.pdfScrollCtl) {
          S.pdfScrollCtl = window.RBPdfView.createScrollView($('rd-content-host'), S.info, { sessionId: S.info.sessionId, getCssSize: (p) => pdfCalcSize(p), onPageChange: (p) => { if (S.active && S.pdf.layout === 'scroll' && p !== S.curPage) { S.curPage = p; afterPosition(true); } } });
        }
        S.pdfScrollCtl.scrollTo(S.curPage);
        S.mountedMode = 'pdf-scroll'; S.lastPdfHtml = '';
        afterPosition(true);
        return;
      }
      destroyPdfScroll();
      S.layout = pdfLayoutNow();
      const sheetHtml = pdfSheetHtml(S.curPage);
      if (!S.st.doc || S.mountedMode !== 'pdf-page') {
        await S.st.mount({ bodyHtml: sheetHtml, cssText: '', settings: settings(), palette: palette(), layout: S.layout, vertical: false });
        if (tok !== S.renderToken || !S.active) return;
        injectDocStyle('rb-pdf-style', PDF_FIXED_CSS);
        S.st.doc.body.classList.add('rb-pdf-fixed'); S.st.doc.body.classList.remove('rb-scroll-mode');
        S.mountedMode = 'pdf-page';
        if (S.marks) S.marks.attachIframe(S.st.doc);
        S.lastPdfHtml = '';
      }
      if (opts.animate) {
        const s = settings();
        await S.st.animateTurn({ dir: opts.dir || 1, fromHtml: S.lastPdfHtml || sheetHtml, fromOffsetPx: 0, toHtml: sheetHtml, toOffsetPx: 0, style: s.animStyle, duration: s.animDuration, startProgress: opts.startProgress || 0, sound: s.soundEffect });
        if (tok !== S.renderToken || !S.active) return;
      } else S.st.setBase(sheetHtml, 0);
      S.lastPdfHtml = sheetHtml;
      drawPdfHits();
      afterPosition(true);
    } catch (e) { logErr(e); }
  }
  function calcSummary(){if(S.isPdf){const pc=pageCountPdf(),labels=(S.info.pdf&&S.info.pdf.pageLabels)||[],percent=pc>1?S.curPage/(pc-1):0,cl=labels[S.curPage]||'PDF 原版面';return{percent,labelText:'第 '+(S.curPage+1)+' / '+pc+' 页',chapterLabel:cl,timeText:'共 '+pc+' 页',toggleText:S.pdf.layout==='scroll'?'连续':'单页'};}
    const n=Math.max(1,secList().length),cl=(secList()[S.curSec]&&secList()[S.curSec].label)||'';if(S.isFxl){const p=n>1?S.curSec/(n-1):1;return{percent:p,labelText:'第 '+(S.curSec+1)+' / '+n+' 页 · '+Math.round(p*100)+'%',chapterLabel:cl,timeText:S.curSec>=n-1?'本章即将读完':'',toggleText:'分页'};}
    const e=progressEst(),intra=S.pagesInSec>1?S.curPage/(S.pagesInSec-1):0,percent=clamp((e.before+intra*e.wCur)/e.total,0,1),sec=secList()[S.curSec]||{},tc=S.mountedMode==='page'&&S.measureItems?PC().textOf(S.measureItems).length:(Number(sec.charCount)||1100),dc=S.pageCharRange?S.pageCharRange[1]:(S.curPageStartChar||0),lc=Math.max(0,tc-dc);
    return{percent,labelText:'第 '+(Math.floor(e.before)+S.curPage+1)+' / '+(e.all?'':'约 ')+Math.round(e.total)+' 页 · '+Math.round(percent*100)+'%',chapterLabel:cl,timeText:S.curPage>=S.pagesInSec-1?'本章即将读完':('本章剩约 '+Math.max(1,Math.round(lc/450))+' 分钟'),toggleText:settings().flowMode==='scroll'?'连续':'分页'};}
  function applySummary(m){S.percent=m.percent;S.labelText=m.labelText;const lt=$('rd-layout-toggle'),cl=$('rd-chapter-label'),hl=$('rd-header-left'),hr=$('rd-header-right'),sl=$('rd-progress-slider'),pl=$('rd-progress-label'),tl=$('rd-time-label');if(lt)lt.textContent=m.toggleText;if(cl)cl.textContent=m.chapterLabel;if(hl)hl.textContent=m.chapterLabel;if(hr)hr.textContent=Math.round(m.percent*100)+'%';if(sl)sl.value=Math.round(m.percent*1000);if(pl)pl.textContent=m.labelText;if(tl)tl.textContent=m.timeText;}
  function updateProgressLabelsOnly(){applySummary(calcSummary());queueSaveProgress();}
  function buildProgress(){const pc=pageCountPdf(),si=S.isPdf?0:S.curSec,co=S.isPdf?0:(S.curPageStartChar||0),pct=S.percent||0;return{sectionIndex:si,charOffset:co,pageIndex:S.curPage,percent:pct,progressLabel:S.labelText||'',locatorJson:JSON.stringify({sectionIndex:si,charOffset:co,pageIndex:S.curPage,percent:pct,pdfPage:S.isPdf?S.curPage:undefined}),pageCount:S.isPdf?pc:null};}
  function queueSaveProgress(){const progress=buildProgress();clearTimeout(S.saveTimer);S.saveTimer=setTimeout(()=>{S.saveChain=(S.saveChain||Promise.resolve()).then(()=>invoke('save_progress',{bookId:S.info.bookId,progress}).catch(()=>{}));},180);}
  function savePageCountsSoon(){if(S.isPdf||S.isFxl)return;clearTimeout(S.pcSaveTimer);S.pcSaveTimer=setTimeout(()=>{if(S.active)invoke('save_page_counts',{bookId:S.info.bookId,layoutKey:S.layoutKey,counts:Array.from(S.pageCounts.entries()).filter(kv=>kv[1]>0)}).catch(()=>{});},1500);}
  function refreshBookmarkUi(listToo){const bm=S.marks?S.marks.isBookmarked():null,b=$('rd-bookmark-btn'),r=$('rd-bookmark-ribbon');if(b)b.classList.toggle('active',!!bm);if(r){r.hidden=!bm;r.classList.toggle('hidden',!bm);}if(listToo){try{if(S.marks)S.marks.renderLists();}catch(_){}}}
  function prefetchAround(){clearTimeout(S.preTimer);S.preTimer=setTimeout(()=>{if(!S.active)return;if(S.isPdf){const pc=pageCountPdf(),pages=[S.curPage-2,S.curPage-1,S.curPage+1,S.curPage+2].filter(q=>q>=0&&q<pc);invoke('prefetch_pdf',{sessionId:S.info.sessionId,pages,width:Math.round(pdfCalcSize(S.curPage).w)}).catch(()=>{});}else if(!S.isFxl){ensureSection(S.curSec-1).catch(()=>{});ensureSection(S.curSec+1).catch(()=>{});}},60);}
  function scheduleBgMeasure(){if(S.isPdf||S.isFxl||!S.active)return;clearTimeout(S.bgTimer);S.bgTimer=setTimeout(bgMeasureTick,350);}
  function bgMeasureTick(){if(!S.active||S.isPdf||S.isFxl||!S.layout||(S.bgMeasured||0)>=40)return;const cand=[];for(let i=0;i<secList().length;i++)if(!(S.pageCounts.get(i)>0))cand.push(i);
    if(!cand.length){if(!S.bgAllDone){S.bgAllDone=true;afterPosition(false);}return;}cand.sort((a,b)=>Math.abs(a-S.curSec)-Math.abs(b-S.curSec));const idx=cand[0],tok=S.renderToken;
    ensureSection(idx).then(sec=>{if(!S.active||tok!==S.renderToken)return;const f=document.createElement('iframe');S.bgFrame=f;f.style.cssText='position:fixed;left:-20000px;top:0;width:900px;height:700px;visibility:hidden;';
      f.onload=()=>{let ok=false;try{const pages=PC().measurePages(f.contentDocument,S.layout);if(pages>0){S.pageCounts.set(idx,pages);S.bgMeasured=(S.bgMeasured||0)+1;ok=true;}}catch(e){logErr(e);}try{f.remove();}catch(_){}if(S.bgFrame===f)S.bgFrame=null;if(S.active){if(ok)afterPosition(false);else scheduleBgMeasure();}};
      f.srcdoc=PC().buildSrcdoc({bodyHtml:sec.bodyHtml,cssText:sec.cssText||'',settings:settings(),palette:palette(),layout:S.layout,vertical:false});}).catch(()=>{S.bgMeasured=(S.bgMeasured||0)+1;scheduleBgMeasure();});}
  function renderProgressMarks(){const box=$('rd-progress-marks');if(!box)return;box.innerHTML='';let acc=0,total=0;const n=Math.min(60,secList().length);for(let i=0;i<secList().length;i++)total+=secWeight(i);for(let i=1;i<n;i++){acc+=secWeight(i-1);const d=document.createElement('div');d.className='progress-mark';d.style.left=(total?acc/total*100:0)+'%';box.appendChild(d);}}
    let wheelAcc = 0, wheelLastTs = 0, wheelLockUntil = 0, wheelResetTimer = null;
  function onWheelTurnPage(e) {
    if (!S.active) return;
    if (e.ctrlKey || e.metaKey) return;
    const t = e.target && e.target.closest ? e.target.closest('#rd-sidebar, .reader-sidebar, #rd-style-popover, #rd-theme-popover, #rd-goto-popover, #rd-more-menu, #rd-footnote-popover, #rd-notes-drawer, .notes-drawer, .reader-notes-drawer, .reader-popover, .modal, .modal-body') : null;
    if (t) return;
    const s = settings();
    const pdfScroll = S.isPdf && S.pdf && S.pdf.layout === 'scroll';
    const flowScroll = !S.isPdf && (s.flowMode === 'scroll' || s.verticalWriting);
    if (pdfScroll || flowScroll) return;
    const dx = Number(e.deltaX) || 0, dyRaw = Number(e.deltaY) || 0;
    if (Math.abs(dx) > 20 && Math.abs(dx) > Math.abs(dyRaw)) return;
    const dy = e.deltaMode === 1 ? dyRaw * 32 : (e.deltaMode === 2 ? dyRaw * 600 : dyRaw);
    if (Math.abs(dy) < 1) return;
    e.preventDefault();
    const now = Date.now();
    if (now < wheelLockUntil) return;
    if (now - wheelLastTs > 200) wheelAcc = 0;
    wheelLastTs = now;
    wheelAcc += dy;
    if (wheelResetTimer) clearTimeout(wheelResetTimer);
    wheelResetTimer = setTimeout(function () { wheelAcc = 0; }, 220);
    if (Math.abs(wheelAcc) >= 50) {
      const forward = wheelAcc > 0;
      wheelAcc = 0;
      wheelLockUntil = now + 480;
      if (forward) doFlip(1); else doFlip(-1);
    }
  }
  function bindWheelPaging() {
    const outerArea = document.getElementById('rd-stage-area') || document.getElementById('reader-root');
    if (outerArea && !outerArea._rbWheelPagingBound) {
      outerArea._rbWheelPagingBound = true;
      outerArea.addEventListener('wheel', onWheelTurnPage, { passive: false });
    }
    const doc = S.st && S.st.doc;
    if (doc && !doc._rbWheelPagingBound) {
      doc._rbWheelPagingBound = true;
      doc.addEventListener('wheel', onWheelTurnPage, { passive: false });
    }
    bindIframeKeyboard();
  }
  // 键盘事件在 iframe 内不会冒泡到顶层 window，需在每个 iframe Document 上单独绑定一次
  function bindIframeKeyboardDoc(doc) {
    if (!doc || doc === document || !doc.addEventListener) return;
    try { if (window.RBReaderControls && typeof window.RBReaderControls.bindDoc === 'function') window.RBReaderControls.bindDoc(doc); } catch (_) {}
    if (doc._rbKeyPagingBound) return;
    doc._rbKeyPagingBound = true;
    doc.addEventListener('keydown', (e) => {
      if (window.RBReaderShell && typeof window.RBReaderShell.handleKeydown === 'function') {
        window.RBReaderShell.handleKeydown(e);
      }
    });
  }
  function bindIframeKeyboard() {
    try {
      const fr = $('rd-frame');
      bindIframeKeyboardDoc((S.st && S.st.doc) || (fr && fr.contentDocument));
    } catch (_) {}
  }
function afterPosition(saveIt){if(!S.active)return;applySummary(calcSummary());try{bindWheelPaging();}catch(_){}try{if(S.marks)S.marks.renderHighlights();}catch(_){}refreshBookmarkUi(true);try{if(window.RBReaderShell&&window.RBReaderShell.onPositionChanged)window.RBReaderShell.onPositionChanged();}catch(_){}try{if(window.RBReaderControls&&window.RBReaderControls.sync)window.RBReaderControls.sync(settings());}catch(_){}prefetchAround();if(saveIt)queueSaveProgress();savePageCountsSoon();scheduleBgMeasure();}
  function showFootnote(html, ev) { const pop=$('rd-footnote-popover'); if(!pop)return; pop.innerHTML='<div class="rb-footnote-body">'+html+'</div>'; pop.style.position='fixed'; const w=Math.min(420,window.innerWidth-32); pop.style.width=w+'px'; pop.style.left=clamp((ev&&ev.clientX||100)-40,16,Math.max(16,window.innerWidth-w-16))+'px'; pop.style.top=clamp((ev&&ev.clientY||100)+14,16,Math.max(16,window.innerHeight-240))+'px'; pop.hidden=false; pop.classList.remove('hidden'); }
  function bindIframeLinks() {
    const doc=S.st&&S.st.doc; if(!doc)return; bindIframeKeyboardDoc(doc); if(doc._rbLinksBound)return; doc._rbLinksBound=true;
    doc.addEventListener('click',(e)=>{(async()=>{try{const a=e.target&&e.target.closest?e.target.closest('a'):null;if(!a)return;e.preventDefault();const dh=a.getAttribute('data-href');
      if(dh){const hi=dh.lastIndexOf('#');let pathPart=dh.charAt(0)==='#'?'':(hi>=0?dh.slice(0,hi):dh),frag=hi>=0?dh.slice(hi+1):'';try{pathPart=decodeURIComponent(pathPart);}catch(_){}try{frag=decodeURIComponent(frag);}catch(_){}
        let tSec=pathPart?secList().findIndex(s=>s.path&&(s.path===pathPart||s.path.endsWith('/'+pathPart))):-1;if(tSec<0)tSec=S.curSec;
        if(frag){const root=(tSec===S.curSec&&S.mountedMode==='page'&&S.st.doc)?S.st.doc:new DOMParser().parseFromString((await ensureSection(tSec)).bodyHtml,'text/html');let el=null;const nodes=root.querySelectorAll('[id],[name]');for(let i=0;i<nodes.length;i++){if(nodes[i].getAttribute('id')===frag||nodes[i].getAttribute('name')===frag){el=nodes[i];break;}}
          const epubT=a.getAttribute('epub:type')||a.getAttributeNS&&a.getAttributeNS('http://www.idpf.org/2007/ops','type'),note=a.getAttribute('role')==='doc-noteref'||epubT==='noteref'||(el&&(el.tagName==='ASIDE'||el.getAttribute('epub:type')==='footnote'||el.hasAttribute('data-footnote')||el.classList.contains('footnote')));
          if(note&&el){let html=el.innerHTML;if(!html&&el.tagName==='A'&&el.nextElementSibling)html=el.nextElementSibling.innerHTML;showFootnote(html,e);return;}}
        pushHistory();await renderLocation({sectionIndex:tSec,fragment:frag||undefined,charOffset:frag?undefined:0},{animate:false});return;}
      const href=a.getAttribute('href')||'';if(/^https?:/i.test(href))window.RBApp.toast('外部链接已拦截（离线阅读保护）','info',2500);
    }catch(err){logErr(err);}})();});
  }
  function bookPath(){const b=(window.RBApp.books||[]).find(x=>x.id===S.info.bookId);return S.info.path||(b&&b.path)||'';}
  async function onAction(name){try{if(name==='export-md'||name==='export-json'){if(S.marks)await S.marks.exportData(name==='export-md'?'md':'json');return;}if(name==='shortcuts'){window.RBApp.showShortcuts();return;}if(name==='licenses'){window.RBApp.showLicenses();return;}
    const path=bookPath();if(name==='reveal-finder'||name==='external-open'||name==='open-kindle'){if(!path){window.RBApp.toast('找不到书籍文件路径','error',3000);return;}const cmd=name==='reveal-finder'?'reveal_in_finder':(name==='external-open'?'open_with_external':'open_in_kindle');try{await invoke(cmd,{path});}catch(e){window.RBApp.toast(String(e&&e.message||e),'error',4000);}return;}
    if(name==='calibre-convert'){if(!path){window.RBApp.toast('找不到书籍文件路径','error',3000);return;}window.RBApp.toast('正在调用本机 Calibre 转换…','info',5000);try{const res=await invoke('convert_with_calibre',{path,password:null}),epubPath=typeof res==='string'?res:(res&&(res.epubPath||res.path));if(!epubPath)throw new Error('Calibre 未返回 EPUB 路径');if(window.RBApp.openBookById)await window.RBApp.openBookById(S.info.bookId,{path:epubPath,addToLibrary:false});}catch(e){window.RBApp.toast(String(e&&e.message||e),'error',6000);}}
  }catch(e){logErr(e);}}
  function onPdfAction(name){if(!S.isPdf)return;if(name==='fit-page')S.pdf.fit='page';else if(name==='fit-width')S.pdf.fit='width';else if(name==='single')S.pdf.layout='single';else if(name==='spread')S.pdf.layout='spread';else if(name==='scroll')S.pdf.layout='scroll';else if(name==='rotate')S.pdf.rotation=(S.pdf.rotation+90)%360;else if(name==='trim')S.pdf.trim=!S.pdf.trim;else if(name==='zoom-reset')S.pdf.fit='page';else if(name==='zoom-in'||name==='zoom-out'){S.pdf.customScale=clamp(pdfCalcSize(S.curPage).scale*(name==='zoom-in'?1.15:1/1.15),0.4,6);S.pdf.fit='custom';}showPdf(S.curPage,{animate:false}).catch(logErr);}
  function onGoto(text){const t=String(text||'').trim();if(!t)return;if(t.indexOf('%')>=0){const v=parseFloat(t);if(isFinite(v))jumpTo(locationFromPercent(v/100));return;}const n=parseInt(t,10);if(n>0){if(S.isPdf)jumpTo({pageIndex:clamp(n-1,0,pageCountPdf()-1)});else jumpTo(targetFromGlobalPage(n-1));}}
  function ensureBindings(){
    if(boundUi)return;boundUi=true;
    const on=(id,fn)=>{const el=$(id);if(el)el.addEventListener('click',(e)=>{e.preventDefault();fn(e);});};
    on('rd-prev-btn',()=>doFlip(-1,0));on('rd-prev-bottom',()=>doFlip(-1,0));on('rd-next-btn',()=>doFlip(1,0));on('rd-next-bottom',()=>doFlip(1,0));
    on('rd-layout-toggle',()=>{if(!S.active)return;if(S.isPdf){S.pdf.layout=S.pdf.layout==='scroll'?'single':'scroll';showPdf(S.curPage,{animate:false}).catch(logErr);}else window.RBApp.updateSettings({flowMode:settings().flowMode==='scroll'?'page':'scroll'});});
    const sl=$('rd-progress-slider'),tip=$('rd-progress-tooltip');
    if(sl){sl.addEventListener('input',()=>{const v=Number(sl.value)||0;if(tip){tip.textContent=Math.round(v/10)+'%';tip.style.left=(v/10)+'%';tip.hidden=false;tip.classList.remove('hidden');}});sl.addEventListener('change',()=>{if(tip){tip.hidden=true;tip.classList.add('hidden');}jumpTo(locationFromPercent(Number(sl.value)/1000));});}
  }
  async function onSettingsChanged(){
    if(!S.active)return;try{if(S.st&&S.st.doc)S.st.applySettings(settings(),palette(),S.layout);}catch(e){logErr(e);}
    if(S.isPdf){afterPosition(false);return;}
    const nl=computeLayoutNow(),sig=makeSig(nl);if(sig===S.lastSig)return;S.lastSig=sig;
    const keepChar=S.curPageStartChar||0,wantMode=(settings().flowMode==='scroll'||settings().verticalWriting)?'scroll':'page';
    if(S.mountedMode!==wantMode){S.layout=nl;renderLocation({sectionIndex:S.curSec,charOffset:keepChar},{animate:false}).catch(logErr);}
    else if(wantMode==='page')relayoutPage(keepChar).catch(logErr);
    else{S.layout=nl;if(S.st&&S.st.doc)S.st.applySettings(settings(),palette(),S.layout);afterPosition(false);}
  }
  function onResizeDebounced(){
    if(!S.active)return;
    if(S.isPdf){if(S.pdf.layout==='scroll'&&S.pdfScrollCtl){S.layout=pdfLayoutNow();S.pdfScrollCtl.refresh();afterPosition(false);}else showPdf(S.curPage,{animate:false}).catch(logErr);return;}
    if(S.isFxl){S.layout=computeLayoutNow();if(S.st&&S.st.doc)S.st.applySettings(settings(),palette(),S.layout);return;}
    if(S.mountedMode==='page')relayoutPage(S.curPageStartChar||0).catch(logErr);
    else{S.layout=computeLayoutNow();if(S.st&&S.st.doc)S.st.applySettings(settings(),palette(),S.layout);S.lastSig=makeSig(S.layout);}
  }
  function ensureGlobalListeners(){if(boundWin)return;boundWin=true;window.addEventListener('rb-settings-changed',()=>{onSettingsChanged().catch(logErr);});window.RBApi.onWindowResize(()=>{clearTimeout(resizeTimer);resizeTimer=setTimeout(onResizeDebounced,180);});const fr=$('rd-frame');if(fr)fr.addEventListener('load',()=>{try{bindIframeKeyboardDoc(fr.contentDocument);}catch(_){}});}
  function previewFor(dir){dir=dir<0?-1:1;try{if(S.isPdf){const pc=pageCountPdf();let tp=S.curPage+dir;if(S.pdf.layout==='spread')tp=dir>0?(S.curPage===0?Math.min(1,pc-1):Math.min(pc-1,spreadStart(S.curPage)+2)):(S.curPage<=1?0:Math.max(0,spreadStart(S.curPage)-2));if(tp<0||tp>=pc||tp===S.curPage)return{html:'',offsetPx:0,canFlip:false};return{html:pdfSheetHtml(tp),offsetPx:0,canFlip:true};}
    if(S.isFxl){const t=S.curSec+dir;return{html:(S.preHtml&&S.preHtml[t])||'',offsetPx:0,canFlip:t>=0&&t<secList().length};}const tp=S.curPage+dir;if(tp>=0&&tp<S.pagesInSec)return{html:S.st&&S.st.baseFlow?S.st.baseFlow.innerHTML:'',offsetPx:tp*S.layout.stridePage,canFlip:true};const ni=S.curSec+dir;if(ni<0||ni>=secList().length)return{html:'',offsetPx:0,canFlip:false};if(!S.preHtml)S.preHtml={};if(S.preHtml[ni]===undefined)ensureSection(ni).then(s=>{if(S.preHtml)S.preHtml[ni]=s.bodyHtml;}).catch(()=>{});return{html:S.preHtml[ni]||'',offsetPx:dir<0&&S.layout?S.layout.stridePage*0:0,canFlip:true};}catch(_){return{html:'',offsetPx:0,canFlip:false};}}
  async function open(info){try{if(S.active)await close();else{if(S.pdfScrollCtl){try{S.pdfScrollCtl.destroy();}catch(_){}S.pdfScrollCtl=null;}if(S.st){try{S.st.destroy();}catch(_){}S.st=null;}}
    const isPdf=!!(info.isPdf||info.kind==='pdf'||info.pdf),isFxl=!isPdf&&!!(info.isFxl||info.fixedLayout||info.renditionLayout==='pre-paginated'),kind=info.kind||(isPdf?'pdf':'epub'),layout=computeLayoutNow();
    Object.keys(S).forEach(k=>delete S[k]);Object.assign(S,{active:true,info,isPdf,isFxl,kind,curSec:0,curPage:0,pagesInSec:1,layout,layoutKey:makeLayoutKey(layout),pageCounts:new Map(),cache:new Map(),baseItems:[],measureItems:[],pageCharRange:[0,0],curPageStartChar:0,marks:null,pdf:{fit:'page',customScale:96/72,layout:'single',rotation:0,trim:false,zoomPct:100},st:null,mountedMode:'',renderToken:0,history:[],histPos:-1,percent:0,labelText:'',hitRectPage:-1,hitRects:[],scrollLastIdx:0,saveChain:Promise.resolve(),bgMeasured:0,preHtml:{}});S.lastSig=makeSig(layout);destroyPdfScroll();
    const rv=$('reader-view'),root=$('reader-root');if(rv){rv.hidden=false;rv.classList.remove('hidden');}if(root)root.classList.remove('chrome-hidden');const title=info.title||'未命名';if($('rd-title'))$('rd-title').textContent=title;if($('rd-sidebar-title'))$('rd-sidebar-title').textContent=title;if($('rd-sidebar-author'))$('rd-sidebar-author').textContent=info.author||'';const cov=$('rd-sidebar-cover'),cu=fixCoverUrl(info.coverUrl||info.cover||'');if(cov){if(cu)cov.src=cu;else cov.removeAttribute('src');}
    ['rd-pdf-tools-btn','rd-pdfbar'].forEach(id=>{const el=$(id);if(el){el.hidden=!isPdf;el.classList.toggle('hidden',!isPdf);}});
    S.st=new window.RBStage($('rd-frame'));S.st.onFlipRequest=(dir,sp)=>{if(S.active)doFlip(dir,sp||0);};S.st.previewProvider=(dir)=>previewFor(dir);
    S.marks=new window.RBMarks({state:()=>({bookId:S.info.bookId,sessionId:S.info.sessionId,kind:S.kind,sectionIndex:S.curSec,pageIndex:S.curPage,chapterTitle:(secList()[S.curSec]&&secList()[S.curSec].label)||'',bookTitle:S.info.title||''}),doc:()=>S.st&&S.st.doc,items:()=>S.baseItems,getPageCharRange:()=>S.pageCharRange,canHighlight:()=>!S.isPdf&&!S.isFxl,jump:(t)=>jumpTo(t),getProgressPercent:()=>S.percent||0,onChanged:()=>{refreshBookmarkUi(true);try{if(S.marks&&S.mountedMode==='page')S.marks.renderHighlights();}catch(_){}}});await S.marks.loadBook().catch(()=>{});if(!S.active)return;
    if(window.RBReaderControls&&window.RBReaderControls.init)window.RBReaderControls.init({onAction,onPdfAction,onGoto,getPdfState:()=>({isPdf:S.isPdf,fit:S.pdf.fit,zoomPct:S.pdf.zoomPct,layout:S.pdf.layout,rotation:S.pdf.rotation,trim:S.pdf.trim}),onEyeRest:()=>window.RBApp.toast('护眼提醒：请眺望 6 米外 20 秒，让眼睛休息一下 👀','info',8000)});
    if(!isPdf&&!isFxl){const res=await invoke('get_page_counts',{bookId:S.info.bookId,layoutKey:S.layoutKey}).catch(()=>null);if(!S.active)return;const c=res&&(res.counts||res);if(c){if(Array.isArray(c))c.forEach(kv=>{if(Array.isArray(kv))S.pageCounts.set(Number(kv[0]),Number(kv[1]));else if(kv&&kv.sectionIndex!=null)S.pageCounts.set(Number(kv.sectionIndex),Number(kv.pages||kv.pageCount||0));});else Object.keys(c).forEach(k=>S.pageCounts.set(Number(k),Number(c[k])));}}
    ensureBindings();ensureGlobalListeners();let pj=window.RBApp.pendingJump;if(pj)window.RBApp.pendingJump=null;if(pj&&pj.annotation)pj={sectionIndex:pj.annotation.sectionIndex,charOffset:pj.annotation.charOffset,pageIndex:pj.annotation.pageIndex};const pr=info.progress||{};let target=pj||(isPdf?{pageIndex:pr.pageIndex||0}:(Number(pr.charOffset)>0?{sectionIndex:pr.sectionIndex||0,charOffset:pr.charOffset}:{sectionIndex:pr.sectionIndex||0,pageIndex:pr.pageIndex||0}));if(!target||typeof target!=='object')target={sectionIndex:0,charOffset:0};
    try{await renderLocation(target,{animate:false});}catch(e){logErr(e);if(S.active)await renderLocation({sectionIndex:0,charOffset:0},{animate:false});}if(!S.active)return;pushHistory();renderProgressMarks();if(window.RBReaderShell&&window.RBReaderShell.onOpened)window.RBReaderShell.onOpened();
  }catch(e){logErr(e);}}
  async function close(){try{if(!S.active)return;applySummary(calcSummary());const progress=buildProgress();await invoke('save_progress',{bookId:S.info.bookId,progress}).catch(()=>{});const sid=S.info&&S.info.sessionId;S.active=false;S.renderToken++;
    ['saveTimer','pcSaveTimer','preTimer','bgTimer','scrollTimer'].forEach(k=>clearTimeout(S[k]));clearTimeout(resizeTimer);if(S.bgFrame){try{S.bgFrame.remove();}catch(_){}S.bgFrame=null;}if(S.pdfScrollCtl){try{S.pdfScrollCtl.destroy();}catch(_){}S.pdfScrollCtl=null;}if(S.st){try{S.st.destroy();}catch(_){}S.st=null;}if(S.marks&&S.marks.clearTemp){try{S.marks.clearTemp();}catch(_){}}if(S.cache)S.cache.clear();
    ['rd-style-popover','rd-theme-popover','rd-goto-popover','rd-more-menu','rd-searchbar','rd-footnote-popover','rd-notes-drawer','rd-selection-toolbar','rd-progress-tooltip','rd-bookmark-ribbon'].forEach(id=>{const el=$(id);if(el){el.hidden=true;el.classList.add('hidden');}});if(sid!=null)invoke('close_book',{sessionId:sid}).catch(()=>{});}catch(e){logErr(e);}}
  window.RBReader={state:S,open,close,jumpTo,renderLocation,nextPage:(sp)=>doFlip(1,sp),prevPage:(sp)=>doFlip(-1,sp),goHistory,toggleFullscreen,setPdfHitRects,clearPdfHitRects,locationFromPercent};
  if(window.RBReaderShell&&window.RBReaderShell.mountOnce)window.RBReaderShell.mountOnce(window.RBReader);
})();
