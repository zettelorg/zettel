import { onErase } from "@/lib/erasers";
import { holdLock, type PageLock } from "@/lib/page-lock";
import { randomUuid } from "@/lib/random-uuid";

/**
 * What this page of the browser is called in the names of its drafts. It holds a lock of that name for as long as it is there,
 * so every other tab can tell a draft that somebody is still writing from one whose tab is gone.
 */
let name: string | null = null;
const LOCK = "zettel-values:";

export function tabName(): string {
  if (name !== null) return name;
  name = randomUuid();
  const lock = holdLock(LOCK + name, "leave");
  onErase(() => {
    name = null;
    lock.release();
  });
  return name;
}

/** Settles once another tab is gone, at once where the browser has no locks to tell. */
export async function otherTab(tab: string): Promise<PageLock> {
  const lock = holdLock(LOCK + tab, "wait");
  await lock.given;
  return lock;
}
