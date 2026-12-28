import { useState } from 'react';
import useStore from '../store';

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

      <div className="flex-1 overflow-y-auto py-2 px-2 space-y-0.5">
        {tabs.map(tab => {
          const isActive = tab.id === activeTabId;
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

              {editingId === tab.id ? (
                <input
                  autoFocus
                  value={editName}
                  onChange={e => setEditName(e.target.value)}
                  onBlur={() => commitEdit(tab.id)}
                  onKeyDown={e => {
                    if (e.key === 'Enter') commitEdit(tab.id);
                    if (e.key === 'Escape') setEditingId(null);
                  }}
                  onClick={e => e.stopPropagation()}
                  className="w-full min-w-0 bg-transparent border-b border-accent text-fg text-[14px] outline-none p-0"
                />
              ) : (
                <span
                  onDoubleClick={() => startEdit(tab)}
                  className="truncate flex-1"
                >
                  {tab.name}
                </span>
              )}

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
