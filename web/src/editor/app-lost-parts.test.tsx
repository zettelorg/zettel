import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { nodeOf } from "@/api/page-node";
import type { ViewId } from "@/api/types";
import type * as FetchedCode from "@/lib/fetched-code";
import { newSpace } from "@/lib/new-space";
import { apiFailure } from "@/test/api-mock";
import { DatabaseServer } from "@/test/databases/server";
import { aRow, aView, due, inOption, status, tasks, todo } from "@/test/databases/things";
import { listOf } from "@/test/lists";

import { aWorkspace, signedIn } from "@/test/people";
import { workspace_id } from "@/test/sharing";

import { holdWork } from "./index";
import { openApp, pageText, plan, settle, shownEditor, typeAt } from "./testing/app";

/** The files that do not come, by what stands in the `import(…)` that asks for them. */
const gone = vi.hoisted((): { files: RegExp | null } => ({ files: null }));

vi.mock("@/lib/fetched-code", async (original) => {
  const real = await original<typeof FetchedCode>();
  return {
    ...real,
    fetched: <Code,>(load: () => Promise<Code>) => {
      const ask = real.fetched(load);
      return () =>
        gone.files?.test(String(load)) === true
          ? Promise.reject(new TypeError("Failed to fetch dynamically imported module"))
          : ask();
    },
  };
});

afterEach(() => {
  gone.files = null;
  act(() => newSpace.close());
});

/** Whether the browser would ask before the tab goes. */
function isAsked(): boolean {
  const leaving = new Event("beforeunload", { cancelable: true });
  window.dispatchEvent(leaving);
  return leaving.defaultPrevented;
}

const W = "/api/workspaces/{workspace_id}";
const board = aView(2, { name: "Board", layout: "board", group_by: status.id });
const calendar = aView(3, { name: "Calendar", layout: "calendar", date_property: due.id });

/** The page "Plan" in the whole app, on a server with the database "Tasks". */
async function open() {
  const database = new DatabaseServer([aRow(1, { [status.id]: inOption(todo) })], {
    columns: [status, due],
    views: [aView(1), board, calendar],
  });
  const [node] = database.pages;
  if (node === undefined) throw new Error("no page of the database");
  const app = await openApp({
    more: {
      // Asked for ahead by whoever points at the button.
      [`GET ${W}/groups`]: () => listOf([]),
      [`GET ${W}/pages/{page_id}/access`]: () => apiFailure("unavailable"),
      ...database.handlers,
      // Somebody who may make a space.
      "GET /api/session": () => signedIn({ workspaces: [aWorkspace({ role: "admin" })] }),
      [`GET ${W}/tree`]: () => ({ items: [plan, node].map(nodeOf), next: null }),
      [`GET ${W}/pages/{page_id}`]: ({ path }) =>
        [plan, node].find(({ id }) => id === path.page_id) ?? apiFailure("not_found"),
      [`GET ${W}/pages/{page_id}/versions`]: () => listOf([]),
    },
  });
  return app;
}

type Opened = Awaited<ReturnType<typeof open>>;

/** Puts the database at the end of the text. */
const putRows = async (viewId: ViewId | null = null) => {
  const editor = await shownEditor();
  act(() => {
    const at = editor.state.doc.content.size;
    const attrs = { id: `rows${at}`, pageId: tasks.id, viewId };
    editor.commands.insertContentAt(at, { type: "databaseBlock", attrs });
  });
};

const press = (role: "button" | "menuitem", name: RegExp | string) => async (app: Opened) => {
  await app.user.click(await screen.findByRole(role, { name }));
};

/** What the menu of the page in the sidebar has. */
const inTheTree = (name: string) => async (app: Opened) => {
  fireEvent.contextMenu(await screen.findByRole("treeitem", { name: "Plan" }));
  await press("menuitem", name)(app);
};

async function choose(app: Opened) {
  const editor = await shownEditor();
  act(() => {
    editor.commands.insertContentAt(editor.state.doc.content.size, { type: "textBlock" });
    editor.commands.focus("end");
  });
  for (const char of "/Existing database") {
    act(() => {
      const { view } = editor;
      const { from, to } = view.state.selection;
      const insert = () => view.state.tr.insertText(char, from, to);
      const isHandled = view.someProp("handleTextInput", (handle) =>
        handle(view, from, to, char, insert),
      );
      if (isHandled !== true) view.dispatch(insert());
    });
  }
  await app.user.click(await screen.findByRole("option", { name: /^Existing database/iu }));
}

/** What somebody has typed is there, in the text that they typed it into, and they go on. */
async function expectText(words: string): Promise<void> {
  expect(await pageText()).toHaveTextContent(words);
  expect(screen.queryByText("Something went wrong")).not.toBeInTheDocument();
  expect(screen.getByRole("textbox", { name: "Title" })).toBeInTheDocument();
}

/**
 * Each part that stands in or beside the text of a page and is a file of its own: which file, what somebody does to have it, and
 * what is said if it does not come. They are asked for here in this order: one that has come once is there for good.
 */
const parts: readonly (readonly [string, RegExp, (app: Opened) => Promise<void>, string])[] = [
  ["the rows in a text", /database-parts/, () => putRows(), "The rows could not be loaded."],
  ["the choice of a database", /database-parts/, choose, "The databases could not be loaded"],
  ["a board in a text", /board-view/, () => putRows(board.id), "The board could not be loaded."],
  [
    "a calendar in a text",
    /calendar-view/,
    () => putRows(calendar.id),
    "The calendar could not be loaded.",
  ],
  ["the history", /history-dialog/, press("button", /^Edited/), "The history could not be loaded"],
  ["sharing", /share-dialog/, press("button", "Share"), "Sharing could not be loaded"],
  ["the icons", /icon-picker/, press("button", "Add icon"), "The icons could not be loaded."],
  [
    "the field for a comment",
    /comment\/parts/,
    press("button", "Add a comment…"),
    "The field could not be loaded.",
  ],
  [
    "the form for a space",
    /features\/spaces/,
    () => {
      act(() => newSpace.ask(workspace_id));
      return Promise.resolve();
    },
    "The form for a space could not be loaded",
  ],
  [
    "sharing from the sidebar",
    /features\/sharing/,
    inTheTree("Share…"),
    "Sharing could not be loaded",
  ],
  [
    "the form for a space where a page goes",
    /features\/spaces/,
    async (app) => {
      await inTheTree("Move to…")(app);
      await press("button", "New space…")(app);
    },
    "The form for a space could not be loaded",
  ],
  [
    "the form for a workspace",
    /features\/auth/,
    async (app) => {
      await press("button", /^Family/)(app);
      await press("menuitem", "New workspace…")(app);
    },
    "The form for a workspace could not be loaded",
  ],
];

describe("a page of which some files do not come", () => {
  it("has what has come, and the rest when somebody asks again or the connection is back", async () => {
    gone.files = /editor\/editor|page-properties|\/root/;
    const app = await open();
    const lost = await screen.findByText("The text of this page could not be loaded.");
    expect(screen.getByRole("textbox", { name: "Title" })).toHaveValue("Plan");
    // Nor does the tab go without a question while something is not stored.
    holdWork("a value", { page: plan.id, text: "12" });
    expect(isAsked()).toBe(true);
    holdWork("a value", null);
    expect(isAsked()).toBe(false);
    gone.files = /page-properties|\/root/;
    const box = within(lost.parentElement ?? lost);
    await app.user.click(box.getByRole("button", { name: "Try again" }));
    await pageText();
    await settle(app);
    await typeAt(0, 0, "Typed before. ");
    await app.user.click(await screen.findByRole("button", { name: "Add a comment…" }));
    expect(await screen.findByText("The properties could not be loaded.")).toBeVisible();
    expect(await screen.findByText("Could not load the comments.")).toBeVisible();
    await expectText("Typed before.");
    gone.files = null;
    act(() => void window.dispatchEvent(new Event("online")));
    await waitFor(() => expect(screen.queryByText(/could not|Could not/u)).not.toBeInTheDocument());
    await expectText("Typed before.");
  });

  it.each(parts)("keeps its text without %s", async (_name, files, act_, says) => {
    const app = await open();
    await settle(app);
    await typeAt(0, 0, "Typed before. ");
    gone.files = files;
    await act_(app);
    expect((await screen.findAllByText(says)).length).toBeGreaterThan(0);
    // What it was asked for from stays open, as the choice of where a page goes: it is over the text.
    await app.user.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    await expectText("Typed before.");
    await typeAt(0, 0, "And after. ");
    await expectText("And after. Typed before.");
  });
});

it("a page that cannot be read says so without the way to recover it", async () => {
  gone.files = /Recovery/;
  const app = await open();
  await settle(app);
  app.server.closeAll(4410);
  await settle(app);
  expect(
    await screen.findByText("The way to recover this page could not be loaded."),
  ).toBeVisible();
  expect(screen.getByRole("heading", { name: "What was on your screen" })).toBeInTheDocument();
});
