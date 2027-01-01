import type { PageId } from "@/api/types";
import type { TextQuestion, TextState } from "@/features/search";

import { answerTo } from "./answer";
import type { NearRow, Row } from "./rows";
import type { Clock, NearSource } from "./view";

/** How long after the last key the server is asked what else means the same. */
export const NEAR_AFTER_MS = 600;

export interface NearInput {
  /** What the server is asked, or `null` when it is asked nothing. */
  question: TextQuestion | null;
  /** `undefined` where there is no server to ask. */
  state: TextState | undefined;
  /** The rows that are listed above. */
  rows: readonly Row[];
  /** The pages that left the workspace's tree while the list was open. */
  gone: ReadonlySet<PageId>;
  /** The row that is selected in the whole list. */
  selected: Row["key"] | null;
}

/**
 * Whoever has gone down to one of these pages keeps their place there while the server is asked
 * once more, as after every change of who may open what.
 * - `elsewhere`: no page here was selected;
 * - `away`: one was, and may come back. Until then no row is selected, and keys wait;
 * - `back`: it is in the list;
 * - `gone`: it is not. Keys that waited were meant for it, and for no other page.
 */
export type NearPlace =
  | { is: "elsewhere" }
  | { is: "away" | "gone"; key: null }
  | { is: "back"; key: Row["key"] };

export interface NearRows {
  rows: readonly NearRow[];
  /** The server has not read every page for this yet, so one may be missing. */
  building: boolean;
  place: NearPlace;
}

export const nothingNear: NearRows = { rows: [], building: false, place: { is: "elsewhere" } };

/**
 * The pages that mean what was typed and may have none of the words. They are the last rows of the
 * list, and are asked for when everything else is there and the typing has rested: so they move
 * nothing, and nothing that comes later moves them but what the person asks for. Enter never opens
 * one by itself.
 */
export class NearPages {
  readonly #clock: Clock;
  readonly #source: NearSource | null;
  readonly #onDue: () => void;
  /** The moment has passed since the last key. */
  #due = false;
  #stop: (() => void) | null = null;
  /** The pages that were listed last. */
  #listed: readonly NearRow[] = [];
  /** The one of them that is selected, or was when they were taken away. */
  #place: Row["key"] | null = null;

  constructor(clock: Clock, source: NearSource | null, onDue: () => void) {
    this.#clock = clock;
    this.#source = source;
    this.#onDue = onDue;
  }

  /** Calls `listener` when an answer is there, until the result is called. */
  subscribe(listener: () => void): () => void {
    return this.#source?.subscribe(listener) ?? (() => undefined);
  }

  /** Another question: what was near to the last one is gone with its first letter. */
  typed(): void {
    this.forget();
    if (this.#source === null) return;
    this.#stop = this.#clock.after(NEAR_AFTER_MS, () => {
      this.#due = true;
      this.#onDue();
    });
  }

  /** Nothing is asked any more. */
  forget(): void {
    this.#stop?.();
    this.#stop = null;
    this.#due = false;
    this.#listed = [];
    this.#place = null;
    this.#source?.ask(null);
  }

  /** What is near now. It asks for that as soon as it is time to. */
  now(input: NearInput): NearRows {
    const { selected, rows } = input;
    if (selected !== null) {
      this.#place = this.#listed.some(({ key }) => key === selected) ? selected : null;
    }
    const now = this.#found(input);
    this.#listed = now.rows;
    const key = this.#place;
    if (key === null) return { ...now, place: nothingNear.place };
    if ([...rows, ...now.rows].some((row) => row.key === key)) {
      return { ...now, place: { is: "back", key } };
    }
    if (now.place.is === "away") return now;
    this.#place = null;
    return { ...now, place: { is: "gone", key: null } };
  }

  /** The pages, or that they are `away`: asked for, and not here yet. */
  #found({ question, state, rows, gone }: NearInput): NearRows {
    if (this.#source === null || !this.#due || question === null || state === undefined)
      return nothingNear;
    const found = answerTo(question, state);
    // The server says with every answer whether it would look for them. It never does for exact words, and without a model.
    if (found?.meaning !== "not_asked") return nothingNear;
    this.#source.ask(question);
    const answer = this.#source.answer();
    if (answer?.question !== found.question) {
      return this.#source.waits()
        ? { ...nothingNear, place: { is: "away", key: null } }
        : nothingNear;
    }
    const listed = new Set<string>(rows.map(({ key }) => key));
    const hits = answer.hits.filter(({ id }) => !listed.has(id) && !gone.has(id));
    return {
      rows: hits.map((hit) => ({ kind: "near", group: "near", key: hit.id, hit })),
      building: answer.meaning === "building",
      place: nothingNear.place,
    };
  }
}
