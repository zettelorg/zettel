import { waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import type { PageWas, TokenActivity } from "@/api/types";
import { apiFailure } from "@/test/api-mock";
import { testId } from "@/test/ids";
import { aPage, P } from "@/test/workspace";

import { findToast } from "../test-data";
import { did, line, open, soups, table, trashed, workspace_id } from "./activity-setup";

const PATCH = `PATCH ${P}/{page_id}` as const;

describe("a page that a program gave another title, icon or names", () => {
  const change = (was: PageWas | null, changes: Partial<TokenActivity> = {}) =>
    did(1, { operation: "change_page", was, ...changes });
  const changed = /changed the title, the icon or the other names of the page “Soups”/;

  it("says what it had before, and gives it all of that back at once", async () => {
    const was = { title: "Broths", icon: "", other_names: ["Stock", "Bouillon"] };
    const { api, user } = await open({
      entries: [change(was)],
      more: {
        [PATCH]: () =>
          aPage({ ...soups, title: was.title, icon: null, other_names: was.other_names }),
      },
    });
    const row = await line(changed);
    expect(row).toHaveTextContent(
      "Before, it had the title “Broths”, no icon, and the other names “Stock”, “Bouillon”. To undo it, press Put back.",
    );

    await user.click(within(row).getByRole("button", { name: "Put back what “Soups” was called" }));
    await waitFor(() =>
      expect(api.calls(PATCH)).toEqual([
        {
          path: { workspace_id, page_id: soups.id },
          // Somebody may have given it another title that this person has not seen.
          body: { ...was, expected_titles: ["Soups"] },
        },
      ]),
    );
    const again = await line(/the other names of the page “Broths”/);
    expect(again).toHaveTextContent("and it has that again.");
    expect(within(again).queryByRole("button")).not.toBeInTheDocument();
  });

  it("sends nothing about a title that was not changed", async () => {
    const { api, user } = await open({
      entries: [change({ icon: "🍲" })],
      more: { [PATCH]: () => aPage({ ...soups, icon: "🍲" }) },
    });
    const row = await line(changed);
    expect(row).toHaveTextContent("Before, it had the icon 🍲.");
    await user.click(within(row).getByRole("button"));
    await waitFor(() => expect(api.calls(PATCH)[0]?.body).toEqual({ icon: "🍲" }));
  });

  it("offers nothing when it is not known, was not done, or the page is in the trash", async () => {
    await open({
      entries: [
        change(null, { id: testId("TokenActivityId", 3) }),
        change(null, {
          id: testId("TokenActivityId", 2),
          outcome: { kind: "refused", code: "title_changed" },
        }),
        change({ title: "" }, { subject: trashed.id }),
      ],
    });
    const rows = within(await table())
      .getAllByRole("row")
      .slice(1);
    await waitFor(() => expect(rows[2]).toHaveTextContent("Before, it had no title."));
    for (const row of rows) expect(row).not.toHaveTextContent("To undo it");
    expect(within(await table()).queryByRole("button")).not.toBeInTheDocument();
  });

  it("says why when somebody has renamed the page meanwhile", async () => {
    const { user } = await open({
      entries: [change({ title: "Broths" })],
      more: { [PATCH]: () => apiFailure("title_changed") },
    });
    const row = await line(changed);
    await user.click(within(row).getByRole("button"));
    expect(await findToast("Mocked title_changed")).toBeInTheDocument();
  });
});
