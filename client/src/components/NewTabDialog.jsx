import { useEffect, useRef, useState } from 'react';

const inputCls =
  'bg-canvas border border-line focus:border-accent rounded-ui px-3 h-9 text-[14px] text-fg placeholder:text-fg-subtle outline-none focus:ring-2 focus:ring-accent-soft transition-colors';

const labelCls = 'text-[13px] text-fg-muted';

const PRESETS = [
  { name: 'Shell', command: '' },
  { name: 'omp', command: 'omp' },
  { name: 'claude', command: 'claude' },
  { name: 'codex', command: 'codex' },
  { name: 'opencode', command: 'opencode' },
];

export default function NewTabDialog({ onConfirm, onCancel }) {
  const [name, setName] = useState('Terminal');
  const [command, setCommand] = useState('');
  const [cwd, setCwd] = useState('');
  const dialogRef = useRef(null);
  const nameRef = useRef(null);
  const doneRef = useRef(false);

  const cancelOnce = () => {
    if (doneRef.current) return;
    doneRef.current = true;
    onCancel?.();
  };

  const dismiss = () => {
    cancelOnce();
    dialogRef.current?.close();
  };

  useEffect(() => {
    const d = dialogRef.current;
    if (!d) return;
    if (!d.open) d.showModal();
    nameRef.current?.focus();
    nameRef.current?.select();
  }, []);

  const handleSubmit = (e) => {
    e.preventDefault();
    doneRef.current = true;
    onConfirm(name.trim() || 'Terminal', command, cwd);
  };

  // Fallback light-dismiss for browsers without `closedby` support.
  const handleDialogClick = (e) => {
    const d = dialogRef.current;
    if (!d || e.target !== d) return;
    const r = d.getBoundingClientRect();
    const outside = e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom;
    if (outside) dismiss();
  };

  return (
    <dialog
      ref={dialogRef}
      closedby="any"
      onCancel={cancelOnce}
      onClose={cancelOnce}
      onClick={handleDialogClick}
      className="m-auto w-[min(420px,calc(100vw-2rem))] bg-surface-elevated text-fg border border-line-strong rounded-panel p-0 shadow-xl backdrop:bg-black/60"
      style={{ animation: 'dialogIn 160ms cubic-bezier(0.22, 1, 0.36, 1)' }}
    >
      <form onSubmit={handleSubmit} className="flex flex-col gap-4 p-6">
        <h2 className="text-[14px] font-semibold text-fg">New session</h2>

        <div className="flex flex-wrap gap-1.5" role="group" aria-label="Presets">
          {PRESETS.map(preset => {
            const active = name === preset.name && command === preset.command;
            return (
              <button
                key={preset.name}
                type="button"
                aria-pressed={active}
                onClick={() => {
                  setName(preset.name);
                  setCommand(preset.command);
                }}
                className={`h-8 px-3 rounded-ui border text-[13px] transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent-soft ${
                  active
                    ? 'bg-accent-soft border-accent text-accent'
                    : 'bg-canvas border-line text-fg-muted hover:text-fg hover:bg-surface-hover'
                }`}
              >
                {preset.name}
              </button>
            );
          })}
        </div>

        <div className="flex flex-col gap-1.5">
          <label htmlFor="new-tab-name" className={labelCls}>Name</label>
          <input
            id="new-tab-name"
            ref={nameRef}
            value={name}
            onChange={e => setName(e.target.value)}
            className={inputCls}
          />
        </div>

        <div className="flex flex-col gap-1.5">
          <label htmlFor="new-tab-command" className={labelCls}>Command</label>
          <input
            id="new-tab-command"
            value={command}
            onChange={e => setCommand(e.target.value)}
            className={inputCls}
            placeholder="Leave empty for default shell"
          />
        </div>

        <div className="flex flex-col gap-1.5">
          <label htmlFor="new-tab-cwd" className={labelCls}>Directory</label>
          <input
            id="new-tab-cwd"
            value={cwd}
            onChange={e => setCwd(e.target.value)}
            className={inputCls}
            placeholder="Leave empty for home folder"
          />
        </div>

        <div className="flex justify-end gap-2 mt-1">
          <button
            type="button"
            onClick={dismiss}
            className="text-fg-muted hover:text-fg px-3 h-9 rounded-ui text-[13px] transition-colors"
          >
            Cancel
          </button>
          <button
            type="submit"
            className="bg-accent hover:bg-accent-hover text-canvas font-medium px-4 h-9 rounded-ui text-[13px] transition-colors"
          >
            Create
          </button>
        </div>
      </form>
    </dialog>
  );
}
