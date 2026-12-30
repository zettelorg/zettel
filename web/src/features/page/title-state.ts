/**
 * The title of a page while somebody types it, as data: the states it can be in, what can happen
 * to it, and what a step asks to be done. The rules that lead from one state to the next are in
 * `title-draft.ts`.
 */

import type { UnsavedTitle } from "@/features/tree";

/** How long after the last key a title is sent. */
export const SAVE_AFTER_MS = 300;

/**
 * What a draft is as a title. The server composes every title (Unicode's NFC): without that here, an "é" that
 * was typed or pasted as an "e" and an accent would come back as what looks like somebody else's title.
 */
export const asTitle = (draft: string) => draft.trim().normalize("NFC");

export type TitleDraft =
  /** Nothing was typed: the field shows the server's title, also when somebody else changes it. */
  | { status: "idle" }
  /** `base` is the server's title that `draft` was typed over. */
  | {
      status: "editing";
      draft: string;
      base: string;
      /**
       * Somebody else's title that `draft` replaces when it is saved, and that the person may not
       * have seen: the server refused an earlier text for it, and they typed on.
       */
      over: string | null;
    }
  | {
      status: "saving";
      /** What the field holds, which may be newer than what was sent. */
      draft: string;
      /** The title that is on its way, as save number `id`. */
      sent: string;
      id: number;
      base: string;
      /** Somebody else's title that `sent` replaces for certain: it was there before it went. */
      over: string | null;
      /** Somebody else's title that arrived while `sent` was on its way. */
      theirs: string | null;
    }
  /** The last title sent was not saved (`why`), or nobody knows (`lost`). The text stays. */
  | { status: "failed"; draft: string; base: string; lost: boolean; why: string }
  /**
   * The server refused the title because `theirs` stands there, which this change did not know
   * of. The text stays, and nothing is sent until the person has said which of the two it is.
   */
  | { status: "taken"; draft: string; theirs: string };

export interface TitleState {
  title: TitleDraft;
  /** The title as the server has it, as far as this browser knows. */
  server: string;
  /** An input method is putting a character together. Nothing is sent until it is done. */
  composing: boolean;
  /**
   * When the draft is sent by itself, or `null` when nothing waits for the clock. An answer is not
   * waited for by this clock: every request gives up by itself when the server stays silent.
   */
  due: number | null;
  /** The screen with the field was left for another one. */
  left: boolean;
  /** How many titles were sent. Each save has its number, and an answer says which it is to. */
  sends: number;
  /**
   * Titles this change has sent that may still arrive at the server: their answer never came, or
   * a newer one overtook them. When one turns up it is this change's own, and nobody else's.
   */
  own: readonly string[];
  /** How many characters the last input was longer than a title may be, and was cut by. */
  cut: number;
}

/** The state of a title nobody has typed in. */
export function untouched(server: string): TitleState {
  return {
    title: { status: "idle" },
    server,
    composing: false,
    due: null,
    left: false,
    sends: 0,
    own: [],
    cut: 0,
  };
}

export type TitleEvent =
  /** The field's text changed. */
  | { type: "typed"; text: string; now: number }
  | { type: "composing"; on: boolean; now: number }
  /** The clock: `due` may have come. */
  | { type: "tick"; now: number }
  /** The field was left, or Enter was pressed, or the person asked to try again. */
  | { type: "flush" }
  /** The window is hidden, closed, reloaded or left: there may be no later. */
  | { type: "hide" }
  /** The screen with the field is left for another one, or the field is taken away. */
  | { type: "leave" }
  /** The screen with the field is shown again. */
  | { type: "join" }
  /** What was typed before and is not saved, as this browser has kept it. */
  | { type: "restored"; unsaved: UnsavedTitle }
  /** The server's title changed, as the tree tells it. */
  | { type: "server"; title: string }
  /** Save `id` was answered: `title` is what the server made of it. */
  | { type: "saved"; id: number; title: string }
  /** Save `id` was refused (`why`), or its answer never came (`lost`). */
  | { type: "failed"; id: number; lost: boolean; why: string }
  /** Save `id` was refused because `theirs` stands at the server, which it did not know of. */
  | { type: "taken"; id: number; theirs: string }
  /** The person has seen the other title, and says that theirs is to replace it. */
  | { type: "insist" }
  /** The person has seen the other title, and lets it stand. */
  | { type: "yield" };

/** A title to send. */
export interface Save {
  id: number;
  title: string;
  /**
   * The titles this change knows: the one it was typed over, the one it has seen at the server
   * since, and every one it has sent that may still arrive. The server refuses the save when
   * another title stands there, so nobody's title is ever replaced unseen.
   */
  expected: readonly string[];
}

/** A typed title that could not be saved and has no field to stay in: for the person to keep. */
export interface Unsaved {
  title: string;
  lost: boolean;
  why: string;
  /** Somebody else's title that stands at the server in its place, if that is why. */
  theirs: string | null;
}

export interface Step {
  state: TitleState;
  save: Save | null;
  /** Somebody else's title that the title just saved replaced. Their change leaves a trace too. */
  replaced: string | null;
  unsaved: Unsaved | null;
}

export type Saving = Extract<TitleDraft, { status: "saving" }>;

/** What the field shows. An empty title is drawn as "Untitled" by the field's placeholder. */
export function shownTitle({ title, server }: TitleState): string {
  return title.status === "idle" ? server : title.draft;
}

/** Whether nothing is typed and nothing is on its way: there is nothing left to keep. */
export function isSettled({ title }: TitleState): boolean {
  return title.status === "idle";
}
