/**
 * Whether the dialog that makes a space is asked for. The sidebar, the quick switcher and the dialog for a new workspace ask
 * for it, and the shell shows it (`app/shell/Shell.tsx`): so it stays when what asked for it is gone, as a menu is.
 */
let asked = false;
const listeners = new Set<() => void>();

function set(now: boolean): void {
  asked = now;
  for (const listener of listeners) listener();
}

export const newSpace = {
  get: (): boolean => asked,
  subscribe: (listener: () => void): (() => void) => {
    listeners.add(listener);
    return () => {
      listeners.delete(listener);
    };
  },
  ask: () => set(true),
  close: () => set(false),
};
