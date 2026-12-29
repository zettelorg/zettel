/**
 * What a person pressed on a page, as the script that runs before the page tells the main process. The
 * main process sees every press in a window and cannot tell where it landed. A page's own document hears
 * only of the presses on itself: a frame is another document, so a press inside a frame is not told here.
 *
 * Only what the browser itself says a person did counts (`isTrusted`): a page cannot make such an event.
 * If the press was on a link, its address is told with it, because that address is all the main process
 * ever learns of whoever asks for a new window (`main/inputs.ts`).
 *
 * Which events are a press is said once, for this script and for the main process: `shared/presses.ts`.
 */
import { isHeard, isTakenBack } from "../shared/presses.ts";

/** What is asked of an event of the browser to know what was pressed. */
export interface Pressing {
  readonly isTrusted: boolean;
  readonly type: string;
  readonly composedPath: () => readonly unknown[];
  /** Of a key: whether it is held down and says the same again. */
  readonly repeat?: boolean;
  readonly key?: string;
  /** Of a pointer: which button, 0 for the main one and 1 for the wheel. */
  readonly button?: number;
  /** Of a pointer: what it is, a mouse, a finger or a pen. */
  readonly pointerType?: string;
}

/** A press of a person: on a link, by its address, or on anything else. */
export interface Pressed {
  readonly link: string | null;
}

/** The address of a link of HTML, as the browser has resolved it. */
function addressOf(node: unknown): string | null {
  if (typeof node !== "object" || node === null) return null;
  if (!("tagName" in node) || node.tagName !== "A" || !("href" in node)) return null;
  return typeof node.href === "string" && node.href !== "" ? node.href : null;
}

function linkAt(event: Pressing): string | null {
  for (const node of event.composedPath()) {
    const address = addressOf(node);
    if (address !== null) return address;
  }
  return null;
}

/** Whether this press is one that follows a link: the main button, the wheel, or Enter. */
function follows(event: Pressing): boolean {
  if (event.type === "keydown") return event.key === "Enter";
  return event.button === 0 || event.button === 1;
}

/** What an event says was pressed, or `null` if it is no press of a person. */
export function pressedOn(event: Pressing): Pressed | null {
  if (!event.isTrusted || event.repeat === true) return null;
  if (!isHeard(event.type, event.pointerType)) return null;
  return { link: follows(event) ? linkAt(event) : null };
}

/**
 * Whether an event says that the browser took a press back from the page: a finger that scrolls, a link
 * that is dragged. The link under that press is not followed.
 */
export function takenBackOn(event: Pressing): boolean {
  return event.isTrusted && isTakenBack(event.type, event.pointerType);
}
