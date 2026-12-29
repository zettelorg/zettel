import type { JSONContent } from "@tiptap/core";
import { storedPage } from "../../fuzz/seed";
import { fetched } from "../lazy";
import { type OpenPage, openStored } from "../testing";
import { sharedShown } from "./lazy";

export { comes, frames, lastFrame, ready, says } from "@/test/frames";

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
