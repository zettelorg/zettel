import { screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { threadHash, threadIn } from "@/features/tree";
import { testId, testTime } from "@/test/ids";
import { addressOf } from "@/test/workspace";

import {
  aComment,
  ana,
  aThread,
  ben,
  openPlan,
  panel,
  plan,
  planFor,
  threadServer,
} from "./testing";

const asked = () => aThread(1, [aComment(1, ben, "Is that the 14th?"), aComment(2, ana, "Yes.")]);
const done = () =>
  aThread(2, [aComment(3, ben, "The date is in.")], {
    status: { state: "resolved", by: ana, at: testTime("2026-12-02T09:00:00Z") },
  });

const at = (n: number) => `${addressOf(plan)}#${threadHash(testId("ThreadId", n))}`;

it("names a thread in an address, and reads nothing else as one", () => {
  const id = testId("ThreadId", 1);
  expect(threadIn(threadHash(id))).toBe(id);
  expect(threadIn("thread=1")).toBeNull();
  expect(threadIn(id)).toBeNull();
  expect(threadIn("")).toBeNull();
});

describe("a link to a thread", () => {
  it("is copied from the menu of its first comment, by anybody who reads it", async () => {
    const { user } = await openPlan(threadServer([asked()]), { pages: [planFor("view")] });
    await user.click(await screen.findByRole("button", { name: "Actions for the comment by Ben" }));
    await user.click(await screen.findByRole("menuitem", { name: "Copy link" }));
    const copied = new URL(await waitForCopy());
    expect(copied.pathname + copied.hash).toBe(at(1));
    expect(await screen.findByText("Link copied")).toBeInTheDocument();
  });

  it("shows that thread in the panel, whole, with the focus on it", async () => {
    await openPlan(threadServer([asked(), aThread(3, [aComment(4, ana, "Other.")])]), {
      at: at(1),
    });
    const side = within(await panel());
    const one = await side.findByRole("article", { name: /^Comment by Ben/ });
    await waitFor(() => expect(one).toHaveFocus());
    expect(within(one).getByText("Yes.")).toBeInTheDocument();
    expect(side.getAllByRole("article")).toHaveLength(1);
  });

  it("shows one that is resolved, and leads from it to all of them", async () => {
    const { user } = await openPlan(threadServer([asked(), done()]), { at: at(2) });
    const side = within(await panel());
    expect(await side.findByText(/^Resolved/)).toBeInTheDocument();
    await user.click(side.getByRole("button", { name: "All comments" }));
    expect(await side.findByRole("article", { name: /1 answer, open$/ })).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "Comments", level: 2 })).toHaveFocus();
  });

  it("says that a thread is gone, and that one could not be loaded", async () => {
    const server = threadServer([asked()]);
    server.down(true);
    const { user } = await openPlan(server, { at: at(9) });
    const side = within(await panel());
    expect(await side.findByText("Could not load the comments")).toBeInTheDocument();
    server.down(false);
    await user.click(side.getByRole("button", { name: "Try again" }));
    expect(await side.findByText("This thread was deleted.")).toBeInTheDocument();
  });

  it("leads from one thread to another on the page that is open", async () => {
    const { router } = await openPlan(threadServer([asked(), done()]), { at: at(1) });
    const side = within(await panel());
    expect(await side.findByRole("article", { name: /1 answer, open$/ })).toBeInTheDocument();
    await router.navigate({ href: at(2) });
    expect(await side.findByRole("article", { name: /no answers, resolved$/ })).toHaveFocus();
    expect(side.getAllByRole("article")).toHaveLength(1);
  });
});

async function waitForCopy(): Promise<string> {
  await screen.findByText("Link copied");
  return navigator.clipboard.readText();
}
