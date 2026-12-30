import { fireEvent, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { pageRef } from "@/api/page-ref";
import { apiFailure } from "@/test/api-mock";
import { deferred } from "@/test/deferred";
import { aPageVersion } from "@/test/history";
import { testId } from "@/test/ids";
import { aNode, asMade } from "@/test/pages";
import { aPerson } from "@/test/people";
import { renderApp } from "@/test/render-app";
import { passwordOnly } from "@/test/sign-in";
import { aPage } from "@/test/workspace";

import {
  asText,
  BODY,
  family,
  FIRST,
  inFamily,
  keptDraft,
  later,
  open,
  PAGES,
  saveButton,
  serve,
  SPACES,
} from "./capture-setup";

const first = testId("PageId", FIRST);
const saved = () => screen.findByRole("status");

describe("the quick note", () => {
  it("asks whoever is signed out to sign in, and is where they come to afterwards", async () => {
    const api = serve([family], {
      "GET /api/auth/methods": passwordOnly,
      "GET /api/session": () => ({ state: "anonymous" }) as const,
      "POST /api/auth/login": () => aPerson(),
    });
    const { router } = renderApp("/capture");
    const user = userEvent.setup();
    await screen.findByRole("heading", { level: 1, name: "Sign in" });
    expect(router.state.location.search).toEqual({ next: "/capture" });
    expect(api.calls(SPACES)).toEqual([]);

    await user.type(screen.getByLabelText("Email address"), "ana@example.org");
    await user.type(screen.getByLabelText("Password"), "correct horse");
    await user.keyboard("{Enter}");
    expect(await screen.findByRole("textbox", { name: "Note" })).toHaveFocus();
    expect(router.state.location.pathname).toBe("/capture");
  });

  it("opens with the cursor in the text, and with nothing to choose in one workspace", async () => {
    serve();
    const { note } = await open();
    expect(note).toHaveFocus();
    expect(screen.getByRole("heading", { level: 1, name: "Quick capture" })).toBeInTheDocument();
    expect(screen.getByText("It goes to your private space.")).toBeInTheDocument();
    expect(screen.queryByRole("combobox")).not.toBeInTheDocument();
    expect(screen.queryByRole("status")).not.toBeInTheDocument();
  });

  it("makes a page in the person's own private space, with the lines as its paragraphs", async () => {
    const api = serve();
    const { user, note, title } = await open();
    await user.type(note, "Milk and bread{Enter}{Enter}# not a heading{Enter}- **nor** a list");
    await user.keyboard("{Control>}{Enter}{/Control}");

    expect(await saved()).toHaveTextContent("Saved “Milk and bread”.");
    expect(api.calls(PAGES)).toEqual([
      {
        path: { workspace_id: family.id },
        query: {},
        body: {
          // Neither the team space nor the private space of somebody else, though both are listed first.
          parent: { in: "space", space_id: inFamily.id },
          order: { to: "last" },
          title: "Milk and bread",
          icon: null,
        },
      },
    ]);
    expect(api.calls(BODY)).toEqual([
      {
        path: { workspace_id: family.id, page_id: first },
        query: {},
        body: asText("Milk and bread", "# not a heading", "- **nor** a list"),
      },
    ]);
    expect(screen.getByRole("link", { name: "Open it" })).toHaveAttribute(
      "href",
      `/w/family/p/${pageRef({ id: first, title: "Milk and bread" })}`,
    );
    // Ready for the next one.
    expect(note).toHaveValue("");
    expect(title).toHaveValue("");
    expect(note).toHaveFocus();
    expect(keptDraft()).toBeNull();
  });

  it("says that it is saved only once the server has answered for the page and for its text", async () => {
    const page = deferred();
    const text = deferred();
    const api = serve([family], {
      [PAGES]: async ({ body }) => {
        await page.promise;
        return asMade(aPage(aNode(FIRST, { title: body.title })));
      },
      [BODY]: async () => {
        await text.promise;
        return { version: aPageVersion("1") };
      },
    });
    const { user, note, router } = await open();
    const navigate = vi.spyOn(router, "navigate");
    await user.type(note, "Call the plumber");
    await user.keyboard("{Control>}{Enter}{/Control}");

    await waitFor(() => expect(api.calls(PAGES)).toHaveLength(1));
    expect(note).toHaveAttribute("readonly");
    expect(note).toHaveFocus();
    // Nobody leaves a note that is on its way.
    await user.keyboard("{Escape}");
    expect(navigate).not.toHaveBeenCalled();
    expect(screen.queryByRole("status")).not.toBeInTheDocument();

    page.resolve();
    await waitFor(() => expect(api.calls(BODY)).toHaveLength(1));
    expect(screen.queryByRole("status")).not.toBeInTheDocument();
    expect(note).toHaveValue("Call the plumber");

    text.resolve();
    expect(await saved()).toHaveTextContent("Saved “Call the plumber”.");
  });

  it("sends a note once, however often it is sent while it is on its way", async () => {
    const page = deferred();
    const api = serve([family], {
      [PAGES]: async ({ body }) => {
        await page.promise;
        return asMade(aPage(aNode(FIRST, { title: body.title })));
      },
    });
    const { user, note } = await open();
    await user.type(note, "Call the plumber");
    await user.keyboard("{Control>}{Enter}{Enter}{/Control}");
    await waitFor(() => expect(api.calls(PAGES)).toHaveLength(1));
    await user.keyboard("{Control>}{Enter}{/Control}");
    await user.click(saveButton());

    page.resolve();
    expect(await saved()).toHaveTextContent("Saved “Call the plumber”.");
    expect(api.calls(PAGES)).toHaveLength(1);
    expect(api.calls(BODY)).toHaveLength(1);
  });

  it("takes the title that was typed, and Enter in it leads on to the text", async () => {
    const api = serve();
    const { user, note, title } = await open();
    await user.click(title);
    await user.keyboard("  Shopping  {Enter}");
    expect(note).toHaveFocus();
    expect(api.calls(PAGES)).toEqual([]);

    await user.keyboard("Milk{Meta>}{Enter}{/Meta}");
    expect(await saved()).toHaveTextContent("Saved “Shopping”.");
    expect(api.calls(PAGES)[0]?.body).toMatchObject({ title: "Shopping" });
    expect(api.calls(BODY)[0]?.body).toEqual(asText("Milk"));
  });

  it("leaves Ctrl and Enter on its link to the browser, which opens that in a new tab", async () => {
    const api = serve();
    const { user, note } = await open();
    await user.type(note, "Call the plumber");
    await user.click(saveButton());
    const link = await screen.findByRole("link", { name: "Open it" });
    await user.type(note, "The next one");
    // `false` is the answer for a key that somebody has taken for themselves.
    expect(fireEvent.keyDown(link, { key: "Enter", ctrlKey: true })).toBe(true);
    expect(fireEvent.keyDown(link, { key: "Enter", metaKey: true })).toBe(true);
    expect(api.calls(PAGES)).toHaveLength(1);
    expect(note).toHaveValue("The next one");

    later();
    expect(fireEvent.keyDown(note, { key: "Enter", ctrlKey: true })).toBe(false);
    expect(await screen.findByText("Saved “The next one”.", { exact: false })).toBeInTheDocument();
  });

  it("makes a page of a title alone, and nothing of nothing", async () => {
    const api = serve();
    const { user, note, title } = await open();
    await user.type(note, "  {Enter} ");
    await user.keyboard("{Control>}{Enter}{/Control}");
    await user.click(saveButton());
    expect(api.calls(PAGES)).toEqual([]);

    await user.type(title, "Only a name");
    await user.click(saveButton());
    expect(await saved()).toHaveTextContent("Saved “Only a name”.");
    expect(api.calls(PAGES)).toHaveLength(1);
    // A page without text is what the first request made: there is no second one.
    expect(api.calls(BODY)).toEqual([]);
  });

  it("keeps what is typed in the browser, so that a reload takes nothing away", async () => {
    serve();
    const { user, note, title, unmount } = await open();
    await user.type(title, "Ideas");
    await user.type(note, "A lamp for the hall");
    expect(keptDraft()).toEqual({ title: "Ideas", text: "A lamp for the hall", begun: null });
    unmount();

    const again = await open();
    expect(again.title).toHaveValue("Ideas");
    expect(again.note).toHaveValue("A lamp for the hall");
  });
});

describe("a note that the server did not take", () => {
  it("says plainly that it is not saved, and keeps it", async () => {
    const api = serve([family], { [PAGES]: () => apiFailure("forbidden") });
    const { user, note } = await open();
    await user.type(note, "Call the plumber");
    await user.keyboard("{Control>}{Enter}{/Control}");

    expect(await screen.findByRole("alert")).toHaveTextContent(/^Not saved\. \S/);
    expect(screen.queryByRole("status")).not.toBeInTheDocument();
    expect(note).toHaveValue("Call the plumber");
    expect(keptDraft()).toEqual({ title: "", text: "Call the plumber", begun: null });
    expect(api.calls(BODY)).toEqual([]);

    // The next try is a new page: nothing was made.
    api.mock({ [PAGES]: ({ body }) => asMade(aPage(aNode(FIRST, { title: body.title }))) });
    later();
    await user.click(saveButton());
    expect(await saved()).toHaveTextContent("Saved “Call the plumber”.");
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("does not claim either way when no answer came, and says that it can be saved again", async () => {
    serve([family], {
      [PAGES]: () => {
        throw new TypeError("Failed to fetch");
      },
    });
    const { user, note } = await open();
    await user.type(note, "Call the plumber");
    await user.click(saveButton());

    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("We don't know if this went through.");
    expect(alert).toHaveTextContent("Save again: the note is not there twice then.");
    expect(alert).not.toHaveTextContent("Not saved");
    expect(note).toHaveValue("Call the plumber");
  });

  it("does not send a text that is more than a page holds", async () => {
    const api = serve();
    const { user, note } = await open();
    await user.click(note);
    await user.paste("line\n".repeat(20_001));
    await user.click(saveButton());
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Not saved. A page holds 20,000 paragraphs, and this text has 20,001.",
    );
    expect(api.calls(PAGES)).toEqual([]);
  });
});
