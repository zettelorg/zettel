/**
 * The workspace in which the dialog that makes a space is asked for, by its id. The sidebar, the quick switcher and the
 * dialog for a new workspace ask for it, and the shell shows it (`app/shell/Shell.tsx`): so it stays when what asked for it
 * is gone, as a menu is.
 */
let asked: string | null = null;
const listeners = new Set<() => void>();

function set(now: string | null): void {
  asked = now;
  for (const listener of listeners) listener();
}

export const newSpace = {
  get: (): string | null => asked,
  subscribe: (listener: () => void): (() => void) => {
    listeners.add(listener);
    return () => {
      listeners.delete(listener);
    };
  },
  ask: (workspace: string) => set(workspace),
  close: () => set(null),
};
