/** What is being fetched at this moment. */
const underWay = new Set<Promise<unknown>>();

/**
 * For code that is fetched when it is first shown, such as that of each screen:
 * `fetched(() => import("./shell"))` fetches it as `import()` does, and keeps in mind that it is
 * under way until it has arrived or failed.
 *
 * A test waits for that when it ends (`allFetched` in `src/test/setup.ts`). Code that arrives after
 * the page of its test is gone goes on and reaches for a window that is not there any more.
 */
export function fetched<Code>(fetch: () => Promise<Code>): () => Promise<Code> {
  return () => {
    const coming = fetch();
    underWay.add(coming);
    const over = () => {
      underWay.delete(coming);
    };
    void coming.then(over, over);
    return coming;
  };
}

/** Waits until nothing is under way any more, also not what the code that arrived has asked for. */
export async function allFetched(): Promise<void> {
  while (underWay.size > 0) await Promise.allSettled(underWay);
}
