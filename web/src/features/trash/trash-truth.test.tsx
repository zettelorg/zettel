import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import { parseText } from "@/api/boundary";
import { apiFailure, type MockHandlers } from "@/test/api-mock";
import { testId } from "@/test/ids";
import { deferred } from "@/test/deferred";
import { renderApp } from "@/test/render-app";
import { aPage } from "@/test/sharing";

import { budget, P, path, picker, plan, restore, row, serve, show, trashed, W } from "./testing";

describe("a trash that comes in parts", () => {
  const text = `1766674800500001_${plan.id}`;
  const many = Array.from({ length: 200 }, (_one, n) => trashed(1000 + n, `Old page ${n}`));

  function cursor() {
    const read = parseText("TrashCursor", text);
    if (read === null) throw new Error("the cursor of the test is malformed");
    return read;
  }

  it("asks for the next part by itself when the end is near, with the place as it came", async () => {
    const { api } = serve([], {
      [`GET ${W}/trash`]: ({ query }) =>
        query["after"] === undefined
          ? { pages: [plan], next: cursor() }
          : { pages: [budget], next: null },
    });
    renderApp(path);
    expect(await row("Budget")).toBeInTheDocument();
    expect(await row("Plan")).toBeInTheDocument();
    expect(api.calls(`GET ${W}/trash`).at(-1)?.query).toEqual({ after: text });
    // The last part: nothing more is offered, and the table knows how long it is.
    await waitFor(() =>
      expect(screen.queryByRole("button", { name: "Show more" })).not.toBeInTheDocument(),
    );
    expect(screen.getByRole("table")).toHaveAttribute("aria-rowcount", "2");
  });

  it("draws only the rows in view, and says that there is more without a number", async () => {
    const { api } = serve([], {
      [`GET ${W}/trash`]: ({ query }) =>
        query["after"] === undefined
          ? { pages: many, next: cursor() }
          : { pages: [budget], next: null },
    });
    const user = userEvent.setup();
    renderApp(path);
    await row("Old page 0");
    expect(screen.getAllByRole("row").length).toBeLessThanOrEqual(60);
    expect(screen.queryByRole("row", { name: /^Old page 150/ })).toBeNull();
    // Far from the end, nothing is asked for yet.
    expect(api.calls(`GET ${W}/trash`)).toHaveLength(1);
    expect(screen.getByText("There are older pages in the trash.")).not.toHaveTextContent(/\d/);
    expect(screen.getByRole("table")).toHaveAttribute("aria-rowcount", "-1");

    await user.click(screen.getByRole("button", { name: "Show more" }));
    await waitFor(() => expect(api.calls(`GET ${W}/trash`)).toHaveLength(2));
    expect(api.calls(`GET ${W}/trash`).at(-1)?.query).toEqual({ after: text });
  });

  it("keeps what is loaded usable when the next part does not come", async () => {
    let fail = true;
    serve([], {
      [`GET ${W}/trash`]: ({ query }) => {
        if (query["after"] === undefined) return { pages: [plan], next: cursor() };
        return fail ? apiFailure("unavailable") : { pages: [budget], next: null };
      },
    });
    const user = userEvent.setup();
    renderApp(path);
    expect(await screen.findByRole("alert")).toHaveTextContent(
      /The next part of the trash could not be loaded\./,
    );
    // Not locked: the rows that are there are as the server last said.
    expect(screen.queryByText(/could not be reloaded/)).not.toBeInTheDocument();
    expect(within(await row("Plan")).getByRole("button", { name: "Restore Plan" })).toBeEnabled();

    fail = false;
    await user.click(screen.getByRole("button", { name: "Try again" }));
    expect(await row("Budget")).toBeInTheDocument();
  });

  it("offers nothing more when the first part is all there is", async () => {
    serve([plan]);
    renderApp(path);
    await row("Plan");
    expect(screen.queryByRole("button", { name: "Show more" })).not.toBeInTheDocument();
    expect(screen.queryByText("There are older pages in the trash.")).not.toBeInTheDocument();
  });
});

describe("who keeps a page that leaves the trash for another place", () => {
  const cyByName = {
    grantee: { kind: "user", user_id: testId("UserId", 3) },
    name: "Cy",
    level: "edit",
    source: { from: "here" },
    is_capped: false,
    direct: { level: "edit", without: null, mine_without: "full" },
  } as const;

  async function consentFor(place: string, more: MockHandlers) {
    serve([budget], {
      [`POST ${P}/restore`]: () => apiFailure("access_would_change"),
      ...more,
    });
    const user = userEvent.setup();
    await show();
    await restore(user, "Budget");
    const dialog = await screen.findByRole("dialog", { name: "Restore “Budget”" });
    await user.click(await (await picker(dialog)).findByRole("treeitem", { name: place }));
    await user.click(within(dialog).getByRole("button", { name: "Restore here" }));
    return screen.findByRole("alertdialog");
  }

  it("names the people the page itself is shared with, who come along into a private space", async () => {
    const confirm = await consentFor("Private", {
      [`GET ${P}/access`]: () => ({
        mode: "extended",
        mine: { level: "full", source: { from: "here" } },
        entries: [cyByName],
      }),
    });
    await waitFor(() =>
      expect(confirm).toHaveTextContent(
        "Only you and the people this page is shared with separately will be able to open it: Cy.",
      ),
    );
    expect(confirm).not.toHaveTextContent("Only you will be able to open this page.");
  });

  it("does not say that nobody else can open it while that is not known", async () => {
    const confirm = await consentFor("Private", {
      [`GET ${P}/access`]: () => apiFailure("unavailable"),
    });
    expect(confirm).toHaveTextContent(
      "Only you and the people this page is shared with separately will be able to open it.",
    );
    expect(confirm).not.toHaveTextContent("Only you will be able to open this page.");
  });

  it("says that only the reader can open it when the server lists nobody else", async () => {
    const confirm = await consentFor("Private", {});
    await waitFor(() =>
      expect(confirm).toHaveTextContent("Only you will be able to open this page."),
    );
  });
});

describe("what the trash does not know", () => {
  const unknown = "We don't know if this went through.";
  const outOfDate =
    "The trash could not be reloaded, so it may be out of date. Nothing can be changed here until it is.";

  it("restores one page for a double click, not the one that moves up under the pointer", async () => {
    const { api } = serve([plan, budget], { [`POST ${P}/restore`]: () => aPage() });
    const user = userEvent.setup();
    renderApp(path);
    await user.dblClick(within(await row("Plan")).getByRole("button", { name: "Restore Plan" }));
    await waitFor(() => expect(api.calls(`POST ${P}/restore`).length).toBeGreaterThan(0));
    expect(api.calls(`POST ${P}/restore`)).toHaveLength(1);
  });

  it("says that a restore is not known to have happened when no answer came", async () => {
    serve([plan], {
      [`POST ${P}/restore`]: () => {
        throw new TypeError("Failed to fetch");
      },
    });
    const user = userEvent.setup();
    renderApp(path);
    await restore(user, "Plan");
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent(unknown);
    expect(alert).not.toHaveTextContent("was not restored");
  });

  it("marks the list as out of date when it could not be read after a restore, and offers nothing", async () => {
    let down = false;
    serve([plan, budget], {
      [`POST ${P}/restore`]: () => {
        down = true;
        return aPage();
      },
      [`GET ${W}/trash`]: () =>
        down ? apiFailure("unavailable") : { pages: [plan, budget], next: null },
    });
    const user = userEvent.setup();
    renderApp(path);
    await restore(user, "Plan");
    expect(await screen.findByText(outOfDate)).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /^Restore/ })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /^Actions for/ })).not.toBeInTheDocument();

    down = false;
    await user.click(screen.getByRole("button", { name: "Reload" }));
    expect(
      await within(await row("Plan")).findByRole("button", { name: "Restore Plan" }),
    ).toBeInTheDocument();
  });

  it("does not say that a page was not restored when the answer to the consent never came", async () => {
    serve([budget], {
      [`POST ${P}/restore`]: ({ body }) => {
        if (body.space_id !== undefined && body.access_change === "accept") {
          throw new TypeError("Failed to fetch");
        }
        return apiFailure("access_would_change");
      },
    });
    const user = userEvent.setup();
    await show();
    await restore(user, "Budget");
    const dialog = await screen.findByRole("dialog", { name: "Restore “Budget”" });
    await user.click(await (await picker(dialog)).findByRole("treeitem", { name: "General" }));
    await user.click(within(dialog).getByRole("button", { name: "Restore here" }));
    const confirm = await screen.findByRole("alertdialog");
    await user.click(within(confirm).getByRole("button", { name: "Restore" }));
    const alert = await within(confirm).findByRole("alert");
    expect(alert).toHaveTextContent("We don't know if this went through.");
    expect(alert).not.toHaveTextContent("was not restored");
  });

  it("says that a page was not restored when its question arrives after the trash was left", async () => {
    const answer = deferred();
    serve([plan], {
      [`POST ${P}/restore`]: async () => {
        await answer.promise;
        return apiFailure("parent_trashed");
      },
    });
    const user = userEvent.setup();
    const { router } = renderApp(path);
    await restore(user, "Plan");
    await act(() => router.navigate({ to: "/w/$slug", params: { slug: "family" } }));
    answer.resolve();
    // A toast, which is in the page once to be seen and once to be read out.
    const said = await screen.findAllByText(
      "“Plan” was not restored. The page above it is in the trash too, so it needs a new place. Open the trash to restore it.",
    );
    expect(said.length).toBeGreaterThan(0);
  });
});
