import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import type { Page } from "@/api/types";
import { apiFailure } from "@/test/api-mock";
import { deferred } from "@/test/deferred";
import { listOf } from "@/test/lists";
import { holdClock, passes, pause } from "@/test/rest";

import {
  addressOf,
  edited,
  editing,
  open,
  P,
  plan,
  roadmap,
  serve,
  titleField,
  W,
} from "./testing";

const heading = (name: string) => screen.findByRole("heading", { level: 1, name });

describe("the head of a page", () => {
  it("shows title and icon from the tree before the page's own answer is there", async () => {
    const answer = deferred();
    const rocket: Page = { ...plan, node: { ...plan.node, icon: "🚀" } };
    const served = serve({ pages: [roadmap, rocket] });
    served.api.mock({
      [`GET ${P}`]: async () => {
        await answer.promise;
        return rocket;
      },
    });
    await open(addressOf(plan.node), served);
    expect(await titleField()).toHaveValue("Plan");
    expect(await heading("Plan")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Change icon, 🚀" })).toBeInTheDocument();
    expect(document.title).toBe("Plan · Zettel");
    expect(served.api.calls(`GET ${P}`)).toHaveLength(1);
    answer.resolve();
  });

  it("tells of the visit once for each time the page is opened, whatever is asked again", async () => {
    const served = serve();
    await open(addressOf(plan.node), served);
    await titleField();
    await waitFor(() => expect(served.api.calls(`PUT ${P}/visit`)).toHaveLength(1));
    served.say({ type: "pages_changed", page_ids: [plan.node.id] });
    served.say({ type: "pages_changed", page_ids: [roadmap.node.id] });
    await waitFor(() => expect(served.api.calls(`PUT ${P}/visit`)).toHaveLength(1));
  });

  it("shows no toast when the visit could not be told", async () => {
    const served = serve({ more: { [`PUT ${P}/visit`]: () => apiFailure("unavailable") } });
    await open(addressOf(plan.node), served);
    await titleField();
    await waitFor(() => expect(served.api.calls(`PUT ${P}/visit`)).toHaveLength(1));
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    expect(screen.queryByText(/went wrong/i)).not.toBeInTheDocument();
  });

  it("calls a page without a title Untitled, in the field and in the window", async () => {
    const untitled: Page = { ...plan, node: { ...plan.node, title: "" } };
    await open(addressOf(plan.node), serve({ pages: [roadmap, untitled] }));
    const field = await titleField();
    expect(field).toHaveValue("");
    expect(field).toHaveAttribute("placeholder", "Untitled");
    expect(await heading("Untitled")).toBeInTheDocument();
    expect(document.title).toBe("Untitled · Zettel");
  });

  it("gives somebody who may only read the title as text, and says what they may do", async () => {
    const readable: Page = { ...plan, node: { ...plan.node, level: "view" } };
    await open(addressOf(plan.node), serve({ pages: [roadmap, readable] }));
    expect(await heading("Plan")).toBeInTheDocument();
    expect(screen.queryByRole("textbox", { name: "Title" })).not.toBeInTheDocument();
    expect(screen.getByText(/You can view/)).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /icon/i })).not.toBeInTheDocument();
  });

  it("says when the page was last edited", async () => {
    await open(addressOf(plan.node), serve());
    await titleField();
    const edit = screen.getByText(/^Edited/);
    expect(within(edit).getByRole("time")).toHaveAttribute("datetime", plan.node.updated_at);
  });
});

describe("typing a title", () => {
  it("sends it a moment after the last key, and the window and the sidebar follow", async () => {
    const served = editing();
    const { user } = await open(addressOf(plan.node), served);
    const field = await titleField();
    await user.type(field, " B");
    expect(field).toHaveValue("Plan B");
    expect(served.titles()).toEqual([]);
    await waitFor(() => expect(served.titles()).toEqual(["Plan B"]));
    expect(document.title).toBe("Plan B · Zettel");
    expect(await screen.findByRole("treeitem", { name: "Plan B" })).toBeInTheDocument();
    expect(field).toHaveValue("Plan B");
  });

  it.each(["{Enter}", "{Tab}"])("sends it at once on %s, without a line break", async (key) => {
    const served = editing();
    const { user } = await open(addressOf(plan.node), served);
    const field = await titleField();
    await user.type(field, ` B${key}`);
    // It is on its way at once, which takes a few turns and never the wait for another key.
    for (let turn = 0; turn < 20 && served.titles().length === 0; turn += 1) await pause(0);
    expect(served.titles()).toEqual(["Plan B"]);
    expect(field).toHaveValue("Plan B");
  });

  it("keeps a space that is typed before the tree has heard of the title before it", async () => {
    const served = serve();
    const asked = deferred();
    served.api.mock({
      [`PATCH ${P}`]: ({ body }) => {
        const next = edited(served.now(plan), body);
        served.change(next);
        // The workspace's own connection is faster than the answer: the tree asks for the page.
        served.say({ type: "pages_changed", page_ids: [next.node.id] });
        return next;
      },
      [`GET ${W}/pages`]: async () => {
        await asked.promise;
        return listOf([served.now(plan).node]);
      },
    });
    const { user } = await open(addressOf(plan.node), served);
    const field = await titleField();
    await user.type(field, " B");
    // Once for the event, and once more for the answer, which may be older: the title is saved.
    await waitFor(() => expect(served.api.calls(`GET ${W}/pages`)).toHaveLength(2));
    await user.type(field, " ");
    asked.resolve();
    expect(await screen.findByRole("treeitem", { name: "Plan B" })).toBeInTheDocument();
    expect(field).toHaveValue("Plan B ");
  });

  it("sends nothing while an input method composes, and sends when it is done", async () => {
    const served = editing();
    await open(addressOf(plan.node), served);
    const field = await titleField();
    holdClock();
    fireEvent.compositionStart(field);
    fireEvent.change(field, { target: { value: "プラン" } });
    fireEvent.keyDown(field, { key: "Enter", isComposing: true });
    // Longer than a title waits before it is saved.
    await passes(400);
    expect(served.titles()).toEqual([]);
    expect(field).toHaveValue("プラン");
    fireEvent.compositionEnd(field);
    await waitFor(() => expect(served.titles()).toEqual(["プラン"]));
  });

  it("keeps the text when it could not be saved, says so, and sends it again when asked", async () => {
    const served = serve();
    let refuse = true;
    const sent: string[] = [];
    served.api.mock({
      [`PATCH ${P}`]: ({ body }) => {
        if (body.title !== undefined) sent.push(body.title);
        return refuse ? apiFailure("forbidden") : edited(plan, body);
      },
    });
    const { user } = await open(addressOf(plan.node), served);
    const field = await titleField();
    await user.type(field, " B{Enter}");
    expect(await screen.findByText(/This title was not saved/)).toBeInTheDocument();
    // The sidebar shows what the server has. The field keeps what was typed.
    expect(await screen.findByRole("treeitem", { name: "Plan" })).toBeInTheDocument();
    expect(field).toHaveValue("Plan B");
    refuse = false;
    // By keyboard: Tab leaves the field for the button, which sends the title again by itself,
    // and the button is gone before it can be pressed. The focus is in the field, not nowhere.
    await user.tab();
    await waitFor(() => expect(field).toHaveFocus());
    await waitFor(() => expect(sent).toEqual(["Plan B", "Plan B"]));
    await waitFor(() =>
      expect(screen.queryByText(/This title was not saved/)).not.toBeInTheDocument(),
    );
    expect(field).toHaveValue("Plan B");
  });

  it("does not call it a refusal when no answer came", async () => {
    const served = serve({
      more: {
        [`PATCH ${P}`]: () => {
          throw new TypeError("Failed to fetch");
        },
      },
    });
    const { user } = await open(addressOf(plan.node), served);
    await user.type(await titleField(), " B{Enter}");
    expect(await screen.findByText(/We don't know if this title was saved/)).toBeInTheDocument();
    expect(screen.queryByText(/was not saved/)).not.toBeInTheDocument();
  });
});

describe("a title somebody else changes", () => {
  const renamedTo = (title: string): Page => ({ ...plan, node: { ...plan.node, title } });

  it("is shown at once while nothing was typed", async () => {
    const served = serve();
    await open(addressOf(plan.node), served);
    const field = await titleField();
    served.change(renamedTo("Roadmap 2027"));
    served.say({ type: "pages_changed", page_ids: [plan.node.id] });
    await waitFor(() => expect(field).toHaveValue("Roadmap 2027"));
    expect(document.title).toBe("Roadmap 2027 · Zettel");
  });

  it("does not replace what is being typed, and is named when the typed title replaces it", async () => {
    const served = editing();
    const { user } = await open(addressOf(plan.node), served);
    const field = await titleField();
    // Held in the field by a composition, so that nothing is sent meanwhile.
    fireEvent.compositionStart(field);
    await user.type(field, " B");
    served.change(renamedTo("Roadmap 2027"));
    served.say({ type: "pages_changed", page_ids: [plan.node.id] });
    expect(await screen.findByRole("treeitem", { name: "Roadmap 2027" })).toBeInTheDocument();
    expect(field).toHaveValue("Plan B");
    fireEvent.compositionEnd(field);
    await waitFor(() => expect(served.titles()).toEqual(["Plan B"]));
    expect(await screen.findByText("Your title replaced another one")).toBeInTheDocument();
    expect(screen.getByText(/gave this page “Roadmap 2027” as its title/)).toBeInTheDocument();
    expect(field).toHaveValue("Plan B");
  });
});

describe("a page that somebody makes read-only while it is open", () => {
  it("keeps the focus on the page, and tells a screen reader what changed", async () => {
    const served = serve();
    await open(addressOf(plan.node), served);
    (await titleField()).focus();
    served.change({ ...plan, node: { ...plan.node, level: "view" } });
    served.say({ type: "pages_changed", page_ids: [plan.node.id] });
    await waitFor(() =>
      expect(screen.queryByRole("textbox", { name: "Title" })).not.toBeInTheDocument(),
    );
    await waitFor(() =>
      expect(screen.getByRole("heading", { level: 1, name: "Plan" })).toHaveFocus(),
    );
    expect(screen.getByText("You can only read this page now.")).toHaveAttribute("role", "status");
    // And back: whoever may change it again hears that too.
    served.change(plan);
    served.say({ type: "pages_changed", page_ids: [plan.node.id] });
    expect(await screen.findByText("You can change this page now.")).toBeInTheDocument();
  });
});
