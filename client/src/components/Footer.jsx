import { useEffect, useState } from 'react';

const POLL_MS = 10000;

function getPort(entry) {
  if (typeof entry === 'number') return entry;
  if (entry && typeof entry === 'object') return entry.port;
  return null;
}

export default function Footer({ tabsCount = 0 }) {
  const [info, setInfo] = useState(null);

  useEffect(() => {
    let active = true;
    const load = () => {
      fetch('/api/system/info')
        .then((res) => {
          if (!res.ok) throw new Error(`HTTP ${res.status}`);
          return res.json();
        })
        .then((data) => {
          if (active) setInfo(data);
        })
        .catch(() => {
          /* graceful: keep last known info when API is unavailable */
        });
    };
    load();
    const id = setInterval(load, POLL_MS);
    return () => {
      active = false;
      clearInterval(id);
    };
  }, []);

  const hasMem =
    info &&
    typeof info.memUsedMb === 'number' &&
    Number.isFinite(info.memUsedMb) &&
    typeof info.memTotalMb === 'number' &&
    Number.isFinite(info.memTotalMb);

  const ports = (Array.isArray(info?.listeningPorts) ? info.listeningPorts : [])
    .map(getPort)
    .filter((p) => typeof p === 'number' && Number.isFinite(p) && p > 0);
  const hostname = window.location.hostname;

  return (
    <footer className="hidden md:flex items-center justify-between h-7 px-4 bg-surface border-t border-line text-[12px] text-fg-subtle shrink-0">
      <div className="flex items-center gap-3 min-w-0">
        <span className="text-fg-muted shrink-0">FolioChef</span>
        {hasMem && (
          <span className="tabular-nums shrink-0">
            RAM {Math.round(info.memUsedMb)}/{Math.round(info.memTotalMb)} MB
          </span>
        )}
      </div>
      <div className="flex items-center gap-3 min-w-0">
        {ports.length > 0 && (
          <div className="flex items-center gap-1 overflow-x-auto min-w-0">
            {ports.map((port) => (
              <a
                key={port}
                href={`http://${hostname}:${port}`}
                target="_blank"
                rel="noopener noreferrer"
                aria-label={`Open port ${port} in new tab`}
                className="px-1.5 py-0.5 rounded-ui bg-accent-soft text-accent font-mono text-caption hover:bg-surface-hover hover:text-fg transition-colors shrink-0"
              >
                :{port}
              </a>
            ))}
          </div>
        )}
        <span className="tabular-nums shrink-0">
          {tabsCount} active session{tabsCount === 1 ? '' : 's'}
        </span>
      </div>
    </footer>
  );
}
