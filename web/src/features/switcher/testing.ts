import type { PageId } from "@/api/types";
import { TitleSearch, type IndexPort, type TitleHit } from "@/lib/title-index";

/**
 * An index of titles for tests of the screen, in place of the worker and the compiled matcher,
 * which jsdom cannot run: it finds a title that contains the text, and marks where. How titles
 * are really matched and ordered is tested where the matcher is (`tooling/title-index.test.ts`).
 */
export function fakeTitleIndex(): TitleSearch<PageId> {
  return new TitleSearch<PageId>(() => new FakeWorker());
}

type Message = Parameters<IndexPort<PageId>["post"]>[0];
type Hear = Parameters<IndexPort<PageId>["listen"]>[0];

class FakeWorker implements IndexPort<PageId> {
  readonly #titles = new Map<PageId, string>();
  #hear: Hear = () => undefined;

  post(message: Message): void {
    // Like a worker, it answers later.
    queueMicrotask(() => {
      this.#handle(message);
    });
  }

  listen(on: Hear): void {
    this.#hear = on;
  }

  close(): void {
    this.#titles.clear();
  }

  #put(ids: readonly PageId[], names: readonly string[]): void {
    ids.forEach((id, at) => this.#titles.set(id, names[at] ?? ""));
  }

  #find(text: string): TitleHit<PageId>[] {
    const wanted = text.toLowerCase();
    return [...this.#titles].flatMap(([id, title]) => {
      const at = title.toLowerCase().indexOf(wanted);
      return at === -1 ? [] : [{ id, marks: [at, at + wanted.length] }];
    });
  }

  #handle(message: Message): void {
    switch (message.type) {
      case "replace":
        if (message.first) this.#titles.clear();
        this.#put(message.ids, message.titles);
        if (!message.more) this.#hear({ type: "loaded", titles: this.#titles.size });
        return;
      case "patch":
        for (const id of message.removed) this.#titles.delete(id);
        this.#put(message.changed.ids, message.changed.titles);
        return;
      case "personal":
        return;
      case "query":
        this.#hear({ type: "hits", number: message.number, hits: this.#find(message.text) });
        return;
    }
  }
}

/** An index in a browser that cannot run one. */
export function noTitleIndex(): TitleSearch<PageId> {
  return new TitleSearch<PageId>(() => {
    throw new Error("no workers here");
  });
}
