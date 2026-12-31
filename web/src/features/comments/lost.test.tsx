import { screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { hasDraft, keepDraft } from "@/lib/drafts";
import { PERSON, writeStored } from "@/lib/storage";
import { apiFailure } from "@/test/api-mock";
import { testId, testTime } from "@/test/ids";
import { addressOf, aPage } from "@/test/workspace";

import {
  aComment,
  ana,
  aThread,
  ben,
  field,
  openPlan,
  P,
  plan,
  planFor,
  threadServer,
} from "./testing";

const asked = () => aThread(1, [aComment(1, ben, "Is that the 14th?")]);

/** Words that were typed at a place of the page and not sent, as the field keeps them. */
function typed(place: string, text: string, thread: number | null = null): void {
  writeStored(PERSON, ana.user_id);
  keepDraft(`comment-draft:${place}`, {
    page: plan.id,
    thread: thread === null ? null : testId("ThreadId", thread),
    text,
    words: { type: "doc", content: [{ type: "line", content: [{ type: "text", text }] }] },
  });
}

const kept = async (words: RegExp) =>
  within((await screen.findByText(words)).parentElement ?? document.body);

describe("words for a comment whose place is gone", () => {
  it("are shown when their thread is deleted while they are typed, to copy and to put away", async () => {
    const one = asked();
    const server = threadServer([one]);
    const { user, told } = await openPlan(server);
    await user.click(await screen.findByRole("button", { name: "Answer…" }));
    await waitFor(async () => expect(await field("Answer")).toHaveFocus());
    await user.keyboard("The 15th");
    server.drop(one);
    told();
    const said = await screen.findByText(/^You wrote the answer/);
    expect(said).toHaveTextContent(
      "You wrote the answer “The 15th” to a thread that is gone, which was not sent.",
    );
    const about = await kept(/^You wrote the answer/);
    await user.click(about.getByRole("button", { name: "Copy comment" }));
    expect(await screen.findByText("Comment copied")).toBeInTheDocument();
    expect(await navigator.clipboard.readText()).toBe("The 15th");
    await user.click(about.getByRole("button", { name: "Put it away" }));
    expect(screen.queryByText(/^You wrote the answer/)).not.toBeInTheDocument();
    expect(hasDraft(`comment-draft:thread:${one.id}`)).toBe(false);
  });

  it("are shown when somebody resolves the thread meanwhile, until it is open again", async () => {
    const one = asked();
    const server = threadServer([one]);
    const { user, told } = await openPlan(server);
    await user.click(await screen.findByRole("button", { name: "Answer…" }));
    await waitFor(async () => expect(await field("Answer")).toHaveFocus());
    await user.keyboard("The 15th");
    server.resolve(one, ben);
    told();
    expect(await screen.findByText(/^You wrote the answer/)).toHaveTextContent(
      "You wrote the answer “The 15th” to a thread that is resolved by now, which was not sent. Reopen the thread to go on.",
    );
    one.status = { state: "open" };
    told();
    await waitFor(() =>
      expect(screen.queryByText(/^You wrote the answer/)).not.toBeInTheDocument(),
    );
    expect(hasDraft(`comment-draft:thread:${one.id}`)).toBe(true);
  });

  it("are shown after a reload too: for a comment that was changed and is gone", async () => {
    const other = testId("CommentId", 40);
    typed(`comment:${other}`, "Or the 16th?", 1);
    await openPlan(threadServer([asked()]));
    expect(await screen.findByText(/^You changed a comment/)).toHaveTextContent(
      "You changed a comment to “Or the 16th?”, which was not saved. The comment is gone.",
    );
  });

  it("are not shown while their place is there: the line says to go on", async () => {
    typed(`page:${plan.id}`, "Not yet");
    typed(`thread:${testId("ThreadId", 1)}`, "Neither", 1);
    const { api } = await openPlan(threadServer([asked()]));
    await waitFor(() =>
      expect(screen.getAllByRole("button", { name: "Go on writing…" })).toHaveLength(2),
    );
    await waitFor(() =>
      expect(api.calls(`GET ${P}/threads/{thread_id}`).length).toBeGreaterThan(0),
    );
    expect(screen.queryByRole("button", { name: "Copy comment" })).not.toBeInTheDocument();
  });

  it("are shown to somebody who may no longer comment on the page", async () => {
    typed(`page:${plan.id}`, "Shall we meet?");
    await openPlan(threadServer(), { pages: [planFor("view")] });
    expect(await screen.findByText(/^You wrote the comment/)).toHaveTextContent(
      "You wrote the comment “Shall we meet?”, which was not sent. You can no longer comment on this page.",
    );
  });

  it("are shown on a page in the trash, where nobody has lost the right to comment", async () => {
    typed(`page:${plan.id}`, "Shall we meet?");
    typed(`thread:${testId("ThreadId", 1)}`, "On Monday", 1);
    typed(`comment:${testId("CommentId", 40)}`, "Or the 16th?", 1);
    const inTrash = {
      ...aPage(plan),
      state: { state: "trashed" as const, at: testTime("2026-12-22T10:00:00Z"), by: ben },
    };
    await openPlan(threadServer([asked()]), {
      pages: [],
      at: addressOf(plan),
      more: { [`GET ${P}`]: () => inTrash },
    });
    const all = await screen.findAllByText(/The page is in the trash\.$/);
    expect(all.map((one) => one.textContent).toSorted()).toEqual([
      "You changed a comment to “Or the 16th?”, which was not saved. The page is in the trash.",
      "You wrote the answer “On Monday”, which was not sent. The page is in the trash.",
      "You wrote the comment “Shall we meet?”, which was not sent. The page is in the trash.",
    ]);
    expect(screen.queryByText(/no longer comment/)).not.toBeInTheDocument();
  });

  it("say why an answer came back whose thread is gone since: nobody knows whether it was sent", async () => {
    const one = asked();
    const server = threadServer([one]);
    const { user, told } = await openPlan(server);
    await user.click(await screen.findByRole("button", { name: "Answer…" }));
    await waitFor(async () => expect(await field("Answer")).toHaveFocus());
    server.refuse("internal");
    await user.keyboard("The 15th{Enter}");
    await screen.findByText(/We don't know if your comment was sent/);
    server.drop(one);
    told();
    const said = await screen.findByText(/^You wrote the answer/);
    expect(said).toHaveTextContent(
      /“The 15th” to a thread that is gone\. We don't know if your comment was sent\./,
    );
    expect(said).not.toHaveTextContent("was not sent");
  });

  it("do not say so of other words, which were typed after that and never sent", async () => {
    const one = asked();
    const server = threadServer([one]);
    const { user, told } = await openPlan(server);
    await user.click(await screen.findByRole("button", { name: "Answer…" }));
    await waitFor(async () => expect(await field("Answer")).toHaveFocus());
    server.refuse("internal");
    await user.keyboard("The 15th{Enter}");
    await screen.findByText(/We don't know if your comment was sent/);
    await user.click(await field("Answer"));
    await user.keyboard(", or later");
    server.drop(one);
    told();
    const said = await screen.findByText(/^You wrote the answer/);
    expect(said).toHaveTextContent(/or later.*” to a thread that is gone, which was not sent\./);
    expect(said).not.toHaveTextContent("We don't know");
  });

  it("stay on the screen while others are put away", async () => {
    typed(`thread:${testId("ThreadId", 7)}`, "On Monday", 7);
    typed(`thread:${testId("ThreadId", 8)}`, "On Friday", 8);
    let isSlow = false;
    const { user } = await openPlan(threadServer([asked()]), {
      more: {
        [`GET ${P}/threads/{thread_id}`]: () =>
          isSlow ? new Promise<never>(() => undefined) : apiFailure("not_found"),
      },
    });
    const sentences = () => screen.queryAllByText(/^You wrote the answer/);
    await waitFor(() => expect(sentences()).toHaveLength(2));
    // Nobody says again what became of the others.
    isSlow = true;
    const [away] = screen.getAllByRole("button", { name: "Put it away" });
    if (away !== undefined) await user.click(away);
    expect(sentences()).toHaveLength(1);
  });

  it("are shown if they were about marked words, which nobody knows after a reload", async () => {
    typed(`words:${plan.id}`, "Which one?");
    await openPlan(threadServer());
    expect(await screen.findByText(/^You wrote the comment/)).toHaveTextContent(
      "Mark them again to go on.",
    );
  });

  it("are shown on the screen that stands in the place of a page that is gone", async () => {
    typed(`page:${plan.id}`, "Shall we meet?");
    typed(`thread:${testId("ThreadId", 1)}`, "On Monday", 1);
    const { user } = await openPlan(threadServer(), {
      pages: [],
      at: addressOf(plan),
      more: { [`GET ${P}`]: () => apiFailure("not_found") },
    });
    expect(await screen.findByRole("heading", { level: 1, name: "Not found" })).toBeInTheDocument();
    const sentences = () =>
      screen.queryAllByText(/^You wrote the comment/).map((one) => one.textContent);
    await waitFor(() =>
      expect(sentences()).toEqual([
        "You wrote the comment “Shall we meet?” here, which was not sent.",
        "You wrote the comment “On Monday” here, which was not sent.",
      ]),
    );
    const [away] = screen.getAllByRole("button", { name: "Put it away" });
    if (away !== undefined) await user.click(away);
    expect(sentences()).toEqual(["You wrote the comment “On Monday” here, which was not sent."]);
  });
});
