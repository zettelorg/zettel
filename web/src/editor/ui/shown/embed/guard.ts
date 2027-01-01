import { focusStill } from "@/lib/focus";
/**
 * Where the reader is, as far as a page can know it of a frame of another site, which shows the page
 * nothing of what happens in it. `inside`: they went into the player, by a press of ours in its room
 * or by the Tab key. `elsewhere`: anything since then that gave the keyboard to the page, and before
 * the first of those.
 */
type Reader = "inside" | "elsewhere";

/** The watch over one frame, for as long as it is drawn. */
export interface Guard {
  /** A press of ours for the player: the reader is in it, and the keyboard is in its room. */
  enter: () => void;
  stop: () => void;
}

export interface Guarded {
  frame: HTMLIFrameElement;
  /** What the frame stands in, which is ours and can hold the keyboard itself. */
  room: HTMLElement;
  /** Lies over the frame while the reader is elsewhere, so that a press there is one of ours first. */
  shield: HTMLElement;
  /** The frame took the keyboard while the reader was elsewhere. It has to be gone when this returns. */
  onTaken: () => void;
  /** The text of the page, which gets the keyboard when nothing else of the page can have it back. */
  text: HTMLElement;
  /** Gives the keyboard to this element of the page: the one that had it last, or the text. */
  giveBack: (to: HTMLElement) => void;
}

/** What the watch has seen of the reader since the frame was drawn. */
interface Seen {
  where: Reader;
  /** The Tab key while it is down. Whether the page kept it for itself, as the text does, is asked later. */
  tab: KeyboardEvent | null;
  /** What of the page had the keyboard last, outside the room of the frame: the text, if nothing had. */
  last: HTMLElement;
}

const isIn = (room: HTMLElement, target: EventTarget | null) =>
  target instanceof Node && room.contains(target);

/** The window's own event, and not one of an element on its way down through the window. */
const ofWindow = ({ target, currentTarget }: Event) => target === currentTarget;

/**
 * What of the page has the keyboard now. The text of the page stands for nothing at all, and for
 * whatever is in the room of the frame, which is gone when the frame is.
 */
function holder({ room, text }: Guarded): HTMLElement {
  const at = document.activeElement;
  const isOfThePage = at instanceof HTMLElement && at !== document.body && !room.contains(at);
  return isOfThePage ? at : text;
}

/** The room says where the reader is, for the ring around a player that has the keyboard or may take it. */
function put(seen: Seen, { shield, room }: Guarded, next: Reader): void {
  seen.where = next;
  shield.hidden = next === "inside";
  room.dataset["reader"] = next;
}

/** Something of the page got the keyboard. */
function focused(seen: Seen, parts: Guarded, target: EventTarget | null): void {
  // The frame itself is looked at when the window loses the keyboard to it.
  if (target === parts.frame) return;
  seen.tab = null;
  if (isIn(parts.room, target)) return;
  if (target instanceof HTMLElement) seen.last = target;
  put(seen, parts, "elsewhere");
}

function pressed(seen: Seen, parts: Guarded, target: EventTarget | null): void {
  seen.tab = null;
  if (!isIn(parts.room, target)) put(seen, parts, "elsewhere");
}

/**
 * The page has the keyboard again without anything of it being named, as after a press beside
 * everything. A window that comes back with the frame as it was is no such thing.
 */
function cameBack(seen: Seen, parts: Guarded, event: Event): void {
  if (ofWindow(event) && document.activeElement !== parts.frame) put(seen, parts, "elsewhere");
}

/** The window lost the keyboard: to the frame, if the frame has it now. */
function look(seen: Seen, parts: Guarded): void {
  if (document.activeElement !== parts.frame) return;
  const went = seen.where === "inside" || seen.tab?.defaultPrevented === false;
  seen.tab = null;
  if (went) {
    put(seen, parts, "inside");
    return;
  }
  parts.onTaken();
  parts.giveBack(seen.last.isConnected ? seen.last : parts.text);
}

/**
 * Keeps what the reader types into the page from a frame of another site. A script in a frame can
 * take the keyboard whenever it likes once the reader has pressed anything in it, and in one
 * browser before that: no attribute of a frame forbids it. So the page looks at each time the
 * frame gets the keyboard. The reader went into it if their last press was one of ours in its
 * room, or if the Tab key led there. Otherwise the frame took it, and is closed at once: the keys
 * that follow go where the reader was, and into the text of the page if that was nowhere. The watch
 * knows where the keyboard is from its first moment: a frame is drawn anew while somebody types, and
 * nothing tells of a keyboard that stays where it is.
 *
 * The page is told only of a frame that takes the keyboard from the page itself: its window loses
 * it then. A frame that takes it from another frame takes it from no window that the page hears. So
 * this holds for the one frame of another site that a page shows at a time (`Players`), and no
 * frame of ours has the keyboard while that one is shown.
 *
 * The mouse over a frame says nothing: it rests there while somebody types. So a press on a player
 * by a reader who was elsewhere lands on the shield first, and the next one is the player's.
 */
export function guard(parts: Guarded): Guard {
  const seen: Seen = { where: "elsewhere", tab: null, last: holder(parts) };
  const stop = new AbortController();
  const options = { signal: stop.signal, capture: true };
  const enter = () => {
    put(seen, parts, "inside");
    focusStill(parts.room);
  };
  const lookNow = () => {
    if (!stop.signal.aborted) look(seen, parts);
  };
  const remember = (event: KeyboardEvent) => {
    seen.tab = event.key === "Tab" ? event : null;
  };
  const forget = () => {
    seen.tab = null;
  };
  parts.shield.addEventListener("click", enter, options);
  document.addEventListener("focusin", ({ target }) => focused(seen, parts, target), options);
  document.addEventListener("pointerdown", ({ target }) => pressed(seen, parts, target), options);
  document.addEventListener("keydown", remember, options);
  document.addEventListener("keyup", forget, options);
  window.addEventListener("focus", (event) => cameBack(seen, parts, event), options);
  // The window loses the keyboard when a frame in it gets it. One browser names the frame only
  // after the event.
  window.addEventListener(
    "blur",
    (event) => {
      if (ofWindow(event)) queueMicrotask(lookNow);
    },
    options,
  );
  put(seen, parts, seen.where);
  return { enter, stop: () => stop.abort() };
}
