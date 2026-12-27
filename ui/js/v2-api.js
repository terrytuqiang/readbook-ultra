(function () {
  'use strict';
  const T = window.__TAURI__ || {};
  const coreInvoke = (T.core && T.core.invoke) ? T.core.invoke.bind(T.core) : null;
  const tListen = (T.event && T.event.listen) ? T.event.listen.bind(T.event) : null;

  // 同步 UA 检测：确保首帧渲染前就给 html/body 打好平台标记，避免 macOS 布局闪现
  const IS_WIN_UA = (typeof navigator !== 'undefined' && (navigator.userAgent || '').indexOf('Windows') !== -1);

  function applyPlatformClasses(isWin) {
    const plat = isWin ? 'windows' : 'macos';
    const addCls = isWin ? 'platform-windows' : 'platform-macos';
    const delCls = isWin ? 'platform-macos' : 'platform-windows';
    const root = document.documentElement;
    if (root) {
      root.classList.add(addCls);
      root.classList.remove(delCls);
      root.setAttribute('data-platform', plat);
    }
    if (document.body) {
      document.body.classList.add(addCls);
      document.body.classList.remove(delCls);
      document.body.dataset.platform = plat;
    }
  }

  applyPlatformClasses(IS_WIN_UA);

  function parseError(raw) {
    let text = '';
    if (typeof raw === 'string') text = raw;
    else if (raw && typeof raw.message === 'string') text = raw.message;
    else if (raw && typeof raw.error === 'string') text = raw.error;
    else text = String(raw || '未知错误');
    const err = new Error(text);
    err.code = '';
    const m = text.match(/^\[([A-Z_]+)\]\s*/);
    if (m) {
      err.code = m[1];
      err.message = text.slice(m[0].length).trim() || text;
    }
    return err;
  }

  const RBApi = {
    isWindows: IS_WIN_UA,
    protocolBase(scheme) {
      const s = String(scheme || '').replace(/:$/, '');
      return RBApi.isWindows ? ('http://' + s + '.localhost') : (s + '://localhost');
    },
    fixProtocolUrl(u) {
      if (RBApi.isWindows && typeof u === 'string') {
        if (u.indexOf('rbres://localhost/') === 0) return 'http://rbres.localhost/' + u.slice('rbres://localhost/'.length);
        if (u.indexOf('rbpdf://localhost/') === 0) return 'http://rbpdf.localhost/' + u.slice('rbpdf://localhost/'.length);
      }
      return u;
    },
    // 由 app_start_info 的既有调用方回传确认平台，避免重复调用 app_start_info 消费 openPaths
    confirmPlatform(info) {
      if (info && typeof info.platform === 'string' && info.platform) {
        const win = info.platform === 'windows';
        RBApi.isWindows = win;
        applyPlatformClasses(win);
      }
    },
    async invoke(cmd, args) {
      if (!coreInvoke) throw parseError('Tauri IPC 未初始化（请在桌面应用中打开）');
      try {
        return await coreInvoke(cmd, args || {});
      } catch (e) {
        const err = parseError(e);
        if (err.code !== 'LOCKED') {
          RBApi.log('error', 'invoke ' + cmd + ' failed: ' + err.message);
        }
        throw err;
      }
    },
    listen(eventName, cb) {
      if (!tListen) return function () {};
      try {
        const ret = tListen(eventName, (e) => {
          try { cb(e ? e.payload : undefined); } catch (err) { RBApi.log('error', 'listener ' + eventName + ': ' + (err && err.stack || err)); }
        });
        if (ret && typeof ret.then === 'function') {
          let un = null;
          ret.then((u) => { un = u; }).catch(() => {});
          return function () { try { if (un) un(); } catch (_) {} };
        }
        return typeof ret === 'function' ? ret : function () {};
      } catch (_) {
        return function () {};
      }
    },
    onWindowResize(cb) {
      let timer = null;
      const run = () => {
        clearTimeout(timer);
        timer = setTimeout(async () => {
          try {
            const fs = await RBApi.invoke('is_fullscreen', {});
            document.body.classList.toggle('is-fullscreen', !!fs);
          } catch (_) {}
          cb();
        }, 90);
      };
      window.addEventListener('resize', run);
      RBApi.listen('tauri://resize', run);
      return function () { window.removeEventListener('resize', run); };
    },
    log(level, message) {
      try {
        if (coreInvoke) coreInvoke('frontend_log', { level: String(level || 'info'), message: String(message || '') }).catch(() => {});
      } catch (_) {}
    }
  };

  window.addEventListener('error', (e) => {
    RBApi.log('error', (e.message || 'window error') + ' @ ' + (e.filename || '') + ':' + (e.lineno || 0));
  });
  window.addEventListener('unhandledrejection', (e) => {
    RBApi.log('error', 'unhandledrejection: ' + ((e.reason && e.reason.stack) || e.reason));
  });

  const PALETTES = {
    paper: { bg: '#F7F4EE', fg: '#2C2824', muted: '#857D73', surface: '#F2EEE6', surface2: '#E8E2D7', border: 'rgba(70,52,30,0.11)', accent: '#B86B35', link: '#A85C29' },
    sepia: { bg: '#F2E7D0', fg: '#4A3828', muted: '#8B745B', surface: '#EADCC2', surface2: '#E2D1B4', border: 'rgba(96,70,40,0.13)', accent: '#A8602C', link: '#9A5323' },
    green: { bg: '#CFE6D5', fg: '#24382B', muted: '#557665', surface: '#C3DFCA', surface2: '#B6D5BF', border: 'rgba(36,80,50,0.12)', accent: '#3B7D55', link: '#2F6E47' },
    cream: { bg: '#FBF0D9', fg: '#3F3122', muted: '#8C775A', surface: '#F5E6CA', surface2: '#EEDBB9', border: 'rgba(120,90,40,0.12)', accent: '#B56C2D', link: '#A45D22' },
    quiet: { bg: '#E9ECEF', fg: '#2E3338', muted: '#767E86', surface: '#DFE4E8', surface2: '#D5DBE0', border: 'rgba(40,50,60,0.10)', accent: '#4F6D7A', link: '#3E606E' },
    dark: { bg: '#1D2024', fg: '#CFCAC2', muted: '#8D8880', surface: '#25292E', surface2: '#2D3238', border: 'rgba(255,255,255,0.09)', accent: '#D2834F', link: '#DC9868' },
    oled: { bg: '#0B0C0E', fg: '#C5C2BC', muted: '#7B7973', surface: '#141619', surface2: '#1D2024', border: 'rgba(255,255,255,0.10)', accent: '#C97A45', link: '#D88F5B' }
  };

  function isSystemDark() {
    try { return window.matchMedia && window.matchMedia('(prefers-color-scheme: dark)').matches; } catch (_) { return false; }
  }

  function palette(settings) {
    const s = settings || {};
    let key = s.theme || 'paper';
    if (key === 'auto') key = isSystemDark() ? 'dark' : 'paper';
    if (key === 'custom') {
      const bg = s.customBg || '#F7F4EE';
      const fg = s.customFg || '#2C2824';
      return { name: 'custom', bg, fg, muted: fg + '99', surface: bg, surface2: bg, border: 'rgba(128,128,128,0.2)', accent: '#B86B35', link: '#B86B35' };
    }
    const p = PALETTES[key] || PALETTES.paper;
    return Object.assign({ name: key }, p);
  }

  let lastSettings = { uiTheme: 'auto', theme: 'paper' };
  const RBTheme = {
    palette,
    applyChrome(settings) {
      if (settings) lastSettings = Object.assign({}, settings);
      const s = lastSettings || {};
      const p = palette(s);
      const root = document.documentElement;
      const vars = {
        '--rd-bg': p.bg, '--rd-fg': p.fg, '--rd-surface': p.surface, '--rd-surface-2': p.surface2,
        '--rd-muted': p.muted, '--rd-border': p.border, '--rd-accent': p.accent, '--rd-link': p.link
      };
      Object.keys(vars).forEach((k) => root.style.setProperty(k, vars[k]));
      const rroot = document.getElementById('reader-root');
      if (rroot) Object.keys(vars).forEach((k) => rroot.style.setProperty(k, vars[k]));
      let uiDark = false;
      if (s.uiTheme === 'dark') uiDark = true;
      else if (s.uiTheme === 'light') uiDark = false;
      else uiDark = isSystemDark();
      if (document.body) document.body.dataset.uiTheme = uiDark ? 'dark' : 'light';
    }
  };

  try {
    const mq = window.matchMedia('(prefers-color-scheme: dark)');
    if (mq && mq.addEventListener) {
      mq.addEventListener('change', () => {
        if (lastSettings.theme === 'auto' || lastSettings.uiTheme === 'auto') RBTheme.applyChrome(lastSettings);
      });
    }
  } catch (_) {}

  window.RBApi = RBApi;
  window.RBTheme = RBTheme;

  const WIN_TITLES = {
    'lib-open-btn': '打开文件直接阅读 (Ctrl+O)',
    'lib-import-btn': '导入书籍 (Ctrl+Shift+O)',
    'lib-settings-btn': '设置 (Ctrl+,)',
    'rd-toc-toggle': '目录与导航 (Ctrl+T)',
    'rd-bookmark-btn': '添加/移除书签 (Ctrl+D)',
    'rd-annotations-btn': '书签与批注 (Ctrl+Shift+B)',
    'rd-search-toggle': '书内搜索 (Ctrl+F)',
    'rd-style-btn': '排版与翻页 (Aa / Ctrl+,)',
    'rd-fullscreen-btn': '全屏 (Ctrl+Enter / F11)',
    'rd-search-prev': '上一处 (Ctrl+Shift+G / Shift+Enter)',
    'rd-search-next': '下一处 (Ctrl+G / Enter)',
    'rd-pdf-zoom-out': '缩小 (Ctrl+-)',
    'rd-pdf-zoom-in': '放大 (Ctrl++)',
    'rd-layout-toggle': '分页 / 连续滚动切换 (Ctrl+M)'
  };

  function applyPlatformUi() {
    applyPlatformClasses(RBApi.isWindows);
    if (!RBApi.isWindows) return;
    Object.keys(WIN_TITLES).forEach((id) => {
      const el = document.getElementById(id);
      if (el) el.title = WIN_TITLES[id];
    });
    document.querySelectorAll('[title*="⌘"]').forEach((el) => {
      el.title = el.title
        .replace(/⇧⌘/g, 'Ctrl+Shift+')
        .replace(/⌃⌘/g, 'Ctrl+')
        .replace(/⌘\s*/g, 'Ctrl+')
        .replace(/⌥\s*/g, 'Alt+')
        .replace(/⏎/g, 'Enter');
    });
    document.querySelectorAll('[data-rd-action="reveal-finder"]').forEach((el) => {
      el.textContent = '在资源管理器中显示原文件';
    });
    const ff = document.getElementById('set-font-family');
    if (ff) {
      const labels = { sans: '微软雅黑无衬线', song: '宋体（SimSun）', serif: '优雅衬线（中文宋体）' };
      Object.keys(labels).forEach((val) => {
        const opt = ff.querySelector('option[value="' + val + '"]');
        if (opt) opt.textContent = labels[val];
      });
    }
    const badge = document.getElementById('lib-perf-badge');
    if (badge) badge.textContent = 'Rust Native · PDFium · WebView2';
    const lead = document.querySelector('#lib-empty-state .empty-lead');
    if (lead) lead.innerHTML = '把喜欢的书放进来。极速打开、温柔护眼、仿真翻页，<br>阅读进度和书签永远保存在你自己的电脑上。';
  }

  // 窗口控制按钮（最小化 / 最大化-还原 / 关闭）：Windows 与 macOS 共用
  RBApi.windowAction = function (action) {
    return RBApi.invoke('window_action', { action: String(action || 'query') }).then((st) => {
      syncWindowButtons(st);
      return st;
    });
  };

  function syncWindowButtons(state) {
    if (!state || typeof document === 'undefined') return;
    document.querySelectorAll('.win-max-btn').forEach((btn) => {
      btn.classList.toggle('is-maximized', !!state.maximized);
      btn.title = state.maximized ? '还原' : '最大化';
      btn.setAttribute('aria-label', state.maximized ? '还原窗口大小' : '最大化窗口');
    });
  }
  RBApi.syncWindowButtons = syncWindowButtons;

  function initWindowControls() {
    if (typeof document === 'undefined' || window.__rbWinControlsInited) return;
    window.__rbWinControlsInited = true;
    document.addEventListener('pointerdown', (e) => {
      const wc = e.target && e.target.closest ? e.target.closest('.win-controls') : null;
      if (wc) e.stopPropagation();
    }, true);
    document.addEventListener('click', (e) => {
      const btn = e.target && e.target.closest ? e.target.closest('[data-win-action]') : null;
      if (!btn) return;
      e.preventDefault();
      e.stopPropagation();
      const act = btn.getAttribute('data-win-action');
      const cmd = act === 'minimize' ? 'minimize' : (act === 'close' ? 'close' : (act === 'query' ? 'query' : 'toggle_maximize'));
      RBApi.windowAction(cmd).catch((err) => {
        RBApi.log('error', 'window_action failed: ' + String((err && err.message) || err));
      });
    });
    let resizeTimer = null;
    const refreshState = () => {
      clearTimeout(resizeTimer);
      resizeTimer = setTimeout(() => {
        RBApi.windowAction('query').catch(() => {});
      }, 80);
    };
    window.addEventListener('resize', refreshState);
    RBApi.listen('tauri://resize', refreshState);
    RBApi.windowAction('query').catch(() => {});
  }
  RBApi.initWindowControls = initWindowControls;
  initWindowControls();

  applyPlatformUi();
  window.addEventListener('DOMContentLoaded', applyPlatformUi);
  window.addEventListener('DOMContentLoaded', initWindowControls);
})();
