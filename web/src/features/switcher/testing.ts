import type { PageId } from "@/api/types";
import { TitleSearch, type IndexPort, type TitleHit } from "@/lib/title-index";

/**
 * An index of titles for tests of the screen, in place of the worker and the compiled matcher,
 * which jsdom cannot run: it finds a title that contains the text, and marks where. How titles
 * are really matched and ordered is tested where the matcher is (`tooling/title-index.test.ts`).
 */
export function fakeTitleIndex(): TitleSearch<PageId> {
  const titles = new Map<PageId, string>();
  let hear: Parameters<IndexPort<PageId>["listen"]>[0] = () => undefined;
  const put = (ids: readonly PageId[], names: readonly string[]) => {
    ids.forEach((id, at) => titles.set(id, names[at] ?? ""));
  };
  const find = (text: string): TitleHit<PageId>[] => {
    const wanted = text.toLowerCase();
    return [...titles].flatMap(([id, title]) => {
      const at = title.toLowerCase().indexOf(wanted);
      return at === -1 ? [] : [{ id, marks: [at, at + wanted.length] }];
    });
  };
  const port: IndexPort<PageId> = {
    post: (message) => {
      queueMicrotask(() => {
        switch (message.type) {
          case "replace":
            if (message.first) titles.clear();
            put(message.ids, message.titles);
            if (!message.more) hear({ type: "loaded", titles: titles.size });
            return;
          case "patch":
            for (const id of message.removed) titles.delete(id);
            put(message.changed.ids, message.changed.titles);
            return;
          case "personal":
            return;
          case "query":
            hear({ type: "hits", number: message.number, hits: find(message.text) });
            return;
        }
      });
    },
    listen: (on) => {
      hear = on;
    },
    close: () => undefined,
  };
  return new TitleSearch<PageId>(() => port);
}

/** An index in a browser that cannot run one. */
export function noTitleIndex(): TitleSearch<PageId> {
  return new TitleSearch<PageId>(() => {
    throw new Error("no workers here");
  });
}
