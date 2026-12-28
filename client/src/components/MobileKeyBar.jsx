import { useEffect, useState } from 'react';

const KEYS = [
  { id: 'esc', label: 'Esc', seq: '\x1b' },
  { id: 'tab', label: 'Tab', seq: '\t' },
  { id: 'ctrl', label: 'Ctrl', modifier: true },
  { id: 'up', label: '↑', seq: '\x1b[A' },
  { id: 'down', label: '↓', seq: '\x1b[B' },
  { id: 'left', label: '←', seq: '\x1b[D' },
  { id: 'right', label: '→', seq: '\x1b[C' },
  { id: 'enter', label: 'Enter', seq: '\r' },
  { id: 'y', label: 'y', seq: 'y', letter: 'y' },
  { id: 'n', label: 'n', seq: 'n', letter: 'n' },
];

function ctrlByte(letter) {
  return String.fromCharCode(letter.toUpperCase().charCodeAt(0) & 0x1f);
}

export default function MobileKeyBar({ onSend }) {
  const [ctrlOn, setCtrlOn] = useState(false);

  // While Ctrl is sticky, typing a letter (c/d/l/z, etc.) sends its control byte.
  useEffect(() => {
    if (!ctrlOn) return;
    const onKeyDown = (e) => {
      if (e.ctrlKey || e.metaKey || e.altKey) return;
      const k = e.key;
      if (typeof k === 'string' && /^[a-zA-Z]$/.test(k)) {
        e.preventDefault();
        e.stopPropagation();
        onSend?.(ctrlByte(k));
        setCtrlOn(false);
      }
    };
    window.addEventListener('keydown', onKeyDown, true);
    return () => window.removeEventListener('keydown', onKeyDown, true);
  }, [ctrlOn, onSend]);

  const handleKey = (key) => {
    if (key.modifier) {
      setCtrlOn(v => !v);
      return;
    }
    if (ctrlOn) {
      onSend?.(key.letter ? ctrlByte(key.letter) : key.seq);
      setCtrlOn(false);
      return;
    }
    onSend?.(key.seq);
  };

  return (
    <div className="md:hidden flex items-center gap-1 px-2 py-1.5 bg-surface-container/60 border-t border-white/10 shrink-0 overflow-x-auto select-none">
      {KEYS.map(key => {
        const active = key.modifier && ctrlOn;
        return (
          <button
            key={key.id}
            type="button"
            aria-pressed={key.modifier ? ctrlOn : undefined}
            onMouseDown={e => e.preventDefault()}
            onClick={() => handleKey(key)}
            className={`flex-1 h-9 px-1 rounded-subtle border font-mono text-caption whitespace-nowrap touch-manipulation transition-colors duration-150 active:bg-spotify-green/20 active:text-spotify-green ${
              active
                ? 'bg-spotify-green/20 border-spotify-green/50 text-spotify-green'
                : 'bg-surface-container border-white/10 text-interactive-light hover:text-neutral-white'
            }`}
          >
            {key.label}
          </button>
        );
      })}
    </div>
  );
}
