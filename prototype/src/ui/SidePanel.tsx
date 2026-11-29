import type { ReactNode } from 'react';

/**
 * The right-hand panel: Edit's sliders with Lightroom's tool strip down the edge, or the
 * Look's controls under its name. The Agent chat that used to share it was removed on
 * 2026-11-28 (Greg: "remove the agent chat feature"), so the panel holds only controls.
 */
export function SidePanel({ label, title, strip, children }: { label: string; title?: ReactNode; strip?: ReactNode; children: ReactNode }) {
  if (strip)
    return (
      <aside className="panel side-panel with-strip" aria-label={label}>
        <div className="side-col">{children}</div>
        {strip}
      </aside>
    );
  return (
    <aside className="panel side-panel" aria-label={label}>
      {title && <div className="panel-head">{title}</div>}
      <div className="side-body">{children}</div>
    </aside>
  );
}
