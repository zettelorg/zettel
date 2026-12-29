import { screen, within } from "@testing-library/react";

import { draw, type Drawing } from "@/ui/shown/diagram/draw";
import type { Mistake } from "@/ui/shown/diagram/mistake";

import { whenTestEnds } from "./rest";

/** What the tests of diagrams share, wherever one is only read. */

export const FLOW = "flowchart LR\nA[Start] --> B[Done]";

/** The picture of a source, drawn as the app draws it. Throws when there is none. */
export async function drawingOf(source: string): Promise<Drawing> {
  const got = await draw(source, "light").drawn;
  if (got.is !== "drawn") throw new Error(`No picture: ${JSON.stringify(got.mistake)}`);
  return got.drawing;
}

/** Why a source has no picture. Throws when it has one. */
export async function mistakeIn(source: string): Promise<Mistake> {
  const got = await draw(source, "light").drawn;
  if (got.is === "drawn") throw new Error("There is a picture");
  return got.mistake;
}

/** The buttons that show a diagram large: one for each picture in the text. */
export const pictures = (place: HTMLElement = document.body): HTMLElement[] =>
  within(place).queryAllByRole("button", { name: /Show it large\.$/ });

/** What a picture is drawn of, which is in its address, since it is an image. */
export const drawnIn = (button: HTMLElement | undefined): string =>
  decodeURIComponent(button?.querySelector("img")?.getAttribute("src") ?? "");

/** The first picture, once it is there. */
export async function picture(place: HTMLElement = document.body): Promise<string> {
  return drawnIn(await within(place).findByRole("button", { name: /Show it large\.$/ }));
}

/** A picture as the elements that it is made of, which no page ever has as its own. */
export const partsOf = (drawn: string): Document =>
  new DOMParser().parseFromString(
    drawn.replace(/^data:image\/svg\+xml;charset=utf-8,/, ""),
    "image/svg+xml",
  );

/**
 * Notes every element that comes into the document from now on and matches, also one that is gone
 * again a moment later. Returns how to ask for them.
 */
export function watchAdded(selector: string): () => Element[] {
  const found: Element[] = [];
  const look = (records: MutationRecord[]) => {
    for (const { addedNodes } of records) {
      for (const node of addedNodes) {
        if (!(node instanceof Element)) continue;
        if (node.matches(selector)) found.push(node);
        found.push(...node.querySelectorAll(selector));
      }
    }
  };
  const observer = new MutationObserver(look);
  observer.observe(document, { childList: true, subtree: true });
  whenTestEnds(() => observer.disconnect());
  return () => {
    look(observer.takeRecords());
    return found;
  };
}

/** Whether a picture was ever shown in another way than as an image, by anything in the document. */
export const NOT_AN_IMAGE = "script, iframe, object, embed, foreignObject, svg image, svg a";

export const stillLoading = () => screen.queryByRole("status", { name: "Loading the diagram" });
