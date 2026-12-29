import { useEffect, useRef, useState } from 'react';

const iconBtn =
  'flex items-center justify-center w-7 h-7 rounded-ui text-fg-muted hover:text-fg hover:bg-surface-hover transition-colors shrink-0';

const rowCls =
  'w-full flex items-center gap-2 px-2 py-1.5 rounded-ui text-body-sm text-fg-muted hover:text-fg hover:bg-surface-hover transition-colors text-left';

const tabBtn = 'h-7 px-2.5 rounded-ui text-body-sm transition-colors';

function formatSize(bytes) {
  if (typeof bytes !== 'number' || !Number.isFinite(bytes)) return '';
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

function WorkspacePanelContent({ cwd, onClose }) {
  const [tab, setTab] = useState('files');
  const [currentPath, setCurrentPath] = useState(cwd || '');
  const [listState, setListState] = useState({ loading: true, error: null, data: null });
  const [listTick, setListTick] = useState(0);
  const [selectedEntry, setSelectedEntry] = useState(null);
  const [fileState, setFileState] = useState({ loading: false, error: null, data: null });
  const [gitState, setGitState] = useState({ loading: true, error: null, data: null });
  const [gitTick, setGitTick] = useState(0);
  const [copied, setCopied] = useState(false);
  const copyTimer = useRef(null);

  useEffect(() => {
    const onKeyDown = (e) => {
      if (e.key === 'Escape') onClose?.();
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [onClose]);

  useEffect(() => () => {
    if (copyTimer.current) clearTimeout(copyTimer.current);
  }, []);

  useEffect(() => {
    if (tab !== 'files') return undefined;
    let active = true;
    fetch(`/api/fs/list?path=${encodeURIComponent(currentPath)}`)
      .then((res) => {
        if (!res.ok) throw new Error(`HTTP ${res.status}`);
        return res.json();
      })
      .then((data) => {
        if (active) setListState({ loading: false, error: null, data });
      })
      .catch((err) => {
        if (active) setListState({ loading: false, error: err?.message || 'Request failed', data: null });
      });
    return () => {
      active = false;
    };
  }, [tab, currentPath, listTick]);

  useEffect(() => {
    if (tab !== 'git') return undefined;
    let active = true;
    fetch(`/api/git/status?cwd=${encodeURIComponent(cwd || '')}`)
      .then((res) => {
        if (!res.ok) throw new Error(`HTTP ${res.status}`);
        return res.json();
      })
      .then((data) => {
        if (active) setGitState({ loading: false, error: null, data });
      })
      .catch((err) => {
        if (active) setGitState({ loading: false, error: err?.message || 'Request failed', data: null });
      });
    return () => {
      active = false;
    };
  }, [tab, cwd, gitTick]);

  const navigate = (path) => {
    setSelectedEntry(null);
    setFileState({ loading: false, error: null, data: null });
    setCopied(false);
    setListState((prev) => ({ ...prev, loading: true, error: null }));
    setCurrentPath(path);
  };

  const openFile = async (entry) => {
    setSelectedEntry(entry);
    setCopied(false);
    setFileState({ loading: true, error: null, data: null });
    try {
      const res = await fetch(`/api/fs/read?path=${encodeURIComponent(entry.path)}`);
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      const data = await res.json();
      setFileState({ loading: false, error: null, data });
    } catch (err) {
      setFileState({ loading: false, error: err?.message || 'Request failed', data: null });
    }
  };

  const refresh = () => {
    if (tab === 'files') {
      if (selectedEntry) {
        openFile(selectedEntry);
      } else {
        setListState((prev) => ({ ...prev, loading: true, error: null }));
        setListTick((t) => t + 1);
      }
    } else {
      setGitState((prev) => ({ ...prev, loading: true, error: null }));
      setGitTick((t) => t + 1);
    }
  };

  const copyPath = async (path) => {
    try {
      await navigator.clipboard.writeText(path);
      setCopied(true);
      if (copyTimer.current) clearTimeout(copyTimer.current);
      copyTimer.current = setTimeout(() => setCopied(false), 1500);
    } catch {
      setCopied(false);
    }
  };

  const closeFile = () => {
    setSelectedEntry(null);
    setFileState({ loading: false, error: null, data: null });
    setCopied(false);
  };

  const renderFileView = () => {
    const { loading, error, data } = fileState;
    const filePath = data?.path || selectedEntry.path;
    return (
      <div className="flex flex-col min-h-0 flex-1">
        <div className="flex items-center gap-1 px-2 py-1.5 border-b border-line shrink-0">
          <button type="button" onClick={closeFile} aria-label="Back to files" title="Back" className={iconBtn}>
            <span className="material-symbols-outlined text-[18px] leading-none">arrow_back</span>
          </button>
          <span className="text-caption font-mono text-fg-muted truncate flex-1" title={filePath}>
            {filePath}
          </span>
          <button
            type="button"
            onClick={() => copyPath(filePath)}
            aria-label="Copy path"
            title="Copy path"
            className={iconBtn}
          >
            <span className="material-symbols-outlined text-[18px] leading-none">
              {copied ? 'check' : 'content_copy'}
            </span>
          </button>
        </div>
        {copied && (
          <span className="sr-only" role="status">
            Đã sao chép đường dẫn
          </span>
        )}
        <div className="flex-1 min-h-0 overflow-auto p-3">
          {loading && <p className="text-body-sm text-fg-muted">Đang tải…</p>}
          {!loading && error && <p className="text-body-sm text-fg-muted">Không lấy được nội dung tệp.</p>}
          {!loading && !error && data && (
            data.binary ? (
              <div className="space-y-1">
                <p className="text-body-sm text-fg-muted">Tệp nhị phân</p>
                <p className="text-caption text-fg-subtle font-mono tabular-nums">{formatSize(data.size)}</p>
              </div>
            ) : (
              <div className="space-y-1.5">
                {data.truncated && (
                  <span className="inline-block text-caption text-fg-subtle border border-line rounded-ui px-1.5 py-0.5">
                    Truncated (256 KB)
                  </span>
                )}
                <pre className="font-mono text-code text-fg whitespace-pre">{data.content}</pre>
              </div>
            )
          )}
        </div>
      </div>
    );
  };

  const renderFiles = () => {
    if (selectedEntry) return renderFileView();
    const entries = listState.data?.entries || [];
    return (
      <div className="flex flex-col min-h-0 flex-1">
        <div className="px-3 py-1.5 border-b border-line shrink-0">
          <p className="text-caption font-mono text-fg-subtle truncate" title={currentPath || '~'}>
            {currentPath || '~'}
          </p>
        </div>
        <div className="flex-1 min-h-0 overflow-y-auto p-1.5 space-y-0.5">
          {listState.loading && <p className="px-2 py-3 text-body-sm text-fg-muted">Đang tải…</p>}
          {!listState.loading && listState.error && (
            <p className="px-2 py-3 text-body-sm text-fg-muted">Không lấy được danh sách tệp.</p>
          )}
          {!listState.loading && !listState.error && listState.data && (
            <>
              {listState.data.parent && (
                <button
                  type="button"
                  onClick={() => navigate(listState.data.parent)}
                  aria-label="Go to parent directory"
                  className={rowCls}
                >
                  <span className="material-symbols-outlined text-[18px] leading-none text-fg-muted shrink-0">
                    arrow_upward
                  </span>
                  <span className="truncate">..</span>
                </button>
              )}
              {entries.length === 0 && (
                <p className="px-2 py-3 text-body-sm text-fg-subtle">Không có dữ liệu</p>
              )}
              {entries.map((entry) => (
                <button
                  key={entry.path}
                  type="button"
                  onClick={() => (entry.isDir ? navigate(entry.path) : openFile(entry))}
                  className={rowCls}
                >
                  <span className="material-symbols-outlined text-[18px] leading-none text-fg-muted shrink-0">
                    {entry.isDir ? 'folder' : 'description'}
                  </span>
                  <span className="truncate flex-1">{entry.name}</span>
                  {!entry.isDir && (
                    <span className="text-caption text-fg-subtle tabular-nums shrink-0">
                      {formatSize(entry.size)}
                    </span>
                  )}
                </button>
              ))}
            </>
          )}
        </div>
      </div>
    );
  };

  const renderGit = () => {
    const { loading, error, data } = gitState;
    if (loading) return <p className="px-3 py-3 text-body-sm text-fg-muted">Đang tải…</p>;
    if (error) return <p className="px-3 py-3 text-body-sm text-fg-muted">Không lấy được trạng thái git.</p>;
    if (!data) return null;
    if (!data.isRepo) return <p className="px-3 py-3 text-body-sm text-fg-muted">Not a git repository</p>;
    const changes = data.changes || [];
    return (
      <div className="flex-1 min-h-0 overflow-y-auto p-2 space-y-1.5">
        <div className="flex items-center gap-1.5 px-1 py-1 text-body-sm text-fg">
          <span className="material-symbols-outlined text-[16px] leading-none text-accent shrink-0">branch</span>
          <span className="font-mono truncate">{data.branch || '—'}</span>
        </div>
        {changes.length === 0 ? (
          <p className="px-1 py-2 text-body-sm text-fg-subtle">Không có dữ liệu</p>
        ) : (
          <ul className="space-y-0.5">
            {changes.map((c, i) => (
              <li
                key={`${c.code}-${c.path}-${i}`}
                className="flex items-center gap-2 px-1 py-1 rounded-ui hover:bg-surface-hover/60"
              >
                <span className="font-mono text-caption text-accent bg-accent-soft rounded-ui px-1.5 py-0.5 shrink-0">
                  {c.code}
                </span>
                <span className="font-mono text-caption text-fg-muted truncate" title={c.path}>
                  {c.path}
                </span>
              </li>
            ))}
          </ul>
        )}
      </div>
    );
  };

  return (
    <div className="flex flex-col h-full min-h-0 bg-surface">
      <div className="h-11 px-2 border-b border-line flex items-center gap-1 shrink-0">
        <div className="flex items-center gap-0.5">
          <button
            type="button"
            onClick={() => setTab('files')}
            aria-pressed={tab === 'files'}
            className={`${tabBtn} ${
              tab === 'files' ? 'bg-accent-soft text-accent' : 'text-fg-muted hover:text-fg hover:bg-surface-hover'
            }`}
          >
            Files
          </button>
          <button
            type="button"
            onClick={() => setTab('git')}
            aria-pressed={tab === 'git'}
            className={`${tabBtn} ${
              tab === 'git' ? 'bg-accent-soft text-accent' : 'text-fg-muted hover:text-fg hover:bg-surface-hover'
            }`}
          >
            Git
          </button>
        </div>
        <div className="ml-auto flex items-center gap-0.5">
          <button type="button" onClick={refresh} aria-label="Refresh" title="Refresh" className={iconBtn}>
            <span className="material-symbols-outlined text-[18px] leading-none">refresh</span>
          </button>
          <button type="button" onClick={onClose} aria-label="Close workspace panel" title="Close" className={iconBtn}>
            <span className="material-symbols-outlined text-[18px] leading-none">close</span>
          </button>
        </div>
      </div>
      {tab === 'files' ? renderFiles() : renderGit()}
    </div>
  );
}

export default function WorkspacePanel({ open, cwd, onClose }) {
  if (!open) return null;
  return (
    <div className="fixed inset-0 z-50 md:static md:inset-auto md:z-auto md:flex md:shrink-0">
      <button
        type="button"
        aria-label="Close workspace panel"
        onClick={onClose}
        className="absolute inset-0 bg-black/60 backdrop-blur-[2px] md:hidden"
      />
      <aside
        aria-label="Workspace panel"
        className="absolute inset-y-0 right-0 flex flex-col w-[300px] max-w-[85vw] bg-surface border-l border-line shadow-xl animate-panel-in md:static md:inset-auto md:max-w-none md:shadow-none md:animate-none md:h-full md:min-h-0 md:w-[300px] md:shrink-0"
      >
        <WorkspacePanelContent key={cwd || ''} cwd={cwd} onClose={onClose} />
      </aside>
    </div>
  );
}
