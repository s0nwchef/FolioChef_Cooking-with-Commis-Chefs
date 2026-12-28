import { useCallback, useEffect, useRef, useState } from 'react';
import { Terminal } from '@xterm/xterm';
import { FitAddon } from '@xterm/addon-fit';

const WS_BASE = `${window.location.protocol === 'https:' ? 'wss:' : 'ws:'}//${window.location.host}/ws`;
const RECONNECT_BASE_MS = 1000;
const RECONNECT_MAX_MS = 10000;

const THEMES = {
  'Spotify Dark': {
    background: '#121212', foreground: '#FFFFFF', cursor: '#1ED760', cursorAccent: '#121212',
    black: '#121212', red: '#E61E32', green: '#1ED760', yellow: '#BD5839', blue: '#1078C0',
    magenta: '#B85860', cyan: '#687A80', white: '#FFFFFF',
    brightBlack: '#1F1F1F', brightRed: '#E61E32', brightGreen: '#1ED760', brightYellow: '#BD5839',
    brightBlue: '#1078C0', brightMagenta: '#B85860', brightCyan: '#687A80', brightWhite: '#FFFFFF',
  },
  'Expedition 33': {
    background: '#0A0B14', foreground: '#E8E0D0', cursor: '#C9A96E', cursorAccent: '#0A0B14',
    black: '#1A1820', red: '#C97B8A', green: '#8BAF7A', yellow: '#C9A96E', blue: '#7A9BBF',
    magenta: '#B07AAF', cyan: '#7ABFB0', white: '#E8E0D0',
    brightBlack: '#4A4858', brightRed: '#D4899A', brightGreen: '#9BBF8A', brightYellow: '#D4B97E',
    brightBlue: '#8AABCF', brightMagenta: '#C08ABF', brightCyan: '#8ACFBF', brightWhite: '#F2EAE0',
  },
  Dracula: {
    background: '#282a36', foreground: '#f8f8f2', cursor: '#ff79c6', cursorAccent: '#282a36',
    black: '#21222c', red: '#ff5555', green: '#50fa7b', yellow: '#f1fa8c', blue: '#bd93f9',
    magenta: '#ff79c6', cyan: '#8be9fd', white: '#f8f8f2',
    brightBlack: '#6272a4', brightRed: '#ff6e6e', brightGreen: '#69ff94', brightYellow: '#ffffa5',
    brightBlue: '#d6acff', brightMagenta: '#ff92df', brightCyan: '#a4ffff', brightWhite: '#ffffff',
  },
  Nord: {
    background: '#2e3440', foreground: '#d8dee9', cursor: '#88c0d0', cursorAccent: '#2e3440',
    black: '#3b4252', red: '#bf616a', green: '#a3be8c', yellow: '#ebcb8b', blue: '#81a1c1',
    magenta: '#b48ead', cyan: '#88c0d0', white: '#e5e9f0',
    brightBlack: '#4c566a', brightRed: '#bf616a', brightGreen: '#a3be8c', brightYellow: '#ebcb8b',
    brightBlue: '#81a1c1', brightMagenta: '#b48ead', brightCyan: '#8fbcbb', brightWhite: '#eceff4',
  },
  'Solarized Dark': {
    background: '#002b36', foreground: '#839496', cursor: '#268bd2', cursorAccent: '#002b36',
    black: '#073642', red: '#dc322f', green: '#859900', yellow: '#b58900', blue: '#268bd2',
    magenta: '#d33682', cyan: '#2aa198', white: '#eee8d5',
    brightBlack: '#002b36', brightRed: '#cb4b16', brightGreen: '#586e75', brightYellow: '#657b83',
    brightBlue: '#839496', brightMagenta: '#6c71c4', brightCyan: '#93a1a1', brightWhite: '#fdf6e3',
  },
};

function loadSettings() {
  try { const r = localStorage.getItem('terminal-settings'); return r ? JSON.parse(r) : null; } catch { return null; }
}

function getThemeBackground() {
  const saved = loadSettings();
  const themeName = saved?.theme && THEMES[saved.theme] ? saved.theme : 'Spotify Dark';
  if (saved?.theme === 'Custom' && saved?.customBg) return saved.customBg;
  return THEMES[themeName].background;
}

function buildOptions() {
  const saved = loadSettings();
  const themeName = saved?.theme && THEMES[saved.theme] ? saved.theme : 'Spotify Dark';
  return {
    scrollback: 10000,
    scrollOnUserInput: true,
    rightClickSelectsWord: true,
    macOptionClickForcesSelection: true,
    cursorBlink: true,
    cursorStyle: 'underline',
    fontSize: saved?.fontSize ?? 14,
    fontFamily: saved?.fontFamily ?? 'JetBrains Mono, Fira Code, Courier Prime, monospace',
    letterSpacing: 0,
    lineHeight: 1.6,
    theme: { ...THEMES[themeName], background: getThemeBackground() },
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
        <div className="absolute top-2 right-3 z-10 flex items-center gap-1.5 px-2 py-0.5 rounded-pill bg-surface-container/90 border border-white/10 text-caption uppercase tracking-wider text-interactive-light/80 pointer-events-none">
          <span className="w-1.5 h-1.5 rounded-full bg-accent-orange animate-pulse" />
          Reconnecting…
        </div>
      )}
      {contextMenu && (
        <div
          role="menu"
          className="fixed z-50 w-44 overflow-hidden rounded-card border border-white/10 bg-[#181818] py-1 text-body-sm text-interactive-light shadow-overlay"
          style={{ left: contextMenu.x, top: contextMenu.y }}
          onPointerDown={(event) => event.stopPropagation()}
          onMouseDown={(event) => event.preventDefault()}
        >
          <button
            type="button"
            role="menuitem"
            className="block w-full px-3 py-2 text-left hover:bg-white/10 hover:text-white"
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
            className="block w-full px-3 py-2 text-left hover:bg-white/10 hover:text-white"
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
            className="block w-full px-3 py-2 text-left hover:bg-white/10 hover:text-white"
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
            className="block w-full px-3 py-2 text-left hover:bg-white/10 hover:text-white"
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
