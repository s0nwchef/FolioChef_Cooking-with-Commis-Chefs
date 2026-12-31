import { memo, useEffect, useRef, useState } from 'react';

const QUICK_COMMANDS = ['omp', 'claude', 'codex', 'git status'];

const chipCls =
  'h-6 px-2 rounded-ui border border-line bg-surface-elevated text-caption font-mono text-fg-muted hover:text-fg hover:bg-surface-hover transition-colors shrink-0';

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

function PromptComposer({ open, onSend, onClose }) {
  const [text, setText] = useState('');
  const [uploadState, setUploadState] = useState(null);
  const textareaRef = useRef(null);
  const sendTimerRef = useRef(null);
  const uploadErrorTimerRef = useRef(null);
  const unmountedRef = useRef(false);

  useEffect(() => {
    unmountedRef.current = false;
    return () => {
      unmountedRef.current = true;
      if (sendTimerRef.current) {
        clearTimeout(sendTimerRef.current);
        sendTimerRef.current = null;
      }
      if (uploadErrorTimerRef.current) {
        clearTimeout(uploadErrorTimerRef.current);
        uploadErrorTimerRef.current = null;
      }
    };
  }, []);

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
    const payload = text;
    setText('');
    onSend?.(payload);
    if (sendTimerRef.current) clearTimeout(sendTimerRef.current);
    sendTimerRef.current = setTimeout(() => {
      sendTimerRef.current = null;
      onSend?.('\r');
    }, 40);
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

  const onTextareaPaste = (e) => {
    const clipboard = e.clipboardData;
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
    if (!imageFile) return;

    e.preventDefault();
    const textarea = textareaRef.current;
    const start = textarea?.selectionStart ?? text.length;
    const end = textarea?.selectionEnd ?? start;

    if (uploadErrorTimerRef.current) {
      clearTimeout(uploadErrorTimerRef.current);
      uploadErrorTimerRef.current = null;
    }
    setUploadState('uploading');

    uploadPastedImage(imageFile)
      .then((formattedPath) => {
        if (unmountedRef.current) return;
        setUploadState(null);
        setText((prev) => {
          const s = Math.min(start, prev.length);
          const t = Math.min(end, prev.length);
          return `${prev.slice(0, s)}${formattedPath}${prev.slice(t)}`;
        });
        requestAnimationFrame(() => {
          const node = textareaRef.current;
          if (!node) return;
          const pos = Math.min(start + formattedPath.length, node.value.length);
          node.focus();
          node.setSelectionRange(pos, pos);
        });
      })
      .catch(() => {
        if (unmountedRef.current) return;
        setUploadState('error');
        uploadErrorTimerRef.current = setTimeout(() => {
          uploadErrorTimerRef.current = null;
          setUploadState(null);
        }, 3000);
      });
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
          onPaste={onTextareaPaste}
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

      {uploadState && (
        <div
          role="status"
          className={`mt-1 text-caption ${uploadState === 'error' ? 'text-danger' : 'text-fg-muted'}`}
        >
          {uploadState === 'uploading' ? 'Uploading image…' : 'Image upload failed'}
        </div>
      )}
    </div>
  );
}

export default memo(PromptComposer);
