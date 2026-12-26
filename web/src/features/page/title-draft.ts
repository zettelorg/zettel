import { fitted, onOneLine, PAGE_TITLE_MAX } from "@/api/single-line";
import { PATIENCE } from "@/lib/patience";

/**
 * The title of a page while somebody types it: what the field shows, and when what was typed is
 * sent. A pure state machine: time comes in as numbers of one clock, and what the server says as
 * events, so every rule can be tested without either.
 *
 * What must never happen here: that typed text is lost, that it is replaced by somebody else's
 * title while it is typed, or that an older text is saved over a newer one. So the field shows the
 * server's title only while nothing was changed; one title is on its way at a time, and the
 * newest text follows it; when the screen or the window goes, the newest text is sent at once,
 * next to the one that is still on its way; and a text that could not be saved stays in the
 * field, or is handed back when the field is gone.
 */

/** How long after the last key a title is sent. */
export const SAVE_AFTER_MS = 300;

/**
 * How long an answer is waited for: as long as any request is. After that nobody knows whether
 * the title was saved.
 */
export const GIVE_UP_AFTER_MS = PATIENCE;

export type TitleDraft =
  /** Nothing was typed: the field shows the server's title, also when somebody else changes it. */
  | { status: "idle" }
  /** `base` is the server's title that `draft` was typed over. */
  | { status: "editing"; draft: string; base: string }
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
  /** When the clock is needed next: to send the draft, or to give up on an answer. */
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
  | { type: "flush"; now: number }
  /** The window is hidden, closed, reloaded or left: there may be no later. */
  | { type: "hide"; now: number }
  /** The screen with the field is left for another one, or the field is taken away. */
  | { type: "leave"; now: number }
  /** The screen with the field is shown again. */
  | { type: "join" }
  /** The server's title changed, as the tree tells it. */
  | { type: "server"; title: string }
  /** Save `id` was answered: `title` is what the server made of it. */
  | { type: "saved"; id: number; title: string; now: number }
  /** Save `id` was refused (`why`), or its answer never came (`lost`). */
  | { type: "failed"; id: number; lost: boolean; why: string; now: number }
  /** Save `id` was refused because `theirs` stands at the server, which it did not know of. */
  | { type: "taken"; id: number; theirs: string; now: number }
  /** The person has seen the other title, and says that theirs is to replace it. */
  | { type: "insist"; now: number }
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
  /** A save nobody waits for any longer: its request can be let go. */
  abandoned: number | null;
}

type Saving = Extract<TitleDraft, { status: "saving" }>;

/** What the field shows. An empty title is drawn as "Untitled" by the field's placeholder. */
export function shownTitle({ title, server }: TitleState): string {
  return title.status === "idle" ? server : title.draft;
}

/** Whether nothing is typed and nothing is on its way: there is nothing left to keep. */
export function isSettled({ title }: TitleState): boolean {
  return title.status === "idle";
}

const only = (state: TitleState): Step => ({
  state,
  save: null,
  replaced: null,
  unsaved: null,
  abandoned: null,
});

const idle = (state: TitleState): TitleState => ({
  ...state,
  due: null,
  title: { status: "idle" },
});

/** When to send a draft that was typed at `now`. */
const dueAfter = (state: TitleState, now: number) => (state.composing ? null : now + SAVE_AFTER_MS);

/**
 * How many of its own titles a change remembers. The server takes 20 known titles with a save,
 * and two of them are the one it was typed over and the one that stands there now.
 */
const MOST_OWN = 18;

const unique = (titles: readonly string[]) => [...new Set(titles)];

/** `state` with one more title of its own that may still arrive. */
function owning(state: TitleState, title: string): TitleState {
  return { ...state, own: unique([...state.own, title]).slice(-MOST_OWN) };
}

/** Sends `draft` as the next save. `over` is somebody else's title that it replaces for certain. */
function send(
  state: TitleState,
  draft: string,
  base: string,
  over: string | null,
  now: number,
): Step {
  const id = state.sends + 1;
  const sent = draft.trim();
  const title: Saving = { status: "saving", draft, sent, id, base, over, theirs: null };
  return {
    ...only({ ...state, sends: id, due: now + GIVE_UP_AFTER_MS, title }),
    save: { id, title: sent, expected: unique([base, state.server, ...state.own]) },
  };
}

/** Somebody else's title that stands at the server now, where `base` was expected. */
function theirsNow({ server, own }: TitleState, base: string): string | null {
  return server === base || own.includes(server) ? null : server;
}

/** How a draft that is not sent ends: the field goes on as it is, or it is over. */
type Rest = "stays" | "ends";

/**
 * Sends the draft, unless the server has it already. `rest` says what becomes of the field: after
 * a pause in typing it stays as it was typed, white space and all, and when it is left it shows
 * the server's title again. `seen` is somebody else's title that is known to have been there.
 */
function sendOrRest(
  state: TitleState,
  draft: string,
  base: string,
  rest: Rest,
  now: number,
  seen: string | null = null,
): Step {
  const title = draft.trim();
  const { server } = state;
  if (title !== base && title !== server) {
    const over = seen ?? theirsNow(state, base);
    return send(state, rest === "ends" ? title : draft, base, over === title ? null : over, now);
  }
  // Typed back to where it started, or to what somebody else made of it meanwhile.
  if (rest === "ends") return only(idle(state));
  const kept = title === server ? draft : server;
  return only({ ...state, due: null, title: { status: "editing", draft: kept, base: server } });
}

function typed(state: TitleState, raw: string, now: number): Step {
  const { text, cut } = fitted(onOneLine(raw), PAGE_TITLE_MAX);
  const { title } = state;
  const next = { ...state, cut, left: false };
  switch (title.status) {
    case "idle":
      return only({
        ...next,
        due: dueAfter(state, now),
        title: { status: "editing", draft: text, base: state.server },
      });
    case "editing":
      return only({ ...next, due: dueAfter(state, now), title: { ...title, draft: text } });
    case "saving":
      // The clock stays as it is: it says when to give up on the answer.
      return only({ ...next, title: { ...title, draft: text } });
    case "failed":
      return only({
        ...next,
        due: dueAfter(state, now),
        title: { status: "editing", draft: text, base: title.base },
      });
    case "taken":
      // They have seen the other title, and type on: over that one, then.
      return only({
        ...next,
        due: dueAfter(state, now),
        title: { status: "editing", draft: text, base: title.theirs },
      });
  }
}

function composing(state: TitleState, on: boolean, now: number): Step {
  const { title } = state;
  if (title.status !== "editing") return only({ ...state, composing: on });
  const due = !on && title.draft.trim() !== title.base ? now + SAVE_AFTER_MS : null;
  return only({ ...state, composing: on, due });
}

/**
 * What follows a save that was not saved, or whose answer nobody waits for any longer. A newer
 * text in the field gets its own try. Else the text stays in the field with the reason, or, when
 * there is no field, is handed back.
 */
function notSaved(state: TitleState, title: Saving, lost: boolean, why: string, now: number): Step {
  const known = lost ? owning(state, title.sent) : state;
  const { draft, base } = title;
  const newer = draft.trim() !== title.sent;
  if (newer && (!state.composing || state.left)) {
    const rest = state.left ? "ends" : "stays";
    return sendOrRest(known, draft, base, rest, now, title.theirs ?? title.over);
  }
  if (state.left)
    return { ...only(idle(known)), unsaved: { title: draft, lost, why, theirs: null } };
  return only({ ...known, due: null, title: { status: "failed", draft, base, lost, why } });
}

function tick(state: TitleState, now: number): Step {
  if (state.due === null || now < state.due) return only(state);
  const { title } = state;
  switch (title.status) {
    case "idle":
    case "failed":
    case "taken":
      // A title that failed waits for the person, not for the clock.
      return only({ ...state, due: null });
    case "editing":
      if (state.composing) return only(state);
      return sendOrRest(state, title.draft, title.base, "stays", now);
    case "saving":
      return { ...notSaved(state, title, true, "", now), abandoned: title.id };
  }
}

function flush(state: TitleState, now: number): Step {
  const { title } = state;
  // Enter belongs to the input method while it composes, and so does the text.
  if (state.composing) return only(state);
  switch (title.status) {
    case "idle":
    case "saving":
    case "taken":
      // One title is on its way at a time, and what was typed meanwhile follows it. A title
      // that somebody else's stands in the way of waits for the person's word.
      return only(state);
    case "editing":
    case "failed":
      return sendOrRest(state, title.draft, title.base, "ends", now);
  }
}

/**
 * The window goes, and may never come back: everything typed is sent now, composed or not, also
 * next to a title that is on its way. That one counts no more, but it may still arrive, after the
 * newer one too: the server refuses it then, because it does not know the newer one.
 */
function hide(state: TitleState, now: number): Step {
  const { title } = state;
  switch (title.status) {
    case "idle":
    case "taken":
      return only(state);
    case "editing":
    case "failed":
      return sendOrRest(state, title.draft, title.base, "stays", now);
    case "saving":
      if (title.draft.trim() === title.sent) return only(state);
      return send(
        owning(state, title.sent),
        title.draft,
        title.base,
        title.theirs ?? title.over,
        now,
      );
  }
}

/** A typed title for which there is no field any more, handed back to the person. */
function handBack(state: TitleState, unsaved: Unsaved): Step {
  return { ...only(idle(state)), unsaved };
}

/**
 * The field is gone, and the composition with it. What was typed is sent, unless a title is on
 * its way: then it follows that one, as it would with the field there. A title that could not be
 * saved has no field to stay in any more, and is handed back.
 */
function leave(state: TitleState, now: number): Step {
  const gone = { ...state, left: true, composing: false };
  const { title } = state;
  switch (title.status) {
    case "idle":
    case "saving":
      return only(gone);
    case "editing":
      return sendOrRest(gone, title.draft, title.base, "ends", now);
    case "failed": {
      const { draft, lost, why } = title;
      // It may have gone through after all.
      if (draft.trim() === state.server) return only(idle(gone));
      return handBack(gone, { title: draft, lost, why, theirs: null });
    }
    case "taken":
      return handBack(gone, { title: title.draft, lost: false, why: "", theirs: title.theirs });
  }
}

function serverChanged(state: TitleState, server: string): Step {
  const known = { ...state, server };
  const { title } = state;
  switch (title.status) {
    case "idle":
      return only(known);
    case "editing": {
      const changed = state.composing || title.draft.trim() !== title.base;
      if (changed) return only(known);
      return only({ ...known, title: { ...title, draft: server, base: server } });
    }
    case "saving": {
      // The echo of this browser's own titles is nobody else's.
      const own = [title.sent, title.base, title.draft.trim(), ...state.own];
      return only(own.includes(server) ? known : { ...known, title: { ...title, theirs: server } });
    }
    case "failed":
      // It went through after all.
      return only(title.draft.trim() === server ? idle(known) : known);
    case "taken":
      // Somebody gave it the typed title after all, or yet another one.
      if (title.draft.trim() === server) return only(idle(known));
      return only({ ...known, title: { ...title, theirs: server } });
  }
}

function saved(state: TitleState, id: number, answer: string, now: number): Step {
  const { title } = state;
  const known = { ...state, server: answer };
  // An answer that was given up on comes late, and says that the text in the field was saved.
  if (title.status === "failed") {
    return only(title.draft.trim() === answer ? idle(known) : state);
  }
  if (title.status !== "saving" || title.id !== id) return only(state);
  const replaced = title.over === answer ? null : title.over;
  const { draft } = title;
  // A text that is still being composed is not sent: the end of the composition sends it.
  if (state.composing && !state.left && draft.trim() !== title.sent) {
    const editing: TitleDraft = { status: "editing", draft, base: answer };
    return { ...only({ ...known, due: null, title: editing }), replaced };
  }
  const rest = state.left ? "ends" : "stays";
  return { ...sendOrRest(known, draft, answer, rest, now, title.theirs), replaced };
}

function failed(state: TitleState, id: number, lost: boolean, why: string, now: number): Step {
  const { title } = state;
  if (title.status !== "saving" || title.id !== id) return only(state);
  return notSaved(state, title, lost, why, now);
}

/**
 * The server refused save `id`: `theirs` stands there, and the save did not know of it. Nothing
 * follows by itself, also not a newer text: the person is shown both titles, and says which.
 */
function taken(state: TitleState, id: number, theirs: string, now: number): Step {
  const { title } = state;
  if (title.status !== "saving" || title.id !== id) return only(state);
  // The title that stands there is the one that was sent: an earlier request of this change's
  // own got there first, and the title is saved.
  if (theirs === title.sent) return saved(state, id, theirs, now);
  const known = { ...state, server: theirs, due: null };
  if (state.left) {
    return handBack(known, { title: title.draft, lost: false, why: "", theirs });
  }
  return only({ ...known, title: { status: "taken", draft: title.draft, theirs } });
}

/** The person has seen both titles and says which it is: theirs is sent over the other, or not. */
function decided(state: TitleState, which: "mine" | "theirs", now: number): Step {
  const { title } = state;
  if (title.status !== "taken") return only(state);
  if (which === "theirs") return only(idle(state));
  // They were shown the other title, so nothing more is said about replacing it.
  return send(state, title.draft, title.theirs, null, now);
}

/** What an event makes of the state, and what is to be done because of it. */
export function titleStep(state: TitleState, event: TitleEvent): Step {
  switch (event.type) {
    case "typed":
      return typed(state, event.text, event.now);
    case "composing":
      return composing(state, event.on, event.now);
    case "tick":
      return tick(state, event.now);
    case "flush":
      return flush(state, event.now);
    case "hide":
      return hide(state, event.now);
    case "leave":
      return leave(state, event.now);
    case "join":
      return only({ ...state, left: false });
    case "server":
      return serverChanged(state, event.title);
    case "saved":
      return saved(state, event.id, event.title, event.now);
    case "failed":
      return failed(state, event.id, event.lost, event.why, event.now);
    case "taken":
      return taken(state, event.id, event.theirs, event.now);
    case "insist":
      return decided(state, "mine", event.now);
    case "yield":
      return decided(state, "theirs", 0);
  }
}
