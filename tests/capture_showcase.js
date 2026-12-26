/* Capture clean gallery screenshots using only self-made demo books from scripts/make_showcase_books.py. */
(async function () {
  const OUT_DIR = (window.__RB_E2E_DIR || '/tmp/rb-clean-showcase');
  const out = { startedAt: new Date().toISOString(), shots: [], done: false };
  const inv = (c, a) => window.RBApi.invoke(c, a || {});
  const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
  async function saveState() {
    await inv('save_text_file', { path: OUT_DIR + '/showcase.json', content: JSON.stringify(out, null, 2) });
  }
  async function snap(name) {
    try {
      const p = await inv('e2e_snapshot', { name });
      out.shots.push({ name, ok: true, path: p });
    } catch (e) {
      out.shots.push({ name, ok: false, error: String(e && e.message || e) });
    }
    await saveState();
  }
  function frameDoc() { return document.getElementById('rd-frame').contentDocument; }
  try {
    await RBApp.ready();
    await RBApp.updateSettings({ autoHideToolbar: false, uiTheme: 'light', theme: 'paper', fontSize: 19, lineHeight: 1.8, animStyle: 'curl', animDuration: 380, warmth: 12 }, true);
    const rep = await RBApp.importPaths(['/tmp/rb-ultra-showcase-books']);
    out.import = { imported: rep.imported, skipped: rep.skipped, failed: rep.failed, total: RBApp.books.length };
    await sleep(1200);
    await snap('01-bookshelf');

    const targetBook = RBApp.books.find((b) => b.format === 'epub' && b.title.indexOf('松风书简') >= 0)
      || RBApp.books.find((b) => b.format === 'epub');
    await RBApp.openBookById(targetBook.id);
    await sleep(500);
    let targetSec = 1, targetChar = 0;
    const secs = window.RBReader.state.info.sections || [];
    for (let i = 1; i < Math.min(20, secs.length); i++) {
      if (!isNaN(i)) { targetSec = i; break; }
    }
    // Pick chapter with rich text via get_section
    const sid = window.RBReader.state.info.sessionId;
    for (let i = 1; i < Math.min(8, secs.length); i++) {
      const sec = await inv('get_section', { sessionId: sid, sectionIndex: i });
      if ((sec.plainText || '').trim().length >= 1000) { targetSec = i; targetChar = 20; break; }
    }
    out.pickedChapter = { targetSec, label: secs[targetSec] && secs[targetSec].label };
    await RBReader.jumpTo({ sectionIndex: targetSec, charOffset: targetChar });
    await sleep(600);
    await snap('02-reader-paper');

    // 3D curl mid-turn via normal nextPage with slightly longer duration for capture
    await RBApp.updateSettings({ animDuration: 1600 }, false);
    const tp = RBReader.nextPage();
    await sleep(90);
    await snap('03-reader-curl-flip');
    await tp;
    await RBApp.updateSettings({ animDuration: 380 }, false);
    await sleep(200);

    await RBApp.updateSettings({ theme: 'green', warmth: 22 });
    await sleep(300);
    await snap('04-reader-eye-care-green');

    await RBApp.updateSettings({ theme: 'dark', warmth: 10 });
    await sleep(300);
    await snap('05-reader-dark');
    await RBApp.updateSettings({ theme: 'paper', warmth: 12 });
    await sleep(250);

    // Selection toolbar on visible page
    const S0 = window.RBReader.state;
    const doc = frameDoc();
    const pcr = S0.pageCharRange || [0, 200];
    const sa = (pcr[0] || 0) + 12, sb = Math.min((pcr[1] || (sa + 80)), sa + 22);
    const range = window.RBPagerCore.rangeForSpan(doc, S0.baseItems, sa, sb);
    if (range) {
      const sel = doc.defaultView.getSelection();
      sel.removeAllRanges(); sel.addRange(range);
      const el = range.commonAncestorContainer.nodeType === 1 ? range.commonAncestorContainer : range.commonAncestorContainer.parentElement;
      (el || doc.body).dispatchEvent(new (doc.defaultView.MouseEvent)('mouseup', { bubbles: true, cancelable: true }));
      await sleep(180);
      await snap('06-selection-toolbar');
      const tb = document.getElementById('rd-selection-toolbar');
      tb.querySelector('.hl-color[data-color="green"]').click();
      await sleep(450);
      await snap('07-highlight-applied');
    }

    const hls = await inv('list_annotations', { bookId: window.RBReader.state.info.bookId, kind: 'highlight' });
    if (hls.length) {
      window.RBReader.state.marks.openNoteEditor(hls[0]);
      await sleep(150);
      await snap('08-note-drawer');
      document.getElementById('rd-notes-drawer-close').click();
      await sleep(120);
    }

    if (!window.RBReader.state.marks.isBookmarked()) {
      await window.RBReader.state.marks.toggleBookmark();
      await sleep(250);
    }
    document.getElementById('rd-toc-toggle').click();
    await sleep(200);
    const bmTab = Array.from(document.querySelectorAll('button')).find((b) => b.classList.contains('rd-side-tab') && (b.textContent || '').indexOf('书签') >= 0);
    if (bmTab) bmTab.click();
    await sleep(350);
    await snap('09-bookmarks-ribbon-and-panel');
    const closeSide = document.getElementById('rd-sidebar-close');
    if (closeSide) closeSide.click();
    await sleep(120);

    await Promise.race([RBApp.backToLibrary(), sleep(3000)]);
    const pdfB = RBApp.books.find((b) => b.format === 'pdf');
    if (pdfB) {
      await Promise.race([RBApp.openBookById(pdfB.id), sleep(15000)]);
      await sleep(1200);
      await snap('10-pdf-reader');
    }
  } catch (e) {
    out.error = String(e && e.message || e) + ' | ' + String(e && e.stack || '');
  }
  out.done = true;
  await saveState();
})();
