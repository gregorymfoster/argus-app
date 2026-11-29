// "When heavy AI runs" (Settings › AI and Compute; Greg, 2026-11-29): one question with three
// answers in place of five switches whose notes referred to each other. Pure: each answer is
// a patch to the engine's queue settings (engine/src/jobs/policy.rs `held_kinds`), and the
// answer shown is read back from them, so Advanced and this choice can never disagree.

export type When = 'work' | 'away' | 'overnight';

/** The queue settings this choice reads and writes. */
export interface WhenSettings {
  compute: 'gentle' | 'balanced' | 'full';
  /** false: model work runs while the person works. Absent means true (the engine's default). */
  idle_only?: boolean;
  /** Minutes idle before the Mac goes to Full; 0 = never. */
  idle_boost_min: number;
  overnight: boolean;
}

/** Which answer the settings amount to. */
export function whenOf(q: WhenSettings): When {
  if (q.idle_only === false) return 'work';
  return q.idle_boost_min > 0 ? 'away' : 'overnight';
}

/** The settings an answer sets; what it leaves alone stays as Advanced has it. */
export function setWhen(when: When, q: WhenSettings): Partial<WhenSettings> {
  if (when === 'work') return { idle_only: false };
  // Big batches wait for overnight under both other answers, so overnight goes on with them.
  if (when === 'away') return { idle_only: true, idle_boost_min: q.idle_boost_min > 0 ? q.idle_boost_min : 10, overnight: true };
  return { idle_only: true, idle_boost_min: 0, overnight: true };
}

const LEVEL = { gentle: 'Gentle', balanced: 'Balanced', full: 'Full' } as const;

export const WHEN: { id: When; title: (q: WhenSettings) => string; note: (q: WhenSettings, hours: string) => string }[] = [
  {
    id: 'work',
    title: (q) => (q.compute === 'gentle' ? 'While I work, gently' : 'While I work'),
    note: (q) => `Culls and Suggestions run in the background at the ${LEVEL[q.compute]} level${q.compute === 'gentle' ? ' and back off when you are busy' : ''}.`,
  },
  {
    id: 'away',
    title: () => 'When I step away',
    note: (q, hours) => `A few photos' Suggestions run at Full once the Mac is idle for ${q.idle_boost_min > 0 ? q.idle_boost_min : 10} min and plugged in. Culls and big batches wait for ${hours}.`,
  },
  {
    id: 'overnight',
    title: () => 'Overnight only',
    note: (_q, hours) => `Everything heavy waits for ${hours}, plugged in.`,
  },
];
