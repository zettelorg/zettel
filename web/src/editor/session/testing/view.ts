import { Editor } from "@tiptap/core";
import type { Command } from "@tiptap/pm/state";

import { testId } from "@/test/ids";
import { whenTestEnds } from "@/test/rest";
import type { AccessLevel, PresentPerson } from "@/api/types";

import { pageBodyOptions } from "../../collab/body";
import { carets } from "../../extensions";
import { select } from "../../fuzz/client";
import type { CopyOffer } from "../copy-offer";
import type { PageAnswer } from "../machine";
import { type Body, Session } from "../session";
import type { Maker } from "../view";
import { ana, type FakeServer } from "./fake-server";

export const WORKSPACE = testId("WorkspaceId", 1);
export const PAGE = testId("PageId", 10);

export interface Viewing {
  who?: PresentPerson;
  /** Who made the page, as the tab has heard. */
  maker?: Maker;
  level?: AccessLevel;
  /** What the server says when it is asked for the page. */
  answer?: PageAnswer;
}

/**
 * Somebody with the page open: a session against the server of the tests, and the real editor on its
 * document from the moment the text is there, as the page shows it.
 */
export function openView(
  server: FakeServer,
  { who = ana, level = "edit", answer = "there", maker = "me" }: Viewing = {},
) {
  const offers: Omit<CopyOffer, "id">[] = [];
  const told = { signedOut: 0, asked: 0 };
  const session = new Session(WORKSPACE, PAGE, {
    connect: server.as(who, level),
    maker: () => maker,
    ask: () => {
      told.asked += 1;
      return Promise.resolve(answer);
    },
    // As the board has it: an offer that says just what the last one of its document said is no news.
    offer: (offer) => {
      const last = offers.findLast((one) => one.document === offer.document);
      const isNews =
        last?.why !== offer.why || last.text !== offer.text || last.others !== offer.others;
      if (isNews) offers.push(offer);
    },
    signedOut: () => {
      told.signedOut += 1;
    },
  });
  /** In the window, so that the text can have the focus, as it has for whoever types. */
  const place = () => {
    const element = document.createElement("div");
    document.body.append(element);
    return element;
  };
  let editor: Editor | null = null;
  let mounted: Body | null = null;
  const draw = () => {
    const { body, typing } = session.view;
    const editable = typing !== "closed";
    if (body !== mounted) {
      editor?.destroy();
      mounted = body;
      editor =
        body === null
          ? null
          : new Editor({
              ...pageBodyOptions,
              element: place(),
              extensions: [...body.extensions, carets(body)],
              editable,
            });
    }
    if (editor && editor.isEditable !== editable) editor.setEditable(editable);
  };
  session.subscribe(draw);
  draw();
  const detach = session.attach();
  const shown = (): Editor => {
    if (editor === null) throw new Error("The page shows no text");
    return editor;
  };
  const view = {
    session,
    offers,
    told,
    get editor() {
      return shown();
    },
    get hasText() {
      return editor !== null;
    },
    /** The page as it reads, block by block. */
    lines: (): string[] => {
      const lines: string[] = [];
      shown().state.doc.forEach((node) => lines.push(node.textContent));
      return lines;
    },
    type: (line: number, offset: number, text: string): void => {
      select({ editor: shown() }, line, offset);
      shown().view.dispatch(shown().state.tr.insertText(text));
    },
    /** Runs a command with the caret in `line`. */
    run: (line: number, command: Command): void => {
      select({ editor: shown() }, line, 0);
      command(shown().state, (tr) => shown().view.dispatch(tr), shown().view);
    },
    save: () => session.view.save,
    close: () => {
      detach();
      editor?.destroy();
      editor = null;
      session.close();
    },
  };
  whenTestEnds(() => view.close());
  return view;
}

export type PageView = ReturnType<typeof openView>;
