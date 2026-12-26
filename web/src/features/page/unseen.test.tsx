import { act, fireEvent, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import type { PageEdit } from "@/api/types";
import { runErasers } from "@/lib/erasers";
import { apiFailure } from "@/test/api-mock";
import { testId } from "@/test/ids";

import {
  addressOf,
  edited,
  editing,
  hideWindow,
  open,
  P,
  plan,
  roadmap,
  serve,
  titleField,
  typeHeld,
  W,
} from "./testing";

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

  it.each([
    [
      "cannot be read",
      () =>
        vi.spyOn(Storage.prototype, "getItem").mockImplementation(() => {
          throw new DOMException("The operation is insecure.", "SecurityError");
        }),
    ],
    ["was cleared under the open tab", () => window.localStorage.clear()],
  ])("is saved as ever when the note of whose the browser is %s", async (_how, lose) => {
    const served = editing();
    const { user } = await open(addressOf(plan.node), served);
    const field = await titleField();
    lose();
    await user.type(field, " B{Enter}");
    await waitFor(() => expect(served.titles()).toEqual(["Plan B"]));
    expect(screen.queryByText(/no longer signed in/)).not.toBeInTheDocument();
  });

  it("is not sent between her sign-out and the next sign-in, when the note is gone and so are her titles", async () => {
    const served = editing();
    const { user } = await open(addressOf(plan.node), served);
    const field = await typeHeld(user, " B");
    // Signing out erases what the tab keeps of her, the note included. Nobody has signed in yet.
    await act(() => runErasers());
    window.localStorage.removeItem("zettel:person");
    fireEvent(window, new Event("pagehide"));
    hideWindow();
    fireEvent.compositionEnd(field);
    fireEvent.blur(field);
    await new Promise((resolve) => setTimeout(resolve, 500));
    expect(served.titles()).toEqual([]);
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

    // By keyboard, as by pointer: the button goes with the notice, and the focus goes to the field.
    screen.getByRole("button", { name: "Use mine" }).focus();
    await user.keyboard("{Enter}");
    expect(field).toHaveFocus();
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
    (await screen.findByRole("button", { name: "Use theirs" })).focus();
    await user.keyboard("{Enter}");
    expect(field).toHaveValue("Agenda");
    expect(field).toHaveFocus();
    expect(served.sent).toHaveLength(1);
    expect(document.title).toBe("Agenda · Zettel");
  });
});
