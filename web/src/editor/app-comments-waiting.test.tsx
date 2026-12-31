import { act, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { commentDraftsOf } from "@/api/comment-drafts";
import { apiFailure, type MockHandlers } from "@/test/api-mock";
import { deferred } from "@/test/deferred";

import { unsavedWork } from "./index";
import { openApp, type OpenApp, pageText, plan, settle, shownEditor } from "./testing/app";
import { commentOnFirst, oneThread, P, theField } from "./testing/comments";

const LATER = "Your comment is sent as soon as the page is saved.";
const sent = (app: OpenApp) => app.api.calls(`POST ${P}/threads`);

/** A page with something typed that is not saved, and a comment on its first word that waits for that. */
async function waiting(more: MockHandlers = {}) {
  const app = await openApp({ more: { ...oneThread(), ...more } });
  await pageText();
  await settle(app);
  app.server.autosave = false;
  const editor = await shownEditor();
  act(() => editor.view.dispatch(editor.state.tr.insertText("!", 11)));
  await commentOnFirst();
  await app.user.keyboard("Is it?{Enter}");
  expect(await screen.findByText(LATER)).toBeInTheDocument();
  const save = async () => {
    act(() => app.server.save());
    await settle(app);
  };
  return { app, save };
}

const leavesTab = (): boolean => {
  const event = new Event("beforeunload", { cancelable: true });
  window.dispatchEvent(event);
  return !event.defaultPrevented;
};

const goTo = async ({ user }: OpenApp, title: string) => {
  await user.click(await screen.findByRole("treeitem", { name: title }));
  await screen.findByRole("textbox", { name: "Title" });
  await waitFor(() => expect(document.title).toContain(title));
};

const ways: Record<string, (app: OpenApp) => Promise<unknown>> = {
  "is closed": ({ user }) => user.click(screen.getByRole("button", { name: "Close the comments" })),
  "shows all comments": ({ user }) =>
    user.click(screen.getByRole("button", { name: "All comments" })),
  "shows the field of another comment": async () => {
    const editor = await shownEditor();
    act(() => editor.view.focus());
    const { field } = await commentOnFirst();
    expect(field).toHaveTextContent(/^$/);
  },
  "is gone with its page": (app) => goTo(app, "Notes"),
};

describe("a comment that waits for the page to be saved", () => {
  it.each(Object.keys(ways))("is sent once that is, though the panel %s", async (way) => {
    const { app, save } = await waiting();
    await ways[way]?.(app);
    // It is said where the person is looking then.
    expect(await screen.findAllByText(LATER)).not.toHaveLength(0);
    expect(sent(app)).toHaveLength(0);
    await save();
    await waitFor(() => expect(sent(app)).toHaveLength(1));
    expect(sent(app)[0]?.body).toMatchObject({ text: [{ text: "Is it?" }] });
    await waitFor(() => expect(commentDraftsOf(plan.id)).toEqual([]));
    expect(screen.queryByText(/which was not sent/)).not.toBeInTheDocument();
  });

  it("is said under the title while its field is closed, and can be changed from there", async () => {
    const { app, save } = await waiting();
    await app.user.click(screen.getByRole("button", { name: "Close the comments" }));
    const said = await screen.findByText(/^Your comment “/);
    expect(said).toHaveTextContent(
      "Your comment “Is it?” on “first” is sent as soon as the page is saved.",
    );
    await app.user.click(screen.getByRole("button", { name: "Change it" }));
    const field = await theField();
    expect(field).toHaveTextContent("Is it?");
    await waitFor(() => expect(field).toHaveFocus());
    await save();
    expect(sent(app)).toHaveLength(0);
    await app.user.keyboard(" Or not?{Enter}");
    await waitFor(() => expect(sent(app)).toHaveLength(1));
    expect(sent(app)[0]?.body).toMatchObject({ text: [{ text: "Is it? Or not?" }] });
  });

  it("is a kept draft with its reason if it is refused, wherever the person is by then", async () => {
    const { app, save } = await waiting({ [`POST ${P}/threads`]: () => apiFailure("bad_request") });
    await goTo(app, "Notes");
    await save();
    // In a toast on the page that they are on, and with the draft once they are back.
    expect(
      await screen.findAllByText(/^Your comment was not sent\. These words take no/),
    ).not.toEqual([]);
    await goTo(app, "Plan");
    const kept = await screen.findByText(/^You wrote the comment/);
    expect(kept).toHaveTextContent(
      /“Is it\?” on words that you had marked\. Your comment was not sent\./,
    );
    expect(commentDraftsOf(plan.id).map(({ text }) => text)).toEqual(["Is it?"]);
  });

  it("is a kept draft with its reason if the page can never be saved", async () => {
    const { app } = await waiting();
    app.server.refuseNext("invalid", 4400);
    const editor = await shownEditor();
    act(() => editor.view.dispatch(editor.state.tr.insertText("!", 11)));
    await settle(app);
    const why = await screen.findAllByText(/the page has to be saved first, and it could not be/);
    expect(why).not.toHaveLength(0);
    expect(sent(app)).toHaveLength(0);
    expect(commentDraftsOf(plan.id).map(({ text }) => text)).toEqual(["Is it?"]);
  });

  it("holds the tab like unsaved text until the server has it, also when the page is saved by then", async () => {
    const answer = deferred();
    const taken = oneThread(answer.promise);
    const { app, save } = await waiting(taken);
    await app.user.click(screen.getByRole("button", { name: "Close the comments" }));
    expect(leavesTab()).toBe(false);
    expect(unsavedWork().pages).toBe(1);
    await save();
    await waitFor(() => expect(sent(app)).toHaveLength(1));
    expect(leavesTab()).toBe(false);
    expect(unsavedWork().pages).toBe(1);
    answer.resolve();
    await waitFor(() => expect(leavesTab()).toBe(true));
    expect(unsavedWork().pages).toBe(0);
  });
});

it("a comment that is on its way is shown so when the person comes back to the page, and is not sent twice", async () => {
  const answer = deferred();
  const app = await openApp({ more: oneThread(answer.promise) });
  await pageText();
  await settle(app);
  await app.user.click(await screen.findByRole("button", { name: "Add a comment…" }));
  await waitFor(async () =>
    expect(await screen.findByRole("textbox", { name: "Add a comment" })).toHaveFocus(),
  );
  await app.user.keyboard("Shall we?{Enter}");
  await screen.findByText(/Sending…/);
  await goTo(app, "Notes");
  await goTo(app, "Plan");
  expect(await screen.findByText(/Sending…/)).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Go on writing…" })).not.toBeInTheDocument();
  answer.resolve();
  await waitFor(() => expect(screen.queryByText(/Sending…/)).not.toBeInTheDocument());
  expect(sent(app)).toHaveLength(1);
  expect(within(await screen.findByRole("main")).getAllByRole("article").length).toBeGreaterThan(0);
});
