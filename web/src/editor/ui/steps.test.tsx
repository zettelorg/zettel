import { act, fireEvent, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, it, vi } from "vitest";

import { ApiError } from "@/api/errors";
import { testId } from "@/test/ids";

import { turnInto } from "../flat/turnInto";
import { pasteText } from "../fuzz/client";
import {
  fakeFiles,
  fileNumber,
  line,
  pageOf,
  pasteFiles,
  picture,
  png,
  settle,
  stubPreviews,
} from "./files/testing";
import { applyLink, paintText, toggleMark } from "./format/marks";
import { addBelow, onBlock, paint } from "./handle/actions";
import { dropBlocks } from "./handle/dragged";
import type { PageDirectory } from "./pages/directory";
import { replaceMarked } from "./help/apply";
import { runAsStep, STEPS, type StepName } from "./steps";
import { runTableAction, TABLE_ACTIONS } from "./table/actions";
import {
  caretAt,
  closePagesAfterEach,
  openPage,
  openStored,
  press,
  typeText,
  type OpenPage,
} from "./testing";

closePagesAfterEach();

/**
 * Everything that is a step of undo, one row each: something is typed, the step follows at once, and
 * one undo takes back the step and nothing of what was typed. A step without a row does not compile.
 */
interface Row {
  /** The page, with the caret in a line of text. Lines as `openPage` takes them, or a page made here. */
  open: readonly string[] | (() => OpenPage | Promise<OpenPage>);
  /** Where the caret is put in a page given as lines. */
  at?: [number, number];
  typed: string;
  act: (page: OpenPage) => void | Promise<void>;
  /** What one undo leaves when that is not the page as it was typed: the signs that made the step. */
  undone?: (page: OpenPage) => void;
}

const pages: PageDirectory = {
  find: () => null,
  subscribe: () => () => undefined,
  search: () => [{ id: testId("PageId", 5), title: "Close codes", icon: null, place: "" }],
  href: () => "",
  open: () => undefined,
  createSubpage: () => Promise.resolve(testId("PageId", 6)),
  people: {
    find: () => "Ben",
    subscribe: () => () => undefined,
    search: () => [{ id: testId("UserId", 2), name: "Ben", hint: "" }],
  },
};

const files = () =>
  fakeFiles([{ id: fileNumber(7), name: "cat.png", kind: "image", size_bytes: 4 }]);

/** A line "a" with the caret behind it, and a picture that has its file. */
function withPicture(): OpenPage {
  const page = openStored(pageOf(line("a"), picture({ fileId: fileNumber(7) })), {
    ui: [{ files: files().store }],
  });
  caretAt(page, [0, 1]);
  return page;
}

/** The same with a picture whose upload the server has refused. */
async function withRefusedPicture(): Promise<OpenPage> {
  stubPreviews();
  const fake = fakeFiles();
  const page = openStored(pageOf(line("a")), { ui: [{ files: fake.store }] });
  caretAt(page, [0, 1]);
  pasteFiles(page, [png()]);
  const body = {
    code: "payload_too_large",
    message: "Too large",
    field: null,
    made: null,
  } as const;
  act(() => fake.pending[0]?.fail(new ApiError(413, "Too large", body)));
  await settle();
  caretAt(page, [0, 1]);
  return page;
}

/** A table with the caret in its first cell. */
function withTable(): OpenPage {
  const page = openPage([""]);
  caretAt(page, [0, 0]);
  typeText(page, "/table");
  press(page, "Enter");
  return page;
}

/** An HTML block with the caret in its source. */
function withHtml(): OpenPage {
  const attrs = { id: "html", language: "html", view: "html" };
  const html = { type: "codeBlock", attrs, content: [{ type: "text", text: "a" }] };
  const page = openStored(pageOf(html));
  caretAt(page, [0, 1]);
  return page;
}

/** Marks the last `letters` letters of the first block. */
function mark(page: OpenPage, letters: number): void {
  const size = page.editor.state.doc.child(0).content.size;
  caretAt(page, [0, size - letters], [0, size]);
}

const run = (_page: OpenPage, change: () => void): void => {
  act(change);
};

/** What the browser does for a cut and for a drop, as ProseMirror dispatches it. */
function byBrowser({ editor }: OpenPage, event: "cut" | "drop", text = ""): void {
  act(() => {
    const { state, view } = editor;
    const tr = text === "" ? state.tr.deleteSelection() : state.tr.insertText(text);
    view.dispatch(tr.setMeta("uiEvent", event));
  });
}

const firstId = ({ editor }: OpenPage): string => String(editor.state.doc.child(0).attrs["id"]);
const text = (page: OpenPage, index = 0) => page.editor.state.doc.child(index).textContent;
const quote = turnInto({ kind: "quote" });

const ROWS: Record<StepName, Row> = {
  block: { open: [""], typed: "b /quote", act: (page) => void press(page, "Enter") },
  markdown: {
    open: [""],
    typed: "#",
    act: (page) => typeText(page, " "),
    undone: (page) => expect(text(page)).toBe("# "),
  },
  addBelow: {
    open: ["a"],
    typed: "b",
    act: (page) => run(page, () => addBelow(page.editor, "b0")),
  },
  turnInto: {
    open: ["a"],
    typed: "b",
    act: (page) => run(page, () => onBlock(page.editor, "b0", "turnInto", quote, "alone")),
  },
  blockColour: {
    open: ["callout:a"],
    typed: "b",
    act: (page) =>
      run(page, () => onBlock(page.editor, "b0", "blockColour", paint("rose"), "alone")),
  },
  duplicate: { open: ["a"], typed: "b", act: (page) => void press(page, "Mod-d") },
  moveUp: {
    open: ["x", "a"],
    at: [1, 1],
    typed: "b",
    act: (page) => void press(page, "Mod-Shift-ArrowUp"),
  },
  moveDown: {
    open: ["a", "x"],
    typed: "b",
    act: (page) => void press(page, "Mod-Shift-ArrowDown"),
  },
  indent: { open: ["x", "a"], at: [1, 1], typed: "b", act: (page) => void press(page, "Tab") },
  outdent: {
    open: ["x", ">a"],
    at: [1, 1],
    typed: "b",
    act: (page) => void press(page, "Shift-Tab"),
  },
  delete: {
    open: ["x", "a"],
    at: [1, 1],
    typed: "b",
    act: (page) => {
      press(page, "Escape");
      press(page, "Delete");
    },
  },
  dragBlocks: {
    open: ["x", "a"],
    at: [1, 1],
    typed: "b",
    act: (page) => run(page, () => dropBlocks(page.editor, ["b1"], { before: 0, indent: 0 })),
  },
  tick: { open: ["todo:a"], typed: "b", act: (page) => void press(page, "Mod-Enter") },
  language: {
    open: ["codeBlock:a"],
    typed: "b",
    act: async () => {
      await userEvent.click(screen.getByRole("combobox", { name: "Language" }));
      await userEvent.click(await screen.findByRole("option", { name: "Rust" }));
    },
  },
  longLines: {
    open: ["codeBlock:a"],
    typed: "b",
    act: () => userEvent.click(screen.getByRole("button", { name: "Wrap lines" })),
  },
  view: {
    open: withHtml,
    typed: "b",
    act: async () => {
      await userEvent.click(await screen.findByRole("button", { name: "HTML actions" }));
      await userEvent.click(await screen.findByRole("menuitem", { name: "Show as code" }));
    },
  },
  height: {
    open: withHtml,
    typed: "b",
    act: async () => {
      const handle = await screen.findByRole("slider", { name: "Height" });
      fireEvent.keyDown(handle, { key: "ArrowDown" });
    },
  },
  table: {
    open: withTable,
    typed: "b",
    act: (page) => {
      const below = TABLE_ACTIONS.find(({ id }) => id === "rowBelow");
      if (below) run(page, () => runTableAction(page.editor, below, firstId(page)));
    },
  },
  files: {
    open: () => {
      stubPreviews();
      const page = openStored(pageOf(line("a")), { ui: [{ files: fakeFiles().store }] });
      caretAt(page, [0, 1]);
      return page;
    },
    typed: "b",
    act: (page) => void pasteFiles(page, [png()]),
  },
  removeFile: {
    open: withRefusedPicture,
    typed: "b",
    act: () => userEvent.click(screen.getByRole("button", { name: "Remove" })),
  },
  width: {
    open: withPicture,
    typed: "b",
    act: () =>
      void fireEvent.keyDown(screen.getByRole("slider", { name: "Width" }), { key: "ArrowLeft" }),
  },
  align: {
    open: withPicture,
    typed: "b",
    act: () => userEvent.click(screen.getByRole("button", { name: "Centre" })),
  },
  description: {
    open: withPicture,
    typed: "b",
    act: async () => {
      const field = screen.getByRole("textbox", { name: "Description" });
      await userEvent.type(field, "A cat");
      fireEvent.blur(field);
    },
  },
  pageLink: { open: [""], typed: "b [[clo", act: (page) => void press(page, "Enter") },
  mention: { open: [""], typed: "b @be", act: (page) => void press(page, "Enter") },
  subpage: {
    open: [""],
    typed: "b /sub",
    act: async (page) => {
      press(page, "Enter");
      await settle();
    },
    // The typed words of the question went as part of asking; the page's block is the step.
    undone: (page) => expect(page.editor.state.doc.childCount).toBe(1),
  },
  mark: {
    open: ["a"],
    typed: " words",
    act: (page) => {
      mark(page, 5);
      run(page, () => toggleMark(page.editor, "bold"));
    },
  },
  markKey: {
    open: ["a"],
    typed: " words",
    act: (page) => {
      mark(page, 5);
      press(page, "Mod-b");
    },
  },
  textColour: {
    open: ["a"],
    typed: " words",
    act: (page) => {
      mark(page, 5);
      run(page, () => paintText(page.editor, "text", "rose"));
    },
  },
  link: {
    open: ["a"],
    typed: " words",
    act: (page) =>
      run(page, () => applyLink(page.editor, { from: 3, to: 8 }, "https://example.org/")),
  },
  typedLink: {
    open: [""],
    typed: "https://example.org/x",
    act: (page) => typeText(page, " "),
    undone: (page) => {
      expect(text(page)).toBe("https://example.org/x ");
      expect(page.editor.state.doc.child(0).firstChild?.marks).toEqual([]);
    },
  },
  paste: { open: ["a"], typed: "b", act: (page) => act(() => pasteText(page, " pasted")) },
  pasteLink: {
    open: ["a"],
    typed: " words",
    act: (page) => {
      mark(page, 5);
      act(() => pasteText(page, "https://example.org/"));
    },
  },
  cut: {
    open: ["a"],
    typed: " words",
    act: (page) => {
      mark(page, 5);
      byBrowser(page, "cut");
    },
  },
  dropText: { open: ["a"], typed: "b", act: (page) => byBrowser(page, "drop", " dropped") },
  help: {
    open: ["a"],
    typed: "b",
    act: (page) =>
      run(page, () => {
        const { editor } = page;
        runAsStep(editor, "help", (state, dispatch) => {
          const line = editor.schema.node("textBlock", null, editor.schema.text("suggested"));
          const tr = replaceMarked(state, { from: 1, to: 3 }, [line]);
          if (tr) dispatch?.(tr);
          return tr !== null;
        });
      }),
  },
};

async function opened({ open, at }: Row): Promise<OpenPage> {
  if (typeof open === "function") return open();
  const page = openPage(open, { ui: [{ pages }] });
  caretAt(page, at ?? [0, open[0]?.replace(/^.*:/, "").length ?? 0]);
  return page;
}

const whole = ({ editor }: OpenPage): string => JSON.stringify(editor.state.doc.toJSON());

it.each(STEPS)(
  "%s is one step: one undo takes it back, and nothing that was typed before",
  async (step) => {
    vi.spyOn(window, "open").mockReturnValue(null);
    const row = ROWS[step];
    const page = await opened(row);
    typeText(page, row.typed);
    const before = whole(page);
    await row.act(page);
    expect(whole(page), "the step changes the page").not.toBe(before);
    act(() => {
      page.editor.commands.undo();
    });
    if (row.undone) row.undone(page);
    else expect(whole(page)).toBe(before);
  },
);
