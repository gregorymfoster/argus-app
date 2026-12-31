// An empty state: Greg's small glass art over one plain line and the next step (Greg, 2026-10-27).
// The art rises in once as the state appears; Reduce motion shows it still. Kept small and
// quiet so it never reads louder than the photos it stands in for.

import type { ReactNode } from 'react';
import { EMPTY_ART, type EmptyArt } from './emptyArt';

export function EmptyState({ art, title, children, testId }: { art?: EmptyArt; title: ReactNode; children?: ReactNode; testId?: string }) {
  return (
    <div className="empty-state" data-testid={testId}>
      {art && <img className={`empty-art ${art}`} src={EMPTY_ART[art]} alt="" draggable={false} />}
      <div className="empty-title">{title}</div>
      {children && <div className="empty-body">{children}</div>}
    </div>
  );
}

/** At toast size, one glass rim and one highlight leave room for the check. */
export function SavedTray() {
  return (
    <svg className="saved-tray" width="32" height="32" aria-hidden="true" viewBox="0 0 32 32" fill="none" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
      <path stroke="var(--pick)" d="M6 17V6a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2v10M3 16h7l2 3h5l2-3h8v4M3 16v9a2 2 0 0 0 2 2h10" />
      <path stroke="var(--accent-hover)" d="M6 12V6a2 2 0 0 1 2-2h4" />
      <path className="tray-check" stroke="var(--text)" strokeWidth="2.6" pathLength="1" d="m19 25 3 3 7-8" />
    </svg>
  );
}
