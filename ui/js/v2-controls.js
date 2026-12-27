(function () {
  'use strict';

  var hooks = {};
  var bound = false;
  var eyeTimer = null;
  var eyeMinutes = 0;

  var POPOVER_IDS = [
    'rd-style-popover', 'rd-theme-popover', 'rd-more-menu', 'rd-goto-popover'
  ];
  var TRIGGER_IDS = [
    'rd-style-btn', 'rd-theme-btn', 'rd-more-btn'
  ];
  var PDF_ACTIONS = {
    'rd-pdf-fit-page': 'fit-page',
    'rd-pdf-fit-width': 'fit-width',
    'rd-pdf-zoom-out': 'zoom-out',
    'rd-pdf-zoom-in': 'zoom-in',
    'rd-pdf-zoom-label': 'zoom-reset',
    'rd-pdf-single': 'single',
    'rd-pdf-spread': 'spread',
    'rd-pdf-scroll': 'scroll',
    'rd-pdf-rotate': 'rotate',
    'rd-pdf-trim': 'trim'
  };

  function $(id) {
    return document.getElementById(id);
  }

  function appSettings() {
    return (window.RBApp && window.RBApp.settings) || {};
  }

  function updateSettings(patch, persist) {
    if (window.RBApp && typeof window.RBApp.updateSettings === 'function') {
      window.RBApp.updateSettings(patch, persist);
    }
  }

  function setHidden(el, hidden) {
    if (!el) return;
    el.classList.toggle('hidden', hidden);
    el.hidden = hidden;
  }

  function clearTriggerActive(exceptId) {
    TRIGGER_IDS.forEach(function (id) {
      if (id !== exceptId) {
        var btn = $(id);
        if (btn) btn.classList.remove('active');
      }
    });
  }

  function hideOthers(keepId) {
    POPOVER_IDS.forEach(function (id) {
      if (id !== keepId) setHidden($(id), true);
    });
    clearTriggerActive(keepId);
  }

  function closePopovers() {
    var anyOpen = POPOVER_IDS.some(function (id) {
      var el = $(id);
      return !!el && !el.classList.contains('hidden');
    });
    if (!anyOpen) return false;
    hideOthers(null);
    POPOVER_IDS.forEach(function (id) { setHidden($(id), true); });
    return true;
  }

  function togglePopover(popId, btnId, onOpen) {
    var pop = $(popId);
    if (!pop) return;
    var opening = pop.classList.contains('hidden');
    hideOthers(opening ? popId : null);
    setHidden(pop, !opening);
    var btn = $(btnId);
    if (btn) btn.classList.toggle('active', opening);
    if (opening && typeof onOpen === 'function') onOpen();
  }

  function toggleMoreMenu() {
    var menu = $('rd-more-menu');
    if (!menu) return;
    var opening = menu.classList.contains('hidden');
    togglePopover('rd-more-menu', 'rd-more-btn');
    if (opening) setHidden($('rd-goto-popover'), true);
  }

  function runGoto() {
    var input = $('rd-goto-input');
    var text = input ? String(input.value || '').trim() : '';
    setHidden($('rd-goto-popover'), true);
    if (typeof hooks.onGoto === 'function') hooks.onGoto(text);
  }

  function bindPopovers() {
    var styleBtn = $('rd-style-btn');
    if (styleBtn) styleBtn.addEventListener('click', function () {
      togglePopover('rd-style-popover', 'rd-style-btn', function () {
        api.sync(appSettings());
      });
    });

    var themeBtn = $('rd-theme-btn');
    if (themeBtn) themeBtn.addEventListener('click', function () {
      togglePopover('rd-theme-popover', 'rd-theme-btn');
    });

    var moreBtn = $('rd-more-btn');
    if (moreBtn) moreBtn.addEventListener('click', toggleMoreMenu);

    var progress = $('rd-progress-label');
    if (progress) progress.addEventListener('click', function () {
      togglePopover('rd-goto-popover', null, function () {
        setTimeout(function () {
          var input = $('rd-goto-input');
          if (input) {
            input.focus();
            if (typeof input.select === 'function') input.select();
          }
        }, 20);
      });
    });

    // 关闭按钮（×）点击退出：不触发外层冒泡与拖拽
    Array.prototype.forEach.call(document.querySelectorAll('[data-popover-close]'), function (btn) {
      btn.addEventListener('click', function (e) {
        e.preventDefault();
        e.stopPropagation();
        closePopovers();
      });
    });

    // 外部点击关闭同时绑定到顶层文档与阅读器 iframe 内部文档
    // （正文在 #rd-frame 内，iframe 内点击不会冒泡到顶层 document，此前点击正文无法关闭弹层）
    bindOutsideDoc(document);
    var frameEl = $('rd-frame');
    if (frameEl) {
      frameEl.addEventListener('load', function () {
        try { bindOutsideDoc(frameEl.contentDocument); } catch (_) {}
      });
      try { if (frameEl.contentDocument) bindOutsideDoc(frameEl.contentDocument); } catch (_) {}
    }
  }

  function bindOutsideDoc(doc) {
    if (!doc || typeof doc.addEventListener !== 'function' || doc._rbPopoverOutsideBound) return;
    doc._rbPopoverOutsideBound = true;
    doc.addEventListener('pointerdown', onOutsidePointerDown, false);
  }

  function onOutsidePointerDown(e) {
    var target = e.target;
    if (!target || typeof target.closest !== 'function') return;
    if (target.closest('.reader-popover') || target.closest('#rd-more-menu')) return;
    var onTrigger = TRIGGER_IDS.concat(['rd-progress-label']).some(function (id) {
      var btn = $(id);
      return !!btn && (btn === target || btn.contains(target));
    });
    if (!onTrigger) closePopovers();
  }

  function bindActions() {
    var menu = $('rd-more-menu');
    if (menu) menu.addEventListener('click', function (e) {
      var btn = e.target && e.target.closest ? e.target.closest('[data-rd-action]') : null;
      if (!btn || !menu.contains(btn)) return;
      var name = btn.dataset.rdAction;
      closePopovers();
      if (typeof hooks.onAction === 'function') hooks.onAction(name);
    });

    Object.keys(PDF_ACTIONS).forEach(function (id) {
      var btn = $(id);
      if (btn) btn.addEventListener('click', function () {
        if (typeof hooks.onPdfAction === 'function') hooks.onPdfAction(PDF_ACTIONS[id]);
      });
    });

    var toolsBtn = $('rd-pdf-tools-btn');
    if (toolsBtn) toolsBtn.addEventListener('click', function () {
      var bar = $('rd-pdfbar');
      if (!bar) return;
      var opening = bar.classList.contains('hidden');
      setHidden(bar, !opening);
      toolsBtn.classList.toggle('active', opening);
    });

    var gotoBtn = $('rd-goto-btn');
    if (gotoBtn) gotoBtn.addEventListener('click', runGoto);
    var gotoInput = $('rd-goto-input');
    if (gotoInput) gotoInput.addEventListener('keydown', function (e) {
      if (e.key === 'Enter' || e.keyCode === 13) {
        e.preventDefault();
        runGoto();
      }
    });
  }


  var FIELDS = [
    ['set-font-family', 'fontFamily', 'string'], ['set-font-size', 'fontSize', 'number'],
    ['set-line-height', 'lineHeight', 'number'], ['set-para-spacing', 'paragraphSpacing', 'number'],
    ['set-letter-spacing', 'letterSpacing', 'number'], ['set-page-width', 'pageWidth', 'number'],
    ['set-margin-x', 'marginX', 'number'], ['set-font-weight', 'fontWeight', 'number'],
    ['set-text-align', 'textAlign', 'string'], ['set-columns', 'columns', 'number'],
    ['set-flow-mode', 'flowMode', 'string'], ['set-anim-style', 'animStyle', 'string'],
    ['set-anim-duration', 'animDuration', 'number'], ['set-text-indent', 'textIndent', 'boolean'],
    ['set-vertical-writing', 'verticalWriting', 'boolean'], ['set-use-book-styles', 'useBookStyles', 'boolean'],
    ['set-sound-effect', 'soundEffect', 'boolean'], ['set-warmth', 'warmth', 'number'],
    ['set-brightness', 'brightness', 'number'], ['set-image-dim', 'imageDim', 'number']
  ];

  function readField(el, kind) {
    return kind === 'boolean' ? !!el.checked : (kind === 'number' ? Number(el.value) : String(el.value));
  }

  function writeField(el, value, kind, id) {
    if (!el || value === undefined || value === null) return;
    if (kind === 'boolean') { el.checked = !!value; return; }
    if ((id === 'set-custom-bg' || id === 'set-custom-fg') && document.activeElement === el) return;
    el.value = value;
  }

  function bindField(id, key, kind) {
    var el = $(id);
    if (!el) return;
    var apply = function (persist) {
      var patch = {};
      patch[key] = readField(el, kind);
      updateSettings(patch, persist);
    };
    if (el.type === 'range') el.addEventListener('input', function () { apply(false); });
    el.addEventListener('change', function () { apply(true); });
  }

  function bindCustomColor(id) {
    var el = $(id);
    if (!el) return;
    var apply = function (persist) {
      var bg = $('set-custom-bg'), fg = $('set-custom-fg');
      updateSettings({ customBg: bg ? bg.value : '', customFg: fg ? fg.value : '', theme: 'custom' }, persist);
    };
    el.addEventListener('input', function () { apply(false); });
    el.addEventListener('change', function () { apply(true); });
  }

  var systemFontsLoaded = false;
  function loadSystemFonts() {
    if (systemFontsLoaded || !window.RBApi || !window.RBApi.invoke) return;
    var sel = $('set-font-family');
    if (!sel) return;
    systemFontsLoaded = true;
    window.RBApi.invoke('list_system_fonts', {}).then(function (list) {
      if (!Array.isArray(list) || !list.length) return;
      var old = document.getElementById('sys-fonts-optgroup');
      if (old && old.parentNode) old.parentNode.removeChild(old);
      var group = document.createElement('optgroup');
      group.id = 'sys-fonts-optgroup';
      group.label = '系统已安装字体（' + list.length + ' 款）';
      for (var i = 0; i < list.length; i++) {
        var opt = document.createElement('option');
        opt.value = 'sys:' + list[i];
        opt.textContent = list[i];
        opt.style.fontFamily = '"' + String(list[i]).replace(/"/g, '') + '"';
        group.appendChild(opt);
      }
      sel.appendChild(group);
      try { sync(appSettings()); } catch (_) {}
    }).catch(function (e) { if (window.RBApi.log) window.RBApi.log('warn', '加载系统字体失败: ' + String(e)); });
  }

  function bindSettings() {
    loadSystemFonts();
    // 字体下拉每一项用它自身的字体栈渲染（下拉框内即可预览）
    try {
      var ffSel = $('set-font-family');
      if (ffSel) {
        Array.prototype.forEach.call(ffSel.querySelectorAll('option[value]'), function (opt) {
          var val = opt.getAttribute('value');
          if (val && val !== 'book' && window.RBPagerCore && typeof window.RBPagerCore.fontStackOf === 'function') {
            var st = window.RBPagerCore.fontStackOf({ fontFamily: val });
            if (st) opt.style.fontFamily = st;
          }
        });
      }
    } catch (_) {}
    FIELDS.forEach(function (f) { bindField(f[0], f[1], f[2]); });
    bindCustomColor('set-custom-bg');
    bindCustomColor('set-custom-fg');
    var eyeRest = $('set-eye-rest');
    if (eyeRest) eyeRest.addEventListener('change', function () {
      var minutes = Number(eyeRest.value);
      updateSettings({ eyeRestMinutes: minutes }, true);
      api.updateEyeRest(minutes);
    });
    var uiTheme = $('set-ui-theme');
    if (uiTheme) uiTheme.addEventListener('change', function () {
      updateSettings({ uiTheme: uiTheme.value }, true);
    });
    Array.prototype.forEach.call(document.querySelectorAll('.theme-swatch[data-theme]'), function (btn) {
      btn.addEventListener('click', function () {
        updateSettings({ theme: btn.dataset.theme }, true);
        api.sync(appSettings());
      });
    });
    window.addEventListener('rb-settings-changed', function (e) {
      api.sync((e && e.detail) || appSettings());
    });
  }


  function setText(id, value) { var el = $(id); if (el) el.textContent = String(value); }
  function setActive(id, on) { var el = $(id); if (el) el.classList.toggle('active', !!on); }

  function sync(settings) {
    var s = settings || appSettings();
    if (s && s.fontFamily && s.fontFamily.indexOf('sys:') === 0) {
      var fsel = $('set-font-family');
      if (fsel && !fsel.querySelector('option[value="' + String(s.fontFamily).replace(/"/g, '') + '"]')) {
        var placeholder = document.createElement('option');
        placeholder.value = s.fontFamily;
        placeholder.textContent = s.fontFamily.slice(4) + '（当前选择）';
        placeholder.setAttribute('data-temp-font', '1');
        fsel.appendChild(placeholder);
      }
    }
    FIELDS.forEach(function (f) { writeField($(f[0]), s[f[1]], f[2], f[0]); }); writeField($('set-eye-rest'), s.eyeRestMinutes, 'number'); writeField($('set-ui-theme'), s.uiTheme, 'string');
    writeField($('set-custom-bg'), s.customBg, 'string', 'set-custom-bg'); writeField($('set-custom-fg'), s.customFg, 'string', 'set-custom-fg');
    setText('set-font-size-val', s.fontSize + ' px'); setText('set-line-height-val', Number(s.lineHeight || 1.75).toFixed(2));
    setText('set-para-spacing-val', Number(s.paragraphSpacing || 0).toFixed(1) + ' em'); setText('set-letter-spacing-val', Number(s.letterSpacing || 0).toFixed(2) + ' em');
    setText('set-page-width-val', s.pageWidth + ' px'); setText('set-margin-x-val', s.marginX + ' px');
    setText('set-anim-duration-val', s.animDuration + ' ms'); setText('set-warmth-val', s.warmth + '%');
    setText('set-brightness-val', s.brightness + '%'); setText('set-image-dim-val', s.imageDim + '%');
    Array.prototype.forEach.call(document.querySelectorAll('.theme-swatch'), function (el) { el.classList.toggle('active', el.dataset.theme === s.theme); });
    var _ps = (typeof hooks.getPdfState === 'function') ? (hooks.getPdfState() || {}) : {}; if (!_ps.isPdf) setText('rd-layout-toggle', s.flowMode === 'scroll' ? '连续' : '分页');
    var warmthEl = $('rd-warmth-overlay'); if (warmthEl) warmthEl.style.opacity = String(Math.min(0.28, (Number(s.warmth) || 0) / 100 * 0.42));
    var brightEl = $('rd-brightness-overlay'); if (brightEl) brightEl.style.opacity = String(Math.max(0, (100 - (Number(s.brightness) || 100)) / 100 * 0.85));
    if (typeof hooks.getPdfState === 'function') {
      var ps = hooks.getPdfState() || {}; setText('rd-pdf-zoom-label', ps.zoomPct + '%');
      setActive('rd-pdf-single', ps.layout === 'single'); setActive('rd-pdf-spread', ps.layout === 'spread'); setActive('rd-pdf-scroll', ps.layout === 'scroll');
      setActive('rd-pdf-fit-page', ps.fit === 'page'); setActive('rd-pdf-fit-width', ps.fit === 'width'); setActive('rd-pdf-trim', ps.trim); setText('rd-pdf-rotate', ps.rotation ? ps.rotation + '°' : '旋转');
    }
  }

  function scheduleEyeRest(minutes) {
    eyeTimer = setTimeout(function () {
      eyeTimer = null; if (typeof hooks.onEyeRest === 'function') hooks.onEyeRest(); else if (window.RBApp && typeof window.RBApp.toast === 'function') window.RBApp.toast('护眼提醒：请眺望 6 米外 20 秒，放松眼睛', 'info', 8000);
      var current = Number(appSettings().eyeRestMinutes) || 0; if (current > 0 || minutes > 0) scheduleEyeRest(current > 0 ? current : minutes);
    }, minutes * 60 * 1000);
  }
  function updateEyeRest(minutes) { if (eyeTimer) { clearTimeout(eyeTimer); eyeTimer = null; } eyeMinutes = Number(minutes) || 0; if (eyeMinutes > 0) scheduleEyeRest(eyeMinutes); }
  function notifyActivity() { if (eyeTimer) api.updateEyeRest(eyeMinutes); }

  var api = { init: init, sync: sync, closePopovers: closePopovers, bindDoc: bindOutsideDoc, updateEyeRest: updateEyeRest, notifyActivity: notifyActivity };
  function init(nextHooks) {
    hooks = nextHooks || {}; if (bound) return api; bound = true;
    bindPopovers(); bindActions(); bindSettings(); api.sync(appSettings()); api.updateEyeRest(Number(appSettings().eyeRestMinutes) || 0); return api;
  }
  window.RBReaderControls = api;
})();
