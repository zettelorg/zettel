import { fitted, onOneLine, PAGE_TITLE_MAX } from "@/api/single-line";

import type { UnsavedTitle } from "@/features/tree";

import {
  asTitle,
  SAVE_AFTER_MS,
  type Saving,
  type Step,
  type TitleDraft,
  type TitleEvent,
  type TitleState,
  type Unsaved,
} from "./title-state";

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

const only = (state: TitleState): Step => ({
  state,
  save: null,
  replaced: null,
  unsaved: null,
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
function send(state: TitleState, draft: string, base: string, over: string | null): Step {
  const id = state.sends + 1;
  const sent = asTitle(draft);
  const title: Saving = { status: "saving", draft, sent, id, base, over, theirs: null };
  return {
    ...only({ ...state, sends: id, due: null, title }),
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
  seen: string | null = null,
): Step {
  const title = asTitle(draft);
  const { server } = state;
  if (title !== base && title !== server) {
    const over = seen ?? theirsNow(state, base);
    return send(state, rest === "ends" ? title : draft, base, over === title ? null : over);
  }
  // Typed back to where it started, or to what somebody else made of it meanwhile.
  if (rest === "ends") return only(idle(state));
  const kept = title === server ? draft : server;
  return only({
    ...state,
    due: null,
    title: { status: "editing", draft: kept, base: server, over: null },
  });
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
        title: { status: "editing", draft: text, base: state.server, over: null },
      });
    case "editing":
      return only({ ...next, due: dueAfter(state, now), title: { ...title, draft: text } });
    case "saving":
      // Nothing waits for the clock: what is typed now follows the title that is on its way.
      return only({ ...next, title: { ...title, draft: text } });
    case "failed":
      return only({
        ...next,
        due: dueAfter(state, now),
        title: { status: "editing", draft: text, base: title.base, over: null },
      });
    case "taken":
      // They type on: over the other title, then. Whether they have seen it nobody knows, since
      // the notice may have stood for the time between two keys: the save says what it replaced.
      return only({
        ...next,
        due: dueAfter(state, now),
        title: { status: "editing", draft: text, base: title.theirs, over: title.theirs },
      });
  }
}

function composing(state: TitleState, on: boolean, now: number): Step {
  const { title } = state;
  if (title.status !== "editing") return only({ ...state, composing: on });
  const due = !on && asTitle(title.draft) !== title.base ? now + SAVE_AFTER_MS : null;
  return only({ ...state, composing: on, due });
}

/**
 * What follows a save that was not saved, or whose answer never came. A newer text in the field
 * gets its own try, at once: nothing typed waits behind an answer that does not come. Else the text stays in the field with the reason, or, when
 * there is no field, is handed back.
 */
function notSaved(state: TitleState, title: Saving, lost: boolean, why: string): Step {
  const known = lost ? owning(state, title.sent) : state;
  const { draft, base } = title;
  const newer = asTitle(draft) !== title.sent;
  if (newer && (!state.composing || state.left)) {
    const rest = state.left ? "ends" : "stays";
    return sendOrRest(known, draft, base, rest, title.theirs ?? title.over);
  }
  // Nobody knows what became of the save, and by now another title stands there that it did not
  // know of: the person says which it is, as when the server says so.
  const theirs = lost ? theirsNow(known, base) : null;
  if (state.left) return { ...only(idle(known)), unsaved: { title: draft, lost, why, theirs } };
  if (theirs !== null)
    return only({ ...known, due: null, title: { status: "taken", draft, theirs } });
  return only({ ...known, due: null, title: { status: "failed", draft, base, lost, why } });
}

function tick(state: TitleState, now: number): Step {
  if (state.due === null || now < state.due) return only(state);
  const { title } = state;
  switch (title.status) {
    case "idle":
    case "saving":
    case "failed":
    case "taken":
      // A title that failed waits for the person, not for the clock.
      return only({ ...state, due: null });
    case "editing":
      if (state.composing) return only(state);
      return sendOrRest(state, title.draft, title.base, "stays", title.over);
  }
}

function flush(state: TitleState): Step {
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
      return sendOrRest(state, title.draft, title.base, "ends", title.over);
    case "failed":
      return sendOrRest(state, title.draft, title.base, "ends");
  }
}

/**
 * The window goes, and may never come back: everything typed is sent now, composed or not, also
 * next to a title that is on its way. That one counts no more, but it may still arrive, after the
 * newer one too: the server refuses it then, because it does not know the newer one.
 */
function hide(state: TitleState): Step {
  const { title } = state;
  switch (title.status) {
    case "idle":
    case "taken":
      return only(state);
    case "editing":
      return sendOrRest(state, title.draft, title.base, "stays", title.over);
    case "failed":
      return sendOrRest(state, title.draft, title.base, "stays");
    case "saving":
      if (asTitle(title.draft) === title.sent) return only(state);
      return send(owning(state, title.sent), title.draft, title.base, title.theirs ?? title.over);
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
function leave(state: TitleState): Step {
  const gone = { ...state, left: true, composing: false };
  const { title } = state;
  switch (title.status) {
    case "idle":
    case "saving":
      return only(gone);
    case "editing":
      return sendOrRest(gone, title.draft, title.base, "ends", title.over);
    case "failed": {
      const { draft, lost, why } = title;
      // It may have gone through after all.
      if (asTitle(draft) === state.server) return only(idle(gone));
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
      const draft = asTitle(title.draft);
      const changed = state.composing || draft !== title.base;
      // The tree may tell of a title only after its save was answered. That is what the field holds
      // already, and the space after it, from which the person types on, stays.
      if (changed || draft === server) return only(known);
      return only({ ...known, title: { ...title, draft: server, base: server } });
    }
    case "saving": {
      // The echo of this browser's own titles is nobody else's.
      const own = [title.sent, title.base, asTitle(title.draft), ...state.own];
      return only(own.includes(server) ? known : { ...known, title: { ...title, theirs: server } });
    }
    case "failed": {
      const { draft, base, lost } = title;
      // It went through after all.
      if (asTitle(draft) === server) return only(idle(known));
      const theirs = lost ? theirsNow(known, base) : null;
      if (theirs === null) return only(known);
      return only({ ...known, title: { status: "taken", draft, theirs } });
    }
    case "taken":
      // Somebody gave it the typed title after all, or yet another one.
      if (asTitle(title.draft) === server) return only(idle(known));
      return only({ ...known, title: { ...title, theirs: server } });
  }
}

function saved(state: TitleState, id: number, answer: string): Step {
  const { title } = state;
  if (title.status !== "saving" || title.id !== id) return only(state);
  const known = { ...state, server: answer };
  const replaced = title.over === answer ? null : title.over;
  // The server may know how to compose letters that are new to this browser: then its spelling stands, and
  // nothing is sent again because of it.
  const draft = answer !== title.sent && asTitle(title.draft) === title.sent ? answer : title.draft;
  // A text that is still being composed is not sent: the end of the composition sends it.
  if (state.composing && !state.left && asTitle(draft) !== title.sent) {
    const editing: TitleDraft = { status: "editing", draft, base: answer, over: null };
    return { ...only({ ...known, due: null, title: editing }), replaced };
  }
  const rest = state.left ? "ends" : "stays";
  return { ...sendOrRest(known, draft, answer, rest, title.theirs), replaced };
}

function failed(state: TitleState, id: number, lost: boolean, why: string): Step {
  const { title } = state;
  if (title.status !== "saving" || title.id !== id) return only(state);
  return notSaved(state, title, lost, why);
}

/**
 * The server refused save `id`: `theirs` stands there, and the save did not know of it. Nothing
 * follows by itself, also not a newer text: the person is shown both titles, and says which.
 */
function taken(state: TitleState, id: number, theirs: string): Step {
  const { title } = state;
  if (title.status !== "saving" || title.id !== id) return only(state);
  // The title that stands there is the one that was sent: an earlier request of this change's
  // own got there first, and the title is saved.
  if (theirs === title.sent) return saved(state, id, theirs);
  const known = { ...state, server: theirs, due: null };
  if (state.left) {
    return handBack(known, { title: title.draft, lost: false, why: "", theirs });
  }
  return only({ ...known, title: { status: "taken", draft: title.draft, theirs } });
}

/** The person has seen both titles and says which it is: theirs is sent over the other, or not. */
function decided(state: TitleState, which: "mine" | "theirs"): Step {
  const { title } = state;
  if (title.status !== "taken") return only(state);
  if (which === "theirs") return only(idle(state));
  // They were shown the other title, so nothing more is said about replacing it.
  return send(state, title.draft, title.theirs, null);
}

/**
 * What was typed before a reload, or before the page was left, is there again. It is sent at once,
 * by the rule of every save: only over a title that whoever typed it knew. When another one stands
 * there it is somebody else's, and the person is shown both.
 */
function restored(state: TitleState, { title: draft, known }: UnsavedTitle): Step {
  const { server } = state;
  // Somebody types already, or the server has it.
  if (state.title.status !== "idle" || asTitle(draft) === server) return only(state);
  const own = unique(known).slice(-MOST_OWN);
  if (known.includes(server)) return send({ ...state, own }, draft, server, null);
  return only({ ...state, own, title: { status: "taken", draft, theirs: server } });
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
      return flush(state);
    case "hide":
      return hide(state);
    case "leave":
      return leave(state);
    case "join":
      return only({ ...state, left: false });
    case "restored":
      return restored(state, event.unsaved);
    case "server":
      return serverChanged(state, event.title);
    case "saved":
      return saved(state, event.id, event.title);
    case "failed":
      return failed(state, event.id, event.lost, event.why);
    case "taken":
      return taken(state, event.id, event.theirs);
    case "insist":
      return decided(state, "mine");
    case "yield":
      return decided(state, "theirs");
  }
}
