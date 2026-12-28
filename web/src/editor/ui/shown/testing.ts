import type { JSONContent } from "@tiptap/core";
import { act, fireEvent } from "@testing-library/react";

import { storedPage } from "../../fuzz/seed";
import { fetched } from "../lazy";
import { type OpenPage, openStored } from "../testing";
import { sharedShown } from "./lazy";

// As a page has it a moment after it has opened.
await fetched(sharedShown);

const code = (id: string, attrs: Record<string, unknown>, text: string): JSONContent => ({
  type: "codeBlock",
  attrs: { id, ...attrs },
  ...(text !== "" && { content: [{ type: "text", text }] }),
});

export const html = (text: string, attrs: Record<string, unknown> = {}): JSONContent =>
  code("html", { language: "html", view: "html", ...attrs }, text);

export const mermaid = (text: string): JSONContent => code("dia", { language: "mermaid" }, text);

/** A page with the block between two lines of text. */
export const around = (block: JSONContent): Uint8Array =>
  storedPage([line("above", "above"), block, line("below", "below")]);

const line = (id: string, text: string): JSONContent => ({
  type: "textBlock",
  attrs: { id },
  content: [{ type: "text", text }],
});

export const openShown = (block: JSONContent, options?: Parameters<typeof openStored>[1]) =>
  openStored(around(block), options);

/** Whether the source of the block is to be seen. */
export const isSourceShown = ({ editor }: OpenPage): boolean =>
  !editor.view.dom.querySelector(".blk-code")?.hasAttribute("data-closed");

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
