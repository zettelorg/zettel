import { act } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { caretAt, closePagesAfterEach, openPair, shown, typeText, type OpenPage } from "../testing";
import { gdocs } from "./fixtures/gdocs";
import { pastePlugin } from "./paste";
import { attributes, linkOn, openForPaste, paste, pastePlain, runs } from "./testing";

closePagesAfterEach();

describe("plain text", () => {
  it("is a paragraph for each line, and Markdown stays the text it is", () => {
    const page = openForPaste();
    pastePlain(page, "# Title\n- item\n\n1. first\n> quoted\n[ ] box\n```\ncode\n```");
    expect(shown(page)).toEqual([
      "# Title",
      "- item",
      "1. first",
      "> quoted",
      "[ ] box",
      "```",
      "code",
      "```",
    ]);
  });

  it("keeps its lines in a code block", () => {
    const page = openForPaste(["codeBlock:"]);
    pastePlain(page, "a\n  b\n\nc");
    expect(shown(page)).toEqual(["codeBlock:a\n  b\n\nc"]);
  });
});

describe("an address that is pasted alone", () => {
  it("is a link where the caret is, and one undo takes it away", () => {
    const page = openForPaste(["see "]);
    caretAt(page, [0, 4]);
    pastePlain(page, "https://example.org/a");
    expect(runs(page, 0)).toEqual(["see ", "https://example.org/a:link"]);
    expect(linkOn(page, "https://example.org/a")).toBe("https://example.org/a");
    typeText(page, " and");
    expect(runs(page, 0).at(-1)).toBe(" and");
    act(() => {
      page.editor.commands.undo();
      page.editor.commands.undo();
    });
    expect(shown(page)).toEqual(["see "]);
  });

  it("gets its scheme, and keeps the words that were pasted", () => {
    const page = openForPaste();
    pastePlain(page, "www.example.org");
    expect(linkOn(page, "www.example.org")).toBe("https://www.example.org");
    const mail = openForPaste();
    pastePlain(mail, "ana@example.org");
    expect(linkOn(mail, "ana@example.org")).toBe("mailto:ana@example.org");
  });

  it("goes on the words that are marked, which stay the words they were", () => {
    const { a, b, sync } = openPair(["read the manual now"]);
    act(() => {
      a.editor.registerPlugin(pastePlugin(a.editor, null));
    });
    caretAt(a, [0, 5], [0, 15]);
    // Somebody else writes in the marked words at that moment.
    caretAt(b, [0, 8], [0, 8], { focus: false });
    typeText(b, " fine");
    pastePlain(a, "https://example.org/manual");
    sync();
    for (const page of [a, b] satisfies OpenPage[]) {
      expect(shown(page)).toEqual(["read the fine manual now"]);
      expect(runs(page, 0).at(0)).toBe("read ");
      expect(runs(page, 0).at(-1)).toBe(" now");
    }
    // What the other person wrote may or may not be part of the link; the marked words are.
    const linked = runs(a, 0)
      .filter((run) => run.endsWith(":link"))
      .join("");
    expect(linked).toContain("the");
    expect(linked).toContain("manual");
    expect(runs(b, 0)).toEqual(runs(a, 0));
  });

  it("is text in code, and among other words", () => {
    const code = openForPaste(["codeBlock:"]);
    pastePlain(code, "https://example.org");
    expect(shown(code)).toEqual(["codeBlock:https://example.org"]);
    expect(code.editor.state.doc.firstChild?.firstChild?.marks).toEqual([]);
    const page = openForPaste();
    pastePlain(page, "go to https://example.org now");
    expect(runs(page, 0)).toEqual(["go to https://example.org now"]);
    const name = openForPaste();
    pastePlain(name, "notes.txt");
    expect(runs(name, 0)).toEqual(["notes.txt"]);
  });
});

describe("the ids of pasted blocks", () => {
  it("are new ones, whatever the HTML says", () => {
    const page = openForPaste(["a", "b"]);
    caretAt(page, [1, 1]);
    paste(
      page,
      '<div data-kind="paragraph" data-id="b0">x</div><div data-kind="todo" data-id="b0">y</div><p id="b1" data-id="b1">z</p>',
    );
    const ids = attributes(page, "id").flat();
    expect(shown(page)).toEqual(["a", "bx", "todo:y", "z"]);
    expect(new Set(ids).size).toBe(ids.length);
    expect(ids.every((id) => typeof id === "string" && id !== "")).toBe(true);
    expect(ids.filter((id) => id === "b0")).toHaveLength(1);
    expect(ids.filter((id) => id === "b1")).toHaveLength(1);
  });
});

describe("somebody types in a block while another pastes into it", () => {
  it("keeps the typed words and everything pasted, the same for both", () => {
    const { a, b, sync } = openPair(["start ", "end"]);
    act(() => {
      a.editor.registerPlugin(pastePlugin(a.editor, null));
    });
    caretAt(a, [0, 6]);
    caretAt(b, [0, 0], [0, 0], { focus: false });
    typeText(b, "typed ");
    paste(a, gdocs);
    sync();
    expect(shown(a)).toEqual(shown(b));
    const all = shown(a).join("|");
    expect(all).toContain("typed ");
    expect(all).toContain("Trip plan");
    expect(all).toContain("todo:Book the hotel");
    expect(shown(a).at(-1)).toBe("end");
    const ids = attributes(a, "id").flat();
    expect(new Set(ids).size).toBe(ids.length);
  });
});
