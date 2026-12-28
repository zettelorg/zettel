import { screen, waitFor, within } from "@testing-library/react";
import { expect, vi } from "vitest";

import { parseText } from "@/api/boundary";
import type { Block, LastGoodBody, PageNode } from "@/api/types";
import { useSaveState, type UnsentText } from "@/editor";
import type { MockHandlers } from "@/test/api-mock";
import { testTime } from "@/test/ids";
import { aNode } from "@/test/pages";
import { addressOf, openApp, W } from "@/test/workspace";

export const RECOVERY = `GET ${W}/pages/{page_id}/recovery`;
export const RECOVER = `POST ${W}/pages/{page_id}/body/recover`;

export const plan = aNode(7, { title: "Plan" });
export const budget = aNode(8, { title: "Budget" });

export function point(digit: string) {
  const version = parseText("PageVersion", digit.repeat(48));
  if (version === null) throw new Error("no such point");
  return version;
}

export const line = (text: string): Block => ({
  id: null,
  indent: 0,
  content: { type: "paragraph", text: [{ type: "text", text, marks: [] }] },
});

export const lastGood: LastGoodBody = {
  version: point("a"),
  at: testTime("2026-12-25T14:02:00Z"),
  blocks: [
    {
      id: null,
      indent: 0,
      content: {
        type: "heading",
        level: "one",
        text: [{ type: "text", text: "This week", marks: [] }],
      },
    },
    line("Rain on Monday."),
    {
      id: null,
      indent: 0,
      content: {
        type: "todo",
        state: "done",
        text: [{ type: "text", text: "Pay the rent", marks: [] }],
      },
    },
    { id: null, indent: 0, content: { type: "page_link", page_id: budget.id } },
  ],
};

/**
 * Opens the page as one whose text the server cannot read. `vi.mock("@/editor")` comes first in
 * the test, with `useSaveState` as a `vi.fn`: what a page says of its changes is the test's to say.
 */
export async function openDamaged(
  { unsent = null, node = plan }: { unsent?: UnsentText | null; node?: PageNode } = {},
  more: MockHandlers = {},
) {
  vi.mocked(useSaveState).mockReturnValue({ is: "stopped", why: "unreadable", unsent });
  const app = await openApp({
    pages: [node, budget],
    at: addressOf(node),
    more: { [RECOVERY]: () => lastGood, ...more },
  });
  const view = (await screen.findByRole("heading", { level: 2, name: "Recover this page" }))
    .parentElement;
  if (view === null) throw new Error("no recovery");
  // What the server offers is there, whatever it is.
  await waitFor(() => expect(within(view).queryByRole("status", { name: /^Looking/ })).toBeNull());
  return { ...app, view };
}

/** A browser that offers a page no clipboard, as over plain HTTP. Call it once the app is open. */
export const noClipboard = () =>
  Object.defineProperty(navigator, "clipboard", { configurable: true, value: undefined });
