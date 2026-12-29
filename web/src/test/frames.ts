import { act, fireEvent } from "@testing-library/react";

/**
 * What the tests of HTML blocks share, wherever one is shown: the frames in the page, and the empty
 * page in one of them, which no test has, so a test says what that page would say.
 */

/** The frames that show a source. */
export const frames = (): HTMLIFrameElement[] => [
  ...document.querySelectorAll<HTMLIFrameElement>("iframe.blk-html-frame"),
];

/** The frame that came last. */
export function lastFrame(): HTMLIFrameElement {
  const frame = frames().at(-1);
  if (!frame) throw new Error("There is no frame");
  return frame;
}

/** What the empty page in a frame says to the page around it. */
export function says(frame: HTMLIFrameElement, data: unknown): void {
  act(() => {
    fireEvent(window, new MessageEvent("message", { data, source: frame.contentWindow }));
  });
}

const handed = new WeakMap<HTMLIFrameElement, unknown[]>();

/** The empty page of a frame has come. Gives all that it was ever handed, which is its source. */
export function ready(frame: HTMLIFrameElement): unknown[] {
  const { contentWindow } = frame;
  if (!contentWindow) throw new Error("The frame is not in the page");
  const known = handed.get(frame) ?? [];
  if (!handed.has(frame)) {
    handed.set(frame, known);
    contentWindow.postMessage = (...given: unknown[]) => void known.push(given);
  }
  says(frame, { is: "ready" });
  return known;
}

/** The empty page comes, reads the source, and shows it so high. */
export function comes(frame: HTMLIFrameElement, height = 100, hasScript = false): void {
  ready(frame);
  says(frame, { is: "drawn", hasScript });
  says(frame, { is: "height", height });
}
