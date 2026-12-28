import { useCallback, useEffect, useRef, useState } from 'react';
import { Terminal } from '@xterm/xterm';
import { FitAddon } from '@xterm/addon-fit';
import { THEMES, STORAGE_KEY, FONT_OPTIONS, DEFAULT_THEME_NAME, resolveThemeName } from '../themes';

const WS_BASE = `${window.location.protocol === 'https:' ? 'wss:' : 'ws:'}//${window.location.host}/ws`;
const RECONNECT_BASE_MS = 1000;
const RECONNECT_MAX_MS = 10000;

function loadSettings() {
  try { const r = localStorage.getItem(STORAGE_KEY); return r ? JSON.parse(r) : null; } catch { return null; }
}

function getThemeBackground(saved) {
  const themeName = saved?.theme === 'Custom' ? DEFAULT_THEME_NAME : resolveThemeName(saved?.theme);
  if (saved?.theme === 'Custom' && saved?.customBg) return saved.customBg;
  return THEMES[themeName].background;
}

function buildOptions() {
  const saved = loadSettings();
  const themeName = saved?.theme === 'Custom' ? DEFAULT_THEME_NAME : resolveThemeName(saved?.theme);
  return {
    scrollback: 10000,
    scrollOnUserInput: true,
    rightClickSelectsWord: true,
    macOptionClickForcesSelection: true,
    cursorBlink: true,
    cursorStyle: 'underline',
    fontSize: saved?.fontSize ?? 14,
    fontFamily: saved?.fontFamily ?? FONT_OPTIONS[0],
    letterSpacing: 0,
    lineHeight: 1.6,
    theme: { ...THEMES[themeName], background: getThemeBackground(saved) },
    cols: 80,
    rows: 24,
  };
}

export default function TerminalPane({ tab, isActive, onReady }) {
  const containerRef = useRef(null);
  const wsRef = useRef(null);
  const termRef = useRef(null);
  const fitAddonRef = useRef(null);
  const readyCalled = useRef(false);
  const [connState, setConnState] = useState('connecting');
  const [contextMenu, setContextMenu] = useState(null);

  const sendInput = useCallback((data) => {
    const ws = wsRef.current;
    if (ws && ws.readyState === WebSocket.OPEN) {
      ws.send(JSON.stringify({ type: 'input', data }));
    }
  }, []);

  useEffect(() => {
    if (!contextMenu) return;
    const closeMenu = () => setContextMenu(null);
    const handleKeyDown = (event) => {
      if (event.key === 'Escape') closeMenu();
    };
    document.addEventListener('pointerdown', closeMenu);
    document.addEventListener('keydown', handleKeyDown);
    return () => {
      document.removeEventListener('pointerdown', closeMenu);
      document.removeEventListener('keydown', handleKeyDown);
    };
  }, [contextMenu]);

  useEffect(() => {
    if (!tab || !containerRef.current) return;
    readyCalled.current = false;

    const term = new Terminal(buildOptions());
    const fitAddon = new FitAddon();
    term.loadAddon(fitAddon);
    term.open(containerRef.current);
    fitAddon.fit();
    termRef.current = term;
    fitAddonRef.current = fitAddon;

    const copySelection = () => {
      const selection = term.getSelection();
      if (selection && navigator.clipboard?.writeText) {
        navigator.clipboard.writeText(selection).catch(() => {});
      }
    };

    const pasteClipboard = () => {
      if (!navigator.clipboard?.readText) return;
      navigator.clipboard.readText()
        .then(text => term.paste(text))
        .catch(() => {});
    };

    term.attachCustomKeyEventHandler((event) => {
      if (event.type !== 'keydown') return true;
      if (event.ctrlKey && event.shiftKey && event.key.toLowerCase() === 'c') {
        event.preventDefault();
        copySelection();
        return false;
      }
      if (event.ctrlKey && event.shiftKey && event.key.toLowerCase() === 'v') {
        event.preventDefault();
        pasteClipboard();
        return false;
      }
      if (event.ctrlKey && event.key.toLowerCase() === 'c' && term.hasSelection()) {
        event.preventDefault();
        copySelection();
        return false;
      }
      return true;
    });

    const linkProviderDisposable = term.registerLinkProvider({
      provideLinks(bufferLineNumber, callback) {
        const line = term.buffer.active.getLine(bufferLineNumber - 1)?.translateToString(true);
        if (!line) {
          callback([]);
          return;
        }
        const links = [];
        const pattern = /https?:\/\/[^\s]+/gi;
        let match;
        while ((match = pattern.exec(line)) !== null) {
          const text = match[0].replace(/[),.;!?]+$/, '');
          links.push({
            text,
            range: {
              start: { x: match.index + 1, y: bufferLineNumber },
              end: { x: match.index + text.length, y: bufferLineNumber },
            },
            activate: () => window.open(text, '_blank', 'noopener,noreferrer'),
          });
        }
        callback(links);
      },
    });

    if (onReady && !readyCalled.current) {
      readyCalled.current = true;
      onReady(tab.id, term, fitAddon, sendInput);
    }

    let disposed = false;
    let reconnectTimer = null;
    let attempt = 0;

    fetch(`/api/history/${tab.id}`)
      .then(r => r.json())
      .then(history => {
        if (!disposed && Array.isArray(history)) history.forEach(chunk => term.write(chunk));
      })
      .catch(() => {});

    const buildUrl = () => {
      const { cols, rows } = term;
      return `${WS_BASE}?tabId=${tab.id}&cols=${cols}&rows=${rows}&command=${encodeURIComponent(tab.command || '')}&cwd=${encodeURIComponent(tab.cwd || '')}`;
    };

    function scheduleReconnect() {
      if (disposed) return;
      const delay = Math.min(RECONNECT_BASE_MS * 2 ** attempt, RECONNECT_MAX_MS);
      attempt += 1;
      setConnState('reconnecting');
      reconnectTimer = setTimeout(connect, delay);
    }

    function connect() {
      if (disposed) return;
      const ws = new WebSocket(buildUrl());
      wsRef.current = ws;

      ws.onopen = () => {
        if (disposed) {
          ws.close();
          return;
        }
        attempt = 0;
        setConnState('connected');
        const { cols, rows } = term;
        if (ws.readyState === WebSocket.OPEN) {
          ws.send(JSON.stringify({ type: 'resize', cols, rows }));
        }
      };

      ws.onmessage = (e) => {
        try {
          const msg = JSON.parse(e.data);
          if (msg.type === 'output') term.write(msg.data);
          if (msg.type === 'exit') term.write('\r\n\x1b[33m[Process exited]\x1b[0m\r\n');
          if (msg.type === 'restarted') {
            term.write('\r\n\x1b[32m[Session restarted]\x1b[0m\r\n');
            term.focus();
          }
        } catch { /* ignore parse errors */ }
      };

      ws.onerror = () => {
        try { ws.close(); } catch { /* ignore */ }
      };

      ws.onclose = () => {
        if (wsRef.current === ws) wsRef.current = null;
        if (disposed) return;
        scheduleReconnect();
      };
    }

    connect();

    term.onData(data => {
      const ws = wsRef.current;
      if (ws && ws.readyState === WebSocket.OPEN) {
        ws.send(JSON.stringify({ type: 'input', data }));
      }
    });

    const resizeObserver = new ResizeObserver(() => {
      try {
        fitAddon.fit();
        const { cols, rows } = term;
        const ws = wsRef.current;
        if (ws && ws.readyState === WebSocket.OPEN) {
          ws.send(JSON.stringify({ type: 'resize', cols, rows }));
        }
      } catch { /* ignore resize errors */ }
    });

    resizeObserver.observe(containerRef.current);

    return () => {
      disposed = true;
      if (reconnectTimer) clearTimeout(reconnectTimer);
      resizeObserver.disconnect();
      if (wsRef.current) {
        wsRef.current.close();
        wsRef.current = null;
      }
      linkProviderDisposable.dispose();
      term.dispose();
      termRef.current = null;
      fitAddonRef.current = null;
    };
  }, [tab?.id, onReady, sendInput]);

  useEffect(() => {
    if (!isActive) return;
    const frame = requestAnimationFrame(() => {
      try {
        fitAddonRef.current?.fit();
      } catch { /* ignore resize errors */ }
    });
    return () => cancelAnimationFrame(frame);
  }, [isActive]);

  return (
    <div
      className="relative w-full h-full overflow-hidden"
      style={{ display: isActive ? 'block' : 'none' }}
      onContextMenu={(event) => {
        event.preventDefault();
        setContextMenu({
          x: Math.min(event.clientX, window.innerWidth - 180),
          y: Math.min(event.clientY, window.innerHeight - 176),
        });
      }}
    >
      <div ref={containerRef} className="w-full h-full overflow-hidden" />
      {connState === 'reconnecting' && (
        <div className="absolute top-2 right-3 z-10 flex items-center gap-1.5 px-2 py-1 rounded-ui bg-surface-elevated/95 border border-line text-[12px] text-fg-muted pointer-events-none">
          <span className="w-1.5 h-1.5 rounded-full bg-danger animate-pulse" />
          Reconnecting…
        </div>
      )}
      {contextMenu && (
        <div
          role="menu"
          className="fixed z-50 w-44 overflow-hidden rounded-panel border border-line-strong bg-surface-elevated py-1 text-[13px] text-fg shadow-xl"
          style={{ left: contextMenu.x, top: contextMenu.y }}
          onPointerDown={(event) => event.stopPropagation()}
          onMouseDown={(event) => event.preventDefault()}
        >
          <button
            type="button"
            role="menuitem"
            className="block w-full px-3 py-2 text-left transition-colors duration-150 hover:bg-surface-hover"
            onClick={() => {
              const term = termRef.current;
              const selection = term?.getSelection();
              if (selection && navigator.clipboard?.writeText) navigator.clipboard.writeText(selection).catch(() => {});
              setContextMenu(null);
              term?.focus();
            }}
          >
            Copy
          </button>
          <button
            type="button"
            role="menuitem"
            className="block w-full px-3 py-2 text-left transition-colors duration-150 hover:bg-surface-hover"
            onClick={() => {
              if (navigator.clipboard?.readText) {
                navigator.clipboard.readText()
                  .then(text => termRef.current?.paste(text))
                  .catch(() => {});
              }
              setContextMenu(null);
              termRef.current?.focus();
            }}
          >
            Paste
          </button>
          <button
            type="button"
            role="menuitem"
            className="block w-full px-3 py-2 text-left transition-colors duration-150 hover:bg-surface-hover"
            onClick={() => {
              termRef.current?.selectAll();
              setContextMenu(null);
              termRef.current?.focus();
            }}
          >
            Select All
          </button>
          <button
            type="button"
            role="menuitem"
            className="block w-full px-3 py-2 text-left transition-colors duration-150 hover:bg-surface-hover"
            onClick={() => {
              termRef.current?.clear();
              setContextMenu(null);
              termRef.current?.focus();
            }}
          >
            Clear
          </button>
        </div>
      )}
    </div>
  );
}
