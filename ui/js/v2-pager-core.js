(function () {
  'use strict';

  const IS_WIN_UA = (typeof navigator !== 'undefined' && (navigator.userAgent || '').indexOf('Windows') !== -1);
  const FONT_STACKS = IS_WIN_UA ? {
    serif: "'Palatino Linotype','Georgia','SimSun','宋体',serif",
    song: "'SimSun','宋体','NSimSun',serif",
    kai: "'KaiTi','楷体',serif",
    sans: "'Microsoft YaHei UI','Microsoft YaHei','微软雅黑',sans-serif",
    rounded: "'Microsoft YaHei UI','YouYuan','微软雅黑',sans-serif",
    mono: "'Cascadia Mono','Consolas','Menlo',monospace",
    book: ''
  } : {
    serif: "'Palatino','Palatino Linotype','Songti SC','STSong',Georgia,serif",
    song: "'Songti SC','STSong',serif",
    kai: "'Kaiti SC','STKaiti','KaiTi',serif",
    sans: "'PingFang SC','Hiragino Sans GB',sans-serif",
    rounded: "'Yuanti SC','PingFang SC',sans-serif",
    mono: "'Menlo','Monaco',monospace",
    book: ''
  };
  const DEFAULT_FF = FONT_STACKS.serif;

  function computeLayout(hostW, hostH, settings) {
    const s = settings || {};
    const padX = Math.round(s.marginX || 48);
    const padY = Math.round(s.marginY || 28);
    const availW = Math.max(200, (Number(hostW) || 800) - 2 * padX);
    const pageH = Math.max(200, (Number(hostH) || 600) - 2 * padY);
    const colGap = Math.round((s.fontSize || 19) * 2.4);
    const pageCols = (Number(s.columns) === 2 && availW >= 680) ? 2 : 1;
    const maxColW = Math.max(160, Number(s.pageWidth) || 760);
    const colW = pageCols === 1
      ? Math.min(availW, maxColW)
      : Math.max(160, Math.min(Math.floor((availW - colGap) / 2), Math.floor(maxColW * 0.62)));
    const clipW = pageCols * colW + (pageCols - 1) * colGap;
    const strideCol = colW + colGap;
    const stridePage = pageCols * strideCol;
    const sheetW = clipW + 2 * padX;
    const sheetH = pageH + 2 * padY;
    return { padX, padY, colW, colGap, pageH, pageCols, clipW, strideCol, stridePage, sheetW, sheetH };
  }

  function fontStackOf(s) {
    if (!s) return '';
    if (s.fontFamily && s.fontFamily.indexOf('sys:') === 0) {
      const fam = s.fontFamily.slice(4).replace(/["'\\;{}]/g, '').trim().slice(0, 80);
      return fam ? (IS_WIN_UA ? ('"' + fam + '","Microsoft YaHei","SimSun",sans-serif') : ('"' + fam + '","PingFang SC","Songti SC",sans-serif')) : '';
    }
    if (s.customFontFamily && String(s.customFontFamily).trim()) return String(s.customFontFamily).trim();
    if (s.fontFamily === 'book') return '';
    return FONT_STACKS[s.fontFamily] || '';
  }

  function buildReaderCss(s, palette, layout, vertical) {
    s = s || {}; palette = palette || {}; layout = layout || computeLayout(900, 700, s);
    const bg = palette.bg || '#F7F4EE', fg = palette.fg || '#2C2824', muted = palette.muted || '#8A837A';
    const link = palette.link || palette.accent || '#3B6EA5', accent = palette.accent || '#C46E32';
    const ff = fontStackOf(s);
    const fs = Number(s.fontSize) || 19, lh = Number(s.lineHeight) || 1.75;
    const ps = Number.isFinite(Number(s.paragraphSpacing)) ? Number(s.paragraphSpacing) : 0.75;
    const ls = Number.isFinite(Number(s.letterSpacing)) ? Number(s.letterSpacing) : 0.02;
    const fw = Number(s.fontWeight) || 400;
    const align = (s.textAlign === 'left' || s.isMarkdown) ? 'left' : 'justify';
    const bright = (1 - (Number(s.imageDim) || 0) / 100 * 0.75).toFixed(3);
    const indentCss = (s.textIndent && !s.isMarkdown) ? '.rb-flow p,.rb-scroll-inner p{text-indent:2em}' : '.rb-flow p,.rb-scroll-inner p,.rb-flow li p,.rb-scroll-inner li p{text-indent:0!important}';
    const ffRule = ff ? `font-family:${ff} !important;` : `font-family:inherit;`;
    const vertFlow = vertical ? 'writing-mode:vertical-rl;' : '';
    return `
:root{--rb-bg:${bg};--rb-fg:${fg};--rb-muted:${muted};--rb-link:${link};--rb-accent:${accent};--rb-font-family:${ff};--rb-font-size:${fs}px;--rb-line-height:${lh};--rb-para-spacing:${ps}em;--rb-letter-spacing:${ls}em;--rb-font-weight:${fw};--rb-text-align:${align};--rb-pad-x:${layout.padX}px;--rb-pad-y:${layout.padY}px;--rb-col-w:${layout.colW}px;--rb-page-h:${layout.pageH}px;--rb-col-gap:${layout.colGap}px;--rb-clip-w:${layout.clipW}px;--rb-sheet-w:${layout.sheetW}px;--rb-sheet-h:${layout.sheetH}px;--rb-scroll-w:${Math.max(320, Number(s.pageWidth) || 760)}px;--rb-image-brightness:${bright}}
*{box-sizing:border-box}
html,body{margin:0!important;padding:0!important;width:100%;height:100%;overflow:hidden;background:var(--rb-bg)!important;color:var(--rb-fg);font-family:${ff || DEFAULT_FF}}
body{font-size:var(--rb-font-size);line-height:var(--rb-line-height)}
::highlight(rb-hl-yellow){background-color:rgba(255,210,52,.40)}
::highlight(rb-hl-green){background-color:rgba(92,201,126,.36)}
::highlight(rb-hl-blue){background-color:rgba(86,168,255,.34)}
::highlight(rb-hl-pink){background-color:rgba(255,126,182,.36)}
::highlight(rb-ul-yellow){text-decoration:underline 2px rgba(214,158,0,.95);text-underline-offset:3px}
::highlight(rb-ul-green){text-decoration:underline 2px rgba(46,160,90,.95);text-underline-offset:3px}
::highlight(rb-ul-blue){text-decoration:underline 2px rgba(52,132,230,.95);text-underline-offset:3px}
::highlight(rb-ul-pink){text-decoration:underline 2px rgba(226,86,145,.95);text-underline-offset:3px}
::highlight(rb-search){background-color:rgba(255,166,26,.52)}
::highlight(rb-search-cur){background-color:rgba(255,120,20,.78)}
.rb-flow,.rb-scroll-inner{font-size:var(--rb-font-size)!important;line-height:var(--rb-line-height)!important;letter-spacing:var(--rb-letter-spacing)!important;font-weight:var(--rb-font-weight)!important;text-align:var(--rb-text-align)!important;color:var(--rb-fg)!important;${ff ? `font-family:${ff} !important;` : ''}${vertFlow}}
${ff ? `.rb-flow p,.rb-flow div,.rb-flow span,.rb-flow li,.rb-flow blockquote,.rb-scroll-inner p,.rb-scroll-inner div{font-family:${ff} !important;}` : ''}
.rb-flow,.rb-flow p,.rb-flow div,.rb-flow span,.rb-flow li,.rb-flow blockquote,.rb-flow h1,.rb-flow h2,.rb-flow h3,.rb-flow h4,.rb-flow h5,.rb-flow h6,.rb-scroll-inner,.rb-scroll-inner p,.rb-scroll-inner div,.rb-scroll-inner span,.rb-scroll-inner li,.rb-scroll-inner blockquote{color:var(--rb-fg)!important;background-color:transparent!important}
.rb-flow a,.rb-flow a *,.rb-scroll-inner a,.rb-scroll-inner a *{color:var(--rb-link)!important;text-decoration:underline;text-underline-offset:2px;cursor:pointer}
.rb-flow p,.rb-scroll-inner p{margin:0 0 var(--rb-para-spacing) 0!important;font-size:1em!important;line-height:var(--rb-line-height)!important;letter-spacing:var(--rb-letter-spacing)!important}
${indentCss}
.rb-flow p.verse,.rb-flow p.center,.rb-flow p.no-indent,.rb-flow .verse p,.rb-flow .center p,.rb-flow .no-indent,.rb-scroll-inner p.verse,.rb-scroll-inner p.center,.rb-scroll-inner p.no-indent{text-indent:0!important}
${s.textIndent ? '.rb-flow p.verse,.rb-flow p.center,.rb-flow p.no-indent,.rb-scroll-inner p.verse,.rb-scroll-inner p.center,.rb-scroll-inner p.no-indent{text-indent:0!important}' : ''}
.rb-flow h1,.rb-flow h2,.rb-flow h3,.rb-flow h4,.rb-flow h5,.rb-flow h6,.rb-scroll-inner h1,.rb-scroll-inner h2,.rb-scroll-inner h3,.rb-scroll-inner h4,.rb-scroll-inner h5,.rb-scroll-inner h6{break-after:avoid-column;page-break-after:avoid;break-inside:avoid;margin:0.8em 0 0.5em!important;line-height:1.35!important;color:var(--rb-fg)!important;background-color:transparent!important;text-indent:0!important}
.rb-flow h1{font-size:1.6em}.rb-flow h2{font-size:1.34em}.rb-flow h3{font-size:1.18em}
.rb-flow img,.rb-flow svg{max-width:100%!important;max-height:calc(var(--rb-page-h) - 16px)!important;width:auto;height:auto;object-fit:contain;filter:brightness(var(--rb-image-brightness))!important;break-inside:avoid}
.rb-flow svg{overflow:visible}
.rb-flow figure{margin:0.8em auto;text-align:center;break-inside:avoid;max-width:100%}
.rb-flow table,.rb-scroll-inner table{max-width:100%;border-collapse:collapse;font-size:0.92em}
.rb-flow td,.rb-flow th,.rb-scroll-inner td,.rb-scroll-inner th{border:1px solid rgba(128,128,128,.3);padding:.3em .5em}
.rb-flow pre,.rb-scroll-inner pre{white-space:pre-wrap;overflow-wrap:anywhere;font-size:.88em;background-color:rgba(127,127,127,.1)!important;padding:.6em .8em;border-radius:6px}
.rb-flow blockquote,.rb-scroll-inner blockquote{border-left:3px solid var(--rb-accent);margin:0.8em 0;padding-left:1em;opacity:.9}
.rb-flow aside,.rb-scroll-inner aside{font-size:.88em;color:var(--rb-muted)!important;opacity:.9;margin:.6em 0;padding:.4em .7em;border-left:2px solid rgba(128,128,128,.3)}
.rb-hl{border-radius:2px;box-decoration-break:clone;-webkit-box-decoration-break:clone}
.rb-hl-yellow{background-color:rgba(255,210,52,.40)!important}.rb-hl-green{background-color:rgba(92,201,126,.36)!important}
.rb-hl-blue{background-color:rgba(86,168,255,.34)!important}.rb-hl-pink{background-color:rgba(255,126,182,.36)!important}
.rb-hl-underline.rb-hl-yellow{text-decoration:underline 2px rgba(214,158,0,.95)!important;background-color:transparent!important}
.rb-hl-underline.rb-hl-green{text-decoration:underline 2px rgba(46,160,90,.95)!important;background-color:transparent!important}
.rb-hl-underline.rb-hl-blue{text-decoration:underline 2px rgba(52,132,230,.95)!important;background-color:transparent!important}
.rb-hl-underline.rb-hl-pink{text-decoration:underline 2px rgba(226,86,145,.95)!important;background-color:transparent!important}
.rb-search-mark{background-color:rgba(255,166,26,.5)!important}
.rb-pdf-holder{display:flex;align-items:center;justify-content:center;width:100%;height:100%;overflow:hidden}
.rb-pdf-holder img{max-height:none!important;max-width:none!important;width:auto;height:auto;object-fit:contain;display:block}
.rb-viewport{position:fixed;inset:0;display:flex;align-items:center;justify-content:center;overflow:hidden;transform-style:preserve-3d;-webkit-transform-style:preserve-3d;perspective:2800px;-webkit-perspective:2800px}
.rb-stage{position:relative;width:${layout.sheetW}px;height:${layout.sheetH}px;width:var(--rb-sheet-w);height:var(--rb-sheet-h);perspective:1800px;-webkit-perspective:1800px}
.rb-sheet,.rb-face{position:absolute;inset:0;overflow:hidden;background:var(--rb-bg);border-radius:6px;box-shadow:0 2px 6px rgba(0,0,0,.05),0 20px 50px -20px rgba(0,0,0,.28),0 0 0 1px rgba(0,0,0,.05)}
.rb-pad{width:100%;height:100%;padding:var(--rb-pad-y) var(--rb-pad-x);position:relative;overflow:hidden}
.rb-clip{width:var(--rb-clip-w);height:var(--rb-page-h);overflow:hidden;margin:0 auto;position:relative}
.rb-flow{width:var(--rb-col-w);height:var(--rb-page-h);column-width:var(--rb-col-w);column-gap:var(--rb-col-gap);column-fill:auto;transform-origin:0 0;transform:translate3d(0,0,0);will-change:transform;overflow-wrap:break-word;cursor:text;-webkit-user-select:text;user-select:text}
.rb-flow.rb-vertical{writing-mode:vertical-rl;column-width:var(--rb-page-h)}
.rb-under{z-index:2;visibility:hidden;pointer-events:none}.rb-under.is-visible{visibility:visible}
.rb-base{z-index:1}
.rb-leaf{position:absolute;inset:0;z-index:5;visibility:hidden;pointer-events:none;transform-origin:left center;transform-style:preserve-3d;-webkit-transform-origin:left center;-webkit-transform-style:preserve-3d;will-change:transform,opacity}
.rb-leaf.is-active{visibility:visible}
.rb-face{backface-visibility:hidden;-webkit-backface-visibility:hidden;position:absolute;inset:0}
.rb-leaf .rb-face{box-shadow:none;-webkit-box-shadow:none}
.rb-face-front{transform:rotateY(0deg)}
.rb-face-back{transform:rotateY(180deg)}
.rb-shade{position:absolute;inset:0;pointer-events:none;opacity:0}
.rb-face-front .rb-shade{background:linear-gradient(90deg,rgba(0,0,0,.32),rgba(0,0,0,0) 55%)}
.rb-face-back .rb-shade{background:linear-gradient(270deg,rgba(0,0,0,.2),transparent 60%)}
.rb-fold-zone{position:absolute;right:0;bottom:0;width:120px;height:120px;z-index:8;cursor:grab;touch-action:none}
.rb-fold-zone:active{cursor:grabbing}
.rb-fold-peek{position:absolute;right:4px;bottom:4px;width:18px;height:18px;background:linear-gradient(135deg,transparent 49%,rgba(0,0,0,.08) 50%,rgba(255,255,255,.5) 72%,var(--rb-bg) 100%);filter:drop-shadow(-2px -2px 3px rgba(0,0,0,.12));transition:width .22s ease,height .22s ease,opacity .2s ease;opacity:.55;pointer-events:none}
.rb-fold-zone:hover .rb-fold-peek{width:40px;height:40px;opacity:.95}
.rb-scroll-view{position:fixed;inset:0;display:none;overflow-y:auto;overflow-x:hidden;background:var(--rb-bg);color:var(--rb-fg);-webkit-overflow-scrolling:touch}
body.rb-scroll-mode .rb-viewport{display:none}
body.rb-scroll-mode .rb-scroll-view{display:block}
body.rb-scroll-mode .rb-fold-zone{display:none}
.rb-scroll-inner{max-width:min(var(--rb-scroll-w,760px), calc(100% - 40px));margin:0 auto;padding:var(--rb-pad-y) 0 80px;font-size:var(--rb-font-size);line-height:var(--rb-line-height);letter-spacing:var(--rb-letter-spacing);font-weight:var(--rb-font-weight);text-align:var(--rb-text-align);color:var(--rb-fg);cursor:text;user-select:text;-webkit-user-select:text}
body.rb-vertical-scroll .rb-scroll-view{overflow-x:auto;overflow-y:hidden}
body.rb-vertical-scroll .rb-scroll-inner{writing-mode:vertical-rl;max-width:none;width:calc(100% - 40px);height:auto;min-height:calc(100vh - var(--rb-pad-y) * 2);padding:var(--rb-pad-y) 0}
${s.isMarkdown ? '.rb-flow code,.rb-scroll-inner code{font-family:Consolas,"Cascadia Mono","SFMono-Regular",ui-monospace,monospace!important;font-size:.9em}.rb-flow pre code,.rb-scroll-inner pre code{font-size:inherit;background:transparent!important;padding:0}.rb-flow li,.rb-scroll-inner li{margin:.25em 0;text-indent:0!important}.rb-flow li p,.rb-scroll-inner li p{margin:.15em 0 .35em 0!important}.rb-flow th,.rb-scroll-inner th{background-color:rgba(127,127,127,.08)!important;font-weight:600}.rb-flow hr,.rb-scroll-inner hr{border:0;border-top:1px solid rgba(128,128,128,.35);margin:1.5em 0}.rb-md-check{display:inline-block;min-width:1.15em;margin-right:.2em;color:var(--rb-muted)}.rb-md-check.checked{color:var(--rb-accent)}' : ''}
`;
  }

  function buildSrcdoc(opts) {
    opts = opts || {};
    const s = opts.settings || {};
    const pal = opts.palette || {};
    const layout = opts.layout || computeLayout(900, 700, s);
    const vertical = !!opts.vertical;
    const bodyHtml = opts.bodyHtml || '';
    const cssText = String(opts.cssText || '').replace(/<\/style/gi, '<\\/style');
    const readerCss = buildReaderCss(s, pal, layout, vertical);
    const flowCls = vertical ? 'rb-flow rb-vertical' : 'rb-flow';
    const flowStyle = vertical ? ' style="writing-mode:vertical-rl"' : '';
    const measureStyle = vertical ? 'transform:none !important;writing-mode:vertical-rl' : 'transform:none !important';
    const bodyCls = [vertical ? 'rb-vertical-mode' : '', s.flowMode === 'scroll' ? 'rb-scroll-mode' : '', vertical ? 'rb-vertical-scroll' : ''].filter(Boolean).join(' ');
    return '<!DOCTYPE html><html lang="zh-CN"><head><meta charset="utf-8">' +
      '<meta name="viewport" content="width=device-width,initial-scale=1">' +
      '<style id="rb-book-style">' + cssText + '</style>' +
      '<style id="rb-reader-style">' + readerCss + '</style></head>' +
      '<body class="' + bodyCls + '">' +
      '<div class="rb-viewport" id="rb-viewport"><div class="rb-stage" id="rb-stage">' +
      '<div class="rb-sheet rb-under" id="rb-under"><div class="rb-pad"><div class="rb-clip" id="rb-under-clip"><div class="' + flowCls + '" id="rb-under-flow"' + flowStyle + '>' + bodyHtml + '</div></div></div></div>' +
      '<div class="rb-sheet rb-base" id="rb-base"><div class="rb-pad"><div class="rb-clip" id="rb-base-clip"><div class="' + flowCls + '" id="rb-base-flow"' + flowStyle + '>' + bodyHtml + '</div></div></div></div>' +
      '<div class="rb-leaf" id="rb-leaf">' +
      '<div class="rb-face rb-face-front" id="rb-leaf-front"><div class="rb-pad"><div class="rb-clip"><div class="' + flowCls + '" id="rb-front-flow"' + flowStyle + '>' + bodyHtml + '</div></div></div><div class="rb-shade"></div></div>' +
      '<div class="rb-face rb-face-back" id="rb-leaf-back"><div class="rb-pad"><div class="rb-clip"><div class="' + flowCls + '" id="rb-back-flow"' + flowStyle + '>' + bodyHtml + '</div></div></div><div class="rb-shade"></div></div>' +
      '</div>' +
      '<div class="rb-fold-zone" id="rb-fold-zone" title="拖拽翻页"><div class="rb-fold-peek"></div></div>' +
      '</div></div>' +
      '<div id="rb-measure-wrap" style="position:fixed;left:-20000px;top:0;width:' + layout.clipW + 'px;height:' + layout.pageH + 'px;overflow:hidden;visibility:hidden;pointer-events:none"><div class="' + flowCls + '" id="rb-measure-flow" style="' + measureStyle + '">' + bodyHtml + '</div></div>' +
      '<div id="rb-scroll-view" class="rb-scroll-view"></div>' +
      '</body></html>';
  }

  function measurePages(doc, layout) {
    if (!doc || !layout) return 1;
    const flow = doc.getElementById('rb-measure-flow');
    if (!flow) return 1;
    flow.style.width = layout.colW + 'px';
    flow.style.height = layout.pageH + 'px';
    flow.style.columnWidth = layout.colW + 'px';
    flow.style.columnGap = layout.colGap + 'px';
    flow.style.columnFill = 'auto';
    flow.style.transform = 'none';
    const stride = layout.strideCol || (layout.colW + layout.colGap);
    let sw = flow.scrollWidth || 0;
    let totalCols = Math.max(1, Math.round((sw + layout.colGap) / stride));
    if (sw <= layout.colW + 2 || totalCols <= 1) {
      const flowLeft = flow.getBoundingClientRect().left;
      let maxRight = flowLeft;
      const kids = flow.children || [];
      for (let i = 0; i < kids.length; i++) {
        const r = kids[i].getBoundingClientRect();
        if (r.width > 0 && r.right > maxRight) maxRight = r.right;
      }
      if (maxRight - flowLeft <= layout.colW + 2) {
        try {
          const range = doc.createRange();
          range.selectNodeContents(flow);
          const rects = range.getClientRects();
          for (let i = 0; i < rects.length; i++) {
            if (rects[i].width > 0 && rects[i].right > maxRight) maxRight = rects[i].right;
          }
          if (range.detach) range.detach();
        } catch (_) {}
      }
      const contentW = maxRight - flowLeft;
      if (contentW > sw) {
        sw = contentW;
        totalCols = Math.max(1, Math.round((sw + layout.colGap) / stride));
      }
    }
    return Math.max(1, Math.ceil(totalCols / layout.pageCols));
  }

  function pageOffsetPx(page, layout) {
    return page * layout.stridePage;
  }

  function collectTextNodes(doc, root) {
    const items = [];
    if (!doc || !root) return items;
    const NF = (typeof NodeFilter !== 'undefined') ? NodeFilter : { SHOW_TEXT: 4, FILTER_ACCEPT: 1, FILTER_REJECT: 2 };
    const walker = doc.createTreeWalker(root, NF.SHOW_TEXT, {
      acceptNode: function (n) {
        if (!n.nodeValue || !n.nodeValue.length) return NF.FILTER_REJECT;
        let p = n.parentNode;
        while (p && p !== root) {
          const tag = p.tagName ? String(p.tagName).toLowerCase() : '';
          if (tag === 'script' || tag === 'style' || tag === 'noscript') return NF.FILTER_REJECT;
          p = p.parentNode;
        }
        return NF.FILTER_ACCEPT;
      }
    });
    let node = walker.nextNode(), total = 0;
    while (node) {
      const len = node.nodeValue.length;
      items.push({ node, start: total, end: total + len });
      total += len;
      node = walker.nextNode();
    }
    return items;
  }

  function textOf(items) {
    return (items || []).map(function (i) { return i.node.nodeValue; }).join('');
  }

  function charOffsetAtPoint(items, node, off) {
    if (!items || !node) return 0;
    const len = node.nodeValue ? node.nodeValue.length : 0;
    for (let i = 0; i < items.length; i++) {
      if (items[i].node === node) return items[i].start + Math.min(Math.max(0, off || 0), len);
    }
    return 0;
  }

  function pointAtCharOffset(items, offset) {
    if (!items || !items.length) return null;
    const first = items[0], last = items[items.length - 1];
    const pos = Number(offset) || 0;
    if (pos <= first.start) return { node: first.node, offset: 0 };
    if (pos >= last.end) return { node: last.node, offset: last.node.nodeValue.length };
    let lo = 0, hi = items.length - 1;
    while (lo <= hi) {
      const mid = (lo + hi) >> 1, it = items[mid];
      if (pos < it.start) hi = mid - 1;
      else if (pos >= it.end) lo = mid + 1;
      else return { node: it.node, offset: Math.min(pos - it.start, it.node.nodeValue.length) };
    }
    const fb = items[Math.max(0, Math.min(items.length - 1, lo))];
    return { node: fb.node, offset: Math.min(Math.max(0, pos - fb.start), fb.node.nodeValue.length) };
  }

  function rangeForSpan(doc, items, start, end) {
    if (!doc || !items || !items.length) return null;
    try {
      let a = Math.max(0, Number(start) || 0), b = Math.max(a, Number(end) || 0);
      const p1 = pointAtCharOffset(items, a), p2 = pointAtCharOffset(items, b);
      if (!p1 || !p2) return null;
      const r = doc.createRange();
      r.setStart(p1.node, Math.min(p1.offset, p1.node.nodeValue.length));
      r.setEnd(p2.node, Math.min(p2.offset, p2.node.nodeValue.length));
      return r;
    } catch (_) { return null; }
  }

  function syncMeasureFlow(flow, layout) {
    flow.style.width = layout.colW + 'px';
    flow.style.height = layout.pageH + 'px';
    flow.style.columnWidth = layout.colW + 'px';
    flow.style.columnGap = layout.colGap + 'px';
    flow.style.columnFill = 'auto';
    flow.style.transform = 'none';
  }

  function charColRect(doc, items, pos, flowRect) {
    const total = items[items.length - 1].end;
    const candidates = [pos, pos + 1, pos - 1, pos + 2, pos - 2, pos + 5, pos - 5];
    for (let i = 0; i < candidates.length; i++) {
      const p = candidates[i];
      if (p < 0 || p >= total) continue;
      const r = rangeForSpan(doc, items, p, p + 1);
      if (!r) continue;
      const rects = r.getClientRects();
      let rect = null;
      for (let j = 0; j < rects.length; j++) {
        if (rects[j].width > 0 || rects[j].height > 0) { rect = rects[j]; break; }
      }
      if (rect) { if (r.detach) r.detach(); return rect; }
    }
    return null;
  }

  function charOffsetForPage(doc, items, layout, page) {
    if (!doc || !items || !items.length || !layout) return 0;
    const flow = doc.getElementById('rb-measure-flow');
    if (!flow) return 0;
    syncMeasureFlow(flow, layout);
    const flowRect = flow.getBoundingClientRect();
    const colStart = Math.max(0, page) * layout.pageCols;
    const totalChars = items[items.length - 1].end;
    const stride = layout.strideCol || (layout.colW + layout.colGap);
    const colAt = function (pos) {
      const rect = charColRect(doc, items, pos, flowRect);
      if (!rect) return -1;
      return Math.max(0, Math.floor((rect.left - flowRect.left + 2) / stride));
    };
    let lo = 0, hi = totalChars - 1, ans = -1;
    while (lo <= hi) {
      const mid = (lo + hi) >> 1;
      if (colAt(mid) >= colStart) { ans = mid; hi = mid - 1; } else lo = mid + 1;
    }
    if (ans >= 0) {
      for (let d = 0; d < 120 && ans + d < totalChars; d++) {
        if (colAt(ans + d) === colStart) return ans + d;
      }
      return ans;
    }
    const pages = measurePages(doc, layout) || 1;
    return Math.max(0, Math.min(totalChars - 1, Math.floor(totalChars * Math.max(0, page) / Math.max(1, pages))));
  }

  function pageForCharOffset(doc, items, layout, charOffset) {
    if (!doc || !items || !items.length || !layout) return 0;
    const flow = doc.getElementById('rb-measure-flow');
    if (!flow) return 0;
    syncMeasureFlow(flow, layout);
    const flowRect = flow.getBoundingClientRect();
    const totalChars = items[items.length - 1].end;
    const pos = Math.max(0, Math.min(totalChars - 1, Number(charOffset) || 0));
    const rect = charColRect(doc, items, pos, flowRect);
    if (!rect) return 0;
    const stride = layout.strideCol || (layout.colW + layout.colGap);
    const col = Math.max(0, Math.floor((rect.left - flowRect.left + 2) / stride));
    return Math.max(0, Math.floor(col / layout.pageCols));
  }

  if (typeof window !== 'undefined') {
    window.RBPagerCore = {
      FONT_STACKS, fontStackOf, computeLayout, buildSrcdoc, measurePages, pageOffsetPx,
      collectTextNodes, textOf, charOffsetAtPoint, pointAtCharOffset,
      rangeForSpan, charOffsetForPage, pageForCharOffset
    };
  }
})();
