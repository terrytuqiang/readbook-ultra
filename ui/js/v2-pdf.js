(function () {
  'use strict';

  var BASE_PT_SCALE = 96 / 72;
  var PAGE_GAP = 16;
  var TOP_PAD = 18;

  function clampPage(p, count) {
    var n = Math.floor(Number(p) || 0);
    if (n < 0) n = 0;
    if (count > 0 && n > count - 1) n = count - 1;
    return n;
  }

  function invokeSafe(cmd, args) {
    try {
      if (window.RBApi && typeof window.RBApi.invoke === 'function') {
        return Promise.resolve(window.RBApi.invoke(cmd, args)).catch(function () {});
      }
    } catch (e) {}
    return Promise.resolve();
  }

  function fmtPct(v) {
    var n = Number(v);
    if (!isFinite(n)) n = 0;
    return (Math.round(n * 1000000) / 10000) + '%';
  }

  function rectValues(r) {
    if (Array.isArray(r)) return [r[0], r[1], r[2], r[3]];
    if (r && typeof r === 'object') {
      if (Array.isArray(r.rect)) return [r.rect[0], r.rect[1], r.rect[2], r.rect[3]];
      return [r.x, r.y, r.w, r.h];
    }
    return [0, 0, 0, 0];
  }

  function rectsHtml(rects) {
    if (!Array.isArray(rects) || !rects.length) return '';
    var out = [];
    for (var i = 0; i < rects.length; i++) {
      var v = rectValues(rects[i]);
      out.push('<div class="pdf-hit-rect" style="position:absolute;left:' +
        fmtPct(Number(v[0]) * 100) + ';top:' + fmtPct(Number(v[1]) * 100) +
        ';width:' + fmtPct(Number(v[2]) * 100) + ';height:' +
        fmtPct(Number(v[3]) * 100) + '"></div>');
    }
    return out.join('');
  }

  function pageUrl(sessionId, pageIndex, cssWidthPx) {
    var w = Math.round(Number(cssWidthPx || 800) * (window.devicePixelRatio || 1));
    w = ((Math.min(3200, Math.max(160, w)) + 15) >> 4) << 4;
    var p = Math.max(0, Math.floor(Number(pageIndex) || 0));
    var isWinUA = (navigator.userAgent || '').indexOf('Windows') !== -1;
    var base = (window.RBApi && RBApi.protocolBase) ? RBApi.protocolBase('rbpdf') : (isWinUA ? 'http://rbpdf.localhost' : 'rbpdf://localhost');
    return base + '/' + encodeURIComponent(String(sessionId)) + '/' + p + '?w=' + w;
  }

  function calcSize(pair, availW, availH, fitMode, customScale, rotation, trim) {
    var wPt = Number(pair && pair[0]) || 1;
    var hPt = Number(pair && pair[1]) || 1;
    if ((Number(rotation) || 0) % 180 !== 0) {
      var t = wPt;
      wPt = hPt;
      hPt = t;
    }
    var aw = Number(availW) || 0;
    var ah = Number(availH) || 0;
    var scale = BASE_PT_SCALE;
    if (fitMode === 'page') {
      scale = Math.min((aw * 0.96) / wPt, (ah * 0.94) / hPt);
    } else if (fitMode === 'width') {
      scale = (aw * 0.96) / wPt;
    } else if (fitMode === 'custom') {
      scale = Number(customScale) || BASE_PT_SCALE;
    } else {
      scale = Math.min((aw * 0.96) / wPt, (ah * 0.94) / hPt) || BASE_PT_SCALE;
    }
    if (!(scale > 0) || !isFinite(scale)) scale = BASE_PT_SCALE;
    return {
      w: Math.round(wPt * scale),
      h: Math.round(hPt * scale),
      scale: scale,
      pct: Math.round(scale / BASE_PT_SCALE * 100)
    };
  }

  function boxHtml(sessionId, pageIndex, sizeObj, opts, extraCss, rects) {
    opts = opts || {};
    var w = (sizeObj && sizeObj.w) || 0;
    var h = (sizeObj && sizeObj.h) || 0;
    var transformCss = opts.trim ? 'transform:scale(1.09);transform-origin:center center;' : '';
    var html = '<div class="pdf-page-wrap rb-pdf-box" data-page="' + pageIndex +
      '" style="position:relative;width:' + w + 'px;height:' + h + 'px;overflow:hidden;' +
      'background:#fff;border-radius:4px;box-shadow:0 8px 30px rgba(0,0,0,0.22);flex:none;' +
      (extraCss || '') + '">' +
      '<img src="' + pageUrl(sessionId, pageIndex, w) + '" draggable="false" alt="" ' +
      'style="width:100%;height:100%;display:block;' + transformCss + '">' +
      '<div class="rb-pdf-hit-layer" style="position:absolute;inset:0;pointer-events:none">' +
      rectsHtml(rects || opts.rects) + '</div></div>';
    return html;
  }

  function pageHtml(info, sessionId, pageIndex, sizeObj, opts) {
    opts = opts || {};
    var p = Math.max(0, Math.floor(Number(pageIndex) || 0));
    return '<div class="rb-pdf-item" style="position:relative;width:100%;height:100%;' +
      'display:flex;align-items:center;justify-content:center">' +
      boxHtml(sessionId, p, sizeObj, opts, '', opts.rects) + '</div>';
  }

  function createSpreadHtml(info, sessionId, pagesArr, sizeObj, opts) {
    opts = opts || {};
    var count = Number(info && info.pdf && info.pdf.pageCount) || 0;
    var list = [];
    var src = Array.isArray(pagesArr) ? pagesArr : [];
    for (var i = 0; i < src.length; i++) {
      var p = Math.floor(Number(src[i]));
      if (isFinite(p) && p >= 0 && p < count) list.push(p);
    }
    var boxes = [];
    for (var j = 0; j < list.length; j++) {
      var pageNo = list[j];
      var pageRects = (opts.rectsByPage && opts.rectsByPage[pageNo]) ||
        (list.length === 1 ? opts.rects : null);
      var innerOpts = { trim: opts.trim, rects: pageRects };
      var between = j > 0 ? '<div style="width:6px;align-self:stretch;flex:none;margin:0 -4px;' +
        'background:linear-gradient(90deg,rgba(0,0,0,0),rgba(0,0,0,0.14),rgba(0,0,0,0));' +
        'pointer-events:none;border-radius:2px"></div>' : '';
      boxes.push(between + boxHtml(sessionId, pageNo, sizeObj, innerOpts,
        'margin-left:2px;margin-right:2px;', pageRects));
    }
    return '<div class="rb-pdf-item" style="position:relative;width:100%;height:100%;' +
      'display:flex;align-items:center;justify-content:center">' +
      '<div style="display:flex;align-items:center;justify-content:center;gap:6px">' +
      boxes.join('') + '</div></div>';
  }

  function drawRectsInBoxes(doc, rectsByPage) {
    if (!doc || !doc.querySelector || !rectsByPage) return;
    Object.keys(rectsByPage).forEach(function (key) {
      var box = doc.querySelector('.rb-pdf-box[data-page="' + key + '"]');
      if (!box) return;
      var layer = box.querySelector('.rb-pdf-hit-layer');
      var target = layer || box;
      if (layer) {
        while (layer.firstChild) layer.removeChild(layer.firstChild);
      } else {
        if (!box.style.position) box.style.position = 'relative';
        var old = box.querySelectorAll('.pdf-hit-rect');
        for (var k = old.length - 1; k >= 0; k--) {
          if (old[k].parentNode) old[k].parentNode.removeChild(old[k]);
        }
      }
      var rects = rectsByPage[key];
      if (!Array.isArray(rects)) return;
      for (var i = 0; i < rects.length; i++) {
        var v = rectValues(rects[i]);
        var el = doc.createElement('div');
        el.className = 'pdf-hit-rect';
        el.style.position = 'absolute';
        el.style.left = fmtPct(Number(v[0]) * 100);
        el.style.top = fmtPct(Number(v[1]) * 100);
        el.style.width = fmtPct(Number(v[2]) * 100);
        el.style.height = fmtPct(Number(v[3]) * 100);
        target.appendChild(el);
      }
    });
  }

  function clearRects(doc) {
    if (!doc || !doc.querySelectorAll) return;
    var all = doc.querySelectorAll('.pdf-hit-rect');
    for (var i = all.length - 1; i >= 0; i--) {
      if (all[i].parentNode) all[i].parentNode.removeChild(all[i]);
    }
  }

  function createScrollView(container, info, opts) {
    opts = opts || {};
    var sessionId = opts.sessionId;
    var count = Math.max(0, Number(info && info.pdf && info.pdf.pageCount) || 0);
    var frame = null;
    if (container && container.querySelector) frame = container.querySelector('#rd-frame');
    if (!frame && typeof document !== 'undefined') frame = document.getElementById('rd-frame');
    if (frame) {
      frame.style.display = 'none';
      frame.style.visibility = 'hidden';
    }

    var doc = (container && container.ownerDocument) || document;
    var el = doc.createElement('div');
    el.className = 'pdf-scroll-view';
    el.style.cssText = 'position:relative;width:100%;height:100%;overflow-y:auto;' +
      'overflow-x:hidden;box-sizing:border-box;padding:' + TOP_PAD + 'px 0;' +
      '-webkit-overflow-scrolling:touch;';
    container.appendChild(el);

    var items = [];
    var imgs = [];
    var heights = [];
    var tops = [];
    var currentIdx = -1;
    var rafId = 0;
    var destroyed = false;
    var observer = null;
    var rafFn = window.requestAnimationFrame || function (cb) { return setTimeout(cb, 16); };
    var cafFn = window.cancelAnimationFrame || function (id) { clearTimeout(id); };

    function measure(i) {
      var s = null;
      if (typeof opts.getCssSize === 'function') s = opts.getCssSize(i);
      s = s || {};
      return { w: Math.max(1, Math.round(Number(s.w) || 600)), h: Math.max(1, Math.round(Number(s.h) || 800)) };
    }

    function rebuildTops() {
      tops = new Array(count);
      var acc = TOP_PAD;
      for (var i = 0; i < count; i++) {
        tops[i] = acc;
        acc += heights[i] + PAGE_GAP;
      }
    }

    for (var i = 0; i < count; i++) {
      var sz = measure(i);
      heights.push(sz.h);
      var pageEl = doc.createElement('div');
      pageEl.className = 'pdf-scroll-page';
      pageEl.setAttribute('data-page', String(i));
      pageEl.style.cssText = 'position:relative;width:' + sz.w + 'px;height:' + sz.h +
        'px;margin-left:auto;margin-right:auto;';
      var img = doc.createElement('img');
      img.setAttribute('data-src', pageUrl(sessionId, i, sz.w));
      img.setAttribute('alt', '');
      img.draggable = false;
      img.style.cssText = 'width:100%;height:100%;display:block;';
      pageEl.appendChild(img);
      el.appendChild(pageEl);
      items.push(pageEl);
      imgs.push(img);
    }
    rebuildTops();

    if (typeof IntersectionObserver !== 'undefined') {
      observer = new IntersectionObserver(function (entries) {
        if (destroyed) return;
        for (var j = 0; j < entries.length; j++) {
          var entry = entries[j];
          if (!entry.isIntersecting) continue;
          var target = entry.target;
          var idx = Number(target.getAttribute('data-page'));
          var im = imgs[idx];
          if (im && !im.getAttribute('src') && im.getAttribute('data-src')) {
            im.src = im.getAttribute('data-src');
          }
        }
      }, { root: el, rootMargin: '900px 0px' });
      for (var k = 0; k < items.length; k++) observer.observe(items[k]);
    }

    function findPage(offset) {
      if (count <= 0) return 0;
      var lo = 0;
      var hi = count - 1;
      var ans = 0;
      while (lo <= hi) {
        var mid = (lo + hi) >> 1;
        if (tops[mid] <= offset) {
          ans = mid;
          lo = mid + 1;
        } else {
          hi = mid - 1;
        }
      }
      return ans;
    }

    function prefetchAround(idx) {
      var pages = [];
      for (var d = -2; d <= 2; d++) {
        if (d === 0) continue;
        var p = idx + d;
        if (p >= 0 && p < count) pages.push(p);
      }
      if (!pages.length) return;
      var dpr = window.devicePixelRatio || 1;
      var baseW = heights.length ? (imgs[idx] && items[idx] ? parseFloat(items[idx].style.width) : 800) : 800;
      var w = Math.round((Number(baseW) || 800) * dpr);
      invokeSafe('prefetch_pdf', { sessionId: sessionId, pages: pages, width: w });
    }

    function updateCurrent() {
      if (destroyed) return;
      var viewH = el.clientHeight || 800;
      var idx = findPage(el.scrollTop + viewH * 0.4);
      if (!observer) {
        for (var j = Math.max(0, idx - 3); j <= Math.min(count - 1, idx + 3); j++) {
          var im0 = imgs[j];
          if (im0 && !im0.getAttribute('src') && im0.getAttribute('data-src')) {
            im0.src = im0.getAttribute('data-src');
          }
        }
      }
      if (idx !== currentIdx) {
        currentIdx = idx;
        for (var k = 0; k < imgs.length; k++) {
          if (Math.abs(k - idx) > 18 && imgs[k].getAttribute('src')) {
            imgs[k].removeAttribute('src');
          }
        }
        if (typeof opts.onPageChange === 'function') {
          try { opts.onPageChange(idx); } catch (e) {}
        }
        prefetchAround(idx);
      }
    }

    function onScroll() {
      if (destroyed || rafId) return;
      rafId = rafFn(function () {
        rafId = 0;
        updateCurrent();
      });
    }

    el.addEventListener('scroll', onScroll, { passive: true });
    updateCurrent();

    return {
      scrollTo: function (pageIndex) {
        if (destroyed || !count) return;
        var p = clampPage(pageIndex, count);
        el.scrollTop = Math.max(0, tops[p] || 0);
        updateCurrent();
      },
      refresh: function () {
        if (destroyed) return;
        var keep = currentIdx >= 0 ? currentIdx : 0;
        for (var i = 0; i < count; i++) {
          var sz = measure(i);
          heights[i] = sz.h;
          items[i].style.width = sz.w + 'px';
          items[i].style.height = sz.h + 'px';
          var url = pageUrl(sessionId, i, sz.w);
          imgs[i].setAttribute('data-src', url);
          if (imgs[i].getAttribute('src')) imgs[i].setAttribute('src', url);
        }
        rebuildTops();
        if (count) el.scrollTop = Math.max(0, tops[clampPage(keep, count)] || 0);
        updateCurrent();
      },
      currentPage: function () {
        return currentIdx >= 0 ? currentIdx : 0;
      },
      destroy: function () {
        if (destroyed) return;
        destroyed = true;
        if (observer) {
          observer.disconnect();
          observer = null;
        }
        if (rafId) {
          cafFn(rafId);
          rafId = 0;
        }
        el.removeEventListener('scroll', onScroll);
        if (el.parentNode) el.parentNode.removeChild(el);
        if (frame) {
          frame.style.display = '';
          frame.style.visibility = '';
        }
      }
    };
  }

  window.RBPdfView = {
    pageUrl: pageUrl,
    calcSize: calcSize,
    pageHtml: pageHtml,
    createSpreadHtml: createSpreadHtml,
    createScrollView: createScrollView,
    drawRectsInBoxes: drawRectsInBoxes,
    clearRects: clearRects
  };
})();
