import { waitFor, within } from "@testing-library/react";
import { expect, it } from "vitest";

import type { Block, BlockChange } from "@/api/types";

import { history, openHistory, today, V } from "./history-testing";
import { serve } from "./testing";

const code = (text: string): Block => ({
  id: null,
  indent: 0,
  content: { type: "code", language: "python", long_lines: "scroll", text },
});

const SAME = "import os";
const BEFORE = "def area(w, h):\n    return w * h";
const AFTER = "def area(w, h):\n    return w * h / 2";

const changes: BlockChange[] = [
  { change: "same", block: code(SAME) },
  { change: "changed", before: code(BEFORE), after: code(AFTER) },
];

const keywords = (place: Element) =>
  [...place.querySelectorAll(".tok-keyword")].map((piece) => piece.textContent);

it("an older version has its code in the colours of the editor, and of code that changed both the text before and after", async () => {
  const served = serve({
    more: history([today(1)], {
      [`GET ${V}/{version_id}/changes`]: () => ({ blocks: changes }),
    }),
  });
  const { dialog } = await openHistory(served);
  await waitFor(() => expect(dialog.querySelectorAll("pre code .tok-keyword")).toHaveLength(5));
  const [same, after, before] = dialog.querySelectorAll<HTMLElement>("pre code");
  if (!same || !after || !before) throw new Error("There are not three blocks of code");
  expect(keywords(same)).toEqual(["import"]);
  // What changed is still two texts, the newer one and under its own words the older one, each whole.
  expect(after.textContent).toBe(AFTER);
  expect(before.textContent).toBe(BEFORE);
  expect(keywords(after)).toEqual(["def", "return"]);
  expect(keywords(before)).toEqual(["def", "return"]);
  const line = after.closest<HTMLElement>("[data-change]");
  if (!line) throw new Error("The code is in no line of the comparison");
  expect(line).toHaveAttribute("data-change", "changed");
  expect(line).toContainElement(before);
  expect(within(line).getByText("Before this version")).toBeVisible();
});
