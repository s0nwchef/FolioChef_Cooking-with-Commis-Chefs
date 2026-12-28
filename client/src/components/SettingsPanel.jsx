import { useState, useEffect, useRef } from 'react';
import { THEMES, FONT_OPTIONS, STORAGE_KEY, DEFAULT_THEME_NAME, resolveThemeName } from '../themes';

function loadFromLS(key) {
  try { const r = localStorage.getItem(key); return r ? JSON.parse(r) : null; } catch { return null; }
}

function saveToLS(key, val) {
  if (val == null) localStorage.removeItem(key);
  else localStorage.setItem(key, JSON.stringify(val));
}

const sliderCls = 'flex-1 h-1.5 accent-accent cursor-pointer';

const selectCls = [
  'w-full h-9 bg-canvas border border-line focus:border-accent rounded-ui text-[13px] text-fg px-3',
  'outline-none focus:ring-2 focus:ring-accent-soft cursor-pointer transition-colors',
].join(' ');

const labelCls = 'text-[13px] text-fg-muted block mb-2';

function getInitialSettings() {
  const saved = loadFromLS(STORAGE_KEY);
  const theme = saved?.theme === 'Custom' ? 'Custom' : resolveThemeName(saved?.theme ?? DEFAULT_THEME_NAME);
  return {
    fontSize: saved?.fontSize ?? 14,
    fontFamily: saved?.fontFamily ?? FONT_OPTIONS[0],
    theme,
    customBg: saved?.customBg ?? THEMES[theme]?.background ?? THEMES[DEFAULT_THEME_NAME].background,
  };
}

export default function SettingsPanel({ term, fitAddon, onClose }) {
  const [fontSize, setFontSize] = useState(() => getInitialSettings().fontSize);
  const [fontFamily, setFontFamily] = useState(() => getInitialSettings().fontFamily);
  const [selectedTheme, setSelectedTheme] = useState(() => getInitialSettings().theme);
  const [customBg, setCustomBg] = useState(() => getInitialSettings().customBg);
  const isInitialMount = useRef(true);

  useEffect(() => {
    const onKeyDown = (e) => {
      if (e.key === 'Escape') onClose?.();
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [onClose]);

  useEffect(() => {
    if (isInitialMount.current && term) {
      const saved = loadFromLS(STORAGE_KEY);
      if (saved) applyTermSettings(saved, term, fitAddon);
      isInitialMount.current = false;
    }
  }, [term, fitAddon]);

  function applyTermSettings(settings, t, fit) {
    t.options.fontSize = settings.fontSize ?? 14;
    t.options.fontFamily = settings.fontFamily ?? FONT_OPTIONS[0];
    const themeName = settings.theme === 'Custom' ? 'Custom' : resolveThemeName(settings.theme);
    if (THEMES[themeName]) {
      t.options.theme = { ...THEMES[themeName] };
    } else if (settings.customBg) {
      t.options.theme = { ...(t.options.theme || {}), background: settings.customBg };
    }
    if (fit) setTimeout(() => fit.fit(), 0);
  }

  function persistTermSettings(overrides) {
    const s = { fontSize, fontFamily, theme: selectedTheme, customBg: selectedTheme === 'Custom' ? customBg : undefined, ...overrides };
    saveToLS(STORAGE_KEY, s);
    return s;
  }

  function updateTerm(overrides) {
    const s = persistTermSettings(overrides);
    if (term) applyTermSettings(s, term, fitAddon);
  }

  function handleThemeSelect(v) {
    setSelectedTheme(v);
    if (THEMES[v]) {
      setCustomBg(THEMES[v].background);
    }
    updateTerm({ theme: v });
  }

  return (
    <div className="fixed inset-0 z-40 flex items-start justify-end" onClick={onClose}>
      <div
        onClick={e => e.stopPropagation()}
        role="dialog"
        aria-label="Settings"
        className="relative z-50 w-[300px] mt-12 mr-3 bg-surface-elevated border border-line-strong rounded-panel shadow-xl overflow-hidden"
        style={{ animation: 'panelIn 150ms cubic-bezier(0.22, 1, 0.36, 1)', maxHeight: 'calc(100vh - 100px)' }}
      >
        <div className="flex items-center justify-between px-4 h-11 border-b border-line shrink-0">
          <span className="text-fg text-[14px] font-semibold">Settings</span>
          <button
            type="button"
            onClick={onClose}
            aria-label="Close settings"
            className="flex items-center justify-center w-7 h-7 rounded-ui text-fg-muted hover:text-fg hover:bg-surface-hover transition-colors"
          >
            <span className="material-symbols-outlined text-[18px] leading-none">close</span>
          </button>
        </div>

        <div className="p-4 space-y-4 overflow-y-auto" style={{ maxHeight: 'calc(100vh - 148px)' }}>
          <div>
            <label htmlFor="settings-font-size" className={labelCls}>Font size</label>
            <div className="flex items-center gap-3">
              <input
                id="settings-font-size"
                type="range"
                min="10"
                max="24"
                step="1"
                value={fontSize}
                onChange={e => { const v = Number(e.target.value); setFontSize(v); updateTerm({ fontSize: v }); }}
                className={sliderCls}
              />
              <span className="text-fg font-mono text-[12px] w-6 text-right tabular-nums">{fontSize}</span>
            </div>
          </div>

          <div>
            <label htmlFor="settings-font-family" className={labelCls}>Font family</label>
            <select
              id="settings-font-family"
              value={fontFamily}
              onChange={e => { const v = e.target.value; setFontFamily(v); updateTerm({ fontFamily: v }); }}
              className={selectCls}
            >
              {FONT_OPTIONS.map(f => <option key={f} value={f}>{f.split(',')[0]}</option>)}
            </select>
          </div>

          <div>
            <label htmlFor="settings-theme" className={labelCls}>Theme preset</label>
            <select
              id="settings-theme"
              value={selectedTheme}
              onChange={e => handleThemeSelect(e.target.value)}
              className={selectCls}
            >
              {Object.keys(THEMES).map(t => <option key={t} value={t}>{t}</option>)}
              <option value="Custom">Custom</option>
            </select>
          </div>

          <div>
            <label htmlFor="settings-bg" className={labelCls}>Background color</label>
            <div className="flex items-center gap-3">
              <input
                id="settings-bg"
                type="color"
                value={customBg}
                onChange={e => { const v = e.target.value; setCustomBg(v); setSelectedTheme('Custom'); updateTerm({ theme: 'Custom', customBg: v }); }}
                className="w-9 h-9 rounded-ui cursor-pointer border border-line bg-transparent p-0.5"
              />
              <span className="text-fg-muted font-mono text-[12px]">{customBg}</span>
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}
