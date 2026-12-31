import { memo, useCallback, useEffect, useRef, useState } from 'react';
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

function copyTextToClipboard(text) {
  if (!text) return Promise.resolve(false);

  const fallbackCopy = () => {
    const previousActive = document.activeElement;
    const textarea = document.createElement('textarea');
    textarea.value = text;
    textarea.setAttribute('readonly', '');
    textarea.style.position = 'fixed';
    textarea.style.top = '0';
    textarea.style.left = '-9999px';
    textarea.style.opacity = '0';
    document.body.appendChild(textarea);
    textarea.focus();
    textarea.select();
    textarea.setSelectionRange(0, textarea.value.length);
    let copied;
    try {
      copied = document.execCommand('copy');
    } catch {
      copied = false;
    }
    document.body.removeChild(textarea);
    if (previousActive instanceof HTMLElement && previousActive.isConnected) {
      previousActive.focus({ preventScroll: true });
    }
    return copied;
  };

  if (window.isSecureContext && navigator.clipboard?.writeText) {
    return navigator.clipboard.writeText(text).then(() => true, () => fallbackCopy());
  }
  return Promise.resolve(fallbackCopy());
}

function formatPastePath(path) {
  if (!path) return '';
  const quoted = /\s/.test(path) ? `"${path}"` : path;
  return `${quoted} `;
}

async function uploadPastedImage(blob) {
  const res = await fetch('/api/paste-image', {
    method: 'POST',
    headers: { 'Content-Type': blob.type || 'image/png' },
    body: blob,
  });
  if (!res.ok) {
    throw new Error(`Image upload failed (${res.status})`);
  }
  const data = await res.json();
  if (!data?.path) {
    throw new Error('Image upload failed');
  }
  return formatPastePath(data.path);
}

function buildOptions() {
  const saved = loadSettings();
  const themeName = saved?.theme === 'Custom' ? DEFAULT_THEME_NAME : resolveThemeName(saved?.theme);
  return {
    scrollback: 10000,
    scrollOnUserInput: true,
    rightClickSelectsWord: false,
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

function TerminalPane({ tab, isActive, onReady }) {
  const containerRef = useRef(null);
  const wsRef = useRef(null);
  const termRef = useRef(null);
  const fitAddonRef = useRef(null);
  const readyCalled = useRef(false);
  const pasteClipboardRef = useRef(null);
  const [connState, setConnState] = useState('connecting');
  const [contextMenu, setContextMenu] = useState(null);
  const [pasteStatus, setPasteStatus] = useState(null);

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

    let disposed = false;
    let uploadErrorTimer = null;
    let pasteHintTimer = null;

    const copySelection = () => {
      const selection = term.getSelection();
      if (selection) copyTextToClipboard(selection);
    };

    const uploadImageAndPaste = (blob) => {
      if (uploadErrorTimer) {
        clearTimeout(uploadErrorTimer);
        uploadErrorTimer = null;
      }
      setPasteStatus({ kind: 'uploading', text: 'Uploading image…' });
      uploadPastedImage(blob)
        .then((formattedPath) => {
          if (disposed) return;
          setPasteStatus(null);
          term.paste(formattedPath);
          term.focus();
        })
        .catch(() => {
          if (disposed) return;
          setPasteStatus({ kind: 'error', text: 'Image upload failed' });
          uploadErrorTimer = setTimeout(() => {
            uploadErrorTimer = null;
            setPasteStatus(null);
          }, 3000);
        });
    };

    const pasteClipboard = async () => {
      const canReadClipboard = window.isSecureContext && (navigator.clipboard?.read || navigator.clipboard?.readText);
      if (!canReadClipboard) {
        if (pasteHintTimer) clearTimeout(pasteHintTimer);
        setPasteStatus({ kind: 'hint', text: 'Use Ctrl+V to paste on HTTP' });
        pasteHintTimer = setTimeout(() => {
          pasteHintTimer = null;
          setPasteStatus(null);
        }, 2500);
        return;
      }
      if (navigator.clipboard?.read) {
        try {
          const items = await navigator.clipboard.read();
          for (const item of items) {
            const imageType = item.types.find(t => t.startsWith('image/'));
            if (imageType) {
              const blob = await item.getType(imageType);
              uploadImageAndPaste(blob);
              return;
            }
          }
        } catch { /* permission denied or unsupported */ }
      }
      if (!navigator.clipboard?.readText) return;
      try {
        const text = await navigator.clipboard.readText();
        if (text) term.paste(text);
      } catch { /* ignore permission errors */ }
    };
    pasteClipboardRef.current = pasteClipboard;

    term.attachCustomKeyEventHandler((event) => {
      const key = event.key.toLowerCase();
      const isPasteKey = (event.ctrlKey || event.metaKey) && !event.altKey && (event.code === 'KeyV' || key === 'v');
      if (isPasteKey) return false;
      if (event.type !== 'keydown') return true;
      const isCopyKey = event.code === 'KeyC' || key === 'c';
      const hasSelection = term.hasSelection();
      if (event.ctrlKey && event.shiftKey && isCopyKey) {
        event.preventDefault();
        copySelection();
        return false;
      }
      if (event.metaKey && !event.ctrlKey && !event.altKey && isCopyKey && hasSelection) {
        event.preventDefault();
        copySelection();
        return false;
      }
      if (event.ctrlKey && !event.altKey && isCopyKey && hasSelection) {
        event.preventDefault();
        copySelection();
        return false;
      }
      return true;
    });

    const handlePaste = (event) => {
      if (disposed) return;
      const container = containerRef.current;
      if (!container || container.offsetParent === null) return;
      const parent = container.parentElement;
      if (parent && window.getComputedStyle(parent).display === 'none') return;
      const target = event.target;
      const isXtermHelper = target instanceof HTMLElement && target.classList.contains('xterm-helper-textarea');
      if (!isXtermHelper && target instanceof HTMLElement) {
        const tag = target.tagName;
        if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT' || target.isContentEditable) return;
      }
      const targetInContainer = target instanceof Node && container.contains(target);
      if (!targetInContainer && !container.contains(document.activeElement)) return;

      const clipboard = event.clipboardData;
      if (!clipboard) return;
      let imageFile = null;
      if (clipboard.items) {
        for (const item of clipboard.items) {
          if (item.kind === 'file' && item.type.startsWith('image/')) {
            imageFile = item.getAsFile();
            if (imageFile) break;
          }
        }
      }
      if (!imageFile && clipboard.files) {
        for (const file of clipboard.files) {
          if (file.type.startsWith('image/')) {
            imageFile = file;
            break;
          }
        }
      }
      if (imageFile) {
        event.preventDefault();
        event.stopPropagation();
        uploadImageAndPaste(imageFile);
        return;
      }
      const text = clipboard.getData('text/plain');
      if (text) {
        event.preventDefault();
        event.stopPropagation();
        term.paste(text);
      }
    };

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

    const container = containerRef.current;
    window.addEventListener('paste', handlePaste, true);
    const getLineHeightPx = () => {
      const row = container.querySelector('.xterm-rows > div');
      const measured = row?.getBoundingClientRect?.().height;
      if (measured && measured > 0) return measured;
      const fontSize = term.options.fontSize ?? 14;
      const lineHeight = term.options.lineHeight ?? 1.6;
      return fontSize * lineHeight || 20;
    };
    const getTouchCell = (clientX, clientY) => {
      const screenEl = container.querySelector('.xterm-screen') || container;
      const rect = screenEl.getBoundingClientRect();
      if (!rect || rect.width <= 0 || rect.height <= 0) {
        return {
          col: Math.max(1, Math.ceil(term.cols / 2)),
          row: Math.max(1, Math.ceil(term.rows / 2)),
        };
      }
      const col = Math.min(Math.max(Math.ceil(((clientX - rect.left) / rect.width) * term.cols), 1), term.cols);
      const row = Math.min(Math.max(Math.ceil(((clientY - rect.top) / rect.height) * term.rows), 1), term.rows);
      return { col, row };
    };

    let touchActive = false;
    let touchStartY = 0;
    let touchLastX = 0;
    let touchLastY = 0;
    let touchLastTime = 0;
    let touchVelocity = 0;
    let touchAccumulatedPx = 0;
    let touchDragging = false;
    let momentumFrame = null;

    const cancelMomentum = () => {
      if (momentumFrame !== null) {
        cancelAnimationFrame(momentumFrame);
        momentumFrame = null;
      }
    };

    const scrollByPixels = (px) => {
      const lineHeightPx = getLineHeightPx();
      touchAccumulatedPx += px;
      if (Math.abs(touchAccumulatedPx) < lineHeightPx) return { attempted: false, moved: false };
      const lines = Math.trunc(touchAccumulatedPx / lineHeightPx);
      touchAccumulatedPx -= lines * lineHeightPx;
      if (!lines) return { attempted: false, moved: false };
      if (term.buffer.active.type === 'alternate') {
        const count = Math.min(Math.abs(lines), 5);
        if (term.modes.mouseTrackingMode !== 'none') {
          const button = lines < 0 ? 64 : 65;
          const { col, row } = getTouchCell(touchLastX, touchLastY);
          sendInput(`\x1b[<${button};${col};${row}M`.repeat(count));
        } else {
          const seq = lines < 0
            ? (term.modes.applicationCursorKeysMode ? '\x1bOA' : '\x1b[A')
            : (term.modes.applicationCursorKeysMode ? '\x1bOB' : '\x1b[B');
          sendInput(seq.repeat(count));
        }
        return { attempted: true, moved: true };
      }
      const before = term.buffer.active.viewportY;
      term.scrollLines(lines);
      return { attempted: true, moved: term.buffer.active.viewportY !== before };
    };

    const handleTouchStart = (event) => {
      if (event.touches.length !== 1) {
        touchActive = false;
        touchDragging = false;
        return;
      }
      cancelMomentum();
      touchActive = true;
      touchStartY = event.touches[0].clientY;
      touchLastX = event.touches[0].clientX;
      touchLastY = touchStartY;
      touchLastTime = performance.now();
      touchVelocity = 0;
      touchAccumulatedPx = 0;
      touchDragging = false;
    };

    const handleTouchMove = (event) => {
      if (!touchActive) return;
      if (event.touches.length !== 1) {
        touchActive = false;
        touchDragging = false;
        return;
      }
      const currentX = event.touches[0].clientX;
      const currentY = event.touches[0].clientY;
      const now = performance.now();
      const deltaY = touchLastY - currentY;
      const dt = Math.max(now - touchLastTime, 1);
      if (Math.abs(touchStartY - currentY) > 4) touchDragging = true;
      event.preventDefault();
      touchVelocity = touchVelocity * 0.7 + (deltaY / dt) * 0.3;
      touchLastX = currentX;
      touchLastY = currentY;
      touchLastTime = now;
      if (deltaY) scrollByPixels(deltaY);
    };

    const handleTouchEnd = (event) => {
      if (!touchActive) return;
      const wasDragging = touchDragging;
      const pausedBeforeRelease = performance.now() - touchLastTime > 100;
      const releaseVelocity = pausedBeforeRelease ? 0 : touchVelocity;
      touchActive = false;
      touchDragging = false;
      if (!wasDragging || event.touches.length > 0) return;
      if (Math.abs(releaseVelocity) < 0.12) return;
      let velocity = releaseVelocity;
      let lastFrameTime = performance.now();
      const momentumStart = lastFrameTime;
      const step = (now) => {
        momentumFrame = null;
        const rawDt = Math.max(now - lastFrameTime, 1);
        const dt = Math.min(rawDt, 48);
        lastFrameTime = now;
        const elapsed = now - momentumStart;
        const { attempted, moved } = scrollByPixels(velocity * dt);
        velocity *= Math.exp(-rawDt / 180);
        if (elapsed > 1200 || Math.abs(velocity) < 0.12 || (attempted && !moved)) {
          touchAccumulatedPx = 0;
          return;
        }
        momentumFrame = requestAnimationFrame(step);
      };
      momentumFrame = requestAnimationFrame(step);
    };

    container.addEventListener('touchstart', handleTouchStart, { passive: false });
    container.addEventListener('touchmove', handleTouchMove, { passive: false });
    container.addEventListener('touchend', handleTouchEnd, { passive: false });
    container.addEventListener('touchcancel', handleTouchEnd, { passive: false });

    if (onReady && !readyCalled.current) {
      readyCalled.current = true;
      onReady(tab.id, term, fitAddon, sendInput);
    }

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

    let resizeFrame = null;
    const resizeObserver = new ResizeObserver(() => {
      if (resizeFrame !== null) return;
      resizeFrame = requestAnimationFrame(() => {
        resizeFrame = null;
        if (disposed) return;
        try {
          fitAddon.fit();
          const { cols, rows } = term;
          const ws = wsRef.current;
          if (ws && ws.readyState === WebSocket.OPEN) {
            ws.send(JSON.stringify({ type: 'resize', cols, rows }));
          }
        } catch { /* ignore resize errors */ }
      });
    });

    resizeObserver.observe(containerRef.current);

    return () => {
      disposed = true;
      cancelMomentum();
      if (resizeFrame !== null) {
        cancelAnimationFrame(resizeFrame);
        resizeFrame = null;
      }
      if (uploadErrorTimer) {
        clearTimeout(uploadErrorTimer);
        uploadErrorTimer = null;
      }
      if (pasteHintTimer) {
        clearTimeout(pasteHintTimer);
        pasteHintTimer = null;
      }
      window.removeEventListener('paste', handlePaste, true);
      pasteClipboardRef.current = null;
      container.removeEventListener('touchstart', handleTouchStart);
      container.removeEventListener('touchmove', handleTouchMove);
      container.removeEventListener('touchend', handleTouchEnd);
      container.removeEventListener('touchcancel', handleTouchEnd);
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
          selection: termRef.current?.getSelection() || '',
        });
      }}
    >
      <div ref={containerRef} className="terminal-container w-full h-full overflow-hidden" />
      {connState === 'reconnecting' && (
        <div className="absolute top-2 right-3 z-10 flex items-center gap-1.5 px-2 py-1 rounded-ui bg-surface-elevated/95 border border-line text-[12px] text-fg-muted pointer-events-none">
          <span className="w-1.5 h-1.5 rounded-full bg-danger animate-pulse" />
          Reconnecting…
        </div>
      )}
      {pasteStatus && (
        <div
          className={`absolute top-2 left-3 z-10 flex items-center gap-1.5 px-2 py-1 rounded-ui bg-surface-elevated/95 border text-[12px] pointer-events-none ${
            pasteStatus.kind === 'error' ? 'border-danger text-danger' : 'border-line text-fg-muted'
          }`}
        >
          {pasteStatus.kind === 'uploading' && <span className="w-1.5 h-1.5 rounded-full bg-accent animate-pulse" />}
          {pasteStatus.text}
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
            aria-disabled={!contextMenu.selection}
            className={`block w-full px-3 py-2 text-left transition-colors duration-150 ${
              contextMenu.selection ? 'hover:bg-surface-hover' : 'cursor-default text-fg-subtle'
            }`}
            onClick={() => {
              const term = termRef.current;
              const selection = term?.getSelection() || contextMenu.selection || '';
              if (selection) copyTextToClipboard(selection);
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
              pasteClipboardRef.current?.();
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

export default memo(TerminalPane);
