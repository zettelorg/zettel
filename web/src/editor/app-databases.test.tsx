import { NodeSelection } from "@tiptap/pm/state";
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { nodeOf } from "@/api/page-node";
import type { Database, Page, PageId, Row, ViewId } from "@/api/types";
import { addressOf, openApp, pageText, plan, settle, shownEditor } from "./testing/app";
import { DatabaseServer } from "@/test/databases/server";
import {
  aRow,
  aView,
  doing,
  done,
  inOption,
  points,
  status,
  tasks,
  todo,
} from "@/test/databases/things";
import { apiFailure } from "@/test/api-mock";
import { aNode } from "@/test/pages";
import { testId, testTime } from "@/test/ids";
import { listOf } from "@/test/lists";

const W = "/api/workspaces/{workspace_id}";
const D = `${W}/databases/{page_id}`;
const board = aView(2, { name: "Board", layout: "board", group_by: status.id });
const rowsOf = (count: number): Row[] =>
  Array.from({ length: count }, (_, n) =>
    aRow(n + 1, { [status.id]: inOption([todo, doing, done][n % 3] ?? todo) }),
  );

interface Opening {
  rows?: Row[];
  changes?: Partial<Database>;
  /** What else the server says of the database, as a page. */
  page?: Partial<Page>;
  isInTree?: boolean;
}

/** The page "Plan" in the app, on a server that has the database "Tasks" as well. */
async function open({ rows = rowsOf(3), changes, page, isInTree = true }: Opening = {}) {
  const database = new DatabaseServer(rows, {
    columns: [status, points],
    views: [aView(1), board],
    ...changes,
  });
  const [node] = database.pages;
  if (node === undefined) throw new Error("no page of the database");
  const shown: Page = { ...node, ...page };
  const app = await openApp({
    more: {
      ...database.handlers,
      [`GET ${W}/tree`]: () => ({
        items: [plan, ...(isInTree ? [shown] : [])].map(nodeOf),
        next: null,
      }),
      [`GET ${W}/pages`]: () => listOf([]),
      [`GET ${W}/pages/{page_id}`]: ({ path }) =>
        [plan, shown].find(({ id }) => id === path.page_id) ?? apiFailure("not_found"),
    },
  });
  await pageText();
  await settle(app);
  const editor = await shownEditor();
  /** Puts the block at the end of the text, as the server or a paste does. */
  const put = (pageId: PageId, viewId: ViewId | null = null) =>
    act(() => {
      const at = editor.state.doc.content.size;
      editor.commands.insertContentAt(at, {
        type: "databaseBlock",
        attrs: { id: `rows${at}`, pageId, viewId },
      });
    });
  return { ...app, database, editor, put };
}

const tables = () => screen.findAllByRole("grid", { name: "Tasks" });
const namesIn = (table: HTMLElement) =>
  [...table.querySelectorAll("[data-row]")].map((cell) => cell.getAttribute("aria-label"));
const firstTable = async () => {
  const [table] = await tables();
  if (table === undefined) throw new Error("no table");
  return table;
};

describe("a database in the text of a page", () => {
  it("is its rows, to be changed where they stand, under its name", async () => {
    const { put, user, database } = await open();
    put(tasks.id);
    const table = await firstTable();
    await waitFor(() => expect(namesIn(table)).toEqual(["Row 1", "Row 2", "Row 3"]));
    const text = await pageText();
    expect(within(text).getByRole("link", { name: "Tasks" })).toBeInTheDocument();
    await user.click(within(table).getByRole("gridcell", { name: "Row 2" }));
    await user.keyboard(" now{Enter}");
    await waitFor(() => expect(database.titles()).toEqual(["Row 1", "Row 2 now", "Row 3"]));
  });

  it("has its first rows alone, and the way to all of them on its page", async () => {
    const { put, user, router, database } = await open({ rows: rowsOf(30) });
    put(tasks.id);
    await screen.findByRole("button", { name: "Open all 30 rows" });
    expect(namesIn(await firstTable()).length).toBeLessThan(13);
    // Where a new one is typed is there all the same, and so is the new one.
    await user.click(screen.getByRole("gridcell", { name: "New row: type its name" }));
    await user.keyboard("Late{Enter}");
    await waitFor(() => expect(database.titles().at(-1)).toBe("Late"));
    expect(namesIn(await firstTable())).toContain("Late");
    await user.click(screen.getByRole("button", { name: /^Open all/ }));
    await waitFor(() =>
      expect(router.state.location.pathname).toContain(tasks.id.replaceAll("-", "")),
    );
  });

  it("has a way to all of it where groups without rows are what does not fit", async () => {
    const more = [1, 2, 3, 4, 5, 6].map((n) => ({
      ...todo,
      id: testId("OptionId", 70 + n),
      name: `Later ${n}`,
    }));
    const property = { ...status, options: [todo, doing, done, ...more] };
    const grouped = aView(1, { group_by: status.id });
    const { put } = await open({
      rows: rowsOf(1),
      changes: { columns: [property, points], views: [grouped] },
    });
    put(tasks.id);
    expect(await screen.findByRole("button", { name: "Open the whole table" })).toBeVisible();
  });

  it("is there twice, each time in a view of its own", async () => {
    const { put, user } = await open();
    put(tasks.id);
    put(tasks.id, board.id);
    await firstTable();
    const text = await pageText();
    const chosen = () =>
      within(text)
        .getAllByRole("tab", { selected: true })
        .map((tab) => tab.textContent);
    await waitFor(() => expect(chosen()).toEqual(["Table", "Board"]));
    const [first] = within(text).getAllByRole("tab", { name: "Board" });
    if (first === undefined) throw new Error("no tab");
    await user.click(first);
    await waitFor(() => expect(chosen()).toEqual(["Board", "Board"]));
  });

  it("shows another view to everybody only when somebody says so", async () => {
    const { put, user, editor } = await open();
    put(tasks.id);
    await firstTable();
    const shownToAll = (): unknown => editor.state.doc.lastChild?.attrs["viewId"];
    await user.click(screen.getByRole("tab", { name: "Board" }));
    expect(shownToAll()).toBeNull();
    await user.click(screen.getByRole("button", { name: "Actions for Tasks" }));
    await user.click(
      await screen.findByRole("menuitem", { name: "Show “Board” here to everybody" }),
    );
    expect(shownToAll()).toBe(board.id);
    expect(screen.getByRole("tab", { name: "Board" })).toHaveAttribute("aria-selected", "true");
  });

  it("opens a row beside the page", async () => {
    const { put, user } = await open();
    put(tasks.id);
    const table = await firstTable();
    await waitFor(() => expect(namesIn(table)).toHaveLength(3));
    await user.click(within(table).getByRole("button", { name: "Open Row 1" }));
    expect(await screen.findByRole("button", { name: "Close the row" })).toBeInTheDocument();
  });
});

/** The page of the database "Tasks", with "Trips", another one, in its text. */
async function openTwo() {
  const trips = aNode(41, { title: "Trips", kind: "database" });
  const own = new DatabaseServer(rowsOf(3), { columns: [status, points] });
  const other = new DatabaseServer(
    [aRow(8, {}, { title: "To the sea", parent_page_id: trips.id })],
    { ...trips, columns: [points], views: [aView(3)] },
  );
  const [tasksPage] = own.pages;
  if (tasksPage === undefined) throw new Error("no page of the database");
  const all = [plan, tasksPage, { ...tasksPage, ...trips }];
  const rows = [own, other].flatMap(({ rows: of }) => [...of.values()].map(({ row }) => row));
  const serverOf = (id: PageId) => (id === trips.id ? other : own);
  const app = await openApp({
    at: tasksPage,
    more: {
      ...own.handlers,
      [`GET ${D}`]: ({ path }) => serverOf(path.page_id).database,
      [`POST ${D}/search`]: ({ path, body }) => serverOf(path.page_id).search(body),
      [`GET ${W}/tree`]: () => ({ items: all.map(nodeOf), next: null }),
      [`GET ${W}/pages/{page_id}`]: ({ path }) => {
        const row = rows.find(({ id }) => id === path.page_id);
        const page = all.find(({ id }) => id === path.page_id);
        return (
          page ?? (row === undefined ? apiFailure("not_found") : { ...tasksPage, ...nodeOf(row) })
        );
      },
    },
  });
  await pageText();
  await settle(app);
  const editor = await shownEditor();
  act(() => {
    const attrs = { id: "trips", pageId: trips.id };
    editor.commands.insertContentAt(editor.state.doc.content.size, {
      type: "databaseBlock",
      attrs,
    });
  });
  return app;
}

it("a row comes to the front each time that it is opened, whatever is beside the page", async () => {
  const { user } = await openTwo();
  const beside = () => within(screen.getByRole("complementary", { name: "Row" }));
  const expectRow = (title: string) =>
    waitFor(() => expect(beside().getByRole("textbox", { name: "Title" })).toHaveValue(title));
  const press = async (row: string) =>
    user.click(await screen.findByRole("button", { name: `Open ${row}` }));
  await press("Row 1");
  await expectRow("Row 1");
  await press("To the sea");
  await expectRow("To the sea");
  await press("Row 2");
  await expectRow("Row 2");
  await press("To the sea");
  await expectRow("To the sea");
  // Also the one that is there already, below the other.
  await press("Row 2");
  await expectRow("Row 2");
});

describe("what stands in the place of rows", () => {
  it("is one quiet line for whoever cannot open the database, and nothing of it", async () => {
    const { put, api } = await open();
    put(testId("PageId", 77));
    expect(
      await screen.findByText(
        "There is a database here that you cannot open, or that was deleted.",
      ),
    ).toBeInTheDocument();
    expect(api.calls(`GET ${D}`)).toHaveLength(0);
  });

  it("says that the database is in the trash", async () => {
    const state = { state: "trashed", at: testTime("2027-01-01T10:00:00Z"), by: null } as const;
    const { put } = await open({ isInTree: false, page: { state } });
    put(tasks.id);
    expect(await screen.findByText(/^The database/)).toHaveTextContent(
      "The database “Tasks” is in the trash.",
    );
  });

  it("is a link for a page without rows, and for the page that the text is on", async () => {
    const { put } = await open();
    put(plan.id);
    const text = await pageText();
    expect(await within(text).findByRole("link", { name: "Plan" })).toHaveAttribute(
      "href",
      expect.stringContaining(addressOf(plan).slice(-32)),
    );
    expect(screen.queryByRole("grid")).not.toBeInTheDocument();
  });
});

describe("the keyboard", () => {
  it("goes into the chosen block with Enter, and out of it again with Escape", async () => {
    const { put, user, editor } = await open();
    put(tasks.id);
    const table = await firstTable();
    await waitFor(() => expect(namesIn(table)).toHaveLength(3));
    act(() => {
      const { doc, tr } = editor.state;
      editor.view.dispatch(tr.setSelection(NodeSelection.create(doc, doc.content.size - 1)));
      editor.view.focus();
    });
    fireEvent.keyDown(editor.view.dom, { key: "Enter" });
    await waitFor(() => expect(table.contains(document.activeElement)).toBe(true));
    await user.keyboard("{ArrowDown}{Escape}");
    expect(await pageText()).toHaveFocus();
    expect(editor.state.selection).toBeInstanceOf(NodeSelection);
  });

  it("takes back what was done in the rows there, and what was typed in the text here", async () => {
    const { put, user, editor, database } = await open();
    put(tasks.id);
    const table = await firstTable();
    await waitFor(() => expect(namesIn(table)).toHaveLength(3));
    act(() => {
      editor.commands.insertContentAt(1, "Mine ");
    });
    const lines = () => editor.state.doc.firstChild?.textContent;
    expect(lines()).toBe("Mine first");
    act(() => within(table).getByRole("gridcell", { name: "Row 1" }).focus());
    await user.keyboard("{Alt>}{ArrowDown}{/Alt}");
    await waitFor(() => expect(database.titles()).toEqual(["Row 2", "Row 1", "Row 3"]));
    await user.keyboard("{Control>}z{/Control}");
    await waitFor(() => expect(database.titles()).toEqual(["Row 1", "Row 2", "Row 3"]));
    // There is nothing more to take back there. The text keeps what was typed.
    await user.keyboard("{Control>}z{/Control}");
    expect(lines()).toBe("Mine first");
    act(() => void editor.commands.undo());
    expect(lines()).toBe("first");
    expect(database.titles()).toEqual(["Row 1", "Row 2", "Row 3"]);
  });
});

describe("putting one into the text", () => {
  const slash = async (name: string, app: Awaited<ReturnType<typeof open>>) => {
    act(() => {
      app.editor.commands.insertContentAt(app.editor.state.doc.content.size, {
        type: "textBlock",
      });
      app.editor.commands.focus("end");
    });
    for (const char of `/${name}`) {
      act(() => {
        const { view } = app.editor;
        const { from, to } = view.state.selection;
        const insert = () => view.state.tr.insertText(char, from, to);
        const isHandled = view.someProp("handleTextInput", (handle) =>
          handle(view, from, to, char, insert),
        );
        if (isHandled !== true) view.dispatch(insert());
      });
    }
    await app.user.click(await screen.findByRole("option", { name: new RegExp(`^${name}`, "iu") }));
  };

  it("shows one that is there, chosen by its name", async () => {
    const app = await open();
    await slash("Existing database", app);
    const dialog = await screen.findByRole("dialog", { name: "Show a database here" });
    await app.user.type(within(dialog).getByRole("textbox", { name: "Find a database" }), "zzz");
    expect(within(dialog).getByText("No database is called that.")).toBeInTheDocument();
    await app.user.clear(within(dialog).getByRole("textbox", { name: "Find a database" }));
    await app.user.click(within(dialog).getByRole("button", { name: /^Tasks/ }));
    await waitFor(async () => expect(namesIn(await firstTable())).toHaveLength(3));
  });

  it("makes a new one inside of the page, and stays there", async () => {
    const app = await open();
    app.api.mock({
      [`POST ${W}/databases`]: ({ body }) => {
        expect(body).toMatchObject({ parent_page_id: plan.id });
        return app.database.database;
      },
    });
    const before = app.router.state.location.pathname;
    await slash("New database", app);
    await waitFor(async () => expect(namesIn(await firstTable())).toHaveLength(3));
    expect(app.router.state.location.pathname).toBe(before);
  });

  it("puts nothing there when nobody has chosen one", async () => {
    const app = await open();
    await slash("Existing database", app);
    await app.user.click(await screen.findByRole("button", { name: "Close" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(app.editor.state.doc.children.map(({ type }) => type.name)).not.toContain(
      "databaseBlock",
    );
  });
});
