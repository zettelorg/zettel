import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { AllSelection } from "@tiptap/pm/state";
import { describe, expect, it, vi } from "vitest";

import { caret, caretAt, press, shown, typeText, type OpenPage } from "../testing";
import { LANGUAGES, languageOf } from "./languages";
import { closeCodePagesAfterEach, openCodePage, openCodePair } from "./testing";
import { tokenize } from "./tokenizer";
import { kindOf, type Tokenize } from "./tokens";

closeCodePagesAfterEach();

const RUST = "// hi\nfn main() { let x = 1; }";

/** A block as the lines of a page name it, with the language set afterwards. */
function withLanguage(page: OpenPage, index: number, language: string | null): void {
  const { state, view } = page.editor;
  let pos = 0;
  for (let at = 0; at < index; at++) pos += state.doc.child(at).nodeSize;
  act(() => {
    view.dispatch(state.tr.setNodeAttribute(pos, "language", language));
  });
}

const code = ({ editor }: OpenPage, index = 0) => {
  const block = editor.view.dom.querySelectorAll<HTMLElement>('[data-block="codeBlock"]')[index];
  if (!block) throw new Error(`There is no code block ${index}`);
  return block;
};

/** The coloured pieces of a block, as `kind:text`. */
const pieces = (page: OpenPage, index = 0): string[] =>
  [...code(page, index).querySelectorAll("code [class^=tok-]")].map(
    (piece) => `${piece.className.slice(4)}:${piece.textContent}`,
  );

/** A way to fetch the grammars that a test ends itself, and that counts what is read. */
function slowLoad() {
  const reads = vi.fn<Tokenize>(tokenize);
  let arrive: () => void = () => undefined;
  const fetched = new Promise<Tokenize>((resolve) => {
    arrive = () => resolve(reads);
  });
  const load = vi.fn(() => fetched);
  const finish = async () => {
    await act(async () => {
      arrive();
      await fetched;
    });
  };
  return { load, reads, finish };
}

describe("the languages", () => {
  it("are found by the name a block stores, by other names for them, and in any case", () => {
    expect(languageOf("rust")?.label).toBe("Rust");
    expect(languageOf("TS")?.name).toBe("typescript");
    expect(languageOf(" c++ ")?.grammar).toBe("cpp");
    expect(languageOf("toml")?.grammar).toBe("ini");
    expect(languageOf("brainfuck")).toBeNull();
    expect(languageOf(null)).toBeNull();
    expect(languageOf(7)).toBeNull();
  });

  it("each have a grammar that reads code, and no name twice", () => {
    const names = LANGUAGES.flatMap(({ name, aliases }) => [name, ...aliases]);
    expect(new Set(names).size).toBe(names.length);
    for (const { grammar } of LANGUAGES) expect(() => tokenize(grammar, "a = 1")).not.toThrow();
  });

  it("are read into pieces that lie in order and inside the code", () => {
    const tokens = tokenize("rust", RUST);
    expect(tokens.map(({ from, to, kind }) => `${kind}:${RUST.slice(from, to)}`)).toEqual([
      "comment:// hi",
      "keyword:fn",
      "title:main",
      "keyword:let",
      "attr:x",
      "number:1",
    ]);
    // A piece inside another is the inner one: the name in a tag, not the tag around it.
    expect(tokenize("xml", "<b id='x'>").map(({ kind }) => kind)).toContain("title");
    expect(kindOf("hljs-keyword")).toBe("keyword");
    expect(kindOf("function_")).toBeNull();
    expect(kindOf("hljs-subst")).toBeNull();
  });
});

describe("code in colours", () => {
  it("is plain until the grammars have arrived, and fetches them once", async () => {
    const { load, finish } = slowLoad();
    const page = openCodePage(["codeBlock:x", "codeBlock:y"], { load });
    expect(load).not.toHaveBeenCalled();
    withLanguage(page, 0, "rust");
    caretAt(page, [0, 1]);
    typeText(page, " // a");
    expect(load).toHaveBeenCalledTimes(1);
    expect(pieces(page)).toEqual([]);
    await finish();
    expect(pieces(page)).toEqual(["comment:// a"]);
    withLanguage(page, 1, "python");
    expect(load).toHaveBeenCalledTimes(1);
  });

  it("fetches the grammars as a file of their own when nothing else is said", async () => {
    const page = openCodePage(["codeBlock:let x = 1;"]);
    expect(pieces(page)).toEqual([]);
    withLanguage(page, 0, "rust");
    await waitFor(() => expect(pieces(page)).toEqual(["keyword:let", "attr:x", "number:1"]));
  });

  it("never fetches them for a page without code in a language", () => {
    const { load } = slowLoad();
    const page = openCodePage(["text", "codeBlock:x = 1"], { load });
    caretAt(page, [1, 0]);
    typeText(page, "y");
    withLanguage(page, 1, "klingon");
    expect(load).not.toHaveBeenCalled();
  });

  it("reads only the block that changed: a key in a paragraph reads nothing", async () => {
    const { load, reads, finish } = slowLoad();
    const page = openCodePage(["text", "codeBlock:let a = 1;", "codeBlock:let b = 2;"], { load });
    withLanguage(page, 1, "rust");
    withLanguage(page, 2, "rust");
    await finish();
    expect(pieces(page, 0)).toEqual(["keyword:let", "attr:a", "number:1"]);
    const before = reads.mock.calls.length;
    caretAt(page, [0, 4]);
    typeText(page, " more");
    press(page, "Enter");
    expect(reads.mock.calls.length).toBe(before);
    // The pieces moved down with their code.
    expect(pieces(page, 0)).toEqual(["keyword:let", "attr:a", "number:1"]);
    caretAt(page, [3, 9]);
    typeText(page, "0");
    expect(reads.mock.calls.length).toBe(before + 1);
    expect(pieces(page, 1)).toEqual(["keyword:let", "attr:b", "number:20"]);
    expect(pieces(page, 0)).toEqual(["keyword:let", "attr:a", "number:1"]);
  });

  it("follows the language, and shows an unknown one and very long code plain", async () => {
    const { load, reads, finish } = slowLoad();
    const page = openCodePage(["codeBlock:# x = 1"], { load });
    withLanguage(page, 0, "python");
    await finish();
    expect(pieces(page)).toEqual(["comment:# x = 1"]);
    withLanguage(page, 0, "markdown");
    expect(pieces(page)).toEqual(["title:# x = 1"]);
    withLanguage(page, 0, "klingon");
    expect(pieces(page)).toEqual([]);
    withLanguage(page, 0, null);
    expect(pieces(page)).toEqual([]);
    const sofar = reads.mock.calls.length;
    const long = openCodePage([`codeBlock:${"let a = 1;\n".repeat(2000)}`], { load });
    withLanguage(long, 0, "rust");
    expect(pieces(long)).toEqual([]);
    expect(reads.mock.calls.length).toBe(sofar);
  });
});

describe("the head of a code block", () => {
  it("names its controls, and shows the language the block stores", () => {
    const page = openCodePage(["codeBlock:x"]);
    withLanguage(page, 0, "ts");
    const head = within(code(page));
    expect(head.getByRole("combobox", { name: "Language" })).toHaveTextContent("TypeScript");
    expect(head.getByRole("button", { name: "Copy code" })).toBeInTheDocument();
    withLanguage(page, 0, "klingon");
    expect(head.getByRole("combobox", { name: "Language" })).toHaveTextContent("klingon");
    withLanguage(page, 0, null);
    expect(head.getByRole("combobox", { name: "Language" })).toHaveTextContent("Plain text");
  });

  it("changes the language as one attribute: the element and somebody's typing stay", async () => {
    const { a, b, sync } = openCodePair(["codeBlock:let x = 1;"]);
    const element = code(a);
    const text = element.querySelector("code");
    caretAt(b, [0, 10], [0, 10], { focus: false });
    typeText(b, " // b");
    await userEvent.click(within(element).getByRole("combobox", { name: "Language" }));
    await userEvent.click(await screen.findByRole("option", { name: "Rust" }));
    sync();
    for (const page of [a, b]) {
      expect(shown(page)).toEqual(["codeBlock:let x = 1; // b"]);
      expect(page.editor.state.doc.firstChild?.attrs).toMatchObject({ id: "b0", language: "rust" });
    }
    expect(code(a)).toBe(element);
    expect(element.querySelector("code")).toBe(text);
    await userEvent.click(within(element).getByRole("combobox", { name: "Language" }));
    await userEvent.click(await screen.findByRole("option", { name: "Plain text" }));
    expect(a.editor.state.doc.firstChild?.attrs["language"]).toBeNull();
  });

  it("changes the language as a step of its own, and not for somebody who may only read", async () => {
    const page = openCodePage(["codeBlock:let x"]);
    caretAt(page, [0, 5]);
    typeText(page, " = 1;");
    const language = () => within(code(page)).getByRole("combobox", { name: "Language" });
    await userEvent.click(language());
    await userEvent.click(await screen.findByRole("option", { name: "Rust" }));
    act(() => {
      page.editor.commands.undo();
    });
    // The language goes back, the code that was typed just before stays.
    expect(shown(page)).toEqual(["codeBlock:let x = 1;"]);
    expect(page.editor.state.doc.firstChild?.attrs["language"]).toBeNull();
    act(() => page.editor.setEditable(false));
    expect(language()).toBeDisabled();
    expect(within(code(page)).getByRole("button", { name: "Copy code" })).toBeEnabled();
  });

  it("copies the code and says so", async () => {
    const user = userEvent.setup();
    const page = openCodePage(["codeBlock:let x = 1;"]);
    const head = within(code(page));
    await user.click(head.getByRole("button", { name: "Copy code" }));
    await waitFor(() => expect(head.getByRole("status")).toHaveTextContent("Copied"));
    expect(await navigator.clipboard.readText()).toBe("let x = 1;");
  });

  it("selects the code and names the keys where the browser offers no clipboard", async () => {
    const user = userEvent.setup();
    const page = openCodePage(["a", "codeBlock:let x = 1;"]);
    vi.spyOn(navigator.clipboard, "writeText").mockRejectedValue(new Error("not allowed"));
    const head = within(code(page));
    await user.click(head.getByRole("button", { name: "Copy code" }));
    await waitFor(() => expect(head.getByRole("status")).toHaveTextContent(/Press Ctrl\+C/));
    const { from, to } = page.editor.state.selection;
    expect(page.editor.state.doc.textBetween(from, to)).toBe("let x = 1;");
  });

  it("keeps its clicks and keys from the text, and always reads from the left", () => {
    const page = openCodePage(["codeBlock:x"]);
    const head = code(page).querySelector<HTMLElement>(".blk-part");
    expect(head?.contentEditable).toBe("false");
    expect(code(page).querySelector<HTMLElement>(".blk-code")?.dir).toBe("ltr");
    expect(code(page).querySelector("pre > code")?.textContent).toBe("x");
  });
});

describe("keys in code", () => {
  it("Tab is a tab at the caret", () => {
    const page = openCodePage(["codeBlock:ab"]);
    caretAt(page, [0, 1]);
    expect(press(page, "Tab")).toBe(true);
    expect(shown(page)).toEqual(["codeBlock:a\tb"]);
    expect(caret(page)).toEqual([0, 2]);
  });

  it("Tab and Shift-Tab move every selected line, and not one that is only touched", () => {
    const page = openCodePage(["codeBlock:a\nb\nc"]);
    caretAt(page, [0, 0], [0, 4]);
    press(page, "Tab");
    expect(shown(page)).toEqual(["codeBlock:\ta\n\tb\nc"]);
    press(page, "Shift-Tab");
    expect(shown(page)).toEqual(["codeBlock:a\nb\nc"]);
  });

  it("Shift-Tab takes a tab or up to four spaces from the line with the caret", () => {
    const page = openCodePage(["codeBlock:      a\n\t\tb\nc"]);
    caretAt(page, [0, 7]);
    press(page, "Shift-Tab");
    expect(shown(page)).toEqual(["codeBlock:  a\n\t\tb\nc"]);
    press(page, "Shift-Tab");
    caretAt(page, [0, 4]);
    press(page, "Shift-Tab");
    expect(shown(page)).toEqual(["codeBlock:a\n\tb\nc"]);
    // With nothing to take away the key does nothing, and does not move the block either.
    caretAt(page, [0, 5]);
    expect(press(page, "Shift-Tab")).toBe(true);
    expect(shown(page)).toEqual(["codeBlock:a\n\tb\nc"]);
  });

  it("Mod-A selects the code of the block, and leaves the page to the next Mod-A", () => {
    const page = openCodePage(["a", "codeBlock:let x;"]);
    caretAt(page, [1, 2]);
    expect(press(page, "Mod-a")).toBe(true);
    const { from, to } = page.editor.state.selection;
    expect(page.editor.state.doc.textBetween(from, to)).toBe("let x;");
    press(page, "Mod-a");
    expect(page.editor.state.selection).toBeInstanceOf(AllSelection);
  });

  it("are the keys of any block outside code", () => {
    const page = openCodePage(["a", "b"]);
    caretAt(page, [1, 0]);
    press(page, "Tab");
    expect(shown(page)).toEqual(["a", ">b"]);
  });
});
