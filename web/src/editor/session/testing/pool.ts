import { Editor } from "@tiptap/core";

import { testId } from "@/test/ids";
import { whenTestEnds } from "@/test/rest";

import { pageBodyOptions } from "../../collab/body";
import { select } from "../../fuzz/client";
import { board } from "../board";
import type { PageAnswer } from "../machine";
import { Pool } from "../pool";
import type { Session } from "../session";
import { FakeSite } from "./fake-site";

export const W = testId("WorkspaceId", 1);
export const page = (n: number) => testId("PageId", n);

/** `answer`: what the server says when it is asked for a page whose socket keeps closing. */
export function openPool(answer: PageAnswer = "there") {
  const site = new FakeSite();
  const pool = new Pool({ connect: site.connect, ask: () => Promise.resolve(answer) });
  whenTestEnds(() => {
    pool.destroy();
    board.erase();
  });
  return { site, pool };
}

/** Types into the first line of a page that is open, as its editor would. */
export function typeInto(session: Session, text: string): void {
  const { body } = session.view;
  if (body === null) throw new Error("The page has no text");
  const editor = new Editor({
    ...pageBodyOptions,
    element: document.createElement("div"),
    extensions: body.extensions,
  });
  select({ editor }, 0, 5);
  editor.view.dispatch(editor.state.tr.insertText(text));
  editor.destroy();
}

/** How many of the pages that these tests open are open. */
export const openPages = (pool: Pool): number =>
  Array.from({ length: 60 }, (_, n) => pool.get(page(n))).filter((session) => session !== null)
    .length;
