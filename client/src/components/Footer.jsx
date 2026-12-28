export default function Footer({ tabsCount = 0 }) {
  return (
    <footer className="hidden md:flex items-center justify-between h-7 px-4 bg-surface border-t border-line text-[12px] text-fg-subtle shrink-0">
      <span>FolioChef</span>
      <span className="tabular-nums">
        {tabsCount} active session{tabsCount === 1 ? '' : 's'}
      </span>
    </footer>
  );
}
