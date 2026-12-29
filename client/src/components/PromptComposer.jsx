import { useEffect, useRef, useState } from 'react';

const QUICK_COMMANDS = ['omp', 'claude', 'codex', 'git status'];

const chipCls =
  'h-6 px-2 rounded-ui border border-line bg-surface-elevated text-caption font-mono text-fg-muted hover:text-fg hover:bg-surface-hover transition-colors shrink-0';

export default function PromptComposer({ open, onSend, onClose }) {
  const [text, setText] = useState('');
  const textareaRef = useRef(null);

  useEffect(() => {
    if (open) textareaRef.current?.focus();
  }, [open]);

  useEffect(() => {
    if (!open) return undefined;
    const onKeyDown = (e) => {
      if (e.key === 'Escape') onClose?.();
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [open, onClose]);

  if (!open) return null;

  const send = () => {
    if (!text.trim()) return;
    onSend?.(`${text}\r`);
    setText('');
    textareaRef.current?.focus();
  };

  const insertChip = (cmd) => {
    setText((prev) => {
      if (!prev) return cmd;
      if (prev.endsWith('\n') || prev.endsWith(' ')) return `${prev}${cmd}`;
      return `${prev} ${cmd}`;
    });
    textareaRef.current?.focus();
  };

  const onTextareaKeyDown = (e) => {
    if (e.key === 'Enter' && (e.ctrlKey || e.metaKey) && !e.nativeEvent.isComposing) {
      e.preventDefault();
      send();
    }
  };

  return (
    <div className="bg-surface border-t border-line p-2 shrink-0">
      <div className="flex items-center gap-1.5 mb-1.5">
        <div className="flex items-center gap-1 overflow-x-auto min-w-0 flex-1">
          {QUICK_COMMANDS.map((cmd) => (
            <button
              key={cmd}
              type="button"
              onClick={() => insertChip(cmd)}
              aria-label={`Insert ${cmd}`}
              className={chipCls}
            >
              {cmd}
            </button>
          ))}
        </div>
        <button
          type="button"
          onClick={onClose}
          aria-label="Close prompt composer"
          title="Close"
          className="flex items-center justify-center w-7 h-7 rounded-ui text-fg-muted hover:text-fg hover:bg-surface-hover transition-colors shrink-0"
        >
          <span className="material-symbols-outlined text-[18px] leading-none">close</span>
        </button>
      </div>

      <div className="flex items-end gap-1.5">
        <textarea
          ref={textareaRef}
          rows={2}
          value={text}
          onChange={(e) => setText(e.target.value)}
          onKeyDown={onTextareaKeyDown}
          aria-label="Prompt input"
          placeholder="Nhập lệnh… (Ctrl+Enter để gửi)"
          className="flex-1 min-w-0 resize-y min-h-[52px] max-h-32 bg-canvas border border-line focus:border-accent rounded-ui px-2.5 py-1.5 font-mono text-code text-fg placeholder:text-fg-subtle outline-none transition-colors"
        />
        <button
          type="button"
          onClick={send}
          disabled={!text.trim()}
          aria-label="Send prompt"
          className="flex items-center justify-center gap-1 h-8 px-2.5 rounded-ui bg-accent-soft text-accent hover:bg-surface-hover hover:text-fg text-body-sm font-medium transition-colors shrink-0 disabled:opacity-40 disabled:cursor-not-allowed disabled:hover:bg-accent-soft disabled:hover:text-accent"
        >
          <span className="material-symbols-outlined text-[16px] leading-none">send</span>
          <span className="hidden sm:inline">Send</span>
        </button>
      </div>
    </div>
  );
}
