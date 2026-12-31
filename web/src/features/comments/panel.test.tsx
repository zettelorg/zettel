import { screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { NARROW_QUERY } from "@/lib/useMediaQuery";
import { deferred } from "@/test/deferred";
import { setMediaQuery } from "@/test/dom";

import {
  aComment,
  ana,
  aThread,
  ben,
  T,
  field,
  openPlan,
  panel,
  planFor,
  thread,
  threadNames,
  threadServer,
} from "./testing";

const question = () => aThread(1, [aComment(1, ben, "Is that the 14th?")]);
const late = () => aThread(2, [aComment(2, ana, "We are late."), aComment(3, ben, "Yes.")]);
const BY_BEN = "Comment by Ben on the page, no answers, open";
const BY_ANA = "Comment by Ana on the page, 1 answer, open";

/** Opens the panel with the button of the top bar. */
async function openPanel(user: Awaited<ReturnType<typeof openPlan>>["user"], name: string) {
  await user.click(await screen.findByRole("button", { name }));
  return panel();
}

describe("the button of the top bar", () => {
  it("is a speech bubble by itself on a page without open threads", async () => {
    await openPlan(threadServer());
    const button = await screen.findByRole("button", { name: "Comments" });
    expect(button).toHaveAttribute("aria-pressed", "false");
    expect(button).toHaveTextContent("");
  });

  it("shows how many threads are open, and says so to a screen reader", async () => {
    const { user } = await openPlan(threadServer([question(), late()]));
    const button = await screen.findByRole("button", { name: "Comments, 2 open" });
    expect(button).toHaveTextContent("2");
    await user.click(button);
    expect(await panel()).toBeInTheDocument();
    expect(button).toHaveAttribute("aria-pressed", "true");
    // The panel begins at its name, and gives the focus back to the button when it goes.
    await waitFor(() =>
      expect(screen.getByRole("heading", { name: "Comments", level: 2 })).toHaveFocus(),
    );
    await user.click(screen.getByRole("button", { name: "Close the comments" }));
    await waitFor(() =>
      expect(screen.queryByRole("complementary", { name: "Comments" })).not.toBeInTheDocument(),
    );
    expect(button).toHaveAttribute("aria-pressed", "false");
  });

  it("stands under the title on a narrow screen, where the bar has no room, with its word", async () => {
    setMediaQuery(NARROW_QUERY, true);
    const { user } = await openPlan(threadServer([question()]));
    const button = await screen.findByRole("button", { name: "Comments 1 open" });
    expect(button.closest("header")).toBeNull();
    // Its name is what it shows and one word more: no label says something else than the screen.
    expect(button).not.toHaveAttribute("aria-label");
    expect(within(button).getByText("1")).toBeVisible();
    await user.click(button);
    expect(await panel()).toBeInTheDocument();
    expect(button).toHaveAttribute("aria-pressed", "true");
  });
});

describe("the panel with all comments of a page", () => {
  it("lists the open threads, and first those whose words are no longer in the text", async () => {
    const marked = aThread(3, [aComment(4, ana, "Which one?"), aComment(5, ben, "The first.")], {
      anchor: { kind: "text", quote: "next Tuesday" },
    });
    const lost = aThread(4, [aComment(6, ben, "Typo.")], {
      anchor: { kind: "detached", quote: null },
    });
    const { user } = await openPlan(threadServer([question(), marked, lost]));
    const side = await openPanel(user, "Comments, 3 open");
    const open = await within(side).findByRole("list", { name: "Open threads" });
    expect(threadNames(open)).toEqual([BY_BEN, "Comment by Ana on: next Tuesday, 1 answer, open"]);
    const gone = within(side).getByRole("region", { name: "No longer in the text" });
    expect(threadNames(gone)).toEqual([
      "Comment by Ben on text that was removed, no answers, open",
    ]);
    expect(within(gone).getByText("on text that was removed")).toBeInTheDocument();
    // The group of what lost its place comes before the rest.
    expect(gone.compareDocumentPosition(open) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(within(open).getByText("next Tuesday").tagName).toBe("BDI");
  });

  it("resolves a thread, which is under “Resolved” from then on, and reopens it", async () => {
    const { user } = await openPlan(threadServer([question()]));
    const side = await openPanel(user, "Comments, 1 open");
    const one = await within(side).findByRole("article", { name: BY_BEN });
    await user.click(within(one).getByRole("button", { name: "Resolve" }));
    expect(await screen.findByText("Thread resolved")).toBeInTheDocument();
    expect(await within(side).findByText("No open comments.")).toBeInTheDocument();
    expect(await screen.findByRole("button", { name: "Comments" })).toBeInTheDocument();

    await user.click(within(side).getByRole("tab", { name: "Resolved" }));
    const resolved = await within(side).findByRole("article", {
      name: "Comment by Ben on the page, no answers, resolved",
    });
    expect(within(resolved).getByText(/^Resolved/)).toHaveTextContent("Resolved by Ana");
    expect(within(resolved).getByText("Ana").tagName).toBe("BDI");
    expect(within(resolved).getByText("Reopen to answer")).toBeInTheDocument();
    expect(within(resolved).queryByRole("button", { name: "Answer…" })).not.toBeInTheDocument();
    expect(within(resolved).queryByRole("button", { name: "Resolve" })).not.toBeInTheDocument();

    await user.click(within(resolved).getByRole("button", { name: "Reopen" }));
    expect(await screen.findByText("Thread reopened")).toBeInTheDocument();
    expect(await within(side).findByText("Nothing is resolved yet.")).toBeInTheDocument();
    await user.click(within(side).getByRole("tab", { name: "Open" }));
    expect(await within(side).findByRole("article", { name: BY_BEN })).toBeInTheDocument();
  });

  it("resolves it only after an answer that was sent before has arrived", async () => {
    const answer = deferred();
    const server = threadServer([question()]);
    server.hold(answer.promise);
    const { user, api } = await openPlan(server);
    const side = await openPanel(user, "Comments, 1 open");
    const one = await within(side).findByRole("article", { name: BY_BEN });
    await user.click(within(one).getByRole("button", { name: "Answer…" }));
    await waitFor(async () => expect(await field("Answer")).toHaveFocus());
    await user.keyboard("Yes.{Enter}");
    await within(side).findByText(/Sending…/);
    await user.click(within(one).getByRole("button", { name: "Resolve" }));
    expect(api.calls(`PUT ${T}/state`)).toHaveLength(0);
    answer.resolve();
    expect(await screen.findByText("Thread resolved")).toBeInTheDocument();
    expect(api.calls(`PUT ${T}/state`)).toHaveLength(1);
    expect(server.kept()[0]?.comments).toHaveLength(2);
  });

  it("says what there is to do while it has no thread", async () => {
    const { user } = await openPlan(threadServer());
    const side = await openPanel(user, "Comments");
    expect(await within(side).findByText("No open comments.")).toBeInTheDocument();
    expect(
      within(side).getByText("Add one under the title of the page, or mark some of its text."),
    ).toBeInTheDocument();
    await user.click(within(side).getByRole("tab", { name: "Resolved" }));
    expect(await within(side).findByText("Nothing is resolved yet.")).toBeInTheDocument();
  });

  it("tells somebody who may only read that they can read here", async () => {
    const { user } = await openPlan(threadServer(), { pages: [planFor("view")] });
    const side = await openPanel(user, "Comments");
    expect(await within(side).findByText("No open comments.")).toBeInTheDocument();
    expect(within(side).getByText("You can read comments here.")).toBeInTheDocument();
  });

  it("says that the comments could not be loaded, and tries again", async () => {
    const server = threadServer([question()]);
    const { user } = await openPlan(server);
    const side = await openPanel(user, "Comments, 1 open");
    server.down(true);
    await user.click(within(side).getByRole("tab", { name: "Resolved" }));
    expect(await within(side).findByText("Could not load the comments")).toBeInTheDocument();
    server.down(false);
    await user.click(within(side).getByRole("button", { name: "Try again" }));
    expect(await within(side).findByText("Nothing is resolved yet.")).toBeInTheDocument();
  });
});

describe("the keys in a list of threads", () => {
  it("move between the threads with Up and Down, and open one with Enter", async () => {
    const { user } = await openPlan(threadServer([question(), late()]));
    const side = await openPanel(user, "Comments, 2 open");
    const first = await within(side).findByRole("article", { name: BY_BEN });
    const second = within(side).getByRole("article", { name: BY_ANA });
    within(first).getByRole("button", { name: "Resolve" }).focus();
    await user.keyboard("{ArrowDown}");
    expect(second).toHaveFocus();
    await user.keyboard("{ArrowDown}");
    expect(second).toHaveFocus();
    await user.keyboard("{ArrowUp}");
    expect(first).toHaveFocus();
    // Its buttons follow it in the order of Tab.
    await user.tab();
    expect(within(first).getByRole("button", { name: "Resolve" })).toHaveFocus();
    first.focus();
    await user.keyboard("{Enter}");
    await waitFor(async () => expect(await field("Answer")).toHaveFocus());
    // In the field the keys are for the text.
    await user.keyboard("{ArrowDown}");
    expect(await field("Answer")).toHaveFocus();
  });
});

describe("what the server answers in parts", () => {
  it("is counted by the server, and the panel reads on when asked", async () => {
    const server = threadServer([question(), late()]);
    server.inParts(1);
    const { user } = await openPlan(server);
    const button = await screen.findByRole("button", { name: "Comments, 2 open" });
    expect(button).toHaveTextContent("2");
    await user.click(button);
    const side = await panel();
    await waitFor(() => expect(threadNames(side)).toEqual([BY_BEN]));
    await user.click(within(side).getByRole("button", { name: "Load more" }));
    await waitFor(() => expect(threadNames(side)).toEqual([BY_BEN, BY_ANA]));
    expect(within(side).queryByRole("button", { name: "Load more" })).not.toBeInTheDocument();
  });

  it("is a long thread too: its comments come part by part", async () => {
    const said = ["One.", "Two.", "Three.", "Four."].map((text, at) => aComment(at + 1, ben, text));
    const server = threadServer([aThread(1, said)]);
    server.inParts(2);
    const { user } = await openPlan(server);
    const long = await thread(/3 answers, open$/);
    await user.click(within(long).getByRole("button", { name: "2 more" }));
    expect(await within(long).findByText("Two.")).toBeInTheDocument();
    expect(within(long).queryByText("Three.")).not.toBeInTheDocument();
    await user.click(within(long).getByRole("button", { name: "Show more" }));
    expect(await within(long).findByText("Four.")).toBeInTheDocument();
    expect(within(long).getByText("Three.")).toBeInTheDocument();
    expect(within(long).queryByRole("button", { name: "Show more" })).not.toBeInTheDocument();
  });
});

it("says so where everybody sees it when the words of a thread are not on the page now", async () => {
  const about = aThread(1, [aComment(1, ben, "Which one?")], {
    anchor: { kind: "text", quote: "the plan" },
  });
  const { user } = await openPlan(threadServer([about]));
  await user.click(await screen.findByRole("button", { name: /^Comments/ }));
  await user.click(await screen.findByTitle("Show in the text"));
  expect(await screen.findByText("These words are not on the page now")).toBeInTheDocument();
  expect(await screen.findByText("Comment by Ben on: the plan, no answers, open")).toHaveAttribute(
    "role",
    "status",
  );
});

it("shows what was said in a thread, each thread in the same words wherever it stands", async () => {
  const { user } = await openPlan(threadServer([late()]));
  await thread(BY_ANA);
  await openPanel(user, "Comments, 1 open");
  await waitFor(() => expect(screen.getAllByRole("article", { name: BY_ANA })).toHaveLength(2));
  expect(screen.getAllByText("We are late.")).toHaveLength(2);
});
