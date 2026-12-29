import { useEffect, useState } from 'react';
import useStore from '../store';

const PINNED_KEY = 'pinned-tabs';

function readPinned() {
  try {
    const raw = JSON.parse(localStorage.getItem(PINNED_KEY) || '[]');
    return Array.isArray(raw) ? raw : [];
  } catch {
    return [];
  }
}

function shortCwd(cwd) {
  const parts = cwd.split(/[\\/]+/).filter(Boolean);
  if (parts.length <= 1) return cwd;
  const tail = parts.slice(-2).join('/');
  return parts.length > 2 ? `.../${tail}` : tail;
}

export default function Sidebar({
  tabs,
  activeTabId,
  onSelectTab,
  onCloseTab,
  onNewTab,
  mobileOpen = false,
  onCloseMobile,
  collapsed = false,
}) {
  const { renameTab } = useStore();
  const [editingId, setEditingId] = useState(null);
  const [editName, setEditName] = useState('');
  const [query, setQuery] = useState('');
  const [pinned, setPinned] = useState(readPinned);

  useEffect(() => {
    try { localStorage.setItem(PINNED_KEY, JSON.stringify(pinned)); } catch { /* ignore */ }
  }, [pinned]);

  useEffect(() => {
    if (!mobileOpen) return;
    const onKeyDown = (e) => {
      if (e.key === 'Escape') onCloseMobile?.();
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [mobileOpen, onCloseMobile]);

  const togglePin = (id) => {
    setPinned(prev => (prev.includes(id) ? prev.filter(x => x !== id) : [...prev, id]));
  };

  const q = query.trim().toLowerCase();
  const visibleTabs = tabs
    .filter(tab => !q
      || (tab.name || '').toLowerCase().includes(q)
      || (tab.cwd || '').toLowerCase().includes(q))
    .sort((a, b) => Number(pinned.includes(b.id)) - Number(pinned.includes(a.id)));

  const startEdit = (tab) => {
    setEditingId(tab.id);
    setEditName(tab.name);
  };

  const commitEdit = async (id) => {
    const name = editName.trim();
    if (!name) {
      setEditingId(null);
      return;
    }
    await fetch(`/api/tabs/${id}`, {
      method: 'PATCH',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ name }),
    });
    renameTab(id, name);
    setEditingId(null);
  };

  const renderContent = (isMobile) => (
    <>
      <div className="h-11 px-4 border-b border-line flex items-center gap-2 shrink-0">
        <span className="material-symbols-outlined text-[20px] leading-none text-accent shrink-0">terminal</span>
        <span className="text-[14px] font-semibold text-fg truncate">FolioChef</span>
        <span className="ml-auto text-[13px] text-fg-muted tabular-nums">{tabs.length}</span>
        {isMobile && (
          <button
            type="button"
            onClick={onCloseMobile}
            aria-label="Close sessions"
            className="-mr-1 flex items-center justify-center w-7 h-7 rounded-ui text-fg-muted hover:text-fg hover:bg-surface-hover transition-colors shrink-0"
          >
            <span className="material-symbols-outlined text-[18px] leading-none">close</span>
          </button>
        )}
      </div>

      <div className="px-2 pt-2 shrink-0">
        <div className="relative">
          <span
            aria-hidden="true"
            className="material-symbols-outlined absolute left-2 top-1/2 -translate-y-1/2 text-[16px] leading-none text-fg-subtle pointer-events-none"
          >
            search
          </span>
          <input
            type="search"
            value={query}
            onChange={e => setQuery(e.target.value)}
            placeholder="Search sessions"
            aria-label="Search sessions"
            className="w-full h-8 pl-7 pr-2 bg-canvas border border-line focus:border-accent rounded-ui text-[13px] text-fg placeholder:text-fg-subtle outline-none focus:ring-2 focus:ring-accent-soft transition-colors"
          />
        </div>
      </div>

      <div className="flex-1 overflow-y-auto py-2 px-2 space-y-0.5">
        {visibleTabs.length === 0 && (
          <p className="px-2.5 py-3 text-[13px] text-fg-subtle">No matching sessions</p>
        )}
        {visibleTabs.map(tab => {
          const isActive = tab.id === activeTabId;
          const isPinned = pinned.includes(tab.id);
          return (
            <div
              key={tab.id}
              onClick={() => onSelectTab(tab.id)}
              className={`group relative flex items-center gap-2 rounded-ui px-2.5 py-2 text-[14px] cursor-pointer select-none transition-colors ${
                isActive
                  ? 'bg-surface-hover text-fg'
                  : 'text-fg-muted hover:text-fg hover:bg-surface-hover/60'
              }`}
            >
              {isActive && (
                <span
                  aria-hidden="true"
                  className="absolute left-0 top-1/2 -translate-y-1/2 w-0.5 h-4 rounded-ui bg-accent"
                />
              )}
              <span
                className={`material-symbols-outlined text-[18px] leading-none shrink-0 ${
                  isActive ? 'text-accent' : 'opacity-60'
                }`}
              >
                terminal
              </span>

              <div className="flex-1 min-w-0">
                {editingId === tab.id ? (
                  <input
                    autoFocus
                    value={editName}
                    onChange={e => setEditName(e.target.value)}
                    onBlur={() => commitEdit(tab.id)}
                    onKeyDown={e => {
                      if (e.key === 'Enter') commitEdit(tab.id);
                      if (e.key === 'Escape') {
                        e.stopPropagation();
                        setEditingId(null);
                      }
                    }}
                    onClick={e => e.stopPropagation()}
                    className="w-full min-w-0 bg-transparent border-b border-accent text-fg text-[14px] outline-none p-0"
                  />
                ) : (
                  <span
                    onDoubleClick={() => startEdit(tab)}
                    className="block truncate"
                  >
                    {tab.name}
                  </span>
                )}
                {tab.cwd && (
                  <span className="block text-[11px] text-fg-subtle truncate" title={tab.cwd}>
                    {shortCwd(tab.cwd)}
                  </span>
                )}
              </div>

              <button
                type="button"
                aria-label={isPinned ? `Unpin ${tab.name}` : `Pin ${tab.name}`}
                aria-pressed={isPinned}
                title={isPinned ? 'Unpin' : 'Pin'}
                onClick={e => { e.stopPropagation(); togglePin(tab.id); }}
                className={`flex items-center justify-center w-6 h-6 rounded-ui hover:text-accent focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent-soft transition-opacity shrink-0 ${
                  isPinned
                    ? 'text-accent opacity-100'
                    : 'text-fg-muted opacity-60 md:opacity-0 md:group-hover:opacity-100 md:focus-visible:opacity-100 focus-visible:opacity-100'
                }`}
              >
                <span
                  className="material-symbols-outlined text-[16px] leading-none"
                  style={{ fontVariationSettings: isPinned ? "'FILL' 1" : "'FILL' 0" }}
                >
                  push_pin
                </span>
              </button>

              <button
                type="button"
                aria-label={`Close ${tab.name}`}
                onClick={e => { e.stopPropagation(); onCloseTab(tab.id); }}
                className="flex items-center justify-center w-6 h-6 rounded-ui text-fg-muted hover:text-danger opacity-60 md:opacity-0 md:group-hover:opacity-100 md:focus-visible:opacity-100 focus-visible:opacity-100 transition-opacity shrink-0"
              >
                <span className="material-symbols-outlined text-[16px] leading-none">close</span>
              </button>
            </div>
          );
        })}
      </div>

      <div className="p-3 border-t border-line shrink-0">
        <button
          type="button"
          onClick={onNewTab}
          className="w-full h-9 flex items-center justify-center gap-1.5 rounded-ui bg-surface-elevated hover:bg-surface-hover border border-line text-fg text-[13px] font-medium transition-colors"
        >
          <span className="material-symbols-outlined text-[18px] leading-none">add</span>
          New session
        </button>
      </div>
    </>
  );

  return (
    <>
      <aside
        className={
          collapsed
            ? 'hidden'
            : 'hidden md:flex flex-col w-[240px] bg-surface border-r border-line shrink-0 relative z-10'
        }
      >
        {renderContent(false)}
      </aside>

      {mobileOpen && (
        <div className="fixed inset-0 z-50 md:hidden" role="dialog" aria-modal="true" aria-label="Sessions">
          <div
            className="absolute inset-0 bg-black/60 backdrop-blur-[2px]"
            onClick={onCloseMobile}
          />
          <aside
            className="absolute inset-y-0 left-0 flex flex-col w-[260px] max-w-[85vw] bg-surface border-r border-line shadow-xl"
            style={{ animation: 'drawerIn 180ms cubic-bezier(0.22, 1, 0.36, 1)' }}
          >
            {renderContent(true)}
          </aside>
        </div>
      )}
    </>
  );
}
