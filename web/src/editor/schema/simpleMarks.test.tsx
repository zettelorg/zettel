import { act } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { pasteHtml } from "../fuzz/client";
import {
  caretAt,
  closePagesAfterEach,
  openPage,
  press,
  typeText,
  type OpenPage,
} from "../ui/testing";

closePagesAfterEach();

/** The pieces of the first line, each behind its marks. */
const pieces = ({ editor }: OpenPage): string[] =>
  editor.state.doc
    .child(0)
    .children.map(({ marks, text }) => [...marks.map(({ type }) => type.name), text].join(":"));

describe("a mark", () => {
  it.each([
    ["**words**", ["bold:words"]],
    ["__words__", ["bold:words"]],
    ["*words*", ["italic:words"]],
    ["_words_", ["italic:words"]],
    ["~~words~~", ["strike:words"]],
    ["`words`", ["code:words"]],
    ["see **two words**", ["see ", "bold:two words"]],
    ["see`words`", ["see", "code:words"]],
    // Not in the middle of a word, and not beside a third tick.
    ["2*3*", ["2*3*"]],
    ["snake_case_", ["snake_case_"]],
    ["``words`", ["``words`"]],
  ])("is made of what is typed: %s", (typed, made) => {
    const page = openPage([""]);
    caretAt(page, [0, 0]);
    typeText(page, typed);
    expect(pieces(page)).toEqual(made);
  });

  it.each([
    ["Mod-b", "bold"],
    ["Mod-i", "italic"],
    ["Mod-u", "underline"],
    ["Mod-Shift-s", "strike"],
    ["Mod-e", "code"],
  ])("comes and goes with its key: %s", (key, name) => {
    const page = openPage(["words"]);
    caretAt(page, [0, 0], [0, 5]);
    press(page, key);
    expect(pieces(page)).toEqual([`${name}:words`]);
    press(page, key);
    expect(pieces(page)).toEqual(["words"]);
  });

  it("is read from what other programs write for it, and not where they say that it is none", () => {
    const page = openPage([""]);
    caretAt(page, [0, 0]);
    const html =
      '<p><b>b</b><b style="font-weight:normal">1</b><span style="font-weight:700">b</span>' +
      '<strong>b<span style="font-weight:400">2</span></strong><i>i</i>' +
      '<span style="font-style:italic">i</span><del>s</del>' +
      '<span style="text-decoration:underline line-through">x</span></p>';
    act(() => pasteHtml(page, html));
    expect(pieces(page)).toEqual([
      "bold:b",
      "1",
      "bold:bb",
      "2",
      "italic:ii",
      "strike:s",
      "underline:strike:x",
    ]);
  });
});
