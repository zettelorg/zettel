/**
 * The title of a page while somebody types it: what the field shows, and when what was typed is
 * sent. A pure state machine. Time comes in as numbers of one clock, and the title as the server
 * has it comes in with every event that needs it, so every rule can be tested without either.
 *
 * Two things must never happen here: that typed text is lost, and that it is replaced by somebody
 * else's title while it is being typed. So the field shows the server's title only while nothing
 * was changed, and one request is on its way at a time, so that the last title sent is the last
 * one typed.
 */

/** How long after the last key a title is sent. */
export const SAVE_AFTER_MS = 300;

export type TitleDraft =
  /** Nothing was typed: the field shows the server's title, also when somebody else changes it. */
  | { status: "idle" }
  /** `base` is the server's title that `draft` was typed over. */
  | { status: "editing"; draft: string; base: string }
  /** `sent` is on its way. `draft` is what the field holds, which may be newer. */
  | { status: "saving"; draft: string; sent: string; base: string }
  /** The last title sent was not saved, or nobody knows (`lost`). The text stays. */
  | { status: "failed"; draft: string; base: string; lost: boolean };

export interface TitleState {
  title: TitleDraft;
  /** An input method is putting a character together. Nothing is sent until it is done. */
  composing: boolean;
  /** When the draft is sent by itself, or `null` when nothing waits for the clock. */
  due: number | null;
}

/** The state of a title nobody has typed in. */
export const untouched: TitleState = { title: { status: "idle" }, composing: false, due: null };

export type TitleEvent =
  /** The field's text changed. */
  | { type: "typed"; text: string; server: string; now: number }
  | { type: "composing"; on: boolean; now: number }
  /** The clock: `due` may have come. */
  | { type: "tick"; server: string; now: number }
  /** The field was left, or Enter was pressed, or the person asked to try again. */
  | { type: "flush"; server: string }
  /** The page is left for another screen, or the window is. */
  | { type: "leave"; server: string }
  /** The server's title changed. */
  | { type: "server"; title: string }
  | { type: "saved" }
  | { type: "failed"; lost: boolean };

/** A title to send. */
export interface Save {
  title: string;
  /**
   * The title somebody else gave the page while this one was typed, and which this one replaces.
   * The screen says so: their change is not lost without a trace either.
   */
  over: string | null;
}

export interface Step {
  state: TitleState;
  save: Save | null;
}

/** A title is one line. What is pasted with line breaks becomes one, with a space for each run. */
export function singleLine(text: string): string {
  return text.replace(/[\r\n]+/g, " ");
}

/** What the field shows. An empty title is drawn as "Untitled" by the field's placeholder. */
export function shownTitle({ title }: TitleState, server: string): string {
  return title.status === "idle" ? server : title.draft;
}

const stay = (state: TitleState): Step => ({ state, save: null });

/** When to send a draft that was typed at `now`. */
const dueAfter = (state: TitleState, now: number) => (state.composing ? null : now + SAVE_AFTER_MS);

function typed(state: TitleState, text: string, server: string, now: number): Step {
  const { title } = state;
  const due = dueAfter(state, now);
  switch (title.status) {
    case "idle":
      return stay({ ...state, due, title: { status: "editing", draft: text, base: server } });
    case "editing":
    case "saving":
      return stay({ ...state, due, title: { ...title, draft: text } });
    case "failed":
      return stay({
        ...state,
        due,
        title: { status: "editing", draft: text, base: title.base },
      });
  }
}

/** Whether the field holds something to send, or is as it was: the clock only matters for the first. */
function isChanged(title: TitleDraft): boolean {
  switch (title.status) {
    case "idle":
    case "failed":
      return false;
    case "editing":
      return title.draft.trim() !== title.base;
    case "saving":
      return title.draft.trim() !== title.sent;
  }
}

function composing(state: TitleState, on: boolean, now: number): Step {
  const due = !on && isChanged(state.title) ? now + SAVE_AFTER_MS : null;
  return stay({ ...state, composing: on, due });
}

/** How a draft that is not sent ends: the field goes on as it is, or it is over. */
type Rest = "stays" | "ends";

/**
 * Sends the draft, unless the server has it already. `rest` says what becomes of a field with
 * nothing to send: after a pause in typing it stays as it was typed, white space and all, and when
 * it is left it shows the server's title again.
 */
function send(state: TitleState, draft: string, base: string, server: string, rest: Rest): Step {
  const title = draft.trim();
  const clear = { ...state, due: null };
  // Typed back to where it started, or to what somebody else made of it meanwhile.
  if (title === base || title === server) {
    if (rest === "ends") return stay({ ...clear, title: { status: "idle" } });
    const kept = title === server ? draft : server;
    return stay({ ...clear, title: { status: "editing", draft: kept, base: server } });
  }
  return {
    state: {
      ...clear,
      title: { status: "saving", draft: rest === "ends" ? title : draft, sent: title, base },
    },
    save: { title, over: server === base ? null : server },
  };
}

function flush(state: TitleState, server: string, rest: Rest): Step {
  const { title } = state;
  switch (title.status) {
    case "idle":
    case "saving":
      // One title is on its way at a time. What was typed meanwhile follows it.
      return stay(state);
    case "editing":
    case "failed":
      return send(state, title.draft, title.base, server, rest);
  }
}

function tick(state: TitleState, server: string, now: number): Step {
  if (state.due === null || now < state.due || state.composing) return stay(state);
  // A title that failed waits for the person, not for the clock.
  if (state.title.status === "failed") return stay({ ...state, due: null });
  return flush(state, server, "stays");
}

function serverChanged(state: TitleState, server: string): Step {
  const { title } = state;
  switch (title.status) {
    case "idle":
    case "saving":
      return stay(state);
    case "editing": {
      const changed = state.composing || title.draft.trim() !== title.base;
      return changed
        ? stay(state)
        : stay({ ...state, title: { ...title, draft: server, base: server } });
    }
    case "failed":
      // It went through after all.
      return title.draft.trim() === server
        ? stay({ ...untouched, composing: state.composing })
        : stay(state);
  }
}

/** What follows an answer when the field holds a newer text than the one that was sent. */
function follow(state: TitleState, draft: string, base: string): Step {
  const title = draft.trim();
  return {
    state: { ...state, due: null, title: { status: "saving", draft, sent: title, base } },
    save: { title, over: null },
  };
}

function saved(state: TitleState): Step {
  const { title } = state;
  if (title.status !== "saving") return stay(state);
  const { draft, sent } = title;
  if (draft === sent) return stay({ ...state, due: null, title: { status: "idle" } });
  const waits = state.composing || draft.trim() === sent;
  if (waits) return stay({ ...state, title: { status: "editing", draft, base: sent } });
  return follow(state, draft, sent);
}

function failed(state: TitleState, lost: boolean): Step {
  const { title } = state;
  if (title.status !== "saving") return stay(state);
  const { draft, sent, base } = title;
  // The failure was about an older text. The newer one gets its own try.
  if (draft.trim() !== sent && !state.composing) return follow(state, draft, base);
  return stay({ ...state, due: null, title: { status: "failed", draft, base, lost } });
}

/** What an event makes of the state, and the title to send because of it, if any. */
export function titleStep(state: TitleState, event: TitleEvent): Step {
  switch (event.type) {
    case "typed":
      return typed(state, event.text, event.server, event.now);
    case "composing":
      return composing(state, event.on, event.now);
    case "tick":
      return tick(state, event.server, event.now);
    case "flush":
      // Enter belongs to the input method while it composes, and so does the text.
      return state.composing ? stay(state) : flush(state, event.server, "ends");
    case "leave":
      // The field is gone, and the composition with it.
      return flush({ ...state, composing: false }, event.server, "ends");
    case "server":
      return serverChanged(state, event.title);
    case "saved":
      return saved(state);
    case "failed":
      return failed(state, event.lost);
  }
}
