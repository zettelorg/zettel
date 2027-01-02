import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { drawn } from "@/test/drawn";
import { LANGUAGES, languageOf } from "@/ui/shown/code/languages";
import { WHY_PLAIN } from "@/ui/shown/code/plain";
import { tokenize } from "@/ui/shown/code/tokenizer";
import { kindOf, type Tokenize } from "@/ui/shown/code/tokens";

import { caretAt, press, shown, typeText, type OpenPage } from "../testing";
import { closeCodePagesAfterEach, openCodePage, openCodePair } from "./testing";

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
    await waitFor(() => expect(pieces(page)).toEqual(["comment:// a"]));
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
    await waitFor(() => expect(pieces(page, 1)).toEqual(["keyword:let", "attr:b", "number:2"]));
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
    await waitFor(() => expect(pieces(page)).toEqual(["comment:# x = 1"]));
    withLanguage(page, 0, "markdown");
    expect(pieces(page)).toEqual(["title:# x = 1"]);
    withLanguage(page, 0, "klingon");
    expect(pieces(page)).toEqual([]);
    withLanguage(page, 0, null);
    expect(pieces(page)).toEqual([]);
    const sofar = reads.mock.calls.length;
    const long = openCodePage([`codeBlock:${"let a = 1;\n".repeat(2000)}`], { load });
    withLanguage(long, 0, "rust");
    await drawn();
    expect(pieces(long)).toEqual([]);
    expect(within(code(long)).getByText(WHY_PLAIN.long)).toBeInTheDocument();
    withLanguage(long, 0, "klingon");
    expect(within(code(long)).queryByText(WHY_PLAIN.long)).not.toBeInTheDocument();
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

  /** Types as a keyboard does: into the text when the focus is there, else into whatever has it. */
  async function keys(page: OpenPage, text: string): Promise<void> {
    if (page.editor.view.hasFocus()) typeText(page, text);
    else await userEvent.keyboard(text);
  }

  /** Types in the open list. What is typed sooner after the click than anybody can is the button's. */
  async function chooseGo(): Promise<void> {
    const list = await screen.findByRole("listbox");
    await waitFor(() => expect(list.contains(document.activeElement)).toBe(true));
    await userEvent.keyboard("go");
    await waitFor(() => expect(document.activeElement).toHaveTextContent("Go"));
    await userEvent.keyboard("{Enter}");
  }

  it.each([
    ["the mouse", async () => userEvent.click(await screen.findByRole("option", { name: "Go" }))],
    ["the keyboard", chooseGo],
  ])("gives the keyboard back to the code after a choice with %s", async (_, choose) => {
    const page = openCodePage(["codeBlock:let x"]);
    caretAt(page, [0, 3]);
    await userEvent.click(within(code(page)).getByRole("combobox", { name: "Language" }));
    await choose();
    expect(page.editor.state.doc.firstChild?.attrs["language"]).toBe("go");
    // The list has closed by the next frame, sooner than anybody types.
    await waitFor(() => expect(page.editor.view.hasFocus()).toBe(true));
    await keys(page, "print(1)");
    // Written where the caret was, and no letter picked another language.
    expect(shown(page)).toEqual(["codeBlock:letprint(1) x"]);
    expect(page.editor.state.doc.firstChild?.attrs["language"]).toBe("go");
    expect(page.editor.view.hasFocus()).toBe(true);
    expect(screen.queryByRole("listbox")).toBeNull();
  });

  it("gives the keyboard to its code after a choice, also when the caret was elsewhere or the choice the same", async () => {
    const page = openCodePage(["above", "codeBlock:let x"]);
    caretAt(page, [0, 2]);
    const language = () => within(code(page)).getByRole("combobox", { name: "Language" });
    await userEvent.click(language());
    await userEvent.click(await screen.findByRole("option", { name: "Plain text" }));
    await keys(page, ";");
    expect(shown(page)).toEqual(["above", "codeBlock:let x;"]);
    expect(page.editor.state.doc.child(1).attrs["language"]).toBeNull();
    // A letter on the button itself is a choice of its own, and stays there for the next one. The
    // button is reached a moment after the choice: until the next frame it hands the keyboard on.
    await act(() => new Promise((resolve) => requestAnimationFrame(resolve)));
    act(() => language().focus());
    await userEvent.keyboard("r");
    expect(page.editor.state.doc.child(1).attrs["language"]).toMatch(/^r/);
    expect(language()).toHaveFocus();
    expect(shown(page)).toEqual(["above", "codeBlock:let x;"]);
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

  /** A click on "Copy code" whose refusal comes when the test says so. */
  async function refusedLate(page: OpenPage) {
    let refuse: () => void = () => undefined;
    const refused = new Promise<void>((_resolve, reject) => {
      refuse = () => reject(new Error("not allowed"));
    });
    vi.spyOn(navigator.clipboard, "writeText").mockReturnValue(refused);
    const head = within(code(page));
    await userEvent.click(head.getByRole("button", { name: "Copy code" }));
    const late = () =>
      act(async () => {
        refuse();
        await Promise.resolve();
      });
    return { head, refuse: late };
  }

  it("leaves the caret alone when the refusal comes after the page has changed", async () => {
    const page = openCodePage(["a", "codeBlock:let x = 1;"]);
    const { head, refuse } = await refusedLate(page);
    // The button still has the focus: only the page is another one.
    caretAt(page, [0, 1], [0, 1], { focus: false });
    typeText(page, "b");
    await refuse();
    await waitFor(() => expect(head.getByRole("status")).toHaveTextContent("Not copied"));
    // Nothing is marked: the next letter goes where the caret is, and replaces no code.
    expect(page.editor.state.selection.empty).toBe(true);
    typeText(page, "c");
    expect(shown(page)).toEqual(["abc", "codeBlock:let x = 1;"]);
  });

  it("leaves the caret alone when the refusal comes after the caret was moved", async () => {
    const page = openCodePage(["a", "codeBlock:let x = 1;"]);
    caretAt(page, [0, 0]);
    const { head, refuse } = await refusedLate(page);
    caretAt(page, [0, 1]);
    await refuse();
    await waitFor(() => expect(head.getByRole("status")).toHaveTextContent("Not copied"));
    expect(page.editor.state.selection.empty).toBe(true);
    typeText(page, "b");
    expect(shown(page)).toEqual(["ab", "codeBlock:let x = 1;"]);
  });

  it("marks the code when the refusal comes late and nothing has happened, though the focus is back in the text", async () => {
    const page = openCodePage(["a", "codeBlock:let x = 1;"]);
    caretAt(page, [0, 1]);
    const { head, refuse } = await refusedLate(page);
    // The text takes the focus back by itself after a click on a control of a block.
    act(() => page.editor.view.focus());
    await refuse();
    await waitFor(() => expect(head.getByRole("status")).toHaveTextContent(/Press Ctrl\+C/));
    const { from, to } = page.editor.state.selection;
    expect(page.editor.state.doc.textBetween(from, to)).toBe("let x = 1;");
  });

  it("leaves the focus alone when the refusal comes after the person has gone elsewhere", async () => {
    const page = openCodePage(["a", "codeBlock:let x = 1;"]);
    const { head, refuse } = await refusedLate(page);
    const field = document.createElement("input");
    document.body.append(field);
    field.focus();
    await refuse();
    await waitFor(() => expect(head.getByRole("status")).toHaveTextContent("Not copied"));
    expect(document.activeElement).toBe(field);
    expect(page.editor.state.selection.empty).toBe(true);
  });

  it("keeps its clicks and keys from the text, and always reads from the left", () => {
    const page = openCodePage(["codeBlock:x"]);
    const head = code(page).querySelector<HTMLElement>(".blk-part");
    expect(head?.contentEditable).toBe("false");
    expect(code(page).querySelector<HTMLElement>(".blk-code")?.dir).toBe("ltr");
    expect(code(page).querySelector("pre > code")?.textContent).toBe("x");
  });
});
