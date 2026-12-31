import { act, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import type { LastGoodBody } from "@/api/types";
import type * as Editor from "@/editor";
import { useSaveState } from "@/editor";
import { reload } from "@/lib/leave";
import { apiFailure } from "@/test/api-mock";
import { deferred } from "@/test/deferred";
import { testTime } from "@/test/ids";
import { listOf } from "@/test/lists";
import { W } from "@/test/workspace";
import { settle } from "@/test/rest";

import {
  budget,
  lastGood,
  line,
  noClipboard,
  openDamaged,
  plan,
  point,
  RECOVER,
  RECOVERY,
} from "./testing";

vi.mock("@/lib/leave", () => ({ leaveFor: vi.fn(), reload: vi.fn() }));
// The door of the editor as it is, with what a page says of its changes open to a test: text
// that was typed and never stored is made by an editor on a socket, which other tests are about.
vi.mock("@/editor", async (original) => {
  const editor = await original<typeof Editor>();
  return { ...editor, useSaveState: vi.fn(editor.useSaveState) };
});

afterEach(() => {
  vi.mocked(useSaveState).mockReset();
});

describe("a page whose text is damaged", () => {
  it("says when the newest readable version is from, and shows it to read", async () => {
    const { view, api } = await openDamaged();
    const when = within(view).getByText(/Dec 25, 2026/);
    expect(when.tagName).toBe("TIME");
    expect(view).toHaveTextContent("Nothing is changed until you recover it.");
    const preview = within(view).getByRole("group", { name: /^The page as it was on/ });
    // One below the heading of the recovery, whatever level it has in the document.
    expect(
      within(preview).getByRole("heading", { name: "This week", level: 3 }),
    ).toBeInTheDocument();
    expect(preview).toHaveTextContent("Rain on Monday.");
    expect(preview).toHaveTextContent("Done: Pay the rent");
    // A link to a page by the title that the tree has for it.
    expect(preview).toHaveTextContent("Budget");
    expect(preview.querySelector("[contenteditable]")).toBeNull();
    expect(api.calls(RECOVER)).toHaveLength(0);
  });

  it("nests a block in by no more than half the width, however deep it is", async () => {
    const deep: LastGoodBody = {
      ...lastGood,
      blocks: [line("Top"), { ...line("Second"), indent: 1 }, { ...line("Deepest"), indent: 32 }],
    };
    await openDamaged({}, { [RECOVERY]: () => deep });
    const preview = await screen.findByRole("group", { name: /^The page as it was on/ });
    const pad = (text: string) =>
      within(preview).getByText(text).closest("div")?.style.paddingInlineStart;
    expect(pad("Second")).toBe("min(1.5rem, 50%)");
    // 48rem would push it off a phone, and off most windows.
    expect(pad("Deepest")).toBe("min(48rem, 50%)");
  });

  it("copies the version as plain text on request", async () => {
    const { view, user } = await openDamaged();
    await user.click(within(view).getByRole("button", { name: "Copy as text" }));
    expect(await within(view).findByText("Copied")).toBeInTheDocument();
    expect(await navigator.clipboard.readText()).toBe(
      "# This week\nRain on Monday.\n[x] Pay the rent\nBudget",
    );
  });

  it("says so where the browser does not let it copy, instead of saying nothing", async () => {
    const { view, user } = await openDamaged();
    noClipboard();
    await user.click(within(view).getByRole("button", { name: "Copy as text" }));
    expect(
      await within(view).findByText(/This browser did not let Zettel copy\./),
    ).toBeInTheDocument();
  });

  it("offers a reader the version to read and to copy, and not to recover", async () => {
    const { view } = await openDamaged({ node: { ...plan, level: "view" } });
    expect(view).toHaveTextContent(
      "Nothing is changed until somebody who may change this page recovers it.",
    );
    expect(within(view).queryByRole("button", { name: /^Recover/ })).not.toBeInTheDocument();
    expect(within(view).getByRole("button", { name: "Copy as text" })).toBeInTheDocument();
  });
});

describe("recovering a page", () => {
  it("asks first, sends the version that was offered, and loads the page anew", async () => {
    const { view, user, api } = await openDamaged(
      {},
      { [RECOVER]: () => ({ version: point("b") }) },
    );
    await user.click(within(view).getByRole("button", { name: "Recover this version…" }));
    const dialog = await screen.findByRole("dialog", { name: "Recover this page?" });
    // What is true of it: the damaged text is kept, and others have to reload.
    expect(dialog).toHaveTextContent(
      "What is damaged is taken out of the page, and kept aside on the server. Everybody else gets it when they reload the page.",
    );
    expect(dialog).not.toHaveTextContent(/for good|sees the recovered text/);
    expect(api.calls(RECOVER)).toHaveLength(0);
    await user.click(within(dialog).getByRole("button", { name: "Recover the page" }));
    await waitFor(() => expect(reload).toHaveBeenCalledTimes(1));
    expect(api.calls(RECOVER)[0]?.body).toEqual({ from: lastGood.version });
    expect(await screen.findByRole("dialog", { name: "The page is recovered" })).toBeVisible();
  });

  it("sends one request for a button that is pressed twice", async () => {
    const { view, user, api } = await openDamaged(
      {},
      { [RECOVER]: () => ({ version: point("b") }) },
    );
    await user.click(within(view).getByRole("button", { name: "Recover this version…" }));
    const dialog = await screen.findByRole("dialog");
    const button = within(dialog).getByRole("button", { name: "Recover the page" });
    // Both before anything is drawn anew, as a double click on a slow device.
    act(() => {
      button.click();
      button.click();
    });
    await waitFor(() => expect(reload).toHaveBeenCalledTimes(1));
    expect(api.calls(RECOVER)).toHaveLength(1);
  });

  it("stays, with its button held, while the request is on its way", async () => {
    const answer = deferred();
    const { view, user } = await openDamaged(
      {},
      {
        [RECOVER]: async () => {
          await answer.promise;
          return { version: point("b") };
        },
      },
    );
    await user.click(within(view).getByRole("button", { name: "Recover this version…" }));
    const dialog = await screen.findByRole("dialog");
    await user.click(within(dialog).getByRole("button", { name: "Recover the page" }));
    // Busy, and still where the focus is: it takes no press.
    const busy = within(dialog).getByRole("button", { name: "Recover the page" });
    await waitFor(() => expect(busy).toHaveAttribute("aria-busy", "true"));
    expect(busy).toHaveAttribute("aria-disabled", "true");
    expect(within(dialog).getByRole("button", { name: "Cancel" })).toBeDisabled();
    // A request that was sent cannot be called back: Escape would look as if it could.
    await user.keyboard("{Escape}");
    expect(screen.getByRole("dialog")).toBeVisible();
    // Behind the question it is on its way, and not done: the server still has the page as damaged.
    expect(view).toHaveTextContent("Recovering the page…");
    expect(view).not.toHaveTextContent("You have recovered this page");
    answer.resolve();
    await waitFor(() => expect(reload).toHaveBeenCalledTimes(1));
    expect(view).toHaveTextContent("You have recovered this page. Reload to see it.");
    expect(view).not.toHaveTextContent("Recovering the page…");
  });

  it("does not tell whoever recovers the page that somebody has, when the news comes first", async () => {
    const answer = deferred();
    let recovered = false;
    const { view, user, say, api } = await openDamaged(
      {},
      {
        [RECOVERY]: () => (recovered ? apiFailure("conflict") : lastGood),
        [`GET ${W}/pages`]: () => listOf([plan]),
        [RECOVER]: async () => {
          await answer.promise;
          return { version: point("b") };
        },
      },
    );
    await user.click(within(view).getByRole("button", { name: "Recover this version…" }));
    const dialog = await screen.findByRole("dialog");
    await user.click(within(dialog).getByRole("button", { name: "Recover the page" }));
    // The server has done it, and says so to the workspace before it answers the request.
    recovered = true;
    const asked = api.calls(RECOVERY).length;
    say({ type: "pages_changed", page_ids: [plan.id] });
    await waitFor(() => expect(api.calls(RECOVERY).length).toBeGreaterThan(asked));
    await settle();
    expect(view).toHaveTextContent("Recovering the page…");
    expect(view).not.toHaveTextContent(/somebody has recovered/);
    expect(screen.getByRole("dialog")).toBeVisible();
    answer.resolve();
    expect(await screen.findByRole("dialog", { name: "The page is recovered" })).toBeVisible();
    await waitFor(() => expect(reload).toHaveBeenCalledTimes(1));
    expect(view).toHaveTextContent("You have recovered this page.");
  });

  it("says that another version is offered now, asks for it, and loads nothing anew", async () => {
    const { view, user, api } = await openDamaged({}, { [RECOVER]: () => apiFailure("conflict") });
    await user.click(within(view).getByRole("button", { name: "Recover this version…" }));
    const dialog = await screen.findByRole("dialog");
    const asked = api.calls(RECOVERY).length;
    await user.click(within(dialog).getByRole("button", { name: "Recover the page" }));
    expect(await within(dialog).findByRole("alert")).toHaveTextContent(
      "The page was not recovered. The page is no longer as it was offered here: somebody recovered it, or a newer version can be read now.",
    );
    await waitFor(() => expect(api.calls(RECOVERY).length).toBeGreaterThan(asked));
    expect(reload).not.toHaveBeenCalled();
  });

  it("asks about what is offered now after a refusal, and sends that", async () => {
    const newer: LastGoodBody = {
      ...lastGood,
      version: point("c"),
      at: testTime("2026-12-26T09:30:00Z"),
    };
    let offered = lastGood;
    const { view, user, api } = await openDamaged(
      {},
      {
        [RECOVERY]: () => offered,
        [RECOVER]: ({ body }) =>
          body.from === newer.version ? { version: point("d") } : apiFailure("conflict"),
      },
    );
    await user.click(within(view).getByRole("button", { name: "Recover this version…" }));
    const dialog = await screen.findByRole("dialog");
    expect(dialog).toHaveTextContent(/Dec 25, 2026/);
    offered = newer;
    await user.click(within(dialog).getByRole("button", { name: "Recover the page" }));
    await within(dialog).findByRole("alert");
    // The question is about the newer one now, by its date, and the button sends it.
    await waitFor(() => expect(dialog).toHaveTextContent(/Dec 26, 2026/));
    expect(dialog).not.toHaveTextContent(/Dec 25, 2026/);
    vi.spyOn(Date, "now").mockReturnValue(Date.now() + 5000);
    await user.click(within(dialog).getByRole("button", { name: "Recover the page" }));
    await waitFor(() => expect(reload).toHaveBeenCalledTimes(1));
    expect(api.calls(RECOVER).map(({ body }) => body)).toEqual([
      { from: lastGood.version },
      { from: newer.version },
    ]);
  });

  it("does not show an old failure when the question is asked again", async () => {
    const { view, user } = await openDamaged({}, { [RECOVER]: () => apiFailure("forbidden") });
    await user.click(within(view).getByRole("button", { name: "Recover this version…" }));
    const dialog = await screen.findByRole("dialog");
    await user.click(within(dialog).getByRole("button", { name: "Recover the page" }));
    await within(dialog).findByRole("alert");
    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    await user.click(within(view).getByRole("button", { name: "Recover this version…" }));
    const again = await screen.findByRole("dialog");
    expect(within(again).queryByRole("alert")).not.toBeInTheDocument();
  });

  it("says that it is not known whether the page was recovered when no answer came", async () => {
    const { view, user } = await openDamaged(
      {},
      {
        [RECOVER]: () => {
          throw new TypeError("Failed to fetch");
        },
      },
    );
    await user.click(within(view).getByRole("button", { name: "Recover this version…" }));
    const dialog = await screen.findByRole("dialog");
    await user.click(within(dialog).getByRole("button", { name: "Recover the page" }));
    const alert = await within(dialog).findByRole("alert");
    expect(alert).toHaveTextContent("We don't know if the page was recovered.");
    expect(alert).not.toHaveTextContent("was not recovered");
    expect(reload).not.toHaveBeenCalled();
  });
});

describe("when there is nothing to recover", () => {
  it("says that no version can be read, and starts the page again only after a question", async () => {
    const { view, user, api } = await openDamaged(
      {},
      { [RECOVERY]: () => apiFailure("not_found"), [RECOVER]: () => ({ version: point("c") }) },
    );
    expect(view).toHaveTextContent("No earlier version of this page can be read either.");
    await user.click(within(view).getByRole("button", { name: "Start again with an empty page…" }));
    const dialog = await screen.findByRole("dialog", { name: "Recover this page?" });
    expect(dialog).toHaveTextContent("The page gets no text at all.");
    await user.click(within(dialog).getByRole("button", { name: "Recover the page" }));
    await waitFor(() => expect(api.calls(RECOVER)).toHaveLength(1));
    // Said, and not left out: an empty page is what was asked for.
    expect(api.calls(RECOVER)[0]?.body).toEqual({ from: null });
  });

  it("says that the page can be read again when somebody has recovered it meanwhile", async () => {
    const { view, user } = await openDamaged({}, { [RECOVERY]: () => apiFailure("conflict") });
    expect(view).toHaveTextContent("somebody has recovered it in the meantime");
    await user.click(within(view).getByRole("button", { name: "Reload page" }));
    expect(reload).toHaveBeenCalledTimes(1);
  });

  it("asks again when the page is said to have changed, and says that somebody recovered it", async () => {
    let recovered = false;
    const { view, say, user } = await openDamaged(
      {},
      {
        [RECOVERY]: () => (recovered ? apiFailure("conflict") : lastGood),
        [`GET ${W}/pages`]: () => listOf([plan]),
      },
    );
    expect(within(view).getByRole("button", { name: "Recover this version…" })).toBeInTheDocument();
    // A change to another page is none of its business.
    say({ type: "pages_changed", page_ids: [budget.id] });
    recovered = true;
    say({ type: "pages_changed", page_ids: [plan.id] });
    await waitFor(() =>
      expect(view).toHaveTextContent("somebody has recovered it in the meantime"),
    );
    // What was offered is gone with it: there is nothing left to recover.
    expect(within(view).queryByRole("button", { name: /^Recover/ })).not.toBeInTheDocument();
    await user.click(within(view).getByRole("button", { name: "Reload page" }));
    expect(reload).toHaveBeenCalledTimes(1);
  });

  it("says that it could not look, which is not the same as nothing being there", async () => {
    let fails = true;
    const { view, user } = await openDamaged(
      {},
      { [RECOVERY]: () => (fails ? apiFailure("unavailable") : lastGood) },
    );
    expect(within(view).getByRole("alert")).toHaveTextContent(
      "Could not look for a version that can be read.",
    );
    expect(view).not.toHaveTextContent("No earlier version");
    fails = false;
    await user.click(within(view).getByRole("button", { name: "Try again" }));
    expect(
      await screen.findByRole("group", { name: /^The page as it was on/ }),
    ).toBeInTheDocument();
  });
});
