import { describe, expect, it } from "vitest";
import * as Y from "yjs";

import { bodyOf } from "../collab/body";
import { type Client, run, select } from "../fuzz/client";
import { closeClientsAfterEach, openBlocks } from "../fuzz/pair";
import { pageOf } from "../fuzz/page";
import { block, type SeedBlock } from "../fuzz/seed";
import { moveDown } from "./moving";
import { indent } from "./nesting";
import { readOutline } from "./outline";
import { closedToggles, flipToggle, flipToggleHere } from "./outlinePlugin";
import { splitBlock } from "./text";
import { turnInto } from "./turnInto";

closeClientsAfterEach();

describe("numbers", () => {
  const numbers = (...lines: string[]) =>
    readOutline(pageOf(...lines).doc, new Set()).map(({ number }) => number);

  it("count each level, and start again below another parent or after something else", () => {
    expect(
      numbers("numbered:", ">numbered:", ">numbered:", "numbered:", ">numbered:", "", "numbered:"),
    ).toEqual([1, 1, 2, 2, 1, null, 1]);
  });

  it("go on over children of any kind", () => {
    expect(numbers("numbered:", ">", ">>numbered:", "numbered:")).toEqual([1, null, 1, 2]);
  });

  it("begin where the item says", () => {
    const page = pageOf("numbered:", "numbered:", "numbered:");
    const { doc } = page.apply(page.tr.setNodeAttribute(2, "start", 7));
    expect(readOutline(doc, new Set()).map(({ number }) => number)).toEqual([1, 7, 8]);
  });
});

/** The indent of each block on the screen, or that it is hidden. */
const shown = ({ editor }: Client) =>
  [...editor.view.dom.children].map((element) => {
    if (element.hasAttribute("hidden")) return "hidden";
    return element instanceof HTMLElement && (element.style.getPropertyValue("--indent") || "0");
  });

/** A closed toggle "a" with the children "b" and "c", then "d". */
function openWithToggle(): Client {
  const client = openBlocks([
    block("a", "a"),
    block("b", "b", 1),
    block("c", "c", 2),
    block("d", "d"),
  ]);
  run(client, turnInto({ kind: "toggle" }));
  run(client, flipToggleHere);
  return client;
}

it("never shows a block more than one step deeper than the one above", () => {
  const blocks: SeedBlock[] = [block("a", "a"), block("b", "b", 3), block("c", "c", 3)];
  expect(shown(openBlocks(blocks))).toEqual(["0", "1", "2"]);
});

it("keeps what is derived for a block that somebody else types in", () => {
  const client = openBlocks([block("a", "a"), block("b", "b", 3)]);
  const remote = new Y.Doc();
  Y.applyUpdate(remote, Y.encodeStateAsUpdate(client.doc));
  const element = bodyOf(remote).get(1);
  const text = element instanceof Y.XmlElement ? element.get(0) : null;
  if (text instanceof Y.XmlText) text.insert(0, "remote ");
  client.receive([Y.encodeStateAsUpdate(remote)]);
  expect(client.editor.view.dom.textContent).toBe("aremote b");
  expect(shown(client)).toEqual(["0", "1"]);
});

describe("a closed toggle", () => {
  it("hides what is below it, for this person only", () => {
    const client = openWithToggle();
    let writes = 0;
    client.doc.on("update", () => writes++);
    expect(shown(client)).toEqual(["0", "hidden", "hidden", "0"]);
    expect([...closedToggles(client.editor.state)]).toEqual(["a"]);
    run(client, flipToggleHere);
    expect(shown(client)).toEqual(["0", "1", "2", "0"]);
    expect(writes).toBe(0);
  });

  it("takes the caret out of what it hides", () => {
    const client = openWithToggle();
    run(client, flipToggleHere);
    select(client, 2, 1);
    run(client, flipToggle(0));
    expect(shown(client)).toEqual(["0", "hidden", "hidden", "0"]);
    expect(client.editor.state.selection.head).toBe(2);
  });

  it.each([
    ["Enter puts a block into it", 0, 1, splitBlock, ["0", "1", "1", "2", "0"]],
    ["a block is indented into it", 3, 0, indent, ["0", "1", "2", "1"]],
  ])(
    "opens when %s, so nobody types where they cannot see it",
    (_when, line, at, command, page) => {
      const client = openWithToggle();
      select(client, line, at);
      run(client, command);
      expect(shown(client)).toEqual(page);
    },
  );

  it("stays closed when it moves", () => {
    const client = openWithToggle();
    select(client, 0, 0);
    run(client, moveDown);
    expect(shown(client)).toEqual(["0", "0", "hidden", "hidden"]);
  });
});
