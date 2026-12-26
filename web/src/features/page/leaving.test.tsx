import { act, fireEvent, screen, waitFor } from "@testing-library/react";
import type { UserEvent } from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import type { Page, PageEdit } from "@/api/types";
import { apiFailure } from "@/test/api-mock";
import { runErasers } from "@/lib/erasers";
import { deferred } from "@/test/deferred";
import { testId } from "@/test/ids";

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
  trashed,
  W,
} from "./testing";

/**
 * Types into the title in a way that the clock never sends: an input method is composing, which
 * holds the text in the field. Whatever is sent after this was sent because of what happened next.
 */
async function typeHeld(user: UserEvent, text: string) {
  const field = await titleField();
  fireEvent.compositionStart(field);
  await user.type(field, text);
  return field;
}

/**
 * The writes of a title that go out from now on, with whether the browser keeps each alive.
 * Call it once the test's server is there: it listens in front of it.
 */
function watchWrites() {
  const sent = vi.spyOn(globalThis, "fetch");
  return (): { title: string; keepalive: boolean }[] =>
    sent.mock.calls.flatMap(([, init]) => {
      if (init?.method !== "PATCH" || typeof init.body !== "string") return [];
      const body: unknown = JSON.parse(init.body);
      const title =
        typeof body === "object" && body !== null && "title" in body ? body.title : null;
      return typeof title === "string" ? [{ title, keepalive: init.keepalive === true }] : [];
    });
}

function hideWindow() {
  vi.spyOn(document, "visibilityState", "get").mockReturnValue("hidden");
  act(() => {
    document.dispatchEvent(new Event("visibilitychange"));
  });
}

/** A server that holds each change of the title until the test lets it go. */
function slow() {
  const served = serve();
  const held: (() => void)[] = [];
  const sent: PageEdit[] = [];
  served.api.mock({
    [`PATCH ${P}`]: async ({ body }) => {
      sent.push(body);
      const answered = deferred();
      held.push(answered.resolve);
      await answered.promise;
      const next = edited(served.now(plan), body);
      served.change(next);
      return next;
    },
  });
  const titles = () => sent.flatMap((edit) => (edit.edit === "set_title" ? [edit.title] : []));
  return { ...served, held, titles };
}

describe("a title that was just typed", () => {
  it.each([
    ["the window is hidden", hideWindow],
    [
      "the window is closed, reloaded or left with Back",
      () => fireEvent(window, new Event("pagehide")),
    ],
  ])("is sent in that moment when %s, as a request that outlives the page", async (_when, go) => {
    const served = editing();
    const writes = watchWrites();
    const { user } = await open(addressOf(plan.node), served);
    await typeHeld(user, " B");
    go();
    await waitFor(() => expect(writes()).toEqual([{ title: "Plan B", keepalive: true }]));
  });

  it("is sent in that moment when the page is left for another screen", async () => {
    const served = editing();
    const { user, router } = await open(addressOf(plan.node), served);
    await typeHeld(user, " B");
    void router.navigate({ to: "/w/$slug", params: { slug: "family" } });
    await waitFor(() => expect(served.titles()).toEqual(["Plan B"]));
  });

  it("is sent next to the one that is on its way when the window goes", async () => {
    const served = slow();
    const { user } = await open(addressOf(plan.node), served);
    const field = await titleField();
    await user.type(field, " one{Enter}");
    await waitFor(() => expect(served.titles()).toEqual(["Plan one"]));
    await user.type(field, " two");
    fireEvent(window, new Event("pagehide"));
    // Nothing else would send it: one title is on its way, and its answer is held.
    await waitFor(() => expect(served.titles()).toEqual(["Plan one", "Plan one two"]));
    for (const answer of served.held) answer();
  });
});

describe("leaving a page while its title is on its way, and coming back", () => {
  it("goes on from the same text, and the newest text is what the server has in the end", async () => {
    const served = slow();
    const { user, router } = await open(addressOf(plan.node), served);
    const field = await titleField();
    await user.type(field, " one{Enter}");
    await waitFor(() => expect(served.titles()).toEqual(["Plan one"]));
    await user.type(field, " two");
    await router.navigate({ to: "/w/$slug", params: { slug: "family" } });
    // One title at a time, also with the screen gone: nothing goes out next to " one".
    expect(served.titles()).toEqual(["Plan one"]);

    await router.navigate({ href: addressOf(plan.node) });
    const again = await titleField();
    expect(again).toHaveValue("Plan one two");
    await user.type(again, " three");
    served.held[0]?.();
    await waitFor(() => expect(served.titles()).toEqual(["Plan one", "Plan one two three"]));
    served.held.at(-1)?.();
    await waitFor(() => expect(served.now(plan).node.title).toBe("Plan one two three"));
    expect(again).toHaveValue("Plan one two three");
  });

  it("sends what waits behind a save when the window goes, although the page was left", async () => {
    const served = slow();
    const { user, router } = await open(addressOf(plan.node), served);
    const field = await titleField();
    await user.type(field, " one{Enter}");
    await waitFor(() => expect(served.titles()).toEqual(["Plan one"]));
    await user.type(field, " two");
    await router.navigate({ to: "/w/$slug", params: { slug: "family" } });
    expect(served.titles()).toEqual(["Plan one"]);
    fireEvent(window, new Event("pagehide"));
    await waitFor(() => expect(served.titles()).toEqual(["Plan one", "Plan one two"]));
    for (const answer of served.held) answer();
  });
});

describe("a title that is saved while the workspace's connection is down", () => {
  /** A server that renames, and tells nobody: the connection that would say so is down. */
  function silent() {
    const served = serve();
    const sent: PageEdit[] = [];
    served.api.mock({
      [`PATCH ${P}`]: ({ body }) => {
        sent.push(body);
        const next = edited(served.now(plan), body);
        served.change(next);
        return next;
      },
    });
    return { ...served, sent };
  }

  it("is known all the same: in the sidebar at once, and in the field of whoever comes back", async () => {
    const served = silent();
    const { user, router } = await open(addressOf(plan.node), served);
    await user.type(await titleField(), " new{Enter}");
    expect(await screen.findByRole("treeitem", { name: "Plan new" })).toBeInTheDocument();

    await router.navigate({ to: "/w/$slug", params: { slug: "family" } });
    await router.navigate({ href: addressOf(plan.node) });
    const again = await titleField();
    expect(again).toHaveValue("Plan new");
    await user.type(again, "!{Enter}");
    await waitFor(() => expect(served.sent).toHaveLength(2));
    // Typed over the title that was saved, and not over the one from before it.
    expect(served.sent[1]).toEqual({
      edit: "set_title",
      title: "Plan new!",
      expected: ["Plan new"],
    });
    expect(served.now(plan).node.title).toBe("Plan new!");
  });
});

describe("a title when the person is gone from this tab", () => {
  it("is not sent once the browser is somebody else's, whatever happens to the window", async () => {
    const served = editing();
    const { user } = await open(addressOf(plan.node), served);
    const field = await typeHeld(user, " B");
    // Somebody else signs in in another tab: the browser is theirs from that moment, and so is
    // the cookie that a request from this tab would carry.
    window.localStorage.setItem("zettel:person", testId("UserId", 2));
    fireEvent(window, new Event("pagehide"));
    hideWindow();
    fireEvent.compositionEnd(field);
    await new Promise((resolve) => setTimeout(resolve, 500));
    expect(served.titles()).toEqual([]);
    // It stays in the field, and says why it is not saved.
    expect(field).toHaveValue("Plan B");
    expect(screen.getByText(/You are no longer signed in in this tab\./)).toBeInTheDocument();
  });

  it("is not sent once the tab has erased its person, and nothing is said about it", async () => {
    const served = editing();
    const { user } = await open(addressOf(plan.node), served);
    const field = await typeHeld(user, " B");
    await act(() => runErasers());
    fireEvent(window, new Event("pagehide"));
    fireEvent.compositionEnd(field);
    fireEvent.blur(field);
    await new Promise((resolve) => setTimeout(resolve, 500));
    expect(served.titles()).toEqual([]);
    expect(screen.queryByText(/not saved/)).not.toBeInTheDocument();
  });
});

describe("a title the server refuses because somebody else's stands there", () => {
  /** A server on which somebody renamed the page to "Agenda" without this browser hearing of it. */
  function renamedUnseen() {
    const served = serve();
    const sent: PageEdit[] = [];
    served.change({ ...plan, node: { ...plan.node, title: "Agenda" } });
    served.api.mock({
      [`GET ${W}/tree`]: () => ({ pages: [roadmap.node, plan.node], next: null }),
      [`PATCH ${P}`]: ({ body }) => {
        sent.push(body);
        const now = served.now(plan);
        const known = body.edit === "set_title" ? (body.expected ?? [now.node.title]) : [];
        if (body.edit === "set_title" && !known.includes(now.node.title)) {
          return apiFailure("title_changed", { message: "the page has another title by now" });
        }
        const next = edited(now, body);
        served.change(next);
        return next;
      },
    });
    return { ...served, sent };
  }

  it("stays in the field next to theirs, and replaces it only when the person says so", async () => {
    const served = renamedUnseen();
    const { user } = await open(addressOf(plan.node), served);
    const field = await titleField();
    expect(field).toHaveValue("Plan");
    await user.type(field, " B{Enter}");
    expect(await screen.findByText(/Somebody else gave this page/)).toHaveTextContent(
      "Somebody else gave this page “Agenda” as its title while you were typing. Yours is not saved.",
    );
    expect(served.sent).toEqual([{ edit: "set_title", title: "Plan B", expected: ["Plan"] }]);
    expect(field).toHaveValue("Plan B");
    expect(served.now(plan).node.title).toBe("Agenda");
    // What is there now is known everywhere, although no event told of it.
    expect(await screen.findByRole("treeitem", { name: "Agenda" })).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Use mine" }));
    await waitFor(() => expect(served.now(plan).node.title).toBe("Plan B"));
    expect(served.sent[1]).toEqual({ edit: "set_title", title: "Plan B", expected: ["Agenda"] });
    await waitFor(() =>
      expect(screen.queryByText(/Somebody else gave this page/)).not.toBeInTheDocument(),
    );
  });

  it("gives way to theirs when the person says so", async () => {
    const served = renamedUnseen();
    const { user } = await open(addressOf(plan.node), served);
    const field = await titleField();
    await user.type(field, " B{Enter}");
    await user.click(await screen.findByRole("button", { name: "Use theirs" }));
    expect(field).toHaveValue("Agenda");
    expect(served.sent).toHaveLength(1);
    expect(document.title).toBe("Agenda · Zettel");
  });
});

describe("a typed title that cannot be saved", () => {
  /** What the person is told when their text has no field any more. */
  async function expectHandedBack(typed: string, why: RegExp) {
    // A toast is drawn once to be seen and once to be read out.
    expect((await screen.findAllByText("Your title was not saved")).length).toBeGreaterThan(0);
    const [said] = screen.getAllByText(new RegExp(`You typed “${typed}”`));
    expect(said).toHaveTextContent(why);
    // The toasts are a region apart, which a reader of the page reaches with a key of its own.
    const [copy] = screen.getAllByRole("button", { name: "Copy title", hidden: true });
    if (copy !== undefined) fireEvent.click(copy);
    await waitFor(async () => expect(await navigator.clipboard.readText()).toBe(typed));
  }

  it("is handed back to copy when the page went to the trash under it", async () => {
    const served = serve({
      more: {
        [`PATCH ${P}`]: () => apiFailure("page_trashed", { message: "this page is in the trash" }),
      },
    });
    const { user } = await open(addressOf(plan.node), served);
    const field = await titleField();
    // Held in the field by a composition, so that nothing is sent before the page goes.
    fireEvent.compositionStart(field);
    await user.type(field, " B");
    served.change(trashed(plan));
    served.say({ type: "pages_removed", page_ids: [plan.node.id] });
    expect(await screen.findByText("This page is in the trash")).toBeInTheDocument();
    await expectHandedBack("Plan B", /This page is in the trash\./);
  });

  it("is handed back when the page was made read-only under it", async () => {
    const served = serve({
      more: {
        [`PATCH ${P}`]: () =>
          apiFailure("forbidden", { message: "your access does not allow this" }),
      },
    });
    const { user } = await open(addressOf(plan.node), served);
    const field = await titleField();
    fireEvent.compositionStart(field);
    await user.type(field, " B");
    const readable: Page = { ...plan, node: { ...plan.node, level: "view" } };
    served.change(readable);
    served.say({ type: "pages_changed", page_ids: [plan.node.id] });
    await waitFor(() =>
      expect(screen.queryByRole("textbox", { name: "Title" })).not.toBeInTheDocument(),
    );
    await expectHandedBack("Plan B", /Your access does not allow this\./);
  });

  it("is handed back when the page was taken away under it", async () => {
    const served = serve({
      more: { [`PATCH ${P}`]: () => apiFailure("not_found", { message: "no such page" }) },
    });
    const { user } = await open(addressOf(plan.node), served);
    const field = await titleField();
    fireEvent.compositionStart(field);
    await user.type(field, " B");
    served.remove(plan);
    served.say({ type: "pages_removed", page_ids: [plan.node.id] });
    expect(await screen.findByRole("heading", { level: 1, name: "Not found" })).toBeInTheDocument();
    await expectHandedBack("Plan B", /No such page\./);
  });

  it("is handed back when the page is left after the save failed", async () => {
    const served = serve({
      more: { [`PATCH ${P}`]: () => apiFailure("conflict", { message: "not now" }) },
    });
    const { user, router } = await open(addressOf(plan.node), served);
    await user.type(await titleField(), " B{Enter}");
    expect(await screen.findByText(/This title was not saved\. Not now\./)).toBeInTheDocument();
    expect(screen.queryByText("Your title was not saved")).not.toBeInTheDocument();
    await router.navigate({ to: "/w/$slug", params: { slug: "family" } });
    await expectHandedBack("Plan B", /Not now\./);
  });

  it("is handed back as unknown when no answer came and the page is left", async () => {
    const served = serve({
      more: {
        [`PATCH ${P}`]: () => {
          throw new TypeError("Failed to fetch");
        },
      },
    });
    const { user, router } = await open(addressOf(plan.node), served);
    await user.type(await titleField(), " B{Enter}");
    expect(await screen.findByText(/We don't know if this title was saved/)).toBeInTheDocument();
    await router.navigate({ to: "/w/$slug", params: { slug: "family" } });
    expect(
      (await screen.findAllByText("We don't know if your title was saved")).length,
    ).toBeGreaterThan(0);
    expect(
      screen.getAllByRole("button", { name: "Copy title", hidden: true }).length,
    ).toBeGreaterThan(0);
  });
});

describe("what is put into the title", () => {
  it("is cut at the 500 characters a title holds, and the field says so", async () => {
    await open(addressOf(plan.node), editing());
    const field = await titleField();
    // No limit on the field itself: a browser would cut without a word, and count differently.
    expect(field).not.toHaveAttribute("maxlength");
    fireEvent.change(field, { target: { value: "x".repeat(4390) } });
    expect(field).toHaveValue("x".repeat(500));
    expect(
      screen.getByText(
        "A title holds 500 characters. The last 3,890 of what you put in were left out.",
      ),
    ).toHaveAttribute("role", "status");
    fireEvent.change(field, { target: { value: "Plan B" } });
    expect(screen.queryByText(/A title holds/)).not.toBeInTheDocument();
  });

  it("is put on one line as the server takes it, and is saved", async () => {
    const served = editing();
    await open(addressOf(plan.node), served);
    const field = await titleField();
    fireEvent.change(field, { target: { value: "Plan\tfor\nthe\u2028ye\u202ear" } });
    expect(field).toHaveValue("Plan for the year");
    fireEvent.blur(field);
    await waitFor(() => expect(served.titles()).toEqual(["Plan for the year"]));
  });
});
