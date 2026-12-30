import { screen, waitFor } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { hasDraft, keepDraft, keptDraft } from "@/lib/drafts";
import { apiFailure } from "@/test/api-mock";

import { addressOf, editing, open, P, plan, serve, titleField, trashed } from "./testing";

const KEPT = `title-draft:${plan.node.id}` as const;

describe("a title that the server never got", () => {
  it("is kept with every key while the server is away, also after the page was left", async () => {
    const served = serve({ more: { [`PATCH ${P}`]: () => apiFailure("unavailable") } });
    const { user, router } = await open(addressOf(plan.node), served);
    await user.type(await titleField(), " B{Enter}");
    expect(keptDraft(KEPT)).toMatchObject({ title: "Plan B" });
    expect(await screen.findByText(/We don't know if this title was saved/)).toBeInTheDocument();
    await router.navigate({ to: "/w/$slug", params: { slug: "family" } });
    expect(
      (await screen.findAllByText(/is there again when you open the page/)).length,
    ).toBeGreaterThan(0);
    expect(keptDraft(KEPT)).toMatchObject({ title: "Plan B" });

    // The server is back, and so is she: the title is in its field, and is saved by itself.
    const back = editing(plan, served);
    await router.navigate({ href: addressOf(plan.node) });
    expect(await titleField()).toHaveValue("Plan B");
    await waitFor(() => expect(back.titles()).toEqual(["Plan B"]));
    await waitFor(() => expect(hasDraft(KEPT)).toBe(false));
  });

  it("is in the field again after a reload, and is saved", async () => {
    keepDraft(KEPT, { title: "Plan B", known: ["Plan"] });
    const served = editing();
    await open(addressOf(plan.node), served);
    await waitFor(async () => expect(await titleField()).toHaveValue("Plan B"));
    await waitFor(() =>
      expect(served.sent).toEqual([{ edit: "set_title", title: "Plan B", expected: ["Plan"] }]),
    );
    await waitFor(() => expect(hasDraft(KEPT)).toBe(false));
  });

  it("is not saved over the title that somebody else gave the page: both are shown", async () => {
    keepDraft(KEPT, { title: "Plan B", known: ["Roadmap for May"] });
    const served = editing();
    const { user } = await open(addressOf(plan.node), served);
    const theirs = await screen.findByRole("button", { name: "Use theirs" });
    expect(await titleField()).toHaveValue("Plan B");
    expect(served.sent).toEqual([]);
    await user.click(theirs);
    expect(await titleField()).toHaveValue("Plan");
    expect(hasDraft(KEPT)).toBe(false);
  });

  it("is forgotten when the server has it already", async () => {
    keepDraft(KEPT, { title: "Plan", known: ["Pla"] });
    const served = editing();
    await open(addressOf(plan.node), served);
    await titleField();
    await waitFor(() => expect(hasDraft(KEPT)).toBe(false));
    expect(served.sent).toEqual([]);
  });

  it.each([
    ["is in the trash", trashed(plan)],
    ["may only be read by now", { ...plan, node: { ...plan.node, level: "view" } } as const],
  ])("is shown to copy or to put away on a page that %s", async (_how, page) => {
    keepDraft(KEPT, { title: "Plan B", known: ["Plan"] });
    const { user } = await open(addressOf(plan.node), serve({ pages: [page] }));
    expect(await screen.findByText(/You gave this page the title/)).toHaveTextContent("Plan B");
    await user.click(screen.getByRole("button", { name: "Copy title" }));
    await waitFor(async () => expect(await navigator.clipboard.readText()).toBe("Plan B"));
    await user.click(screen.getByRole("button", { name: "Put it away" }));
    expect(screen.queryByText(/You gave this page the title/)).not.toBeInTheDocument();
    expect(hasDraft(KEPT)).toBe(false);
  });
});
