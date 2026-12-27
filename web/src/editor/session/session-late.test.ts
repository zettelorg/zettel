import type { Editor } from "@tiptap/core";
import { act } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import * as Y from "yjs";

import { deleteBlocks, moveDown, moveUp } from "../flat/moving";
import { indent } from "../flat/nesting";
import { select } from "../fuzz/client";
import { HOLD_MS } from "./late";
import { FakeServer } from "./testing/fake-server";
import { openView } from "./testing/view";

afterEach(() => vi.useRealTimers());

/** Ana's page has started over, and the server takes its time with the new document. */
async function givenUp(options: ConstructorParameters<typeof FakeServer>[0] = {}, unsent = "") {
  vi.useFakeTimers();
  const server = new FakeServer(options);
  const ana = openView(server);
  await server.quiet(false);
  const first = ana.session.document.clientID;
  if (unsent !== "") {
    ana.type(0, 5, unsent);
    await server.quiet(false);
  }
  server.isAnswering = false;
  server.startOver();
  await server.quiet(false);
  const answer = async () => {
    server.answer();
    await server.quiet(false);
  };
  /** What is on offer of the document that was given up first, as the board has it: the last word. */
  const offered = () => ana.offers.findLast(({ document }) => document === first);
  return { server, ana, late: ana.session.late, answer, offered };
}

describe("a document that was given up a moment ago", () => {
  it("takes typing, which counts as words that are not saved", async () => {
    const { ana, late } = await givenUp();
    expect(ana.session.view.typing).toBe("held");
    expect(late.unsent).toBeNull();
    ana.type(0, 5, "x");
    expect(ana.lines()).toEqual(["firstx", "second"]);
    expect(late.unsent).toEqual({ text: "firstx", others: 0 });
    // Nothing of it is sent: this document has no server any more.
    expect(ana.session.hasUnsent).toBe(false);
    expect(ana.offers).toEqual([]);
  });

  it("puts what was typed on offer when the next document has its text, and types nothing again", async () => {
    const { server, ana, late, answer, offered } = await givenUp();
    ana.type(0, 5, "x");
    await answer();
    expect(ana.session.view.typing).toBe("open");
    expect(offered()).toMatchObject({ why: "started_over", text: "firstx", others: 0 });
    expect(late.unsent).toBeNull();
    // Where the words belong in this document, only the person knows.
    expect(ana.lines()).toEqual(["first", "second"]);
    expect(server.text()).toEqual(["first", "second"]);
    expect(ana.save()).toEqual({ is: "saved" });
  });

  it("offers nothing when nothing was typed", async () => {
    const { ana, answer } = await givenUp();
    await answer();
    await vi.advanceTimersByTimeAsync(HOLD_MS);
    expect(ana.offers).toEqual([]);
  });

  it("takes typing for a second, and then shows what it took", async () => {
    const { ana, late, offered } = await givenUp();
    ana.type(0, 5, "x");
    await vi.advanceTimersByTimeAsync(HOLD_MS - 1);
    expect(ana.session.view.typing).toBe("held");
    await vi.advanceTimersByTimeAsync(1);
    expect(ana.session.view.typing).toBe("closed");
    expect(offered()).toMatchObject({ why: "started_over", text: "firstx" });
    expect(late.unsent).toBeNull();
  });

  it("shows what is typed late in one offer with what was unsent before, under its reason", async () => {
    vi.useFakeTimers();
    const server = new FakeServer({ autosave: false });
    const ana = openView(server);
    await server.quiet(false);
    ana.type(1, 6, " before");
    await server.quiet(false);
    server.isAnswering = false;
    server.claimsNext = true;
    server.closeAll(4409);
    await server.quiet(false);
    expect(ana.offers.map(({ why, text }) => [why, text])).toEqual([["id_taken", " before"]]);
    ana.type(0, 5, " after");
    await vi.advanceTimersByTimeAsync(HOLD_MS);
    expect(ana.offers).toHaveLength(2);
    expect(ana.offers.at(-1)).toMatchObject({ why: "id_taken", text: " after\n before" });
    expect(ana.offers.at(-1)?.document).toBe(ana.offers[0]?.document);
  });

  /** What can happen to the page in that second, after the words were typed. */
  const ENDS: Record<string, (server: FakeServer) => void> = {
    "the page starts over once more (4412)": (server) => server.startOver(),
    "its client id is somebody else's (4409)": (server) => server.closeAll(4409),
    "the page may not be read any more (4403)": (server) => server.closeAll(4403),
    "the page is gone (4404)": (server) => server.closeAll(4404),
    "the session ends (4401)": (server) => server.closeAll(4401),
    "the page stops (4400)": (server) => server.closeAll(4400),
    "the text cannot be read (4410)": (server) => server.closeAll(4410),
    "the page is full (4413)": (server) => server.closeAll(4413),
    "the page is too large for this server (4507)": (server) => server.closeAll(4507),
    "the app is too old (4426)": (server) => server.closeAll(4426),
    "there is no room (4429)": (server) => server.closeAll(4429),
    "the connection breaks (1006)": (server) => server.closeAll(1006),
    "the server restarts (1012)": (server) => server.closeAll(1012),
  };

  it.each(Object.entries(ENDS))("%s: the offer has the words", async (_name, end) => {
    const { server, ana, offered } = await givenUp();
    ana.type(0, 5, " important words");
    end(server);
    await server.quiet(false);
    await vi.advanceTimersByTimeAsync(HOLD_MS);
    expect(offered()?.text).toBe(" important words");
    expect(ana.session.late.unsent).toBeNull();
  });

  it.each(Object.entries(ENDS))("%s, twice: the offer has the words", async (_name, end) => {
    const { server, ana, offered } = await givenUp();
    ana.type(0, 5, " important words");
    end(server);
    await server.quiet(false);
    end(server);
    ana.session.wake();
    await server.quiet(false);
    await vi.advanceTimersByTimeAsync(HOLD_MS);
    expect(offered()?.text).toBe(" important words");
  });

  it("offers no words of a block that was only moved: its text is on the page", async () => {
    const { ana, late, answer, offered } = await givenUp();
    act(() => {
      select({ editor: ana.editor }, 1, 3);
      moveUp(ana.editor.state, (tr) => ana.editor.view.dispatch(tr));
    });
    expect(ana.lines()).toEqual(["second", "first"]);
    expect(late.unsent?.text).toBe("");
    await answer();
    // That it was moved is a change, and that is said. There is nothing to copy.
    expect(offered()?.text).toBe("");
    expect(offered()?.others).toBeGreaterThan(0);
  });

  /** What somebody can do to the lines of a page without typing a letter. */
  const WITHOUT_TYPING: Record<string, (editor: Editor) => void> = {
    "moves the line down": (editor) => {
      select({ editor }, 0, 2);
      moveDown(editor.state, (tr) => editor.view.dispatch(tr));
    },
    "moves the line below it up": (editor) => {
      select({ editor }, 1, 2);
      moveUp(editor.state, (tr) => editor.view.dispatch(tr));
    },
    "moves the line down and up again": (editor) => {
      select({ editor }, 0, 2);
      moveDown(editor.state, (tr) => editor.view.dispatch(tr));
      moveUp(editor.state, (tr) => editor.view.dispatch(tr));
    },
    "indents the line below it": (editor) => {
      select({ editor }, 1, 2);
      indent(editor.state, (tr) => editor.view.dispatch(tr));
    },
    "splits the line in front of the words": (editor) => {
      select({ editor }, 0, 5);
      editor.commands.keyboardShortcut("Enter");
    },
    "joins the line below to it": (editor) => {
      select({ editor }, 1, 0);
      editor.commands.keyboardShortcut("Backspace");
    },
    "deletes the line below it": (editor) => {
      select({ editor }, 1, 2);
      deleteBlocks(editor.state, (tr) => editor.view.dispatch(tr));
    },
  };

  it.each(Object.entries(WITHOUT_TYPING))(
    "somebody %s, with words unsent from before: the offer still has them",
    async (_name, change) => {
      const { server, ana, offered } = await givenUp({ autosave: false }, " UNSENT");
      expect(offered()?.text).toBe(" UNSENT");
      act(() => change(ana.editor));
      // It did something: else this would say nothing.
      expect(ana.session.late.unsent).not.toBeNull();
      await server.quiet(false);
      await vi.advanceTimersByTimeAsync(HOLD_MS);
      expect(offered()?.text).toContain(" UNSENT");
    },
  );

  it("names a file and a picture that were put in late: they are gone with the document", async () => {
    const { ana, answer, offered } = await givenUp();
    act(() => {
      ana.editor.commands.insertContentAt(0, [
        { type: "file", attrs: { id: "f1", fileId: "1", name: "plan.pdf" } },
        { type: "image", attrs: { id: "i1", fileId: "2", alt: "The plot in December" } },
        { type: "image", attrs: { id: "i2", fileId: "3" } },
      ]);
    });
    await answer();
    expect(offered()?.text).toBe("File: plan.pdf\nPicture: The plot in December\nA picture");
  });

  it("keeps to its own document, whatever else is given up while it lasts", async () => {
    const { ana, late, offered } = await givenUp();
    ana.type(0, 5, " important words");
    // A document that nobody has seen, with a reason of its own.
    late.begin(new Y.Doc(), "restored", []);
    await vi.advanceTimersByTimeAsync(HOLD_MS);
    expect(offered()).toMatchObject({ why: "started_over", text: " important words" });
  });

  it("is over at once when the session ends: the words are on offer before anybody is asked to sign in", async () => {
    const { server, ana, offered } = await givenUp();
    ana.type(0, 5, " important words");
    server.closeAll(4401);
    await server.quiet(false);
    // Not a moment later, behind the question.
    expect(offered()?.text).toBe(" important words");
    expect(ana.session.view.typing).toBe("closed");
  });

  it("is still the one on screen when the page starts over a second time", async () => {
    const { server, ana, late } = await givenUp();
    ana.type(0, 5, "x");
    server.isAnswering = true;
    server.startOver();
    server.isAnswering = false;
    ana.session.wake();
    await server.quiet(false);
    expect(ana.lines()).toEqual(["firstx", "second"]);
    expect(late.unsent).toEqual({ text: "firstx", others: 0 });
  });

  it("takes nothing from somebody who may only read", async () => {
    vi.useFakeTimers();
    const server = new FakeServer();
    const reader = openView(server, { level: "view" });
    await server.quiet(false);
    server.isAnswering = false;
    server.startOver();
    await server.quiet(false);
    expect(reader.session.view.typing).toBe("closed");
  });
});
