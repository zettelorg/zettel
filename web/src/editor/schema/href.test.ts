import { describe, expect, it } from "vitest";

import { pasteHtml, select } from "../fuzz/client";
import { closeClientsAfterEach, openBlocks } from "../fuzz/pair";
import { block } from "../fuzz/seed";
import { parseHref } from "./href";

closeClientsAfterEach();

it("has a longest address", () => {
  const longest = `https://example.org/${"a".repeat(2028)}`;
  expect(longest).toHaveLength(2048);
  expect(parseHref(longest)).toBe(longest);
  expect(parseHref(`${longest}a`)).toBeNull();
});

describe("a link", () => {
  it("that is refused stays in the document and is drawn without its address", () => {
    const { editor } = openBlocks([block("x", "words")]);
    select({ editor }, 0, 0, 5);
    editor.commands.setMark("link", { href: "javascript:alert(1)" });
    const link = editor.view.dom.querySelector("a");
    expect(link?.textContent).toBe("words");
    expect(link?.hasAttribute("href")).toBe(false);
  });

  it("that is refused is pasted as text", () => {
    const { editor } = openBlocks([block("x", "")]);
    const html = '<a href="JavaScript:alert(1)">bad</a> <a href="https://a.org/">good</a>';
    select({ editor }, 0, 0);
    pasteHtml({ editor }, html);
    expect(editor.getHTML()).not.toMatch(/javascript/i);
    expect(editor.view.dom.querySelectorAll("a")).toHaveLength(1);
    expect(editor.getText()).toBe("bad good");
  });

  it("is safe to follow, and does not grow when somebody types behind it", () => {
    const { editor } = openBlocks([block("x", "words")]);
    select({ editor }, 0, 0, 5);
    editor.commands.setMark("link", { href: "https://a.org/" });
    select({ editor }, 0, 5);
    editor.view.dispatch(editor.state.tr.insertText("!"));
    const link = editor.view.dom.querySelector("a");
    expect(link?.getAttribute("rel")).toBe("noopener noreferrer nofollow");
    expect(link?.textContent).toBe("words");
  });
});
