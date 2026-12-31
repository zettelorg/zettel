import { vi } from "vitest";

interface Asking {
  name: string;
  give: () => void;
}

/**
 * The locks of a browser, one holder of a name at a time, for all pages of a test. A lock is held
 * until the promise that its holder gave settles, or until its page dies.
 */
export function fakeLocks() {
  const holders = new Map<string, Asking>();
  let waiting: Asking[] = [];

  function letGo(asking: Asking): void {
    if (holders.get(asking.name) !== asking) return;
    holders.delete(asking.name);
    const next = waiting.find(({ name }) => name === asking.name);
    waiting = waiting.filter((one) => one !== next);
    next?.give();
  }

  const request = (
    name: string,
    { ifAvailable }: { ifAvailable: boolean },
    act: (lock: { name: string } | null) => Promise<void> | undefined,
  ): Promise<void> => {
    if (ifAvailable && holders.has(name)) return Promise.resolve(act(null));
    return new Promise((resolve, reject) => {
      const asking: Asking = {
        name,
        give: () => {
          holders.set(name, asking);
          Promise.resolve(act({ name }))
            .finally(() => letGo(asking))
            .then(resolve, reject);
        },
      };
      if (holders.has(name)) waiting.push(asking);
      else asking.give();
    });
  };
  const locks = {
    request,
    query: () => Promise.resolve({ held: [...holders.keys()].map((name) => ({ name })) }),
  };
  vi.stubGlobal("navigator", Object.assign(Object.create(navigator), { locks }));
  return {
    held: (): string[] => [...holders.keys()],
    /** Every page that holds one is gone, and has said nothing. */
    die: () => {
      for (const asking of holders.values()) letGo(asking);
    },
  };
}
