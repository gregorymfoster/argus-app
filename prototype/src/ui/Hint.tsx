// A first-run hint: one quiet line, in the next-step bar's look, that says what an AI feature
// does the first time someone meets it (2026-11-30, after a friend found the AI "a bit hard to
// figure out"). Each shows until it is closed or its action is taken, once per Mac, and
// Settings › AI and Compute › Show tips again brings them all back.

import { useState, type ReactNode } from 'react';
import { X } from 'lucide-react';

const PREFIX = 'argus-hint-';

/** Whether hint `id` still shows, and a way to put it away for good. */
export function useHint(id: string): [boolean, () => void] {
  const [shown, setShown] = useState(() => {
    try {
      return localStorage.getItem(PREFIX + id) !== '1';
    } catch {
      return true;
    }
  });
  const close = () => {
    setShown(false);
    try {
      localStorage.setItem(PREFIX + id, '1');
    } catch {
      /* fine: it shows again next time */
    }
  };
  return [shown, close];
}

/** Bring every hint back (Settings › AI and Compute). */
export function resetHints() {
  try {
    for (const k of Object.keys(localStorage)) if (k.startsWith(PREFIX)) localStorage.removeItem(k);
  } catch {
    /* no storage: they all show anyway */
  }
}

export function Hint({ icon, children, actions, onClose, testId }: { icon: ReactNode; children: ReactNode; actions?: ReactNode; onClose: () => void; testId?: string }) {
  return (
    <div className="ai-bar next-step hint" data-testid={testId}>
      {icon}
      <span>{children}</span>
      <span className="grow" />
      {actions}
      <button className="next-close" onClick={onClose} aria-label="Got it, hide this tip" title="Got it, hide this tip">
        <X size={12} />
      </button>
    </div>
  );
}
