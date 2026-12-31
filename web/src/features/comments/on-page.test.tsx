import { screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { deferred } from "@/test/deferred";
import { testTime } from "@/test/ids";
import { addressOf, aPage } from "@/test/workspace";

import {
  aComment,
  ana,
  aThread,
  ben,
  field,
  onPage,
  openPlan,
  P,
  plain,
  plan,
  planFor,
  T,
  thread,
  threadNames,
  threadServer,
} from "./testing";

const line = (name = "Add a comment…") => screen.findByRole("button", { name });
const question = () => aThread(1, [aComment(1, ben, "Is that the 14th?")]);
const BY_BEN = "Comment by Ben on the page, no answers, open";

describe("the comments about a page", () => {
  it("are nothing but a quiet line under the title while there are none", async () => {
    await openPlan(threadServer());
    expect(await line()).toBeInTheDocument();
    expect(threadNames(onPage())).toEqual([]);
    expect(screen.queryByRole("textbox", { name: "Add a comment" })).not.toBeInTheDocument();
  });

  it("show the threads about the page, each with its first and its last comment", async () => {
    const asked = aThread(1, [
      aComment(1, ana, "Is that the 14th?"),
      aComment(2, ben, "Yes."),
      aComment(3, ana, "Good."),
      aComment(4, ben, "See you there."),
    ]);
    const { user } = await openPlan(threadServer([asked, aThread(2, [aComment(5, ben, "Late.")])]));
    const first = await thread("Comment by Ana on the page, 3 answers, open");
    expect(threadNames(onPage())).toEqual(["Comment by Ana on the page, 3 answers, open", BY_BEN]);
    expect(within(first).getByText("Is that the 14th?")).toBeInTheDocument();
    expect(within(first).getByText("See you there.")).toBeInTheDocument();
    expect(within(first).queryByText("Yes.")).not.toBeInTheDocument();
    // What is between the two comes when it is asked for.
    await user.click(within(first).getByRole("button", { name: "2 more" }));
    expect(await within(first).findByText("Yes.")).toBeInTheDocument();
    expect(within(first).getByText("Good.")).toBeInTheDocument();
    expect(within(first).getAllByText("See you there.")).toHaveLength(1);
  });

  it("take a new comment: pale until the server has it, and said to be sent only then", async () => {
    const server = threadServer();
    const answer = deferred();
    server.hold(answer.promise);
    const { user, api } = await openPlan(server);
    await user.click(await line());
    const text = await field("Add a comment");
    await waitFor(() => expect(text).toHaveFocus());
    await user.keyboard("Shall we meet?{Enter}");
    const sending = await screen.findByText(/Sending…/);
    expect(sending.closest("[data-pale]")).toHaveTextContent("Shall we meet?");
    expect(screen.queryByText("Comment sent")).not.toBeInTheDocument();
    expect(screen.queryByRole("textbox", { name: "Add a comment" })).not.toBeInTheDocument();
    answer.resolve();
    expect(await screen.findByText("Comment sent")).toBeInTheDocument();
    expect(await thread("Comment by Ana on the page, no answers, open")).toHaveTextContent(
      "Shall we meet?",
    );
    expect(screen.queryByText(/Sending…/)).not.toBeInTheDocument();
    expect(api.calls(`POST ${P}/threads`)[0]?.body).toEqual({
      text: [plain("Shall we meet?")],
    });
    // The field is closed, and the line that opens it has the focus again.
    expect(await line()).toHaveFocus();
  });

  it("put the words back into the field, with the reason, when the server refuses them", async () => {
    const server = threadServer([question()]);
    server.refuse("conflict");
    const { user } = await openPlan(server);
    await user.click(await line("Answer…"));
    await waitFor(async () => expect(await field("Answer")).toHaveFocus());
    await user.keyboard("Yes.{Enter}");
    const alert = await screen.findByText(/This thread is full\. Start a new one\./);
    expect(alert).toHaveTextContent("Your comment was not sent.");
    expect(await field("Answer")).toHaveTextContent("Yes.");
    expect(screen.queryByText(/Sending…/)).not.toBeInTheDocument();
    expect(screen.queryByText("Comment sent")).not.toBeInTheDocument();
  });

  it("take an answer, which is the last comment of its thread from then on", async () => {
    const { user, api } = await openPlan(threadServer([question()]));
    await user.click(await line("Answer…"));
    await waitFor(async () => expect(await field("Answer")).toHaveFocus());
    await user.keyboard("Yes.{Enter}");
    const answered = await thread("Comment by Ben on the page, 1 answer, open");
    expect(within(answered).getByText("Yes.")).toBeInTheDocument();
    expect(await screen.findByText("Comment sent")).toBeInTheDocument();
    expect(api.calls(`POST ${T}/comments`)[0]?.body).toEqual({ text: [plain("Yes.")] });
  });
});

describe("what somebody wrote", () => {
  it("is changed by them in a field with its words, and says that it was", async () => {
    const mine = aThread(1, [aComment(1, ana, "Is that the 14th?")]);
    const { user, api } = await openPlan(threadServer([mine]));
    await user.click(await screen.findByRole("button", { name: "Actions for the comment by Ana" }));
    await user.click(await screen.findByRole("menuitem", { name: "Edit" }));
    const text = await field("Change your comment");
    expect(text).toHaveTextContent("Is that the 14th?");
    await waitFor(() => expect(text).toHaveFocus());
    await user.keyboard(" Or the 15th?{Enter}");
    expect(await screen.findByText("Comment changed")).toBeInTheDocument();
    const changed = await thread("Comment by Ana on the page, no answers, open");
    expect(within(changed).getByText("Is that the 14th? Or the 15th?")).toBeInTheDocument();
    expect(await within(changed).findByText(/edited/)).toBeInTheDocument();
    expect(api.calls(`PUT ${T}/comments/{comment_id}`)[0]?.body).toEqual({
      text: [plain("Is that the 14th? Or the 15th?")],
    });
  });

  it("is deleted by them after a question, and the thread goes with its last comment", async () => {
    const server = threadServer([aThread(1, [aComment(1, ana, "Is that the 14th?")])]);
    const { user } = await openPlan(server);
    await user.click(await screen.findByRole("button", { name: "Actions for the comment by Ana" }));
    await user.click(await screen.findByRole("menuitem", { name: "Delete…" }));
    const dialog = await screen.findByRole("alertdialog", { name: "Delete this comment?" });
    await user.click(within(dialog).getByRole("button", { name: "Delete" }));
    expect(await screen.findByText("Comment deleted")).toBeInTheDocument();
    await waitFor(() => expect(threadNames(onPage())).toEqual([]));
    expect(server.kept()).toEqual([]);
  });

  it("is not for others to change or delete, unless they have full access", async () => {
    const { user } = await openPlan(threadServer([question()]));
    await user.click(await screen.findByRole("button", { name: "Actions for the comment by Ben" }));
    expect(await screen.findByRole("menuitem", { name: "Copy link" })).toBeInTheDocument();
    expect(screen.getAllByRole("menuitem")).toHaveLength(1);
  });

  it("is deleted by somebody with full access, who can delete the whole thread too", async () => {
    const server = threadServer([question()]);
    const { user } = await openPlan(server, { pages: [planFor("full")] });
    await user.click(await screen.findByRole("button", { name: "Actions for the comment by Ben" }));
    expect(await screen.findByRole("menuitem", { name: "Delete…" })).toBeInTheDocument();
    expect(screen.queryByRole("menuitem", { name: "Edit" })).not.toBeInTheDocument();
    await user.click(screen.getByRole("menuitem", { name: "Delete thread…" }));
    const dialog = await screen.findByRole("alertdialog", { name: "Delete this thread?" });
    await user.click(within(dialog).getByRole("button", { name: "Delete" }));
    expect(await screen.findByText("Thread deleted")).toBeInTheDocument();
    await waitFor(() => expect(threadNames(onPage())).toEqual([]));
    expect(server.kept()).toEqual([]);
  });
});

describe("somebody who may only read", () => {
  it("gets the comments, a word about it, and no field", async () => {
    await openPlan(threadServer([question()]), { pages: [planFor("view")] });
    const one = await thread(BY_BEN);
    expect(within(one).getByText("Is that the 14th?")).toBeInTheDocument();
    expect(within(onPage()).getByText("You can read comments here.")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Answer…" })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Add a comment…" })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Resolve" })).not.toBeInTheDocument();
  });

  it("gets nothing under the title of a page without comments", async () => {
    await openPlan(threadServer(), { pages: [planFor("view")] });
    expect(await screen.findByRole("button", { name: "Comments" })).toBeInTheDocument();
    expect(screen.queryByRole("region", { name: "Comments on this page" })).not.toBeInTheDocument();
  });
});

it("shows the comments of a page in the trash, and no way to write or change one", async () => {
  const inTrash = {
    ...aPage(planFor("full")),
    state: { state: "trashed" as const, at: testTime("2026-12-22T10:00:00Z"), by: ben },
  };
  const mine = aThread(1, [aComment(1, ana, "Is that the 14th?"), aComment(2, ben, "Yes.")]);
  await openPlan(threadServer([mine]), {
    pages: [],
    at: addressOf(plan),
    more: { [`GET ${P}`]: () => inTrash },
  });
  const one = await thread("Comment by Ana on the page, 1 answer, open");
  expect(within(one).getByText("Yes.")).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Answer…" })).not.toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Add a comment…" })).not.toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Resolve" })).not.toBeInTheDocument();
  expect(screen.queryByRole("button", { name: /^Actions for/ })).not.toBeInTheDocument();
  expect(screen.queryByText("You can read comments here.")).not.toBeInTheDocument();
});

it("keeps the page usable when its comments cannot be loaded, and tries again", async () => {
  const server = threadServer([question()]);
  server.down(true);
  const { user } = await openPlan(server);
  expect(await screen.findByText("Could not load the comments")).toBeInTheDocument();
  expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent(plan.title);
  server.down(false);
  await user.click(within(onPage()).getByRole("button", { name: "Try again" }));
  expect(await screen.findByText("Is that the 14th?")).toBeInTheDocument();
  expect(screen.queryByText("Could not load the comments")).not.toBeInTheDocument();
});

it("keeps every name and every text in a direction of its own", async () => {
  // A name and a comment that both turn what follows them, if nothing holds them.
  const turned = { ...ben, display_name: "\u202Enimda" };
  const said = aThread(1, [aComment(1, turned, "\u202Eti daer"), aComment(2, ana, "שלום")]);
  await openPlan(threadServer([said], [ana, turned]));
  const one = await thread(/1 answer, open$/);
  const name = within(one).getByText(turned.display_name);
  expect(name.tagName).toBe("BDI");
  expect(within(one).getByText("Ana").tagName).toBe("BDI");
  for (const text of ["\u202Eti daer", "שלום"]) {
    expect(within(one).getByText(text).closest("p")).toHaveAttribute("dir", "auto");
  }
});
