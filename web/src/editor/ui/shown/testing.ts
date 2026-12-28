import type { JSONContent } from "@tiptap/core";
import { act, fireEvent } from "@testing-library/react";
import { vi } from "vitest";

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

/** The frames that show a source, without the one that asks the browser. */
export const frames = (): HTMLIFrameElement[] => [
  ...document.querySelectorAll<HTMLIFrameElement>("iframe.blk-html-frame"),
];

/** The frame that came last. */
export function lastFrame(): HTMLIFrameElement {
  const frame = frames().at(-1);
  if (!frame) throw new Error("There is no frame");
  return frame;
}

/** Both ends of a line, which jsdom has none of. What is said arrives at once. */
class Port {
  onmessage: ((event: { data: unknown }) => void) | null = null;
  other: Port | null = null;
  readonly heard: unknown[] = [];
  postMessage(data: unknown): void {
    this.other?.heard.push(data);
    this.other?.onmessage?.({ data });
  }
  close(): void {
    if (this.other) this.other.other = null;
  }
}

class Channel {
  readonly port1 = new Port();
  readonly port2 = new Port();
  constructor() {
    this.port1.other = this.port2;
    this.port2.other = this.port1;
  }
}

/** Every test of a frame begins with it. */
export const stubLines = (): void => void vi.stubGlobal("MessageChannel", Channel);

/** A source in a frame says something to the page around it, which is not for it. */
export function strays(frame: HTMLIFrameElement, data: unknown): void {
  act(() => {
    fireEvent(window, new MessageEvent("message", { data, source: frame.contentWindow }));
  });
}

const lines = new WeakMap<HTMLIFrameElement, { source: unknown; port: Port }>();

/** The empty page of a frame has come. Gives what it was handed, and its end of the line. */
export function ready(frame: HTMLIFrameElement): { source: unknown; port: Port } {
  const known = lines.get(frame);
  if (known) return known;
  const handed: { source: unknown; port: unknown }[] = [];
  const { contentWindow } = frame;
  if (!contentWindow) throw new Error("The frame is not in the page");
  contentWindow.postMessage = (source: unknown, _origin?: unknown, given?: unknown) =>
    void handed.push({ source, port: Array.isArray(given) ? given[0] : null });
  strays(frame, { is: "ready" });
  const [first] = handed;
  if (!(first?.port instanceof Port)) throw new Error("It was handed nothing");
  const line = { source: first.source, port: first.port };
  lines.set(frame, line);
  return line;
}

/** Something that the empty page says for us, over its line. */
export const says = (frame: HTMLIFrameElement, data: unknown): void =>
  act(() => ready(frame).port.postMessage(data));

/** The empty page comes, reads the source, and shows it so high. */
export function comes(frame: HTMLIFrameElement, height = 100, hasScript = false): void {
  says(frame, { is: "drawn", hasScript });
  says(frame, { is: "height", height });
}
