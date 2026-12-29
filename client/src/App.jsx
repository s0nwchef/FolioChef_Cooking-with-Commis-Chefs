import { useEffect, useState, useCallback } from 'react';
import Sidebar from './components/Sidebar';
import TerminalPane from './components/Terminal';
import MobileKeyBar from './components/MobileKeyBar';
import NewTabDialog from './components/NewTabDialog';
import SettingsPanel from './components/SettingsPanel';
import WorkspacePanel from './components/WorkspacePanel';
import PromptComposer from './components/PromptComposer';
import Footer from './components/Footer';
import useStore from './store';

const SIDEBAR_COLLAPSED_KEY = 'sidebar-collapsed';

function readSidebarCollapsed() {
  try {
    return localStorage.getItem(SIDEBAR_COLLAPSED_KEY) === 'true';
  } catch {
    return false;
  }
}

const topBarButton =
  'flex items-center justify-center gap-1.5 h-8 px-2 sm:px-2.5 rounded-ui text-body-sm text-fg-muted hover:text-fg hover:bg-surface-hover transition-colors duration-150 shrink-0';

export default function App() {
  const { tabs, activeTabId, setTabs, setActiveTab, addTab, removeTab } = useStore();
  const [showNewTabDialog, setShowNewTabDialog] = useState(false);
  const [showSettings, setShowSettings] = useState(false);
  const [showWorkspace, setShowWorkspace] = useState(false);
  const [showComposer, setShowComposer] = useState(false);
  const [sidebarOpen, setSidebarOpen] = useState(false);
  const [sidebarCollapsed, setSidebarCollapsed] = useState(readSidebarCollapsed);
  const [termData, setTermData] = useState({});

  useEffect(() => {
    try { localStorage.removeItem('terminal-bg'); } catch { /* ignore */ }
  }, []);

  useEffect(() => {
    try { localStorage.setItem(SIDEBAR_COLLAPSED_KEY, String(sidebarCollapsed)); } catch { /* ignore */ }
  }, [sidebarCollapsed]);

  useEffect(() => {
    fetch('/api/tabs')
      .then(r => r.json())
      .then(data => {
        setTabs(data);
        if (data.length > 0) setActiveTab(data[0].id);
      })
      .catch(() => {});
  }, []);

  const handleTermReady = useCallback((id, term, fitAddon, sendInput) => {
    setTermData(prev => ({ ...prev, [id]: { term, fitAddon, sendInput } }));
  }, []);

  const handleNewTab = (name, command, cwd) => {
    setShowNewTabDialog(false);
    fetch('/api/tabs', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ name, command, cwd }),
    })
      .then(r => r.json())
      .then(tab => {
        addTab(tab);
        setActiveTab(tab.id);
      })
      .catch(() => {});
  };

  const handleCloseTab = useCallback(async (id) => {
    await fetch(`/api/tabs/${id}`, { method: 'DELETE' });
    removeTab(id);
    setTermData(prev => {
      const newData = { ...prev };
      delete newData[id];
      return newData;
    });
  }, [removeTab]);

  const handleRestartProcess = async () => {
    if (!activeTabId) return;
    await fetch(`/api/tabs/${activeTabId}/restart`, { method: 'POST' });
  };

  const handleClearHistory = async () => {
    if (!activeTabId) return;
    try {
      await fetch(`/api/history/${activeTabId}`, { method: 'DELETE' });
    } finally {
      const term = termData[activeTabId]?.term;
      if (term) {
        term.clear();
        term.focus();
      }
    }
  };

  const handleSelectTab = useCallback((id) => {
    setActiveTab(id);
    setSidebarOpen(false);
  }, [setActiveTab]);

  useEffect(() => {
    const onKeyDown = (e) => {
      if (e.key === 'Escape') {
        if (sidebarOpen) setSidebarOpen(false);
        else if (showSettings) setShowSettings(false);
        else if (showComposer) setShowComposer(false);
        return;
      }
      if (!e.altKey || e.ctrlKey || e.metaKey) return;
      const key = e.key.toLowerCase();
      if (key === 't') {
        e.preventDefault();
        setSidebarOpen(false);
        setShowNewTabDialog(true);
      } else if (key === 'w') {
        if (activeTabId) {
          e.preventDefault();
          handleCloseTab(activeTabId);
        }
      } else if (key === 'e') {
        e.preventDefault();
        setShowWorkspace(v => !v);
      } else if (key === 'p') {
        e.preventDefault();
        setShowComposer(v => !v);
      } else if (/^[1-9]$/.test(key)) {
        const tab = tabs[Number(key) - 1];
        if (tab) {
          e.preventDefault();
          handleSelectTab(tab.id);
        }
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [sidebarOpen, showSettings, showComposer, activeTabId, tabs, handleCloseTab, handleSelectTab]);

  const activeTab = tabs.find(t => t.id === activeTabId);
  const activeTermData = termData[activeTabId] || { term: null, fitAddon: null, sendInput: null };
  const toggleCls = (on) =>
    `${topBarButton} ${on ? 'bg-accent-soft text-accent hover:bg-accent-soft hover:text-accent' : ''}`;

  return (
    <>
      <Sidebar
        tabs={tabs}
        activeTabId={activeTabId}
        onSelectTab={handleSelectTab}
        onCloseTab={handleCloseTab}
        onNewTab={() => {
          setSidebarOpen(false);
          setShowNewTabDialog(true);
        }}
        mobileOpen={sidebarOpen}
        onCloseMobile={() => setSidebarOpen(false)}
        collapsed={sidebarCollapsed}
      />

      <main className="flex flex-col flex-1 h-full bg-canvas overflow-hidden min-w-0">
        <header className="flex items-center gap-1.5 sm:gap-2 h-11 px-2 sm:px-3 bg-surface border-b border-line shrink-0">
          <button
            type="button"
            onClick={() => setSidebarOpen(true)}
            aria-label="Open sidebar"
            className="md:hidden flex items-center justify-center w-8 h-8 rounded-ui text-fg-muted hover:text-fg hover:bg-surface-hover transition-colors duration-150 shrink-0"
          >
            <span className="material-symbols-outlined text-[20px]">menu</span>
          </button>
          <button
            type="button"
            onClick={() => setSidebarCollapsed(v => !v)}
            aria-label={sidebarCollapsed ? 'Show sidebar' : 'Hide sidebar'}
            aria-pressed={!sidebarCollapsed}
            className="hidden md:flex items-center justify-center w-8 h-8 rounded-ui text-fg-muted hover:text-fg hover:bg-surface-hover transition-colors duration-150 shrink-0"
          >
            <span className="material-symbols-outlined text-[20px]">
              {sidebarCollapsed ? 'menu' : 'menu_open'}
            </span>
          </button>

          <div className="flex items-center gap-2 min-w-0 flex-1">
            {activeTab ? (
              <>
                <span className="w-1.5 h-1.5 rounded-full bg-accent shrink-0" aria-hidden="true" />
                <span className="truncate text-body-sm text-fg">{activeTab.name}</span>
              </>
            ) : (
              <span className="truncate text-body-sm text-fg-muted">FolioChef</span>
            )}
          </div>

          <div className="flex items-center gap-1 shrink-0">
            <button
              type="button"
              onClick={() => setShowComposer(v => !v)}
              aria-label="Toggle prompt composer"
              aria-pressed={showComposer}
              title="Prompt Composer (Alt+P)"
              className={toggleCls(showComposer)}
            >
              <span className="material-symbols-outlined text-[18px]">
                {showComposer ? 'edit_note' : 'chat'}
              </span>
            </button>
            <button
              type="button"
              onClick={() => setShowWorkspace(v => !v)}
              aria-label="Toggle workspace panel"
              aria-pressed={showWorkspace}
              title="Workspace (Alt+E)"
              className={toggleCls(showWorkspace)}
            >
              <span className="material-symbols-outlined text-[18px]">folder_open</span>
            </button>
          </div>

          {activeTab && (
            <div className="flex items-center gap-1 shrink-0">
              <button
                type="button"
                onClick={handleRestartProcess}
                aria-label="Restart session"
                title="Restart"
                className={topBarButton}
              >
                <span className="material-symbols-outlined text-[18px]">restart_alt</span>
                <span className="hidden sm:inline">Restart</span>
              </button>
              <button
                type="button"
                onClick={handleClearHistory}
                aria-label="Clear terminal history"
                title="Clear"
                className={topBarButton}
              >
                <span className="material-symbols-outlined text-[18px]">delete_sweep</span>
                <span className="hidden sm:inline">Clear</span>
              </button>
              <button
                type="button"
                onClick={() => setShowSettings(v => !v)}
                aria-label="Terminal settings"
                title="Settings"
                aria-pressed={showSettings}
                className={`${topBarButton} ${showSettings ? 'bg-accent-soft text-accent hover:bg-accent-soft hover:text-accent' : ''}`}
              >
                <span className="material-symbols-outlined text-[18px]">settings</span>
                <span className="hidden sm:inline">Settings</span>
              </button>
            </div>
          )}
        </header>

        <div className="flex flex-1 min-h-0 overflow-hidden">
          <div className="flex-1 min-w-0 overflow-hidden relative bg-canvas">
            {tabs.map(tab => (
              <TerminalPane key={tab.id} tab={tab} isActive={tab.id === activeTabId} onReady={handleTermReady} />
            ))}
            {tabs.length === 0 && (
              <div className="flex h-full flex-col items-center justify-center gap-1.5 px-6 text-center">
                <p className="text-body text-fg-muted">No active sessions</p>
                <p className="text-body-sm text-fg-subtle">Create a session from the sidebar to start a terminal.</p>
              </div>
            )}
          </div>
          <WorkspacePanel
            open={showWorkspace}
            cwd={activeTab?.cwd || ''}
            onClose={() => setShowWorkspace(false)}
          />
        </div>

        <PromptComposer
          open={showComposer}
          onSend={activeTermData.sendInput}
          onClose={() => setShowComposer(false)}
        />

        {activeTab && <MobileKeyBar onSend={activeTermData.sendInput} />}

        <Footer tabsCount={tabs.length} />

        {showNewTabDialog && (
          <NewTabDialog onConfirm={handleNewTab} onCancel={() => setShowNewTabDialog(false)} />
        )}

        {showSettings && (
          <SettingsPanel
            term={activeTermData.term}
            fitAddon={activeTermData.fitAddon}
            onClose={() => setShowSettings(false)}
          />
        )}
      </main>
    </>
  );
}
