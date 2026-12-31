import { act, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { hasDraft, keepDraft } from "@/lib/drafts";
import { PERSON, writeStored } from "@/lib/storage";
import { apiFailure } from "@/test/api-mock";
import { deferred } from "@/test/deferred";
import { testId } from "@/test/ids";
import { renderApp } from "@/test/render-app";
import { ana } from "@/test/sharing";
import { dismissToast } from "@/ui/Toast";

import { addressOf, budget, open, P, plan, roadmap, serve, titleField, trashed } from "./testing";

const notFound = () => screen.findByRole("heading", { level: 1, name: "Not found" });

/** Nothing on the screen or around it names the page any more. */
function expectNoTrace(title: string, path: string) {
  expect(document.body).not.toHaveTextContent(title);
  expect(document.title).toBe("Not found · Zettel");
  expect(path.toLowerCase()).not.toContain(title.toLowerCase());
}

describe("a page that is not there", () => {
  it("is not found when the address names no page", async () => {
    await open("/w/family/p/nonsense", serve());
    expect(await notFound()).toBeInTheDocument();
  });

  it("is not found when the server does not know it, and the address keeps no title", async () => {
    const unknown = { id: testId("PageId", 404) };
    const { router } = await open(addressOf(unknown, "secret-plan"), serve());
    expect(await notFound()).toBeInTheDocument();
    expectNoTrace("secret", router.state.location.pathname);
    expect(router.state.location.pathname).toBe(addressOf(unknown));
  });

  it("says that it could not be loaded when the server cannot be asked, and tries again", async () => {
    let down = true;
    const served = serve({ pages: [] });
    served.api.mock({ [`GET ${P}`]: () => (down ? apiFailure("unavailable") : plan) });
    const { user } = await open(addressOf(plan), served);
    expect(
      await screen.findByRole("heading", { level: 1, name: "Something went wrong" }),
    ).toBeInTheDocument();
    down = false;
    await user.click(screen.getByRole("button", { name: "Try again" }));
    expect(await screen.findByRole("heading", { level: 1, name: "Plan" })).toBeInTheDocument();
  });
});

describe("a page that is taken away while it is open", () => {
  it("closes to not found, and leaves its title nowhere", async () => {
    const served = serve();
    const { router } = await open(addressOf(plan, "plan"), served);
    await titleField();
    expect(document.title).toBe("Plan · Zettel");

    // The person is in the title when it happens.
    (await titleField()).focus();
    served.remove(plan);
    served.say({ type: "pages_removed", page_ids: [plan.id] });

    expect(await notFound()).toBeInTheDocument();
    expectNoTrace("Plan", router.state.location.pathname);
    // The field is gone, and the focus is not left nowhere: the screen that took its place has it.
    await waitFor(async () => expect(await notFound()).toHaveFocus());
    expect(screen.queryByRole("navigation", { name: "Breadcrumb" })).not.toBeInTheDocument();
    expect(screen.queryByRole("treeitem", { name: "Plan" })).not.toBeInTheDocument();
    // The entry of the history that Back leads to is the one without the title.
    expect(router.history.location.pathname).toBe(addressOf(plan));
  });

  it("still shows the title that was typed for it and not saved, to copy or to put away", async () => {
    const served = serve();
    served.api.mock({ [`PATCH ${P}`]: () => apiFailure("not_found") });
    const { user, router } = await open(addressOf(plan, "plan"), served);
    await titleField();
    served.remove(plan);
    await user.type(await titleField(), " for May{Enter}");
    served.say({ type: "pages_removed", page_ids: [plan.id] });
    expect(await notFound()).toBeInTheDocument();
    const kept = async () =>
      within(
        (await screen.findByText(/You gave this page the title/)).parentElement ?? document.body,
      );
    expect(await screen.findByText(/You gave this page the title/)).toHaveTextContent(
      "You gave this page the title “Plan for May”, which was not saved.",
    );
    // The toast says where it is, and that is still so once the toast is gone.
    const said = await screen.findAllByText(/is there again at the address of the page/);
    expect(said[0]).toBeInTheDocument();
    act(() => dismissToast());
    await router.navigate({ to: "/w/$slug", params: { slug: "family" } });
    await router.navigate({ href: addressOf(plan) });
    await user.click((await kept()).getByRole("button", { name: "Copy title" }));
    await waitFor(async () => expect(await navigator.clipboard.readText()).toBe("Plan for May"));
    await user.click((await kept()).getByRole("button", { name: "Put it away" }));
    expect(screen.queryByText(/You gave this page the title/)).not.toBeInTheDocument();
    expect(hasDraft(`title-draft:${plan.id}`)).toBe(false);
  });

  it("shows it too when the workspace is no longer theirs", async () => {
    writeStored(PERSON, ana);
    keepDraft(`title-draft:${plan.id}`, { title: "Plan B", known: ["Plan"] });
    serve();
    renderApp(addressOf(plan).replace("/w/family/", "/w/elsewhere/"));
    expect(await screen.findByText(/You gave this page the title/)).toHaveTextContent("Plan B");
  });

  it("shows nothing of it from the moment the workspace says that it is gone, before the server has said why", async () => {
    const answer = deferred();
    const served = serve();
    await open(addressOf(plan, "plan"), served);
    await titleField();
    served.remove(plan);
    served.api.mock({
      [`GET ${P}`]: async () => {
        await answer.promise;
        return apiFailure("not_found");
      },
    });
    // The same word comes for a page that went to the trash: only the page's own answer tells.
    served.say({ type: "pages_removed", page_ids: [plan.id] });
    await waitFor(() =>
      expect(screen.queryByRole("textbox", { name: "Title" })).not.toBeInTheDocument(),
    );
    expect(document.body).not.toHaveTextContent("Plan");
    expect(document.title).toBe("Zettel");
    expect(screen.queryByRole("navigation", { name: "Breadcrumb" })).not.toBeInTheDocument();
    expect(screen.queryByRole("heading", { name: "Not found" })).not.toBeInTheDocument();
    answer.resolve();
    expect(await notFound()).toBeInTheDocument();
  });

  it("shows nothing of a page the tree has lost, before the server has said what became of it", async () => {
    const answer = deferred();
    const served = serve();
    await open(addressOf(budget, "budget"), served);
    await titleField();
    served.remove(budget);
    served.api.mock({
      [`GET ${P}`]: async () => {
        await answer.promise;
        return apiFailure("not_found");
      },
    });
    // The tree is read again, and no longer holds the page: in the trash, or taken away.
    served.say({ type: "access_changed" });
    await waitFor(() =>
      expect(screen.queryByRole("textbox", { name: "Title" })).not.toBeInTheDocument(),
    );
    expect(document.body).not.toHaveTextContent("Budget");
    expect(document.title).toBe("Zettel");
    expect(screen.queryByRole("heading", { name: "Not found" })).not.toBeInTheDocument();
    answer.resolve();
    expect(await notFound()).toBeInTheDocument();
  });

  it("closes too when the tree is read again and no longer holds it", async () => {
    const served = serve();
    const { router } = await open(addressOf(budget, "budget"), served);
    await titleField();
    served.remove(budget);
    served.say({ type: "access_changed" });
    expect(await notFound()).toBeInTheDocument();
    expectNoTrace("Budget", router.state.location.pathname);
  });

  // The server says `pages_removed` for a page that went to the trash. A browser that asks for
  // the pages again after `pages_changed` finds it missing there, which comes to the same.
  it.each(["pages_removed", "pages_changed"] as const)(
    "turns into the page in the trash when that is what became of it (%s)",
    async (type) => {
      const served = serve();
      await open(addressOf(plan), served);
      await titleField();
      served.change(trashed(plan));
      served.say({ type, page_ids: [plan.id] });
      expect(await screen.findByText("This page is in the trash")).toBeInTheDocument();
      expect(await screen.findByRole("heading", { level: 1, name: "Plan" })).toBeInTheDocument();
      // Somebody else did it: a reader who cannot see the banner is told.
      expect(screen.getByText("This page was moved to the trash.")).toBeInTheDocument();
      expect(screen.queryByRole("textbox", { name: "Title" })).not.toBeInTheDocument();
      expect(screen.queryByRole("treeitem", { name: "Plan" })).not.toBeInTheDocument();
    },
  );

  it("keeps the other pages as they were", async () => {
    const served = serve();
    await open(addressOf(plan), served);
    await titleField();
    served.remove(roadmap);
    served.say({ type: "pages_removed", page_ids: [roadmap.id] });
    await waitFor(() =>
      expect(screen.queryByRole("treeitem", { name: "Roadmap" })).not.toBeInTheDocument(),
    );
    expect(await titleField()).toHaveValue("Plan");
  });
});
