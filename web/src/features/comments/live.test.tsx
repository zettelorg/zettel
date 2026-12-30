import { screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import {
  aComment,
  ana,
  aThread,
  ben,
  field,
  onPage,
  openPlan,
  thread,
  threadNames,
  threadServer,
} from "./testing";

const question = () => aThread(1, [aComment(1, ana, "Is that the 14th?")]);
const BY_ANA = "Comment by Ana on the page, no answers, open";

describe("what other people do while the page is open", () => {
  it("is shown without a reload, and said: an answer", async () => {
    const asked = question();
    const server = threadServer([asked]);
    const { told } = await openPlan(server);
    await thread(BY_ANA);
    server.answer(asked, aComment(30, ben, "Yes."));
    told();
    const answered = await thread("Comment by Ana on the page, 1 answer, open");
    expect(within(answered).getByText("Yes.")).toBeInTheDocument();
    expect(await screen.findByText("Ben answered")).toBeInTheDocument();
  });

  it("is shown without a reload, and said: a new thread, which the button counts", async () => {
    const server = threadServer([question()]);
    const { told } = await openPlan(server);
    await screen.findByRole("button", { name: "Comments, 1 open" });
    server.start(aThread(2, [aComment(30, ben, "One more thing.")]));
    told();
    expect(await screen.findByRole("button", { name: "Comments, 2 open" })).toBeInTheDocument();
    expect(await screen.findByText("Ben commented")).toBeInTheDocument();
    expect(threadNames(onPage())).toEqual([BY_ANA, "Comment by Ben on the page, no answers, open"]);
  });

  it("is not said of what the person wrote themselves", async () => {
    const { user } = await openPlan(threadServer([question()]));
    await user.click(await screen.findByRole("button", { name: "Answer…" }));
    await waitFor(async () => expect(await field("Answer")).toHaveFocus());
    await user.keyboard("The 14th.{Enter}");
    await thread("Comment by Ana on the page, 1 answer, open");
    expect(await screen.findByText("Comment sent")).toBeInTheDocument();
    expect(screen.queryByText("Ana answered")).not.toBeInTheDocument();
  });
});

describe("a thread that is gone while it is open here", () => {
  it("says that it was deleted, and goes at the next click", async () => {
    const asked = question();
    const server = threadServer([asked, aThread(2, [aComment(2, ben, "Late.")])]);
    const { user, told } = await openPlan(server);
    await user.click(within(await thread(BY_ANA)).getByRole("button", { name: "Answer…" }));
    await field("Answer");
    server.drop(asked);
    told();
    expect(await screen.findByText("This thread was deleted")).toBeInTheDocument();
    expect(screen.queryByText("Is that the 14th?")).not.toBeInTheDocument();
    expect(screen.queryByRole("textbox", { name: "Answer" })).not.toBeInTheDocument();
    await user.click(screen.getByRole("heading", { level: 1 }));
    expect(screen.queryByText("This thread was deleted")).not.toBeInTheDocument();
    expect(threadNames(onPage())).toEqual(["Comment by Ben on the page, no answers, open"]);
  });

  it("says that it was resolved, if that is what somebody else did", async () => {
    const asked = aThread(1, [
      aComment(1, ana, "Is that the 14th?"),
      aComment(2, ben, "Yes."),
      aComment(3, ana, "Good."),
    ]);
    const server = threadServer([asked]);
    const { user, told } = await openPlan(server);
    const one = await thread("Comment by Ana on the page, 2 answers, open");
    await user.click(within(one).getByRole("button", { name: "1 more" }));
    await within(one).findByText("Yes.");
    server.resolve(asked, ben);
    told();
    expect(await screen.findByText("This thread was resolved")).toBeInTheDocument();
  });

  it("just goes if it was not open here", async () => {
    const asked = question();
    const server = threadServer([asked]);
    const { told } = await openPlan(server);
    await thread(BY_ANA);
    server.drop(asked);
    told();
    await waitFor(() => expect(threadNames(onPage())).toEqual([]));
    expect(screen.queryByText("This thread was deleted")).not.toBeInTheDocument();
  });
});
