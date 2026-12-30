import { waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, it, vi } from "vitest";

import type { Block, BlockChange } from "@/api/types";
import { FLOW, pictures } from "@/test/diagrams";

import { history, openHistory, today, V } from "./history-testing";
import { serve } from "./testing";

/** How often the file that shows a diagram or HTML was asked for. */
const asked = vi.hoisted(() => ({ times: 0 }));

vi.mock("@/features/blocks/shownParts", (original) => {
  asked.times += 1;
  return original();
});

const diagram = (text: string): Block => ({
  id: null,
  indent: 0,
  content: { type: "code", language: "mermaid", long_lines: "scroll", text },
});

const changes: BlockChange[] = [
  { change: "changed", before: diagram(FLOW), after: diagram(`${FLOW}\nB --> C[Later]`) },
  {
    change: "changed",
    before: { id: null, indent: 0, content: { type: "html", height: null, text: "<i>old</i>" } },
    after: { id: null, indent: 0, content: { type: "html", height: null, text: "<i>new</i>" } },
  },
];

// By itself in this file: once what shows a block has come, nobody can tell who asked for it.
it("a version whose diagrams and HTML all changed fetches nothing to show them until the reader asks", async () => {
  const served = serve({
    more: history([today(1)], {
      [`GET ${V}/{version_id}/changes`]: () => ({ blocks: changes }),
    }),
  });
  const { dialog } = await openHistory(served);
  // The button is there once what colours code has come, which is another file than the one counted.
  const [first] = await within(dialog).findAllByRole("button", { name: "Show the diagram" });
  expect(dialog.querySelectorAll("pre code")).toHaveLength(4);
  expect(asked.times).toBe(0);
  expect(dialog.querySelector("[role=status][aria-busy]")).toBeNull();

  if (!first) throw new Error("There is no button");
  await userEvent.click(first);
  await waitFor(() => expect(pictures(dialog)).toHaveLength(1));
  expect(asked.times).toBe(1);
});
