import { within } from "@testing-library/react";
import { expect, it } from "vitest";

import type { Block, BlockChange } from "@/api/types";
import { words } from "@/test/history";

import { history, openHistory, today, V } from "./history-testing";
import { serve } from "./testing";

const toggle: Block = { id: null, indent: 0, content: { type: "toggle", text: words("Packing") } };
const below = (text: string): Block => ({
  id: null,
  indent: 1,
  content: { type: "paragraph", text: words(text) },
});

const changes: BlockChange[] = [
  { change: "same", block: toggle },
  { change: "changed", before: below("Shoes"), after: below("Boots") },
  { change: "added", block: below("Passport") },
];

it("an older version keeps every toggle open, with nothing to fold: a change is never folded away", async () => {
  const served = serve({
    more: history([today(1)], {
      [`GET ${V}/{version_id}/changes`]: () => ({ blocks: changes }),
    }),
  });
  const { dialog } = await openHistory(served);
  const inDialog = within(dialog);
  for (const word of ["Packing", "Boots", "Shoes", "Passport"]) {
    expect(await inDialog.findByText(word)).toBeVisible();
  }
  expect(inDialog.queryByRole("button", { name: "Show what is below" })).not.toBeInTheDocument();
  expect(dialog.querySelector("[aria-expanded], [hidden]")).toBeNull();
  expect(dialog.querySelector('[data-kind="toggle"] .rb-twist')).toHaveAttribute("aria-hidden");
});
