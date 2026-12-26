import { AllSelection } from "@tiptap/pm/state";
import { expect, it, vi } from "vitest";

import { turnInto } from "../flat/turnInto";
import { type Client, pasteText, run } from "../fuzz/client";
import { closeClientsAfterEach, openBlocks } from "../fuzz/pair";
import { block } from "../fuzz/seed";
import { common } from "./spans";

/** Counts how often two spans are compared, which is what a search among copies does. */
vi.mock(import("./spans"), async (original) => {
  const spans = await original();
  return { ...spans, common: vi.fn(spans.common) };
});

closeClientsAfterEach();

const selectAll = ({ editor }: Client) =>
  editor.view.dispatch(editor.state.tr.setSelection(new AllSelection(editor.state.doc)));

const lines = (count: number, text: string) =>
  Array.from({ length: count }, (_, index) => `${text} ${index}`);

const changes: [string, (client: Client, blocks: number) => void][] = [
  ["deleting it", ({ editor }) => editor.view.dispatch(editor.state.tr.deleteSelection())],
  ["pasting over it", (client, blocks) => pasteText(client, lines(blocks, "new").join("\n\n"))],
  ["turning it into code", (client) => run(client, turnInto({ kind: "code" }))],
];

/** The comparisons in each of several undos, with a redo after each, of a change to the whole page. */
function comparisons(blocks: number, change: (client: Client, blocks: number) => void): number[] {
  const client = openBlocks(lines(blocks, "line").map((text, index) => block(`b${index}`, text)));
  selectAll(client);
  change(client, blocks);
  const { commands } = client.editor;
  return Array.from({ length: 4 }, () => {
    vi.mocked(common).mockClear();
    commands.undo();
    const count = vi.mocked(common).mock.calls.length;
    commands.redo();
    return count;
  });
}

it.each(changes)(
  "undoing a change to the whole page, %s, takes steps by its size",
  (_name, change) => {
    const [small, large] = [comparisons(50, change), comparisons(200, change)];
    // Four times the blocks, and no more for each of them. Nor more when it is done again and again.
    expect(Math.max(...large)).toBeLessThan(5 * Math.max(...small));
    expect(Math.max(...large)).toBeLessThan(200 * 40);
  },
);
