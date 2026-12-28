(function () {
  'use strict';
  function scheduleFrame(step) {
    let done = false, timer = null, rafId = null;
    const run = () => {
      if (done) return;
      done = true;
      if (timer) clearTimeout(timer);
      if (rafId !== null && typeof cancelAnimationFrame === 'function') { try { cancelAnimationFrame(rafId); } catch (_) {} }
      step(performance.now());
    };
    if (typeof requestAnimationFrame === 'function') rafId = requestAnimationFrame(run);
    timer = setTimeout(run, 28);
  }

  class RBStage {
    constructor(iframeEl) {
      this.iframe = iframeEl;
      this.doc = null;
      this.stage = null;
      this.under = null;
      this.underFlow = null;
      this.base = null;
      this.baseFlow = null;
      this.leaf = null;
      this.frontFlow = null;
      this.backFlow = null;
      this.frontShade = null;
      this.backShade = null;
      this.foldZone = null;
      this.measureFlow = null;
      this.currentHtml = null;
      this._underHtml = null;
      this._frontHtml = null; this._backHtml = null;
      this.currentOffset = 0;
      this._chain = Promise.resolve();
      this._gen = 0;
      this._layout = null;
      this.onFlipRequest = null;
      this.previewProvider = null;
      this._audioCtx = null;
    }

    async mount(opts) {
      const p = new Promise((res) => {
        let done = false;
        const fin = () => {
          if (!done) {
            done = true;
            res();
          }
        };
        this.iframe.addEventListener('load', fin, { once: true });
        setTimeout(fin, 1200);
      });
      this.iframe.srcdoc = window.RBPagerCore.buildSrcdoc(opts);
      await p;
      this.doc = this.iframe.contentDocument;
      const byId = (id) => (this.doc ? this.doc.getElementById(id) : null);
      this.stage = byId('rb-stage');
      this.under = byId('rb-under');
      this.underFlow = byId('rb-under-flow');
      this.base = byId('rb-base');
      this.baseFlow = byId('rb-base-flow');
      this.leaf = byId('rb-leaf');
      if (this.leaf && this.leaf.parentElement) { this.leaf.parentElement.style.transformStyle = 'preserve-3d'; this.leaf.parentElement.style.webkitTransformStyle = 'preserve-3d'; }
      this.frontFlow = byId('rb-front-flow');
      this.backFlow = byId('rb-back-flow');
      this.frontShade = this.leaf ? this.leaf.querySelector('.rb-face-front .rb-shade') : null;
      this.backShade = this.leaf ? this.leaf.querySelector('.rb-face-back .rb-shade') : null;
      this.foldZone = byId('rb-fold-zone');
      this.measureFlow = byId('rb-measure-flow');
      this.currentHtml = null;
      this._underHtml = null;
      this._frontHtml = null; this._backHtml = null;
      this.currentOffset = 0;
      this._layout = opts.layout;
      this.applySettings(opts.settings, opts.palette, opts.layout);
      this._bindFold();
    }

    applySettings(settings, palette, layout) {
      if (!this.doc) return;
      settings = settings || {};
      palette = palette || {};
      layout = layout || this._layout || {};
      this._layout = layout;
      const core = window.RBPagerCore || {};
      const stacks = core.FONT_STACKS || {};
      const custom = settings.customFontFamily ? String(settings.customFontFamily).trim() : '';
      const family = (typeof core.fontStackOf === 'function') ? core.fontStackOf(settings) : (custom || stacks[settings.fontFamily] || '');
      const bright = Math.max(0.5, 1 - ((settings.imageDim || 0) / 100) * 0.75);
      const px = (v) => (typeof v === 'number' ? v + 'px' : String(v));
      const lsRaw = settings.letterSpacing == null ? 0 : settings.letterSpacing;
      const ls = typeof lsRaw === 'number'
        ? (Math.abs(lsRaw) <= 0.5 ? lsRaw + 'em' : lsRaw + 'px')
        : String(lsRaw);
      const para = settings.paragraphSpacing != null
        ? settings.paragraphSpacing
        : (settings.paraSpacing != null ? settings.paraSpacing : 0);
      const lineHeight = settings.lineHeight != null ? settings.lineHeight : 1.7;
      const fontSize = settings.fontSize != null ? px(settings.fontSize) : '18px';
      const fontWeight = settings.fontWeight != null ? settings.fontWeight : 400;
      const textAlign = settings.isMarkdown ? (settings.textAlign === 'justify' ? 'left' : (settings.textAlign || 'left')) : (settings.textAlign || 'justify');
      const fontColor = palette.fg || '#222';
      const linkColor = palette.link || palette.accent || fontColor;
      const padX = layout.padX != null ? layout.padX : (settings.padX != null ? settings.padX : 0);
      const padY = layout.padY != null ? layout.padY : (settings.padY != null ? settings.padY : 0);
      const rootStyle = this.doc.documentElement.style;
      const vars = {
        '--rb-bg': palette.bg || '',
        '--rb-fg': palette.fg || '',
        '--rb-muted': palette.muted || '',
        '--rb-link': palette.link || '',
        '--rb-accent': palette.accent || '',
        '--rb-font-family': family,
        '--rb-font-size': fontSize,
        '--rb-line-height': String(lineHeight),
        '--rb-para-spacing': para + 'em',
        '--rb-letter-spacing': ls,
        '--rb-font-weight': String(fontWeight),
        '--rb-text-align': textAlign,
        '--rb-pad-x': px(padX),
        '--rb-pad-y': px(padY),
        '--rb-col-w': (layout.colW || 0) + 'px',
        '--rb-page-h': (layout.pageH || 0) + 'px',
        '--rb-col-gap': (layout.colGap || 0) + 'px',
        '--rb-clip-w': (layout.clipW || 0) + 'px',
        '--rb-image-brightness': String(bright)
      };
      Object.keys(vars).forEach((k) => rootStyle.setProperty(k, vars[k]));
      if (this.stage) {
        this.stage.style.width = (layout.sheetW || 0) + 'px';
        this.stage.style.height = (layout.sheetH || 0) + 'px';
      }
      const wm = settings.verticalWriting ? 'vertical-rl' : 'horizontal-tb';
      this.doc.querySelectorAll('.rb-clip').forEach((el) => {
        el.style.width = (layout.clipW || 0) + 'px';
        el.style.height = (layout.pageH || 0) + 'px';
      });
      this.doc.querySelectorAll('.rb-flow').forEach((el) => {
        el.style.width = (layout.colW || 0) + 'px';
        el.style.height = (layout.pageH || 0) + 'px';
        el.style.columnWidth = (layout.colW || 0) + 'px';
        el.style.columnGap = (layout.colGap || 0) + 'px';
        el.style.writingMode = wm;
      });
      if (this.doc.body) this.doc.body.style.background = palette.bg || '';
      let live = this.doc.getElementById('rb-live-type');
      if (!live) {
        live = this.doc.createElement('style');
        live.id = 'rb-live-type';
        (this.doc.head || this.doc.documentElement).appendChild(live);
      }
      const isBookFont = settings.fontFamily === 'book' && !custom;
      const flowFamily = isBookFont ? 'inherit' : (family || 'inherit');
      const indent = (settings.textIndent && !settings.isMarkdown) ? '2em' : '0';
      const rules = [
        '.rb-flow { font-size: ' + fontSize + ' !important; line-height: ' + lineHeight + ' !important; letter-spacing: ' + ls + ' !important; font-weight: ' + fontWeight + ' !important; text-align: ' + textAlign + ' !important; color: ' + fontColor + ' !important; }',
        '.rb-flow p { margin: 0 0 ' + para + 'em 0 !important; text-indent: ' + indent + ' !important; }',
        '.rb-flow h1, .rb-flow h2, .rb-flow h3, .rb-flow h4, .rb-flow h5, .rb-flow h6 { text-indent: 0 !important; }',
        '.rb-flow h1 { font-size: 1.5em !important; }',
        '.rb-flow h2 { font-size: 1.28em !important; }',
        '.rb-flow h3 { font-size: 1.12em !important; }',
        '.rb-flow a { color: ' + linkColor + ' !important; }',
        '.rb-flow img { filter: brightness(' + bright + ') !important; }'
      ];
      // 关键修复（Windows 与 macOS 共用）：字体必须同步覆盖 .rb-flow 与 .rb-scroll-inner 下的
      // 段落/行内子元素（与 buildReaderCss 中硬编码选择器完全对齐，并置于末尾确保同优先级后写胜出），
      // 否则 #rb-reader-style 初次挂载写入的 p/div/span 字体永远不会随下拉选择变化（假生效）。
      if (!isBookFont && this.doc.body) this.doc.body.style.fontFamily = flowFamily;
      const ffTargets = '.rb-flow, .rb-flow p, .rb-flow div, .rb-flow span, .rb-flow li, .rb-flow blockquote, .rb-scroll-inner, .rb-scroll-inner p, .rb-scroll-inner div, .rb-scroll-inner span, .rb-scroll-inner li, .rb-scroll-inner blockquote';
      rules.push(ffTargets + ' { font-family: ' + flowFamily + ' !important; }');
      if (settings.isMarkdown) { rules.push('.rb-flow code, .rb-scroll-inner code { font-family: Consolas, ui-monospace, monospace !important; font-size: .9em; }', '.rb-flow pre code, .rb-scroll-inner pre code { font-size: inherit !important; background: transparent !important; }', '.rb-flow li, .rb-scroll-inner li { margin: .25em 0; text-indent: 0 !important; }'); }
      live.textContent = rules.join('\n');
    }

    measurePages() {
      try {
        return window.RBPagerCore.measurePages(this.doc, this._layout);
      } catch (e) {
        return 1;
      }
    }

    setBase(html, offsetPx) {
      const off = Math.max(0, offsetPx || 0);
      if (html != null && html !== this.currentHtml && this.baseFlow) {
        this.baseFlow.innerHTML = html;
        this.currentHtml = html;
      }
      this._setOffset(this.baseFlow, off);
      if (this.leaf) {
        this.leaf.classList.remove('is-active');
        this.leaf.style.transform = '';
        this.leaf.style.opacity = '';
      }
      if (this.under) {
        this.under.classList.remove('is-visible');
        this.under.style.transform = '';
        this.under.style.opacity = '';
        this.under.style.boxShadow = '';
      }
      if (this.base) {
        this.base.style.transform = '';
        this.base.style.opacity = '1';
      }
      this.currentOffset = off;
    }

    _setOffset(flow, px) {
      if (!flow) return;
      const v = Math.max(0, px || 0);
      flow.style.transform = 'translate3d(' + (-v) + 'px, 0, 0)';
    }

    animateTurn(opts) {
      const gen = ++this._gen;
      const run = () => this._runTurn(opts, gen);
      this._chain = this._chain.then(run, run).catch(() => {});
      return this._chain;
    }

    _updateCurlFaces(angleDeg) {
      const doc = this.doc;
      if (!doc) return;
      const ff = doc.getElementById('rb-leaf-front'), bf = doc.getElementById('rb-leaf-back');
      if (!ff || !bf) return;
      const backVis = angleDeg <= -90;
      ff.style.display = backVis ? 'none' : 'block';
      bf.style.display = backVis ? 'block' : 'none';
      ff.style.visibility = backVis ? 'hidden' : 'visible';
      bf.style.visibility = backVis ? 'visible' : 'hidden';
    }

    _resetCurlFaces() {
      const doc = this.doc;
      if (!doc) return;
      const ff = doc.getElementById('rb-leaf-front'), bf = doc.getElementById('rb-leaf-back');
      if (ff) { ff.style.display = ''; ff.style.visibility = ''; }
      if (bf) { bf.style.display = ''; bf.style.visibility = ''; }
    }

    _runTurn(opts, gen) {
      opts = opts || {};
      const duration = opts.duration == null ? 380 : opts.duration;
      const dir = opts.dir == null ? 1 : opts.dir;
      const style = opts.style || 'curl';
      const sp = opts.startProgress || 0;
      if (gen < this._gen || !this.baseFlow || style === 'none' || duration <= 0) {
        this.setBase(opts.toHtml, opts.toOffsetPx);
        return Promise.resolve();
      }
      if (opts.sound) this.playSound();
      const fromOff = opts.fromOffsetPx || 0;
      const toOff = opts.toOffsetPx || 0;
      if (opts.fromHtml != null && opts.fromHtml !== this.currentHtml) {
        this.setBase(opts.fromHtml, fromOff);
      } else {
        this._setOffset(this.baseFlow, fromOff);
        this.currentOffset = fromOff;
        if (this.base) {
          this.base.style.transform = '';
          this.base.style.opacity = '1';
        }
      }
      const showUnder = () => {
        if (!this.under || !this.underFlow) return;
        if (opts.toHtml !== this._underHtml) {
          this.underFlow.innerHTML = opts.toHtml == null ? '' : opts.toHtml;
          this._underHtml = opts.toHtml;
        }
        this._setOffset(this.underFlow, toOff);
        this.under.style.transform = '';
        this.under.style.opacity = '';
        this.under.style.boxShadow = '';
        this.under.classList.add('is-visible');
      };
      const finish = () => {
        this._resetCurlFaces();
        this.setBase(opts.toHtml, opts.toOffsetPx);
      };
      const easeInOut = (p) => (p < 0.5 ? 4 * p * p * p : 1 - Math.pow(-2 * p + 2, 3) / 2);
      if (style === 'curl') {
        if (!this.leaf || !this.frontFlow) {
          finish();
          return Promise.resolve();
        }
        const dur = Math.max(80, duration * (1 - sp));
        this.leaf.style.transformOrigin = 'left center';
        this.leaf.style.opacity = '1';
        let startAngle = 0;
        let endAngle = 0;
        if (dir >= 0) {
          showUnder();
          const fHtml = opts.fromHtml != null ? opts.fromHtml : (this.currentHtml || '');
          if (fHtml !== this._frontHtml) {
            this.frontFlow.innerHTML = fHtml;
            this._frontHtml = fHtml;
          }
          this._setOffset(this.frontFlow, fromOff);
          this.frontFlow.style.opacity = '1';
          if (this.backFlow) {
            const bHtml = opts.toHtml != null ? opts.toHtml : (this.currentHtml || '');
            if (bHtml !== this._backHtml) { this.backFlow.innerHTML = bHtml; this._backHtml = bHtml; }
            this._setOffset(this.backFlow, toOff);
            this.backFlow.style.opacity = '1';
          }
          startAngle = -180 * sp;
          endAngle = -180;
        } else {
          if (this.under) this.under.classList.remove('is-visible');
          const fHtml = opts.toHtml != null ? opts.toHtml : '';
          if (fHtml !== this._frontHtml) {
            this.frontFlow.innerHTML = fHtml;
            this._frontHtml = fHtml;
          }
          this._setOffset(this.frontFlow, toOff);
          this.frontFlow.style.opacity = '1';
          if (this.backFlow) {
            const bHtml = opts.fromHtml != null ? opts.fromHtml : (this.currentHtml || '');
            if (bHtml !== this._backHtml) { this.backFlow.innerHTML = bHtml; this._backHtml = bHtml; }
            this._setOffset(this.backFlow, fromOff);
            this.backFlow.style.opacity = '1';
          }
          startAngle = -170 + 170 * sp;
          endAngle = 0;
        }
        this.leaf.classList.add('is-active');
        this._updateCurlFaces(startAngle);
        return new Promise((resolve) => {
          const t0 = performance.now();
          const step = (now) => {
            if (this._gen > gen || !this.leaf) {
              this.frontFlow.style.opacity = '';
              finish();
              resolve();
              return;
            }
            const p = Math.min(1, (now - t0) / dur);
            const angle = startAngle + (endAngle - startAngle) * easeInOut(p);
            this.leaf.style.transform = 'rotateY(' + angle + 'deg)';
            this._updateCurlFaces(angle);
            const sh = String(Math.sin(Math.PI * p) * 0.8);
            if (this.frontShade) this.frontShade.style.opacity = sh;
            if (this.backShade) this.backShade.style.opacity = sh;
            if (p > 0.88) this.leaf.style.opacity = String(Math.max(0, (1 - p) / 0.12));
            if (p < 1) {
              scheduleFrame(step);
            } else {
              finish();
              this.frontFlow.style.opacity = '';
              if (this.frontShade) this.frontShade.style.opacity = '0';
              if (this.backShade) this.backShade.style.opacity = '0';
              this.leaf.style.opacity = '';
              resolve();
            }
          };
          scheduleFrame(step);
        });
      }

      if (style === 'slide') {
        showUnder();
        return new Promise((resolve) => {
          const t0 = performance.now();
          const step = (now) => {
            if (this._gen > gen || !this.base) {
              finish();
              resolve();
              return;
            }
            const p = Math.min(1, (now - t0) / duration);
            const e = 1 - Math.pow(1 - p, 3);
            this.base.style.transform = 'translate3d(' + (-dir * e * 45) + '%, 0, 0)';
            this.base.style.opacity = String(1 - e);
            if (this.under) {
              this.under.style.transform = 'translate3d(' + (dir * (1 - e) * 35) + '%, 0, 0)';
              this.under.style.opacity = String(0.3 + 0.7 * e);
            }
            if (p < 1) {
              scheduleFrame(step);
            } else {
              finish();
              resolve();
            }
          };
          scheduleFrame(step);
        });
      }
      if (style === 'cover') {
        showUnder();
        if (this.under) {
          this.under.style.boxShadow = dir >= 0
            ? '-24px 0 52px rgba(0,0,0,0.26)'
            : '24px 0 52px rgba(0,0,0,0.26)';
          this.under.style.transform = 'translate3d(' + (dir * 100) + '%, 0, 0)';
        }
        return new Promise((resolve) => {
          const t0 = performance.now();
          const step = (now) => {
            if (this._gen > gen || !this.under) {
              finish();
              resolve();
              return;
            }
            const p = Math.min(1, (now - t0) / duration);
            const e = easeInOut(p);
            this.under.style.transform = 'translate3d(' + (dir * (1 - e) * 100) + '%, 0, 0)';
            if (p < 1) {
              scheduleFrame(step);
            } else {
              finish();
              resolve();
            }
          };
          scheduleFrame(step);
        });
      }
      if (style === 'fade') {
        showUnder();
        return new Promise((resolve) => {
          const t0 = performance.now();
          const step = (now) => {
            if (this._gen > gen || !this.base) {
              finish();
              resolve();
              return;
            }
            const p = Math.min(1, (now - t0) / duration);
            this.base.style.opacity = String(1 - p);
            if (p < 1) {
              scheduleFrame(step);
            } else {
              finish();
              resolve();
            }
          };
          scheduleFrame(step);
        });
      }
      finish();
      return Promise.resolve();
    }

    _bindFold() {
      const zone = this.foldZone;
      if (!zone) return;
      let startX = 0;
      let startY = 0;
      let dragging = false;
      let progress = 0;
      let active = false;

      const resetPreview = () => { this._resetCurlFaces();
        if (this.leaf) this.leaf.classList.remove('is-active');
        if (this.under) this.under.classList.remove('is-visible');
      };

      zone.addEventListener('pointerdown', (e) => {
        if (e.button !== 0) return;
        e.preventDefault();
        e.stopPropagation();
        startX = e.clientX;
        startY = e.clientY;
        dragging = false;
        progress = 0;
        active = true;
        try { zone.setPointerCapture(e.pointerId); } catch (err) {}
      });

      zone.addEventListener('pointermove', (e) => {
        if (!active) return;
        const dx = startX - e.clientX;
        if (Math.abs(dx) > 5) dragging = true;
        const stageW = this.stage ? this.stage.offsetWidth : 600;
        const span = (stageW || 600) * 0.85;
        progress = Math.max(-1, Math.min(1, dx / span));
        if (!dragging) return;
        if (!this.previewProvider) {
          resetPreview();
          return;
        }
        const dir = progress >= 0 ? 1 : -1;
        let pv = null;
        try { pv = this.previewProvider(dir); } catch (err) { pv = null; }
        if (!pv || !pv.canFlip) {
          resetPreview();
          return;
        }
        const p = Math.abs(progress);
        if (this.leaf) {
          this.leaf.classList.add('is-active');
          this.leaf.style.opacity = '1';
          this.leaf.style.transformOrigin = 'left center';
        }
        if (this.frontFlow) this.frontFlow.style.opacity = '1';
        if (dir > 0) {
          if (this.underFlow && this.under) {
            const h = pv.html != null ? pv.html : '';
            if (h !== this._underHtml) {
              this.underFlow.innerHTML = h;
              this._underHtml = h;
            }
            this._setOffset(this.underFlow, pv.offsetPx || 0);
            this.under.style.transform = '';
            this.under.style.opacity = '';
            this.under.classList.add('is-visible');
          }
          if (this.frontFlow) {
            const cur = this.currentHtml || '';
            if (cur !== this._frontHtml) {
              this.frontFlow.innerHTML = cur;
              this._frontHtml = cur;
            }
            this._setOffset(this.frontFlow, this.currentOffset || 0);
          }
          if (this.backFlow) {
            const bh = pv.html != null ? pv.html : '';
            if (bh !== this._backHtml) { this.backFlow.innerHTML = bh; this._backHtml = bh; }
            this._setOffset(this.backFlow, pv.offsetPx || 0);
            this.backFlow.style.opacity = '1';
          }
          if (this.leaf) this.leaf.style.transform = 'rotateY(' + (-180 * p) + 'deg)';
          this._updateCurlFaces(-180 * p);
        } else {
          if (this.under) this.under.classList.remove('is-visible');
          if (this.frontFlow) {
            const h = pv.html != null ? pv.html : '';
            if (h !== this._frontHtml) {
              this.frontFlow.innerHTML = h;
              this._frontHtml = h;
            }
            this._setOffset(this.frontFlow, pv.offsetPx || 0);
          }
          if (this.backFlow) {
            const bh = this.currentHtml || '';
            if (bh !== this._backHtml) { this.backFlow.innerHTML = bh; this._backHtml = bh; }
            this._setOffset(this.backFlow, this.currentOffset || 0);
            this.backFlow.style.opacity = '1';
          }
          if (this.leaf) this.leaf.style.transform = 'rotateY(' + (-170 + 170 * p) + 'deg)';
          this._updateCurlFaces(-170 + 170 * p);
        }
      });

      const onUp = (e) => {
        if (!active) return;
        active = false;
        try {
          if (zone.hasPointerCapture && zone.hasPointerCapture(e.pointerId)) {
            zone.releasePointerCapture(e.pointerId);
          }
        } catch (err) {}
        if (dragging) {
          if (Math.abs(progress) > 0.22 && this.onFlipRequest) {
            const dir = progress >= 0 ? 1 : -1;
            this.onFlipRequest(dir, Math.abs(progress));
          } else {
            this.setBase(this.currentHtml, this.currentOffset);
          }
        } else if (e.type !== 'pointercancel') {
          if (this.onFlipRequest) this.onFlipRequest(1, 0);
        } else {
          this.setBase(this.currentHtml, this.currentOffset);
        }
        dragging = false;
        progress = 0;
      };
      zone.addEventListener('pointerup', onUp);
      zone.addEventListener('pointercancel', onUp);
    }

    playSound() {
      try {
        const AC = window.AudioContext || window.webkitAudioContext;
        if (!AC) return;
        if (!this._audioCtx) this._audioCtx = new AC();
        const ctx = this._audioCtx;
        if (!ctx) return;
        if (ctx.state === 'suspended' && ctx.resume) ctx.resume();
        const len = Math.max(1, Math.floor(ctx.sampleRate * 0.08));
        const buf = ctx.createBuffer(1, len, ctx.sampleRate);
        const data = buf.getChannelData(0);
        for (let i = 0; i < len; i++) {
          const env = Math.pow(1 - i / len, 2);
          data[i] = (Math.random() * 2 - 1) * env;
        }
        const src = ctx.createBufferSource();
        src.buffer = buf;
        const filter = ctx.createBiquadFilter();
        filter.type = 'lowpass';
        filter.frequency.value = 1500;
        const gain = ctx.createGain();
        gain.gain.value = 0.1;
        src.connect(filter);
        filter.connect(gain);
        gain.connect(ctx.destination);
        src.start();
      } catch (err) {}
    }

    destroy() {
      this._gen++;
      this.doc = null;
      this.stage = null;
      this.under = null;
      this.underFlow = null;
      this.base = null;
      this.baseFlow = null;
      this.leaf = null;
      this.frontFlow = null;
      this.backFlow = null;
      this.frontShade = null;
      this.backShade = null;
      this.foldZone = null;
      this.measureFlow = null;
      this.currentHtml = null;
      this._underHtml = null;
      this._frontHtml = null; this._backHtml = null;
      this.currentOffset = 0;
      this._layout = null;
      try {
        if (this.iframe) this.iframe.srcdoc = 'about:blank';
      } catch (err) {}
    }
  }

  window.RBStage = RBStage;
})();
