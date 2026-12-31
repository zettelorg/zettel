import { screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { deferred } from "@/test/deferred";
import { drawn } from "@/test/drawn";

import {
  aComment,
  ana,
  aThread,
  ben,
  field,
  onPage,
  openPlan,
  P,
  panel,
  planFor,
  T,
  thread,
  threadServer,
} from "./testing";

type User = Awaited<ReturnType<typeof openPlan>>["user"];

const button = (name: string | RegExp) => screen.findByRole("button", { name });
// The numbers of threads and comments are ids of one kind in a test: a refusal goes by the id alone.
const mine = () => aThread(9, [aComment(1, ana, "Is that the 14th?")]);
const talk = () =>
  aThread(1, [
    aComment(1, ana, "Is that the 14th?"),
    aComment(2, ben, "Yes."),
    aComment(3, ana, "Good."),
  ]);

/** Opens the field that changes the first comment, with its words in it. */
async function edit(user: User) {
  await user.click(await button("Actions for the comment by Ana"));
  await user.click(await screen.findByRole("menuitem", { name: "Edit" }));
  await waitFor(async () => expect(await field("Change your comment")).toHaveFocus());
}

describe("the focus", () => {
  it("goes on to the menu of the comment when the field for a change closes", async () => {
    const { user } = await openPlan(threadServer([mine()]));
    await edit(user);
    await user.keyboard("{Escape}");
    await waitFor(async () => expect(await button(/^Actions for/)).toHaveFocus());
    await edit(user);
    await user.keyboard(" Or the 15th?{Enter}");
    expect(await screen.findByText("Comment changed")).toBeInTheDocument();
    await waitFor(async () => expect(await button(/^Actions for/)).toHaveFocus());
  });

  it("stays where the person went while a comment was on its way", async () => {
    const server = threadServer();
    const answer = deferred();
    server.hold(answer.promise);
    const { user } = await openPlan(server);
    await user.click(await button("Add a comment…"));
    await waitFor(async () => expect(await field("Add a comment")).toHaveFocus());
    await user.keyboard("Shall we meet?{Enter}");
    await screen.findByText(/Sending…/);
    const elsewhere = await button("Comments");
    elsewhere.focus();
    answer.resolve();
    expect(await screen.findByText("Comment sent")).toBeInTheDocument();
    expect(await button("Add a comment…")).toBeInTheDocument();
    expect(elsewhere).toHaveFocus();
  });

  const refused = [
    { what: "a new comment", opens: "Add a comment…", name: "Add a comment", words: "Shall we?" },
    { what: "an answer", opens: "Answer…", name: "Answer", words: "Yes." },
    { what: "a change", opens: null, name: "Change your comment", words: " Or not?" },
  ].flatMap((one) => [
    { ...one, goes: true, where: "stays where the person went" },
    { ...one, goes: false, where: "comes to the field if they went nowhere" },
  ]);
  it.each(refused)("$where when $what is refused late", async ({ opens, name, words, goes }) => {
    const server = threadServer([mine()]);
    const answer = deferred();
    server.hold(answer.promise);
    server.refuse("conflict");
    const { user } = await openPlan(server);
    await screen.findByText("Is that the 14th?");
    if (opens === null) await edit(user);
    else await user.click(await button(opens));
    await waitFor(async () => expect(await field(name)).toHaveFocus());
    await user.keyboard(`${words}{Enter}`);
    await screen.findByText(/Sending…/);
    const elsewhere = await button(/^Comments/);
    if (goes) elsewhere.focus();
    answer.resolve();
    expect(await screen.findByRole("alert")).toBeInTheDocument();
    await field(name);
    await drawn();
    await waitFor(async () => expect(goes ? elsewhere : await field(name)).toHaveFocus());
  });

  it("stays on the button of the top bar when the first thread is there", async () => {
    const server = threadServer();
    const { told } = await openPlan(server);
    const comments = await button("Comments");
    comments.focus();
    server.start(mine());
    told();
    await waitFor(() => expect(comments).toHaveAccessibleName("Comments, 1 open"));
    expect(comments).toHaveFocus();
  });

  it("does not leave for another thread with the key that opens a menu", async () => {
    const other = aThread(2, [aComment(5, ben, "Late.")]);
    const { user } = await openPlan(threadServer([mine(), other]));
    // The menu takes the focus in any case: what counts is whether the thread below had it before.
    const left = vi.fn<() => void>();
    (await thread(/^Comment by Ben/)).addEventListener("focus", left);
    (await button("Actions for the comment by Ana")).focus();
    await user.keyboard("{ArrowDown}");
    expect(await screen.findByRole("menuitem", { name: "Edit" })).toBeInTheDocument();
    expect(left).not.toHaveBeenCalled();
  });
});

describe("a comment that another one takes the place of", () => {
  /** Asks whether to delete the comment that `by` wrote, as somebody with full access. */
  async function ask(user: User, by: string) {
    await user.click(await button(`Actions for the comment by ${by}`));
    await user.click(await screen.findByRole("menuitem", { name: "Delete…" }));
    return screen.findByRole("alertdialog", { name: "Delete this comment?" });
  }
  const noQuestion = () =>
    waitFor(() => expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument());

  it("takes the question whether to delete it along: a new answer is not what was asked about", async () => {
    const asked = aThread(1, [aComment(1, ana, "Is that the 14th?"), aComment(2, ben, "Yes.")]);
    const server = threadServer([asked]);
    const { user, told } = await openPlan(server, { pages: [planFor("full")] });
    await ask(user, "Ben");
    server.answer(asked, aComment(3, ana, "Good."));
    told();
    await noQuestion();
    expect(server.kept()[0]?.comments).toHaveLength(3);
  });

  it("does so at the head of a thread too, where the next comment moves up", async () => {
    const asked = aThread(1, [aComment(1, ana, "Is that the 14th?"), aComment(2, ben, "Yes.")]);
    const server = threadServer([asked]);
    const { user, told } = await openPlan(server, { pages: [planFor("full")] });
    await ask(user, "Ana");
    asked.comments.shift();
    told();
    await noQuestion();
    expect(server.kept()[0]?.comments).toHaveLength(1);
  });
});

describe("what fails", () => {
  it("leaves the line that begins a comment when the lists cannot be read again", async () => {
    const server = threadServer();
    const { told, api } = await openPlan(server);
    await button("Add a comment…");
    const before = api.calls(`GET ${P}/threads`).length;
    server.down(true);
    told();
    await waitFor(() => expect(api.calls(`GET ${P}/threads`).length).toBeGreaterThan(before));
    expect(await button("Add a comment…")).toBeInTheDocument();
    expect(screen.queryByText("Could not load the comments")).not.toBeInTheDocument();
  });

  it("is said when the rest of a thread, or its next part, does not come", async () => {
    const server = threadServer([talk()]);
    server.inParts(1);
    const { user } = await openPlan(server);
    const one = within(await thread(/2 answers, open$/));
    server.down(true);
    await user.click(one.getByRole("button", { name: "1 more" }));
    expect(await one.findByText("Could not load the comments")).toBeInTheDocument();
    server.down(false);
    await user.click(one.getByRole("button", { name: "Try again" }));
    const more = await one.findByRole("button", { name: "Show more" });
    server.down(true);
    await user.click(more);
    expect(await one.findByText("Could not load the comments")).toBeInTheDocument();
    server.down(false);
    await user.click(one.getByRole("button", { name: "Try again" }));
    expect(await one.findByText("Yes.")).toBeInTheDocument();
  });

  it("is said when more threads do not come, with a way to ask again", async () => {
    const server = threadServer([mine(), aThread(2, [aComment(5, ben, "Late.")])]);
    server.inParts(1);
    const { user } = await openPlan(server);
    await user.click(await button("Comments, 2 open"));
    const side = within(await panel());
    server.down(true);
    await user.click(await side.findByRole("button", { name: "Load more" }));
    expect(await side.findByText("Could not load the comments")).toBeInTheDocument();
    server.down(false);
    await user.click(side.getByRole("button", { name: "Try again" }));
    expect(await side.findByRole("article", { name: /^Comment by Ben/ })).toBeInTheDocument();
  });

  it("is said at the thread that was not resolved", async () => {
    const server = threadServer([mine()]);
    server.refuse("forbidden");
    const { user } = await openPlan(server);
    const one = within(await thread(/^Comment by Ana/));
    await user.click(one.getByRole("button", { name: "Resolve" }));
    const alert = await one.findByRole("alert");
    expect(alert).toHaveTextContent("The thread was not resolved.");
    expect(alert).toHaveTextContent("You may not do this on this page any more.");
    expect(server.kept()[0]?.status).toEqual({ state: "open" });
  });
});

describe("a thread that is open here", () => {
  it("stays unfolded when an answer arrives that was sent before", async () => {
    const server = threadServer([talk()]);
    const answer = deferred();
    const { user, api } = await openPlan(server);
    const one = within(await thread(/2 answers, open$/));
    await user.click(one.getByRole("button", { name: "Answer…" }));
    await waitFor(async () => expect(await field("Answer")).toHaveFocus());
    server.hold(answer.promise);
    await user.keyboard("See you there.{Enter}");
    await one.findByText(/Sending…/);
    await user.click(one.getByRole("button", { name: "1 more" }));
    expect(await one.findByText("Yes.")).toBeInTheDocument();
    answer.resolve();
    expect(await screen.findByText("Comment sent")).toBeInTheDocument();
    expect(api.calls(`POST ${T}/comments`)).toHaveLength(1);
    expect(within(onPage()).getByText("Yes.")).toBeInTheDocument();
  });

  it("says so when it goes to another group, and is not a picture of something that loads", async () => {
    const marked = aThread(1, [aComment(1, ana, "Which one?")], {
      anchor: { kind: "text", quote: "next Tuesday" },
    });
    const server = threadServer([marked]);
    const { user, told } = await openPlan(server);
    await user.click(await button("Comments, 1 open"));
    const side = within(await panel());
    await user.click(await side.findByRole("button", { name: "Answer…" }));
    marked.anchor = { kind: "detached", quote: "next Tuesday" };
    told();
    expect(await side.findByText("This thread is no longer in this list")).toBeInTheDocument();
    expect(side.getByRole("region", { name: "No longer in the text" })).toBeInTheDocument();
  });
});
