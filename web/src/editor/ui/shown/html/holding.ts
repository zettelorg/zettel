import { createStore, type Store } from "../../store";

/**
 * Whether this browser keeps a script in a frame from every connection (`docs/html-blocks.md`). It
 * is the browser itself that is asked, not its name: a page of ours in a frame tries both kinds of
 * connection that no policy covers.
 */
export type Holding = "unknown" | "yes" | "no";

const ADDRESS = "/sandbox/probe";

/** How long an answer is waited for. Without one the browser is taken for one that does not. */
const PATIENCE = 5000;

const answer = createStore<Holding>("unknown");

export const holding: Store<Holding> = answer;

/** A connection was seen to work. Nothing that is said later changes that. */
let isOpen = false;

function hear(data: unknown): void {
  if (typeof data !== "object" || data === null || !("is" in data)) return;
  if (data.is === "open") {
    isOpen = true;
    answer.set("no");
  } else if (data.is === "held" && !isOpen) answer.set("yes");
}

let ends: (() => void) | null = null;

/** Asks, once for as long as the app is open. */
export function askBrowser(): void {
  if (ends) return;
  const frame = document.createElement("iframe");
  frame.setAttribute("sandbox", "allow-scripts");
  frame.referrerPolicy = "no-referrer";
  frame.hidden = true;
  frame.src = ADDRESS;
  const onMessage = (event: MessageEvent<unknown>) => {
    if (event.source === frame.contentWindow) hear(event.data);
  };
  window.addEventListener("message", onMessage);
  // The frame stays: a connection that works after all may show only later.
  document.body.append(frame);
  const timer = setTimeout(() => {
    if (answer.get() === "unknown") answer.set("no");
  }, PATIENCE);
  ends = () => {
    clearTimeout(timer);
    window.removeEventListener("message", onMessage);
    frame.remove();
  };
}

/** For tests: a browser that nobody has asked, or that has said so. */
export function forgetBrowser(known: Holding = "unknown"): void {
  ends?.();
  ends = known === "unknown" ? null : () => undefined;
  isOpen = false;
  answer.set(known);
}
