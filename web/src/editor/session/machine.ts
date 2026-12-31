import type { EditRefusal } from "@/api/types";
import type { Refusal } from "@/api/why-refused";

/**
 * What one page view does about its connection: when it joins, when it tries again, when it gives its
 * document up, and what it shows before it does. It has no socket, no clock and no document: it is told
 * what happened and answers with what to do, so that every way through it can be tried in a test.
 *
 * The one rule above all others: a document with changes that the server has not stored is never given
 * up before those changes were offered for copying.
 */

/** Why a page view has stopped for good. Only the person can go on from there. */
export type StopReason =
  | "invalid"
  | "update_too_large"
  | "document_full"
  | "too_large"
  | "too_large_here"
  | "forbidden"
  | "gone"
  | "unreadable"
  | "other_schema";

/** Why unsent text is shown for copying. */
export type OfferReason =
  | StopReason
  | "signed_out"
  | "id_taken"
  | "started_over"
  | "restored"
  | "refused"
  /** The page is gone, and the person made it: all that this tab had of it, saved or not. */
  | "gone_own"
  /** As `gone_own`, and all of it was saved. */
  | "gone_saved"
  /** The tab was loaded anew before the server had said that it has the words. */
  | "reloaded";

/** Whether the socket that is open takes this page view's changes. */
export type Writing = { is: "open" } | { is: "refused"; reason: EditRefusal };

/** What an offline page view waits for. `room`: that something else of this account is closed. */
export type Waiting = "retry" | "room" | "sign_in" | "answer";

export type Phase =
  /** A socket is being opened. */
  | { is: "connecting" }
  /** The Join is out, and the catch-up is on its way. Nothing else is sent. */
  | { is: "joining" }
  | { is: "live"; writing: Writing }
  /** There is no socket. Typing goes on, and is kept. */
  | { is: "offline"; waiting: Waiting }
  | { is: "stopped"; why: StopReason };

export interface State {
  phase: Phase;
  /** Connections in a row that ended before they had held for long. */
  failures: number;
  /**
   * Connections in a row that got as far as `ready` and ended before they had held for long. One
   * such end is nothing: the server closes a socket to let somebody write again, or to restart. A
   * row of them is a server that takes a page in and drops it, and is left alone for longer.
   */
  flaps: number;
  /** Sockets in a row that closed before `ready` without a reason of ours. */
  unexplained: number;
}

/** What `GET` for the page said, asked when its socket keeps closing without a reason. */
export type PageAnswer = Refusal;

export type Event =
  | { type: "opened" }
  | { type: "ready" }
  | { type: "refused"; reason: EditRefusal }
  /** The catch-up shows that the server was put back to an older state. */
  | { type: "restored" }
  /** The document has content that the server never got and never will. */
  | { type: "unusable" }
  /** `held`: the connection was a good one. */
  | { type: "closed"; code: number; held: boolean }
  /** The server said nothing for too long, or something that cannot be read. */
  | { type: "lost" }
  | { type: "retry" }
  /** The network is back, or somebody looks at the tab again. */
  | { type: "wake" }
  | { type: "signed_in" }
  | { type: "answered"; answer: PageAnswer };

export type Effect =
  | { do: "connect" }
  /** Closes the socket that is open. */
  | { do: "disconnect" }
  | { do: "join" }
  /** Sends every change that is not stored, in order. */
  | { do: "send" }
  /** Connects after the usual wait for so many failures, and never sooner than `atLeast`. */
  | { do: "wait"; failures: number; atLeast: number }
  /** Shows what is not stored for copying. Of a restored page, all of it. */
  | { do: "offer"; why: OfferReason }
  /** Gives the document up for an empty one under another client id. */
  | { do: "fresh" }
  /** Gives the document up, and shows nothing of the page any more. */
  | { do: "hide" }
  /** Tells the app that the session is over. */
  | { do: "sign_in" }
  | { do: "ask" };

export interface Step {
  state: State;
  effects: Effect[];
}

/** What the page view has at the moment something happens. */
export interface Having {
  /** Changes that the server has not stored. */
  unsent: boolean;
}

/** What a close code of the server asks for. */
type AfterClose =
  | { then: "again"; atOnce: boolean; atLeast: number }
  | { then: "fresh"; offer: OfferReason }
  | { then: "stop"; why: StopReason; hide: boolean }
  | { then: "sign_in" };

/** The code of a server that wants the same page view on a new socket. */
const RESTARTING = 1012;

/** After a used-up budget the server wants to be left alone for this long. */
export const BUDGET_WAIT = 30_000;

/** The code for an account that has too much open already. */
const NO_ROOM = 4429;

const again = (atOnce = false): AfterClose => ({ then: "again", atOnce, atLeast: 0 });
const stop = (why: StopReason, hide = false): AfterClose => ({ then: "stop", why, hide });

/** Every code the server closes a page's socket with. Any other code says nothing. */
export const CLOSES: Readonly<Partial<Record<number, AfterClose>>> = {
  1001: again(),
  1012: again(true),
  1013: again(),
  4400: stop("invalid"),
  4401: { then: "sign_in" },
  4403: stop("forbidden", true),
  4404: stop("gone", true),
  4409: { then: "fresh", offer: "id_taken" },
  4410: stop("unreadable"),
  4412: { then: "fresh", offer: "started_over" },
  4413: stop("too_large"),
  4426: stop("other_schema"),
  4507: stop("too_large_here"),
  // The account has so much open that the server has no room for more.
  [NO_ROOM]: { then: "again", atOnce: false, atLeast: BUDGET_WAIT },
};

export const initial: State = {
  phase: { is: "connecting" },
  failures: 0,
  flaps: 0,
  unexplained: 0,
};

const stay = (state: State): Step => ({ state, effects: [] });

/**
 * The offer, if there is anything to offer. It always comes first. A page that is gone always asks
 * for one: whoever made it is offered all of its text, saved or not, since this tab has the last
 * copy of it.
 */
const offered = (why: OfferReason, { unsent }: Having): Effect[] =>
  unsent || why === "gone" ? [{ do: "offer", why }] : [];

/** The reason of the refusal that the socket was told before it was closed. */
function refusal({ phase }: State): EditRefusal | null {
  return phase.is === "live" && phase.writing.is === "refused" ? phase.writing.reason : null;
}

/** Another try: at once the first time if asked so, else after a wait that grows. */
function tryAgain(state: State, atOnce: boolean, atLeast: number): Step {
  const failures = state.failures + 1;
  // What the wait grows with: tries that never got to `ready`, and all but the first short visit.
  const tries = state.failures + Math.max(state.flaps - 1, 0);
  if (atOnce && tries === 0 && atLeast === 0) {
    return {
      state: { ...state, failures, phase: { is: "connecting" } },
      effects: [{ do: "connect" }],
    };
  }
  return {
    state: { ...state, failures, phase: { is: "offline", waiting: "retry" } },
    effects: [{ do: "wait", failures: tries, atLeast }],
  };
}

/**
 * A new document, and a new socket for it. `open`: the socket that led here is still open.
 */
function startFresh(state: State, why: OfferReason, having: Having, open = false): Step {
  const next = tryAgain(state, true, 0);
  const disconnect: Effect[] = open ? [{ do: "disconnect" }] : [];
  return {
    state: next.state,
    effects: [...offered(why, having), ...disconnect, { do: "fresh" }, ...next.effects],
  };
}

/** A refusal says more about the stop than the code that follows it. */
function stopReason(why: StopReason, state: State): StopReason {
  const told = refusal(state);
  const isSize = told === "update_too_large" || told === "document_full";
  return isSize && (why === "invalid" || why === "too_large") ? told : why;
}

function stopFor(state: State, after: Extract<AfterClose, { then: "stop" }>, having: Having): Step {
  const why = stopReason(after.why, state);
  const hide: Effect[] = after.hide ? [{ do: "hide" }] : [];
  return {
    state: { ...state, phase: { is: "stopped", why } },
    effects: [...offered(why, having), ...hide],
  };
}

function signedOut(state: State, having: Having): Step {
  return {
    state: { ...state, phase: { is: "offline", waiting: "sign_in" } },
    effects: [...offered("signed_out", having), { do: "sign_in" }],
  };
}

function follow(state: State, after: AfterClose, having: Having): Step {
  switch (after.then) {
    case "again":
      return tryAgain(state, after.atOnce, after.atLeast);
    case "fresh":
      return startFresh(state, after.offer, having);
    case "stop":
      return stopFor(state, after, having);
    case "sign_in":
      return signedOut(state, having);
  }
}

/** A socket that ended without a word of ours. Twice in a row before `ready`, and the page is asked. */
function unexplained(state: State): Step {
  const wasReady = state.phase.is === "live";
  const count = wasReady ? 0 : state.unexplained + 1;
  if (count < 2) return tryAgain({ ...state, unexplained: count }, false, 0);
  return {
    state: { ...state, unexplained: 0, phase: { is: "offline", waiting: "answer" } },
    effects: [{ do: "ask" }],
  };
}

/** The connection is over. `held`: it was a good one, and nothing before it counts any more. */
function ended(state: State, held: boolean): State {
  if (held) return { ...state, failures: 0, flaps: 0 };
  return state.phase.is === "live" ? { ...state, flaps: state.flaps + 1 } : state;
}

const hasSocket = ({ is }: Phase): boolean =>
  is === "connecting" || is === "joining" || is === "live";

function closed(
  state: State,
  { code, held }: Extract<Event, { type: "closed" }>,
  having: Having,
): Step {
  if (!hasSocket(state.phase)) return stay(state);
  // A socket that was told its changes are not taken, and is closed to come back: its person may
  // write again. That is no failure of anything, however often it happens.
  if (code === RESTARTING && refusal(state) !== null) return connect(state, true);
  const known = ended(state, held);
  const after = CLOSES[code];
  if (after === undefined) return unexplained(known);
  // A used-up budget is said before the socket is closed for it.
  const isPaused = code === 1013 && refusal(state) === "paused";
  const next = isPaused ? { ...again(), atLeast: BUDGET_WAIT } : after;
  const step = follow(known, next, having);
  return code === NO_ROOM ? withPhase(step, { is: "offline", waiting: "room" }) : step;
}

const withPhase = ({ state, effects }: Step, phase: Phase): Step => ({
  state: { ...state, phase },
  effects,
});

const ANSWERS = {
  there: null,
  unknown: null,
  signed_out: 4401,
  missing: 4404,
  damaged: 4410,
} as const satisfies Record<PageAnswer, number | null>;

function answered(state: State, answer: PageAnswer, having: Having): Step {
  if (state.phase.is !== "offline" || state.phase.waiting !== "answer") return stay(state);
  const code = ANSWERS[answer];
  const after = code === null ? undefined : CLOSES[code];
  return after === undefined ? tryAgain(state, false, 0) : follow(state, after, having);
}

function refused(state: State, reason: EditRefusal, having: Having): Step {
  if (state.phase.is !== "live") return stay(state);
  const next: State = { ...state, phase: { is: "live", writing: { is: "refused", reason } } };
  // The socket stays open for reading after these two. After the others it is closed, which offers.
  const stays = reason === "not_allowed" || reason === "paused";
  return { state: next, effects: stays ? offered("refused", having) : [] };
}

function connect(state: State, when: boolean): Step {
  if (!when) return stay(state);
  return { state: { ...state, phase: { is: "connecting" } }, effects: [{ do: "connect" }] };
}

function lost(state: State): Step {
  const next = unexplained(state);
  return { state: next.state, effects: [{ do: "disconnect" }, ...next.effects] };
}

const waitsFor = ({ phase }: State, waiting: Waiting): boolean =>
  phase.is === "offline" && phase.waiting === waiting;

/** Whether it waits for the moment to connect again: after a while, or until there is room. */
const waitsToTry = (state: State): boolean => waitsFor(state, "retry") || waitsFor(state, "room");

/**
 * Whether somebody who has signed in again is what it waits for. Also a page that waits to try
 * again: its last try may have failed for want of a session.
 */
const waitsForSession = (state: State): boolean => waitsFor(state, "sign_in") || waitsToTry(state);

type SocketEvent = Extract<Event, { type: "opened" | "ready" | "refused" | "closed" | "lost" }>;

/** What follows from something the socket of a page view did or said. */
function onSocket(state: State, event: SocketEvent, having: Having): Step {
  const { phase } = state;
  switch (event.type) {
    case "opened":
      if (phase.is !== "connecting") return stay(state);
      return { state: { ...state, phase: { is: "joining" } }, effects: [{ do: "join" }] };
    case "ready":
      if (phase.is !== "joining") return stay(state);
      return {
        // The server is there: what failed before this does not count against the next try.
        state: {
          ...state,
          failures: 0,
          unexplained: 0,
          phase: { is: "live", writing: { is: "open" } },
        },
        effects: [{ do: "send" }],
      };
    case "refused":
      return refused(state, event.reason, having);
    case "closed":
      return closed(state, event, having);
    case "lost":
      return hasSocket(phase) ? lost(ended(state, false)) : stay(state);
  }
}

/** What follows from `event` for a page view in `state` that has what `having` says. */
export function step(state: State, event: Event, having: Having): Step {
  const { phase } = state;
  switch (event.type) {
    case "restored":
      if (phase.is !== "joining") return stay(state);
      // All of the page is offered, with or without unsent changes: stored text is missing too.
      return startFresh({ ...state, failures: 0 }, "restored", { unsent: true }, true);
    case "unusable":
      if (phase.is !== "live") return stay(state);
      return startFresh({ ...state, failures: 0 }, "started_over", having, true);
    case "retry":
      return connect(state, waitsToTry(state));
    case "wake":
      // A socket that was opening when the network went may hang for long. A new one costs nothing.
      if (phase.is === "connecting")
        return { state, effects: [{ do: "disconnect" }, { do: "connect" }] };
      return connect(state, waitsToTry(state));
    case "signed_in":
      return connect(state, waitsForSession(state));
    case "answered":
      return answered(state, event.answer, having);
    case "opened":
    case "ready":
    case "refused":
    case "closed":
    case "lost":
      return onSocket(state, event, having);
  }
}
