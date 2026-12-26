import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import { apiFailure } from "@/test/api-mock";
import { deferred } from "@/test/deferred";
import { renderApp } from "@/test/render-app";
import { aPage } from "@/test/sharing";

import { budget, P, path, plan, restore, row, serve, W } from "./testing";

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
      [`GET ${W}/trash`]: () => (down ? apiFailure("unavailable") : [plan, budget]),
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
