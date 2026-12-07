// The one way to turn a failure into words for the person. The engine's errors reach the UI as
// "Error: <sentence>" (an Error) or as the bare sentence (a Tauri reply); either way the person
// sees the sentence.

/** The sentence a failure says, without JavaScript's "Error: " prefix. */
export function errorText(e: unknown): string {
  const s = e instanceof Error ? e.message : String(e);
  return s.replace(/^Error: /, '');
}

/** Whether the person stopped the task (the engine's ErrorKind::Stopped, which says "stopped", sometimes after a caller's "name: "). */
export const wasStopped = (e: unknown): boolean => /(^|: )stopped$/.test(errorText(e));
