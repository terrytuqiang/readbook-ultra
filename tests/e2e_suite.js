(async function () {
  'use strict';
  const DIR = (window.__RB_E2E_DIR || '/tmp/rb-ultra-e2e');
  const report = {
    startedAt: new Date().toISOString(),
    done: false,
    cases: [],
    metrics: {},
    snapshotResults: {}
  };
  const invoke = (cmd, args) => window.RBApi.invoke(cmd, args || {});
  const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
  function assert(cond, msg) { if (!cond) throw new Error(msg || 'assertion failed'); }
  async function saveReport() {
    report.summary = {
      total: report.cases.length,
      passed: report.cases.filter((c) => c.pass).length,
      failed: report.cases.filter((c) => !c.pass).length
    };
    try {
      await invoke('save_text_file', { path: DIR + '/report.json', content: JSON.stringify(report, null, 2) });
    } catch (e) {
      try { window.__TAURI__.core.invoke('save_text_file', { path: DIR + '/report.json', content: JSON.stringify(report, null, 2) }); } catch (_) {}
    }
  }
  async function writeText(name, content) {
    await invoke('save_text_file', { path: DIR + '/' + name, content });
  }
  async function snap(name) {
    const _ts0 = performance.now();
    try {
      const p = await invoke('e2e_snapshot', { name });
      report.snapshotResults[name] = { ok: true, path: p };
    } catch (e) {
      report.snapshotResults[name] = { ok: false, error: String(e && e.message || e) };
    }
    report.metrics.timingTrace = report.metrics.timingTrace || [];
    report.metrics.timingTrace.push({ op: "snap:" + name, ms: Math.round(performance.now() - _ts0) });
    await saveReport();
  }
  async function waitFor(fn, ms, label) {
    const t0 = Date.now();
    while (Date.now() - t0 < (ms || 10000)) {
      try {
        const v = fn();
        if (v) return v;
      } catch (_) {}
      await sleep(100);
    }
    throw new Error('等待超时: ' + (label || ''));
  }
  async function runCase(name, fn) {
    const t0 = performance.now();
    try {
      const detail = await fn();
      report.cases.push({ name, pass: true, ms: Math.round(performance.now() - t0), detail: detail || null });
      await writeText('progress.log', report.cases.map((c) => (c.pass ? 'PASS ' : 'FAIL ') + c.name + ' ' + c.ms + 'ms ' + (c.error || '')).join('\n'));
    } catch (e) {
      report.cases.push({ name, pass: false, ms: Math.round(performance.now() - t0), error: String(e && e.message || e) + ' | ' + String(e && e.stack || '') });
      try { await invoke('frontend_log', { level: 'error', message: 'E2E FAIL ' + name + ': ' + String(e && e.stack || e) }); } catch (_) {}
    }
    await saveReport();
  }

  function frameDoc() { const f = document.getElementById('rd-frame'); return f ? f.contentDocument : null; }
  function readerVisible() {
    const v = document.getElementById('reader-view');
    return v && !v.classList.contains('hidden') && !v.hidden && window.RBReader && window.RBReader.state.active;
  }
  async function openBookByIdAndWait(id, extraCheck) {
    const _ts0 = performance.now();
    await RBApp.openBookById(id);
    const _tsOpen = performance.now();
    await waitFor(() => readerVisible(), 20000, '阅读器显示');
    await waitFor(() => {
      const S = window.RBReader.state;
      if (S.isPdf) return S.curPage >= 0 && S.info && S.info.pdf;
      const d = frameDoc();
      if (!d) return false;
      const flow = d.getElementById('rb-base-flow');
      if (!flow) return false;
      const txt = (flow.textContent || '').trim();
      return txt.length > 0 || S.pagesInSec > 0;
    }, 20000, '首屏内容渲染');
    if (extraCheck) await extraCheck();
    report.metrics.timingTrace = report.metrics.timingTrace || [];
    report.metrics.timingTrace.push({ op: "openBook:" + id, openApiMs: Math.round(_tsOpen - _ts0), totalMs: Math.round(performance.now() - _ts0) });
  }
  async function backLib() {
    const _ts0 = performance.now();
    await RBApp.backToLibrary();
    await waitFor(() => {
      const lv = document.getElementById('library-view');
      return lv && !lv.classList.contains('hidden');
    }, 10000, '返回书库');
    report.metrics.timingTrace = report.metrics.timingTrace || [];
    report.metrics.timingTrace.push({ op: 'backLib', ms: Math.round(performance.now() - _ts0) });
  }

  await saveReport();
  try {
    await waitFor(() => window.RBApp && window.RBApp.ready && window.RBReader, 10000, '模块加载');
    await RBApp.ready();
  } catch (e) {
    report.cases.push({ name: 'boot', pass: false, error: String(e) });
    await saveReport();
    return;
  }

  try {
    const c = document.createElement('canvas');
    const gl = c.getContext('webgl2') || c.getContext('webgl');
    let renderer = 'unavailable';
    if (gl) {
      const ext = gl.getExtension('WEBGL_debug_renderer_info');
      renderer = ext ? String(gl.getParameter(ext.UNMASKED_RENDERER_WEBGL)) : String(gl.getParameter(gl.RENDERER));
    }
    report.metrics.gpu = {
      webglRenderer: renderer,
      hardwareAccelerated: !!(renderer && !/swiftshader|software|llvmpipe/i.test(renderer)),
      preserve3dSupported: 'transformStyle' in document.documentElement.style || 'webkitTransformStyle' in document.documentElement.style,
      ua: navigator.userAgent
    };
  } catch (e) {
    report.metrics.gpu = { error: String(e) };
  }

  await runCase('01-书库启动与初始渲染', async () => {
    await RBApp.updateSettings({ autoHideToolbar: false });
    assert(window.RBApi && window.RBTheme && window.RBStage, '全局模块未就绪');
    await sleep(400);
    await snap('01-library-initial');
    report.metrics.initialBookCount = RBApp.books.length;
    return { initialBooks: RBApp.books.length, theme: RBApp.settings.theme };
  });

  let sampleBooks = {};
  await runCase('02-导入EPUB/DOCX/GBK-TXT/PDF/AZW3/MOBI真实与样例书籍', async () => {
    const extraPaths = Array.isArray(window.__RB_E2E_EXTRA_PATHS) ? window.__RB_E2E_EXTRA_PATHS : [];
    const samplesDir = window.__RB_E2E_SAMPLES_DIR || '/tmp/rb-ultra-samples';
    const paths = [samplesDir].concat(extraPaths.filter((p) => typeof p === 'string' && p.length > 0));
    const rep = await RBApp.importPaths(paths);
    assert(rep, 'importPaths 返回空');
    report.metrics.importReport = { imported: rep.imported, skipped: rep.skipped, failed: rep.failed, totalBooks: RBApp.books.length };
    assert(rep.failed.length === 0, '导入失败项: ' + JSON.stringify(rep.failed));
    assert(RBApp.books.length >= 4, '书库书籍数量不足: ' + RBApp.books.length);
    for (const b of RBApp.books) {
      if (b.title.includes('青云') && b.format === 'epub') sampleBooks.epub = b;
      if (b.title.includes('山河手册') && b.format === 'docx') sampleBooks.docx = b;
      if (b.title.includes('编码测试') && b.format === 'txt') sampleBooks.gbk = b;
      if (b.format === 'pdf' && b.path.indexOf('5pages.pdf') >= 0) sampleBooks.pdf5 = b;
      if (b.format === 'pdf' && b.path.indexOf('历史朝代') >= 0) sampleBooks.pdfMap = b;
      if (b.format === 'azw3') sampleBooks.azw3 = b;
      if (!sampleBooks.mobi && b.format === 'mobi') sampleBooks.mobi = b;
    }
    assert(sampleBooks.epub && sampleBooks.docx && sampleBooks.gbk && sampleBooks.pdf5, '样例书键缺失: ' + JSON.stringify(Object.keys(sampleBooks)));
    await sleep(600);
    await snap('02-library-grid');
    return { imported: rep.imported, skipped: rep.skipped, total: RBApp.books.length, covers: RBApp.books.map((b) => ({ f: b.format, hasCover: b.hasCover, title: b.title.slice(0, 18) })) };
  });

  await runCase('03-书库封面协议加载与视图切换筛选', async () => {
    const coverUrls = RBApp.books.filter((b) => b.hasCover).slice(0, 4).map((b) => b.coverUrl);
    const checks = await Promise.all(coverUrls.map((u) => new Promise((resolve) => {
      const im = new Image();
      im.onload = () => resolve({ ok: true, w: im.naturalWidth, h: im.naturalHeight, url: u.slice(0, 40) });
      im.onerror = () => resolve({ ok: false, err: 'img onerror', url: u.slice(0, 40) });
      im.src = u;
      setTimeout(() => { if (!im.complete) resolve({ ok: false, err: 'timeout', url: u.slice(0, 40) }); }, 4000);
    })));
    report.metrics.coverChecks = checks;
    const imgs = { checks: checks, loaded: checks.filter((c) => c.ok).length, total: checks.length };
    assert(imgs.loaded > 0, 'rbres 封面协议加载失败: ' + JSON.stringify(checks));
    document.getElementById('lib-layout-list').click();
    await sleep(150);
    assert(document.getElementById('lib-books-container').classList.contains('book-list'), '未切换到列表视图');
    await snap('03-library-list');
    document.getElementById('lib-layout-grid').click();
    await sleep(120);
    const sInput = document.getElementById('lib-search-input');
    sInput.value = '青云';
    sInput.dispatchEvent(new Event('input', { bubbles: true }));
    await sleep(200);
    const filtered = document.querySelectorAll('#lib-books-container .book-card').length;
    assert(filtered >= 1 && filtered < RBApp.books.length, '搜索过滤未生效: ' + filtered);
    sInput.value = '';
    sInput.dispatchEvent(new Event('input', { bubbles: true }));
    return { coverLoaded: imgs, filteredCount: filtered };
  });

  await runCase('04-EPUB阅读分页与3D翻页动画实测', async () => {
    await openBookByIdAndWait(sampleBooks.epub.id);
    await sleep(500);
    const S = window.RBReader.state;
    const d = frameDoc();
    const textLen = (d.getElementById('rb-base-flow').textContent || '').length;
    assert(textLen > 50, 'EPUB 正文文本太短: ' + textLen);
    report.metrics.epubFirst = { chapter: document.getElementById('rd-chapter-label').textContent, pagesInSec: S.pagesInSec, curPage: S.curPage, textLen, sections: S.info.sections.length, openMs: S.info.timings.openMs };
    await snap('04-epub-reading');

    // 若在章内只有1页则先跳到文字多的章
    if (S.pagesInSec < 2) {
      await RBReader.jumpTo({ sectionIndex: Math.min(2, S.info.sections.length - 1), charOffset: 0 });
      await sleep(400);
    }
    const beforeSec = S.curSec, beforePage = S.curPage;
    await RBApp.updateSettings({ animDuration: 1100 }, false);
    const turnPromise = RBReader.nextPage();
    await sleep(260);
    const dMid = frameDoc();
    const leaf = dMid.getElementById('rb-leaf');
    const leafActive = leaf && (leaf.classList.contains('is-active') || leaf.style.visibility === 'visible');
    const leafTransform = leaf ? (leaf.style.transform || (dMid.defaultView.getComputedStyle(leaf).transform || '')) : '';
    await turnPromise;
    await sleep(350);
    const moved = (S.curSec !== beforeSec || S.curPage !== beforePage);
    assert(moved, '翻页后位置未变化');
    report.metrics.pageTurnAnimation = { leafActiveMidTurn: !!leafActive, leafTransformMidTurn: leafTransform, from: [beforeSec, beforePage], to: [S.curSec, S.curPage] };

    // 在翻页中途抓取一帧画面
    const t2 = RBReader.nextPage();
    await sleep(280);
    await snap('05-curl-turn-mid');
    await t2;
    await RBApp.updateSettings({ animDuration: 380 }, false);
    // Open TOC sidebar briefly for visual verification then close
    document.getElementById('rd-toc-toggle').click();
    await sleep(250);
    await snap('05b-toc-sidebar');
    document.getElementById('rd-sidebar-close').click();
    return report.metrics.pageTurnAnimation;
  });

  await runCase('05-护眼主题切换与字号重排锚定', async () => {
    const S = window.RBReader.state;
    await RBApp.updateSettings({ theme: 'green', warmth: 25 });
    await sleep(300);
    const bgGreen = getComputedStyle(document.getElementById('reader-root')).getPropertyValue('--rd-bg').trim().toLowerCase();
    assert(bgGreen !== '' && bgGreen !== 'rgb(247, 244, 238)' && bgGreen !== '#f7f4ee', '护眼豆绿主题未生效: ' + bgGreen);
    await snap('06-eye-care-green');
    await RBApp.updateSettings({ theme: 'dark', warmth: 10 });
    await sleep(300);
    await snap('07-theme-dark');
    const bgDark = getComputedStyle(document.getElementById('reader-root')).getPropertyValue('--rd-bg').trim().toLowerCase();
    await RBApp.updateSettings({ theme: 'paper', warmth: 12 });
    await sleep(250);

    if (S.curPage === 0) { await RBReader.nextPage(); await sleep(350); }
    const beforeChar = S.pageCharRange[0] || S.curPageStartChar || 0;
    await RBApp.updateSettings({ fontSize: 25 });
    await sleep(700);
    const afterChar = S.pageCharRange[0] || S.curPageStartChar || 0;
    const shift = Math.abs(afterChar - beforeChar);
    await RBApp.updateSettings({ fontSize: 19 });
    await sleep(500);
    assert(shift < 1200, '字号调整后位置偏移过大: ' + shift);
    return { bgGreen, bgDark, charBefore: beforeChar, charAfter: afterChar, shift, afterPages: S.pagesInSec };
  });

  await runCase('06-书签丝带一键切换与重启/重开持久化', async () => {
    const S = window.RBReader.state;
    const bookId = S.info.bookId;
    if (S.marks.isBookmarked()) { await S.marks.toggleBookmark(); await sleep(200); }
    document.getElementById('rd-bookmark-btn').click();
    await sleep(350);
    assert(S.marks.isBookmarked(), '点击书签按钮后未识别当前页书签');
    const ribbon = document.getElementById('rd-bookmark-ribbon');
    assert(ribbon && !ribbon.classList.contains('hidden'), '页角书签丝带未显示');
    await snap('08-bookmark-ribbon');
    const dbBefore = await invoke('list_annotations', { bookId, kind: 'bookmark' });
    assert(dbBefore.length >= 1, '数据库未存书签');

    // 重开书验证持久化
    await backLib();
    await openBookByIdAndWait(bookId);
    await sleep(300);
    assert(window.RBReader.state.marks.isBookmarked(), '重开书后当前页书签未恢复');
    // 点击丝带移除
    document.getElementById('rd-bookmark-ribbon').click();
    await sleep(300);
    const dbAfter = await invoke('list_annotations', { bookId, kind: 'bookmark' });
    assert(!window.RBReader.state.marks.isBookmarked(), '点击丝带后未移除书签');
    return { dbBefore: dbBefore.length, dbAfter: dbAfter.length };
  });

  await runCase('07-选区高亮与右侧抽屉笔记编辑', async () => {
    await RBReader.jumpTo({ sectionIndex: 2, charOffset: 0 });
    await sleep(500);
    const d = frameDoc();
    const p = d.querySelector('#rb-base-flow p');
    assert(p && p.firstChild, '未找到正文段落 p');
    const len = p.firstChild.nodeValue ? p.firstChild.nodeValue.length : 0;
    const range = d.createRange();
    range.setStart(p.firstChild, 0);
    range.setEnd(p.firstChild, Math.min(18, Math.max(1, len)));
    const sel = frameDoc().defaultView.getSelection();
    sel.removeAllRanges();
    sel.addRange(range);
    p.dispatchEvent(new (frameDoc().defaultView.MouseEvent)('mouseup', { bubbles: true, cancelable: true, clientX: 220, clientY: 220 }));
    await sleep(150);
    const tb = document.getElementById('rd-selection-toolbar');
    assert(tb && !tb.classList.contains('hidden'), '选区浮动工具条未弹出');
    await snap('09-selection-toolbar');
    tb.querySelector('.hl-color[data-color="yellow"]').click();
    await sleep(450);
    const bookId = window.RBReader.state.info.bookId;
    const hls = await invoke('list_annotations', { bookId, kind: 'highlight' });
    assert(hls.length >= 1, '高亮未落库');
    // 打开右侧抽屉编辑笔记
    const marks = window.RBReader.state.marks;
    marks.openNoteEditor(hls[0]);
    await sleep(150);
    const ta = document.getElementById('rd-note-text');
    ta.value = '这是 E2E 自动测试写入的笔记内容';
    document.getElementById('rd-note-save').click();
    await sleep(450);
    const after = await invoke('list_annotations', { bookId, kind: 'highlight' });
    const found = after.find((x) => x.id === hls[0].id);
    assert(found && found.note.indexOf('E2E') >= 0, '笔记内容未保存到数据库');
    await snap('10-note-drawer');
    document.getElementById('rd-notes-drawer-close').click();
    return { highlights: hls.length, noteSaved: found.note };
  });

  await runCase('08-书内搜索与脚注气泡弹窗', async () => {
    await RBReader.jumpTo({ sectionIndex: 2, charOffset: 0 });
    await sleep(400);
    document.getElementById('rd-search-toggle').click();
    await sleep(120);
    assert(!document.getElementById('rd-searchbar').classList.contains('hidden'), '搜索条未显示');
    const input = document.getElementById('rd-search-input');
    input.value = '青云令';
    input.dispatchEvent(new Event('input', { bubbles: true }));
    await sleep(1200);
    const countText = document.getElementById('rd-search-count').textContent || '';
    const srItems = document.querySelectorAll('#rd-side-search-list .sr-item').length;
    assert(srItems > 0 || !countText.startsWith('0'), '书内搜索未找到关键词: count=' + countText + ' items=' + srItems);
    await snap('11-search-results');
    document.getElementById('rd-search-close').click();
    await sleep(150);

    // 脚注
    const d = frameDoc();
    const links = Array.from(d.querySelectorAll('a[data-href]')).filter((a) => (a.getAttribute('data-href') || '').indexOf('fn') >= 0 || a.getAttribute('epub:type') === 'noteref');
    assert(links.length > 0, '未找到脚注链接');
    const a = links[0];
    a.dispatchEvent(new (frameDoc().defaultView.MouseEvent)('click', { bubbles: true, cancelable: true, clientX: 240, clientY: 240 }));
    await sleep(600);
    const pop = document.getElementById('rd-footnote-popover');
    assert(pop && !pop.classList.contains('hidden'), '脚注弹窗未显示');
    const popText = pop.textContent || '';
    assert(popText.indexOf('脚注') >= 0, '脚注内容不符: ' + popText.slice(0, 80));
    await snap('12-footnote-popover');
    pop.classList.add('hidden');
    return { searchCount: countText, srItems, footnoteText: popText.slice(0, 80) };
  });

  await runCase('09-PDF原版面协议渲染翻页缩放与PDF搜索框', async () => {
    await backLib();
    await openBookByIdAndWait(sampleBooks.pdf5.id);
    await sleep(600);
    const d = frameDoc();
    assert(d, 'PDF iframe 文档为空');
    const img = await waitFor(() => {
      const dd = frameDoc();
      if (!dd) return null;
      const imgs = Array.from(dd.querySelectorAll('img'));
      return imgs.find((i) => i.complete && i.naturalWidth > 50) || null;
    }, 15000, 'PDF 页面 img 加载');
    assert(img.src.indexOf('rbpdf://') === 0 || img.src.indexOf('http://rbpdf.localhost/') === 0 || img.src.indexOf('https://rbpdf.localhost/') === 0, 'PDF 图片 URL 非 rbpdf 协议: ' + img.src.slice(0, 60));
    const w1 = img.getBoundingClientRect().width;
    await snap('13-pdf-page1');

    const p0 = window.RBReader.state.curPage;
    await RBReader.nextPage();
    await sleep(700);
    assert(window.RBReader.state.curPage !== p0, 'PDF 翻页未改变页码');

    // PDF 搜索并显示高亮框
    const hits = await invoke('search_in_book', { sessionId: window.RBReader.state.info.sessionId, query: 'Page', maxResults: 10, caseSensitive: false });
    assert(hits.length > 0, 'PDF 搜索无结果');
    assert(hits.some((h) => h.rects && h.rects.length > 0), 'PDF 搜索结果缺少高亮框坐标');

    // 点击放大
    const zoomLabelBefore = document.getElementById('rd-pdf-zoom-label').textContent;
    document.getElementById('rd-pdf-zoom-in').click();
    await sleep(500);
    const zoomLabelAfter = document.getElementById('rd-pdf-zoom-label').textContent;
    await snap('14-pdf-zoom');
    return { naturalW: img.naturalWidth, pageChangedFrom: p0, zoomLabelBefore, zoomLabelAfter, pdfHits: hits.length };
  });

  await runCase('10-Kindle-AZW3(KF8/HUFF-CDIC)与MOBI真解析', async () => {
    if (!sampleBooks.azw3 || !sampleBooks.mobi) return { skipped: '未提供可选真实 Kindle 样本（可通过 RB_E2E_EXTRA_PATHS 环境变量传入）' };
    await backLib();
    await openBookByIdAndWait(sampleBooks.azw3.id);
    await sleep(500);
    const d1 = frameDoc();
    const txt1 = (d1.getElementById('rb-base-flow').textContent || '').trim();
    assert(txt1.length > 50 && /[\u4e00-\u9fa5]/.test(txt1), 'AZW3 正文非中文或为空');
    const azwInfo = { title: window.RBReader.state.info.title, sections: window.RBReader.state.info.sections.length, sampleChars: txt1.length, sample: txt1.slice(0, 60) };
    await snap('15-azw3-reader');

    await backLib();
    await openBookByIdAndWait(sampleBooks.mobi.id);
    await sleep(500);
    const d2 = frameDoc();
    const txt2 = (d2.getElementById('rb-base-flow').textContent || '').trim();
    assert(txt2.length > 50 && /[\u4e00-\u9fa5]/.test(txt2), 'MOBI 正文非中文或为空');
    await snap('16-mobi-reader');
    return { azw3: azwInfo, mobi: { title: window.RBReader.state.info.title, sections: window.RBReader.state.info.sections.length, sampleChars: txt2.length, sample: txt2.slice(0, 60) } };
  });

  await runCase('11-DOCX表格标题与GBK-TXT编码渲染', async () => {
    await backLib();
    await openBookByIdAndWait(sampleBooks.docx.id);
    await sleep(500);
    let hasTable = false;
    let docxText = '';
    for (let i = 0; i < Math.min(10, window.RBReader.state.info.sections.length); i++) {
      const sec = await invoke('get_section', { sessionId: window.RBReader.state.info.sessionId, sectionIndex: i });
      if ((sec.bodyHtml || '').indexOf('<table') >= 0) hasTable = true;
      docxText += sec.plainText || '';
    }
    assert(hasTable, 'DOCX 表格未转换为 HTML table');
    assert(docxText.indexOf('山川') >= 0 || docxText.indexOf('山河') >= 0 || docxText.indexOf('地理') >= 0, 'DOCX 文本内容不符');
    await snap('17-docx-reader');

    await backLib();
    await openBookByIdAndWait(sampleBooks.gbk.id);
    await sleep(500);
    const dt = frameDoc();
    let allTxt = '';
    const secCount = Math.min(5, window.RBReader.state.info.sections.length);
    for (let si = 0; si < secCount; si++) {
      const sec = await invoke('get_section', { sessionId: window.RBReader.state.info.sessionId, sectionIndex: si });
      allTxt += (sec.plainText || '') + '\n';
    }
    assert(allTxt.indexOf('�') === -1, 'GBK 文本出现乱码替换符');
    assert(allTxt.indexOf('青山隐隐') >= 0 || allTxt.indexOf('章节标题') >= 0, 'GBK 正文内容不符: ' + allTxt.slice(0, 80));
    await snap('18-gbk-txt-reader');
    return { docxHasTable: hasTable, gbkSections: window.RBReader.state.info.sections.length, gbkSample: allTxt.slice(0, 50) };
  });

  await runCase('12-阅读进度落盘与重开恢复', async () => {
    const S = window.RBReader.state;
    const bookId = S.info.bookId;
    await RBReader.nextPage();
    await sleep(300);
    await RBReader.nextPage();
    await sleep(500);
    const posBeforeClose = { sec: S.curSec, page: S.curPage, char: S.curPageStartChar };
    await backLib();
    const books = await invoke('list_books', {});
    const row = books.find((b) => b.id === bookId);
    assert(row && row.lastReadAt > 0, '书籍 lastReadAt 未更新');
    await openBookByIdAndWait(bookId);
    await sleep(600);
    const S2 = window.RBReader.state;
    const posAfterReopen = { sec: S2.curSec, page: S2.curPage, char: S2.curPageStartChar, progress: S2.info.progress };
    const restored = (posAfterReopen.sec === posBeforeClose.sec && posAfterReopen.page === posBeforeClose.page && Math.abs(posAfterReopen.char - posBeforeClose.char) <= 5);
    assert(restored, '重开书进度未恢复: before=' + JSON.stringify(posBeforeClose) + ' after=' + JSON.stringify(posAfterReopen));
    report.metrics.progressPersistence = { before: posBeforeClose, after: posAfterReopen, rowProgress: row.progress };
    return report.metrics.progressPersistence;
  });

  await runCase('13-回到书库生成最终书架画面', async () => {
    await backLib();
    await sleep(500);
    await snap('19-final-library');
    return { books: RBApp.books.length };
  });

  await runCase('14-系统字体列表与切换排版', async () => {
    await openBookByIdAndWait(sampleBooks.epub.id);
    await sleep(300);
    const fonts = await invoke('list_system_fonts', {});
    assert(Array.isArray(fonts) && fonts.length >= 30, '系统字体列表数量异常: ' + (fonts && fonts.length));
    await waitFor(() => {
      const sel = document.getElementById('set-font-family');
      const opts = sel ? sel.querySelectorAll('#sys-fonts-optgroup option') : [];
      return opts.length >= 30 ? true : null;
    }, 8000, '字体下拉框加载系统字体');
    const fam = fonts.find((f) => /Kaiti SC/i.test(f)) || fonts.find((f) => /Songti SC|PingFang SC|Heiti SC/i.test(f)) || fonts[0];
    await RBApp.updateSettings({ fontFamily: 'sys:' + fam, customFontFamily: '' });
    await sleep(700);
    const selVal = document.getElementById('set-font-family').value;
    assert(selVal === 'sys:' + fam, '下拉框选中值未同步: ' + selVal);
    const d = frameDoc();
    const flowEl = d.getElementById('rb-base-flow');
    const computedFF = d.defaultView.getComputedStyle(flowEl).fontFamily || '';
    assert(computedFF.indexOf(fam) >= 0, '正文实际 font-family 未应用系统字体: ' + computedFF + ' 期望含 ' + fam);
    const pEl14 = d.querySelector('#rb-base-flow p');
    assert(pEl14, '未找到正文 <p> 段落用于字体所见即所得校验');
    const pFF14 = d.defaultView.getComputedStyle(pEl14).fontFamily || '';
    assert(pFF14.indexOf(fam) >= 0, '正文 <p> 段落 font-family 未同步系统字体（假生效回归检查）: ' + pFF14 + ' 期望含 ' + fam);
    await snap('14-system-font-applied');
    await RBApp.updateSettings({ fontFamily: 'serif' });
    await sleep(300);
    return { systemFontCount: fonts.length, selectedFamily: fam, computedFontFamily: computedFF };
  });

  await runCase('15-鼠标滚轮上下翻页与防连翻节流', async () => {
    await RBApp.updateSettings({ flowMode: 'page', verticalWriting: false, animDuration: 300, fontFamily: 'serif' });
    await sleep(500);
    const S = window.RBReader.state;
    // Ensure we are on a section with >= 2 pages
    if (S.pagesInSec < 2) {
      await RBReader.jumpTo({ sectionIndex: Math.min(2, S.info.sections.length - 1), charOffset: 0 });
      await sleep(500);
    }
    function fireWheel(dy) {
      const dd = frameDoc();
      const target = dd.querySelector('#rb-base-flow p') || dd.body;
      const ev = new (dd.defaultView.WheelEvent)('wheel', { deltaY: dy, deltaMode: 0, bubbles: true, cancelable: true, clientX: 320, clientY: 260 });
      target.dispatchEvent(ev);
      return ev.defaultPrevented;
    }
    const pos0 = { sec: S.curSec, page: S.curPage };
    const prevented = fireWheel(120);
    assert(prevented, '分页模式下滚轮应阻止默认滚动行为');
    await waitFor(() => { const st = window.RBReader.state; return st.curSec > pos0.sec || (st.curSec === pos0.sec && st.curPage > pos0.page); }, 8000, '滚轮向下翻页生效');
    await sleep(700);
    const pos1 = { sec: S.curSec, page: S.curPage };

    // Burst of wheel events in one tick must only turn at most one page
    for (let i = 0; i < 8; i++) fireWheel(120);
    await sleep(1200);
    const pos2 = { sec: S.curSec, page: S.curPage };
    const burstOk = pos2.sec === pos1.sec ? pos2.page <= pos1.page + 1 : (pos2.sec === pos1.sec + 1);
    assert(burstOk, '一次惯性滚轮连翻多页（节流失效）: pos1=' + JSON.stringify(pos1) + ' pos2=' + JSON.stringify(pos2));

    // Wheel up flips back (query fresh DOM node in current document)
    fireWheel(-120);
    await waitFor(() => { const st = window.RBReader.state; return st.curSec < pos2.sec || (st.curSec === pos2.sec && st.curPage < pos2.page); }, 10000, '滚轮向上翻回上一页');
    await sleep(300);
    const posBack = { sec: window.RBReader.state.curSec, page: window.RBReader.state.curPage };

    // Continuous scroll mode must NOT intercept wheel
    await RBApp.updateSettings({ flowMode: 'scroll' });
    await waitFor(() => window.RBReader.state.mountedMode === 'scroll', 12000, '进入连续滚动模式');
    await sleep(300);
    const d2 = frameDoc();
    const evScroll = new (d2.defaultView.WheelEvent)('wheel', { deltaY: 120, deltaMode: 0, bubbles: true, cancelable: true, clientX: 320, clientY: 260 });
    d2.body.dispatchEvent(evScroll);
    assert(!evScroll.defaultPrevented, '连续滚动模式下滚轮不应被翻页拦截');
    await RBApp.updateSettings({ flowMode: 'page' });
    await waitFor(() => window.RBReader.state.mountedMode === 'page', 12000, '回到分页模式');
    await sleep(200);
    await Promise.race([backLib(), sleep(8000)]);
    return { preventedDefault: prevented, pos0, pos1, pos2AfterBurst: pos2, posAfterWheelUp: posBack, scrollModeUnprevented: !evScroll.defaultPrevented };
  });

  await runCase('16-窗口控制按钮弹层关闭与字体即选即用', async () => {
    async function waitAsync(fn, ms, label) {
      const t0 = Date.now();
      while (Date.now() - t0 < (ms || 8000)) {
        try { const v = await fn(); if (v) return v; } catch (_) {}
        await sleep(150);
      }
      throw new Error('等待超时: ' + (label || ''));
    }
    await backLib();
    await RBApp.updateSettings({ autoHideToolbar: false });
    await sleep(300);

    // 1) 书库顶栏与阅读器顶栏内嵌窗口控制按钮齐全
    const libCtrls = document.getElementById('lib-win-controls');
    const rdCtrls = document.getElementById('rd-win-controls');
    assert(libCtrls && rdCtrls, '缺少书库或阅读器内嵌窗口控制组');
    const libMin = libCtrls.querySelector('[data-win-action="minimize"]');
    const libMax = libCtrls.querySelector('[data-win-action="toggle-maximize"]');
    const libClose = libCtrls.querySelector('[data-win-action="close"]');
    assert(libMin && libMax && libClose, '书库内嵌最小化/最大化/关闭按钮不完整');
    assert(rdCtrls.querySelector('[data-win-action="minimize"]') && rdCtrls.querySelector('[data-win-action="close"]'), '阅读器内嵌窗口按钮不完整');

    // 2) 最大化 -> 还原（按钮点击与图标状态同步）
    const qs0 = await invoke('window_action', { action: 'query' });
    if (qs0 && qs0.maximized) { await invoke('window_action', { action: 'toggle_maximize' }); await sleep(350); }
    libMax.click();
    await waitAsync(async () => {
      const s = await invoke('window_action', { action: 'query' });
      return s.maximized === true && libMax.classList.contains('is-maximized') ? s : null;
    }, 8000, '点击内嵌最大化按钮后窗口最大化且图标切换');
    libMax.click();
    await waitAsync(async () => {
      const s = await invoke('window_action', { action: 'query' });
      return s.maximized === false && !libMax.classList.contains('is-maximized') ? s : null;
    }, 8000, '再次点击按钮后窗口还原且图标恢复');

    // 3) 最小化按钮与恢复
    libMin.click();
    const sMin = await waitAsync(async () => {
      const s = await invoke('window_action', { action: 'query' });
      return s.minimized === true ? s : null;
    }, 8000, '点击内嵌最小化按钮后窗口最小化');
    await invoke('window_action', { action: 'unminimize' });
    await waitAsync(async () => {
      const s = await invoke('window_action', { action: 'query' });
      return s.minimized === false ? s : null;
    }, 8000, '最小化后窗口恢复显示');
    await sleep(500);

    // 4) 打开 EPUB，验证主题与字体弹层的 × 按钮与“点击面板外（含正文 iframe 内）关闭”
    await openBookByIdAndWait(sampleBooks.epub.id);
    await sleep(500);
    const themePop = document.getElementById('rd-theme-popover');
    const stylePop = document.getElementById('rd-style-popover');
    const themeClose = document.getElementById('rd-theme-popover-close');
    const styleClose = document.getElementById('rd-style-popover-close');
    assert(themeClose && styleClose, '主题或字体面板缺少 × 关闭按钮');

    document.getElementById('rd-theme-btn').click();
    await sleep(200);
    assert(themePop && !themePop.classList.contains('hidden'), '点击主题图标后主题面板未打开');
    themeClose.click();
    await sleep(150);
    assert(themePop.classList.contains('hidden'), '点击主题面板 × 按钮后未关闭');

    document.getElementById('rd-theme-btn').click();
    await sleep(200);
    assert(!themePop.classList.contains('hidden'), '重新打开主题面板失败');
    const ddOut = frameDoc();
    const pOut = ddOut.querySelector('#rb-base-flow p') || ddOut.body;
    const PEv = ddOut.defaultView.PointerEvent || ddOut.defaultView.MouseEvent;
    pOut.dispatchEvent(new PEv('pointerdown', { bubbles: true, cancelable: true }));
    await sleep(200);
    assert(themePop.classList.contains('hidden'), '点击弹窗外正文（iframe 内）未关闭主题面板');

    document.getElementById('rd-style-btn').click();
    await sleep(250);
    assert(!stylePop.classList.contains('hidden'), '点击 Aa 后字体排版面板未打开');
    pOut.dispatchEvent(new PEv('pointerdown', { bubbles: true, cancelable: true }));
    await sleep(200);
    assert(stylePop.classList.contains('hidden'), '点击弹窗外正文未关闭字体面板');
    await snap('16-window-controls-and-popovers');

    // 5) 字体所见即所得：直接修改下拉框并触发 change，无需额外刷新即可改变 <p> 段落字体
    document.getElementById('rd-style-btn').click();
    await sleep(250);
    const sel = document.getElementById('set-font-family');
    const getPFont = () => {
      const d = frameDoc();
      const p = d && d.querySelector('#rb-base-flow p');
      return p ? (d.defaultView.getComputedStyle(p).fontFamily || '') : '';
    };
    const pFFBefore = getPFont();
    sel.value = 'kai';
    sel.dispatchEvent(new Event('change', { bubbles: true }));
    const pKai = await waitAsync(() => {
      const ff = getPFont();
      return ff && /kai/i.test(ff) ? ff : null;
    }, 6000, '选择楷体后正文 <p> 自动应用楷体（无需手动刷新）');
    assert(window.RBApp.settings.fontFamily === 'kai' && sel.value === 'kai', '楷体设置值或下拉选中值未同步');

    sel.value = 'sans';
    sel.dispatchEvent(new Event('change', { bubbles: true }));
    const pSans = await waitAsync(() => {
      const ff = getPFont();
      return ff && ff !== pKai && /yahei|pingfang/i.test(ff) ? ff : null;
    }, 6000, '再切换无衬线后正文 <p> 字体再次即时变化');

    styleClose.click();
    await sleep(150);
    assert(stylePop.classList.contains('hidden'), '点击字体面板 × 按钮后未关闭');
    await RBApp.updateSettings({ fontFamily: 'serif' });
    await backLib();
    return { windowButtonsOk: true, popoverCloseBtnOk: true, outsideIframeClickCloseOk: true, pFFBefore, pKai, pSans };
  });

  report.done = true;
  report.finishedAt = new Date().toISOString();
  await saveReport();
  try { await invoke('frontend_log', { level: 'info', message: 'E2E SUITE DONE pass=' + report.summary.passed + ' fail=' + report.summary.failed }); } catch (_) {}
})();
