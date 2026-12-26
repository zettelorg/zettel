import type { PageId } from "@/api/types";
import { TitleSearch, type IndexPort, type TitleHit } from "@/lib/title-index";

/**
 * An index of titles for tests of the screen, in place of the worker and the compiled matcher,
 * which jsdom cannot run: it finds a title that contains the text, and marks where, and takes one
 * that has a single word of it for a guess. How titles are really matched and ordered is tested
 * where the matcher is (`tooling/title-index.test.ts`).
 */
export function fakeTitleIndex(): TitleSearch<PageId> {
  return new TitleSearch<PageId>(() => new FakeWorker(null));
}

/**
 * A matcher that is slow: while `hold()` stands, its answers wait, and `release()` sends them in
 * the order they were asked for.
 */
export function slowTitleIndex() {
  const gate: Gate = { closed: false, waiting: [] };
  return {
    open: () => new TitleSearch<PageId>(() => new FakeWorker(gate)),
    hold: () => {
      gate.closed = true;
    },
    release: () => {
      gate.closed = false;
      for (const answer of gate.waiting.splice(0)) answer();
    },
  };
}

interface Gate {
  closed: boolean;
  waiting: (() => void)[];
}

type Message = Parameters<IndexPort<PageId>["post"]>[0];
type Hear = Parameters<IndexPort<PageId>["listen"]>[0];

class FakeWorker implements IndexPort<PageId> {
  readonly #titles = new Map<PageId, string>();
  readonly #gate: Gate | null;
  #hear: Hear = () => undefined;

  constructor(gate: Gate | null) {
    this.#gate = gate;
  }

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

  /**
   * A title that contains the text has all of it. One that has only one of its words is a guess,
   * as the matcher says of a title in which a word is missing: those come last.
   */
  #find(text: string): TitleHit<PageId>[] {
    const wanted = text.toLowerCase();
    const words = wanted.split(/\s+/).filter((word) => word.length > 2);
    const sure: TitleHit<PageId>[] = [];
    const guesses: TitleHit<PageId>[] = [];
    for (const [id, title] of this.#titles) {
      const lower = title.toLowerCase();
      const at = lower.indexOf(wanted);
      const one = words.find((word) => lower.includes(word));
      if (at !== -1) {
        sure.push({ id, name: null, marks: [at, at + wanted.length], guessed: false });
      } else if (words.length > 1 && one !== undefined) {
        const from = lower.indexOf(one);
        guesses.push({ id, name: null, marks: [from, from + one.length], guessed: true });
      }
    }
    return [...sure, ...guesses];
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
      case "query": {
        const hits = this.#find(message.text);
        const answer = () => {
          this.#hear({ type: "hits", number: message.number, hits });
        };
        if (this.#gate?.closed === true) this.#gate.waiting.push(answer);
        else answer();
        return;
      }
    }
  }
}

/** An index in a browser that cannot run one. */
export function noTitleIndex(): TitleSearch<PageId> {
  return new TitleSearch<PageId>(() => {
    throw new Error("no workers here");
  });
}
