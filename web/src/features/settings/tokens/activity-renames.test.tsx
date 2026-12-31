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
    const was = {
      title: "Broths",
      icon: "",
      other_names: ["Stock", "Bouillon"],
      expected_titles: ["Soups"],
      expected_icon: "🍲",
      expected_other_names: ["Hot"],
    };
    const { api, user } = await open({
      pages: [{ ...soups, icon: "🍲", other_names: ["Hot"] }],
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
          query: {},
          // Somebody may have made something else of it that this person has not seen.
          body: was,
        },
      ]),
    );
    const again = await line(/the other names of the page “Broths”/);
    expect(again).toHaveTextContent("and it has that again.");
    expect(within(again).queryByRole("button")).not.toBeInTheDocument();
  });

  it("sends nothing about a title that was not changed", async () => {
    const was = { icon: "🍲", expected_icon: "" };
    const { api, user } = await open({
      entries: [change(was)],
      more: { [PATCH]: () => aPage({ ...soups, icon: "🍲" }) },
    });
    const row = await line(changed);
    expect(row).toHaveTextContent("Before, it had the icon 🍲.");
    await user.click(within(row).getByRole("button"));
    await waitFor(() => expect(api.calls(PATCH)[0]?.body).toEqual(was));
  });

  it("offers nothing where somebody has written something else since, and says what is there", async () => {
    // The program called it "Broths" once it was "Stews", and a person calls it "Soups".
    const was = {
      title: "Stews",
      expected_titles: ["Broths"],
      other_names: ["Hot"],
      expected_other_names: [],
    };
    await open({
      pages: [{ ...soups, other_names: ["Dinner", "Lunch"] }],
      entries: [change(was)],
    });
    const row = await line(changed);
    expect(row).toHaveTextContent(
      "Before, it had the title “Stews” and the other names “Hot”. It was changed again since, and has the title “Soups” and the other names “Dinner”, “Lunch” now.",
    );
    expect(row).not.toHaveTextContent("Put back");
    expect(within(row).queryByRole("button")).not.toBeInTheDocument();
  });

  it("puts back only what nobody has changed since", async () => {
    const icon = { icon: "🍲", expected_icon: "" };
    const { api, user } = await open({
      entries: [change({ title: "Stews", expected_titles: ["Broths"], ...icon })],
      more: { [PATCH]: () => aPage({ ...soups, icon: "🍲" }) },
    });
    const row = await line(changed);
    expect(row).toHaveTextContent(
      "It was changed again since, and has the title “Soups” now. Put back leaves that, and undoes the rest.",
    );
    await user.click(within(row).getByRole("button"));
    await waitFor(() => expect(api.calls(PATCH)[0]?.body).toEqual(icon));
  });

  it("offers nothing when it is not known, was not done, or the page is in the trash", async () => {
    await open({
      entries: [
        change(null, { id: testId("TokenActivityId", 3) }),
        change(null, {
          id: testId("TokenActivityId", 2),
          outcome: { kind: "refused", code: "title_changed" },
        }),
        change({ title: "", expected_titles: [trashed.title] }, { subject: trashed.id }),
      ],
    });
    const rows = within(await table())
      .getAllByRole("row")
      .slice(1);
    await waitFor(() => expect(rows[2]).toHaveTextContent("Before, it had no title."));
    for (const row of rows) expect(row).not.toHaveTextContent("To undo it");
    expect(within(await table()).queryByRole("button")).not.toBeInTheDocument();
  });

  it("offers nothing to somebody who may only read the page by now, and says who can do it", async () => {
    await open({
      pages: [{ ...soups, level: "comment" }],
      entries: [
        change(
          { title: "Broths", expected_titles: ["Soups"] },
          { id: testId("TokenActivityId", 3) },
        ),
        change(
          { title: "Stews", expected_titles: ["Broths"], icon: "🍲", expected_icon: "" },
          { id: testId("TokenActivityId", 2) },
        ),
        // Nothing is left to put back, so nobody is told whom to ask for it.
        change({ title: "Soups", expected_titles: ["Broths"] }),
      ],
    });
    const rows = within(await table())
      .getAllByRole("row")
      .slice(1);
    const ask = "You can no longer undo it yourself: ask somebody with full access to the page.";
    expect(rows[0]).toHaveTextContent(`Before, it had the title “Broths”. ${ask}`);
    expect(rows[1]).toHaveTextContent(`and has the title “Soups” now. ${ask}`);
    expect(rows[2]).toHaveTextContent("and it has that again.");
    expect(rows[2]).not.toHaveTextContent(ask);
    expect(await table()).not.toHaveTextContent("Put back");
    expect(within(await table()).queryByRole("button")).not.toBeInTheDocument();
  });

  it("says why when somebody has renamed the page and the tree does not show it yet", async () => {
    const { user } = await open({
      entries: [change({ title: "Broths", expected_titles: ["Soups"] })],
      more: { [PATCH]: () => apiFailure("title_changed") },
    });
    const row = await line(changed);
    await user.click(within(row).getByRole("button"));
    expect(await findToast("Mocked title_changed")).toBeInTheDocument();
  });
});
