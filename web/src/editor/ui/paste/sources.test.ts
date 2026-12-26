import { describe, expect, it } from "vitest";

import { closePagesAfterEach, shown } from "../testing";
import { cleanHtml } from "./clean";
import { gdocs } from "./fixtures/gdocs";
import { github } from "./fixtures/github";
import { notion } from "./fixtures/notion";
import { trilium } from "./fixtures/trilium";
import { word } from "./fixtures/word";
import { attributes, linkOn, openForPaste, paste, runs } from "./testing";

closePagesAfterEach();

function pasted(html: string) {
  const page = openForPaste();
  paste(page, html);
  return page;
}

const cells = (page: ReturnType<typeof pasted>, index: number): string[][] =>
  page.editor.state.doc
    .child(index)
    .children.map((row) => row.children.map((cell) => cell.textContent));

describe("a page copied from Google Docs", () => {
  it("arrives as our blocks, without the empty lines that its breaks would be", () => {
    const page = pasted(gdocs);
    expect(shown(page)).toEqual([
      "heading:Trip plan",
      "We leave on Friday and are back late. Bring the old passes. Here are the tickets.",
      "heading:Packing",
      "bulleted:Papers",
      ">bulleted:Passports",
      "bulleted:Chargers",
      "numbered:Lock the door",
      "todo:Book the hotel",
      "todo:Water the plants",
      "ssh home works from the hotel.",
      "table:DayWhereFridayLisbon",
      "Map of the old town",
      "divider:",
      "See you there.",
    ]);
    expect(attributes(page, "level").slice(0, 3)).toEqual([[1], [null], [2]]);
    expect(cells(page, 10)).toEqual([
      ["Day", "Where"],
      ["Friday", "Lisbon"],
    ]);
  });

  it("reads its styled spans as marks, and a link without the underline it draws", () => {
    const page = pasted(gdocs);
    expect(runs(page, 1)).toEqual([
      "We leave on ",
      "Friday:bold",
      " and are back ",
      "late:italic",
      ". ",
      "Bring:underline",
      " the ",
      "old:strike",
      " passes. Here are ",
      "the tickets:link",
      ".",
    ]);
    expect(linkOn(page, "the tickets")).toBe("https://example.org/tickets");
    expect(runs(page, 9)).toEqual(["ssh home:code", " works from the hotel."]);
  });

  it("makes its checklist to-dos, ticked or not, and does not strike a ticked one twice", () => {
    const page = pasted(gdocs);
    expect(attributes(page, "kind", "checked").slice(7, 9)).toEqual([
      ["todo", true],
      ["todo", null],
    ]);
    expect(runs(page, 7)).toEqual(["Book the hotel"]);
  });

  it("loads no picture: one from the web is a link to it, with its description as the words", () => {
    const page = pasted(gdocs);
    expect(linkOn(page, "Map of the old town")).toBe(
      "https://lh7-rt.googleusercontent.com/docsz/AD_4nXmap",
    );
    expect(page.editor.view.dom.querySelector("img")).toBeNull();
  });
});

describe("a page copied from Word", () => {
  it("arrives without what Word writes around it, and with its lists as lists", () => {
    const page = pasted(word);
    expect(shown(page)).toEqual([
      "heading:Meeting notes",
      "We agreed on three things, mostly. One is urgent and one is done. See the minutes.",
      "heading:Points",
      "bulleted:Ship the import",
      ">bulleted:With attachments",
      "numbered:Write the release notes",
      "numbered:Tell everybody",
      "table:OwnerDueMara14 January",
      "That is all.",
    ]);
    expect(cells(page, 7)).toEqual([
      ["Owner", "Due"],
      ["Mara", "14 January"],
    ]);
  });

  it("keeps bold, italic, underline, strike and the link", () => {
    const page = pasted(word);
    expect(runs(page, 1)).toEqual([
      "We agreed on ",
      "three:bold",
      " things, ",
      "mostly:italic",
      ". One is ",
      "urgent:underline",
      " and one is ",
      "done:strike",
      ". See ",
      "the minutes:link",
      ".",
    ]);
    expect(runs(page, 6)).toEqual(["Tell ", "everybody:bold"]);
  });

  it("drops a picture that is a file on somebody's own disk", () => {
    expect(cleanHtml(word)).not.toMatch(/file:|clip_image|<img|v:shape|o:p/u);
  });
});

describe("a page copied from GitHub", () => {
  it("arrives as our blocks, without the buttons and anchors GitHub draws", () => {
    const page = pasted(github);
    expect(shown(page)).toEqual([
      "heading:Release checklist",
      "Run mise run ci before you tag, always. Not sometimes. See the releases 🚀",
      "todo:Changelog written",
      "todo:Image pushed",
      ">todo:amd64",
      "numbered:Tag",
      "numbered:Push",
      ">bulleted:to the mirror too",
      'codeBlock:fn main() {\n    println!("hi");\n}',
      "table:PlatformStatuslinux/amd64ok",
      "quote:Ship it.",
      "callout:Do not tag on a Friday.",
      ">Really.",
      "The editor",
      "divider:",
      "Done.",
    ]);
  });

  it("reads the ticks of a task list, the language of code, and an alert as a callout", () => {
    const page = pasted(github);
    expect(attributes(page, "checked").slice(2, 5)).toEqual([[true], [null], [true]]);
    expect(attributes(page, "language")[8]).toEqual(["rust"]);
    expect(attributes(page, "kind", "color")[11]).toEqual(["callout", "amber"]);
    expect(cells(page, 9)).toEqual([
      ["Platform", "Status"],
      ["linux/amd64", "ok"],
    ]);
    const table = page.editor.state.doc.child(9);
    expect(table.firstChild?.firstChild?.type.name).toBe("tableHeader");
  });

  it("keeps a linked picture as the link it was, with its description as the words", () => {
    const page = pasted(github);
    expect(linkOn(page, "The editor")).toBe(
      "https://github.com/example/zettel/blob/main/docs/shot.png",
    );
    expect(runs(page, 1).slice(0, 4)).toEqual([
      "Run ",
      "mise run ci:code",
      " before you ",
      "tag:bold",
    ]);
  });
});

describe("a note copied from Trilium", () => {
  it("arrives as our blocks", () => {
    const page = pasted(trilium);
    expect(shown(page)).toEqual([
      "heading:Pesto",
      "Buy fresh basil, not dried, and 2 kg of flour. See Recipes and this recipe.",
      "todo:Basil",
      "todo:Pine nuts",
      ">todo:or walnuts",
      "bulleted:Pasta",
      ">bulleted:Spaghetti",
      "numbered:Toast",
      "numbered:Blend",
      "codeBlock:const grams = 60;\nconsole.log(grams);",
      'codeBlock:print("basil")',
      "codeBlock:no language",
      "table:ItemPriceBasil2",
      "From the market",
      "callout:Toast the pine nuts.",
      ">Not too long.",
      "quote:Simple is best.",
      "divider:",
      "Enjoy.",
    ]);
  });

  it("reads the ticks, the languages behind the names of its note types, and the admonition", () => {
    const page = pasted(trilium);
    expect(attributes(page, "checked").slice(2, 5)).toEqual([[true], [null], [null]]);
    expect(attributes(page, "language").slice(9, 12)).toEqual([["javascript"], ["python"], [null]]);
    expect(attributes(page, "kind", "color")[14]).toEqual(["callout", "green"]);
  });

  it("keeps the words of a link to another note, which leads nowhere here, and a real link", () => {
    const page = pasted(trilium);
    expect(linkOn(page, "Recipes")).toBeNull();
    expect(linkOn(page, "this recipe")).toBe("https://example.org/pesto");
    expect(runs(page, 1).slice(0, 8)).toEqual([
      "Buy ",
      "fresh:bold",
      " ",
      "basil:italic",
      ", ",
      "not:underline",
      " ",
      "dried:strike",
    ]);
  });
});

describe("a page from Notion", () => {
  it("arrives as our blocks, with what is in a toggle, a to-do and a callout below it", () => {
    const page = pasted(notion);
    expect(shown(page)).toEqual([
      "heading:Sync design",
      "The server answers after the commit, never before. Saved is a promise. See the spec and seq.",
      "bulleted:Rooms",
      ">bulleted:one per page",
      "numbered:Join",
      "numbered:Catch up",
      "todo:Write the frames",
      ">in bytes and in words",
      "todo:Test a restored backup",
      "toggle:Why not a timer",
      ">A timer says nothing about the disk.",
      ">bulleted:the commit does",
      ">toggle:And offline",
      ">>Then nothing is saved.",
      "callout:Never show Saved early.",
      "codeBlock:fn saved(sent: u32, acked: u32) -> bool {\n    sent == acked\n}",
      "quote:Correct first.",
      "table:CodeMeaning4400not valid",
      "https://example.org/files/handshake.png",
      "divider:",
      "callout:Copied from the app, a callout is an aside.",
      "todo:Copied to-dos are text in brackets",
      "todo:like these",
    ]);
  });

  it("reads ticks, where a list begins, the icon and colour of a callout, and the language", () => {
    const page = pasted(notion);
    expect(attributes(page, "checked")[6]).toEqual([true]);
    expect(attributes(page, "checked")[8]).toEqual([null]);
    expect(attributes(page, "start").slice(4, 6)).toEqual([[3], [4]]);
    expect(attributes(page, "icon", "color")[14]).toEqual(["💡", "amber"]);
    expect(attributes(page, "icon")[20]).toEqual(["📌"]);
    expect(attributes(page, "language")[15]).toEqual(["rust"]);
    expect(attributes(page, "checked").slice(21)).toEqual([[true], [null]]);
  });

  it("reads its highlights as our colours", () => {
    const page = pasted(notion);
    const line = page.editor.state.doc.child(1);
    const coloured = line.children.flatMap((node) =>
      node.marks
        .filter((mark) => mark.type.name === "color")
        .map((mark) => [node.text, mark.attrs]),
    );
    expect(coloured).toEqual([
      ["Saved", { text: null, background: "blue" }],
      ["promise", { text: "rose", background: null }],
    ]);
  });
});

describe("cleaning", () => {
  it.each(Object.entries({ gdocs, word, github, trilium, notion }))(
    "changes nothing in %s when it is done a second time",
    (_name, html) => {
      const once = cleanHtml(html);
      expect(cleanHtml(once)).toBe(once);
    },
  );

  it.each(Object.entries({ gdocs, word, github, trilium, notion }))(
    "leaves nothing in %s that runs, loads or is a control",
    (_name, html) => {
      expect(cleanHtml(html)).not.toMatch(
        /<(?:script|style|img|svg|input|button|iframe|meta|link)\b/iu,
      );
      expect(cleanHtml(html)).not.toContain("<!--");
    },
  );

  it("takes out what could run, whatever it is wrapped in", () => {
    const html =
      '<div><script>alert(1)</script><p onclick="x()">a<img src="javascript:alert(1)" alt="x"></p>' +
      '<iframe src="https://example.org"></iframe><a href="javascript:alert(1)">b</a></div>';
    const page = pasted(html);
    expect(shown(page)).toEqual(["a", "b"]);
    expect(linkOn(page, "b")).toBeNull();
  });

  it("keeps cells that were copied without their table", () => {
    const page = pasted("<meta charset='utf-8'><tr><td>a</td><td>b</td></tr>");
    expect(page.editor.state.doc.firstChild?.type.name).toBe("table");
    expect(cells(page, 0)).toEqual([["a", "b"]]);
  });

  it("leaves what was copied from a page of ours as it is", () => {
    const own =
      '<div data-pm-slice="0 0 []" data-kind="todo" data-checked="true" data-indent="1">a</div>' +
      '<div data-type="image" data-file-id="x" data-alt="b"></div><pre data-language="rust"><code>c</code></pre>';
    expect(cleanHtml(own)).toBe(own);
  });
});
