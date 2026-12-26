import { describe, expect, it } from "vitest";

import { actionIds, effects, readText, type Action } from "./actions";
import { selectedByItself } from "./model";
import { budget, fixed, lists, setUp, visit } from "./model-testing";
import { switcherRows, type Row } from "./rows";

/**
 * What Enter alone can run. Nothing that creates or changes something is selected without a key
 * or the pointer, unless the person asked for actions with a `>` and named it.
 */

const noGroups = { recent: [], favourites: [], pages: [], actions: [] };
const rowOf = (action: Action): Row => {
  const [row] = switcherRows({ ...noGroups, actions: [action] });
  if (row === undefined) throw new Error("no row");
  return row;
};

describe("which row may be selected by itself", () => {
  const makes = rowOf(fixed("new_page", "New page in Private"));
  const opens = rowOf(fixed("trash", "Trash"));
  const offer = rowOf({
    id: "new_named",
    label: "New page “private” in Private",
    words: "",
    effect: "changes",
    run: () => undefined,
  });
  const [page] = switcherRows({
    ...noGroups,
    pages: [{ page: budget, marks: [], also: null, path: [], visited: null }],
  });

  it.each<[string, Row | undefined, string, boolean]>([
    ["a page, whatever was typed", page, "budget", true],
    ["a page, before anything was typed", page, "", true],
    ["an action that opens a screen, among titles", opens, "trash", false],
    ["the same after a >", opens, "> tr", true],
    ["the same after a > alone", opens, ">", true],
    ["an action that makes something, among titles", makes, "new page", false],
    ["the same after a > alone, where it is only the first of all", makes, ">", false],
    ["the same once words after the > name it", makes, "> new", true],
    ["an offer to make a page of the text", offer, "private", false],
  ])("%s: %o for %o is %o", (_, row, text, expected) => {
    expect(row).toBeDefined();
    if (row !== undefined) expect(selectedByItself(row, readText(text))).toBe(expected);
  });

  it("holds for every action there is: none that changes something, but for words after a >", () => {
    for (const id of actionIds) {
      const row = rowOf(fixed(id, "Label"));
      const changes = effects[id] === "changes";
      expect([id, selectedByItself(row, readText("label"))]).toEqual([id, false]);
      expect([id, selectedByItself(row, readText(">"))]).toEqual([id, !changes]);
      expect([id, selectedByItself(row, readText("> label"))]).toEqual([id, true]);
    }
  });
});

describe("Enter alone", () => {
  /** A model whose actions say what they ran, with a page open that she may edit. */
  function withActions() {
    const ran: string[] = [];
    const run = (name: string) => () => ran.push(name);
    const actions = [
      fixed("new_page_here", "New page in “Weekly review”", run("page here")),
      fixed("new_page", "New page in Private", run("page")),
      fixed("trash", "Trash", run("trash")),
      fixed("theme", "Dark theme", run("theme")),
      fixed("sign_out", "Sign out", run("sign out")),
    ];
    const set = setUp(lists({ actions, recent: [visit(budget)] }));
    set.model.onChosen((row) => {
      if (row.kind === "action") row.action.run();
    });
    const press = (text: string) => {
      set.model.type(text);
      if (readText(text).only === "pages") set.answer(readText(text).words);
      set.model.enter("here");
      set.model.enter("here");
    };
    return { ...set, ran, press };
  }

  it.each(["private", "review", "weekly review", "in", "inside", "add", "new page", "create"])(
    "makes no page for %o, with the matcher working",
    (text) => {
      const { ran, press, model } = withActions();
      press(text);
      expect(model.view().selected).toBeNull();
      expect(ran).toEqual([]);
    },
  );

  it.each(["private", "review", "new page", "dark", "sign out", "trash"])(
    "runs nothing for %o when titles cannot be searched",
    (text) => {
      const { ran, model, say } = withActions();
      say({ status: "unavailable" });
      model.type(text);
      model.enter("here");
      expect(model.view().selected).toBeNull();
      expect(ran).toEqual([]);
    },
  );

  it("runs nothing after a > alone, although the first action is listed first", () => {
    const { ran, press, model } = withActions();
    press(">");
    expect(model.view().rows).toHaveLength(5);
    expect(ran).toEqual([]);
  });

  it("runs the action that words after a > name, and each takes one Enter", () => {
    const { ran, model } = withActions();
    for (const text of ["> new", "> dark", "> sign", "> tr"]) {
      model.type(text);
      model.enter("here");
    }
    expect(ran).toEqual(["page here", "theme", "sign out", "trash"]);
  });

  it("still runs what an arrow key or the pointer selected, among titles too", () => {
    const { ran, model, answer } = withActions();
    model.type("new page");
    answer("new page");
    model.move(1);
    model.enter("here");
    model.type("dark");
    answer("dark");
    model.select("action:theme");
    model.enter("here");
    expect(ran).toEqual(["page here", "theme"]);
  });
});
