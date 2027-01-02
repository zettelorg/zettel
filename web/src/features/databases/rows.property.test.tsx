import { act, screen, waitFor, fireEvent } from "@testing-library/react";
import { expect, it, vi } from "vitest";

import type { PageId } from "@/api/types";
import { plainText } from "@/features/properties";
import { valueIn } from "@/api/values";
import type { MockHandlers } from "@/test/api-mock";
import { setClientHeight } from "@/test/dom";
import { drag } from "@/test/drag";
import { random } from "@/test/random";

import { openTasks } from "./testing/open";
import { amount, aRow, aView, done, inOption, points, status, todo } from "@/test/databases/things";

vi.mock("@atlaskit/pragmatic-drag-and-drop/element/adapter", async () => {
  const { fakeAdapter } = await import("@/test/drag");
  return fakeAdapter;
});

const W = "/api/workspaces/{workspace_id}";
const VALUES = `PATCH ${W}/pages/{page_id}/properties` as const;
const MOVE = `PATCH ${W}/databases/{page_id}/rows/{row_page_id}` as const;
const ROWS = 6;

/** The rows as they have to be: in the order of each list, with their numbers. */
interface Model {
  lists: string[][];
  numbers: Record<string, number>;
}

/** Undoes one thing in a model, whatever was done after it. */
interface Back {
  row: string;
  apply: (model: Model) => Model;
}

const put = (list: readonly string[], row: string, above: string | undefined) => {
  const rest = list.filter((one) => one !== row);
  return rest.toSpliced(above === undefined ? 0 : rest.indexOf(above) + 1, 0, row);
};

/** A row in the list `into`, behind another one, and in no list but that. */
const placed = ({ lists, numbers }: Model, row: string, into: number, above?: string): Model => ({
  numbers,
  lists: lists.map((list, at) =>
    at === into ? put(list, row, above) : list.filter((one) => one !== row),
  ),
});

const moved = ({ lists, numbers }: Model, row: string, by: number): Model => ({
  numbers,
  lists: lists.map((list) => {
    const at = list.indexOf(row);
    return at < 0 || list[at + by] === undefined
      ? list
      : list.toSpliced(at, 1).toSpliced(at + by, 0, row);
  }),
});

/** Somebody who moves rows with the keys and the pointer, writes numbers and takes things back, while the server takes its time. */
class World {
  readonly next: () => number;
  readonly waiting: { go: () => void; writes: string | null }[] = [];
  readonly log: string[] = [];
  /** How many changes the server has to hear of, and how many it has answered. */
  #asked = 0;
  #answered = 0;
  readonly done: Back[] = [];
  readonly isGrouped: boolean;
  model: Model;
  #app: Awaited<ReturnType<typeof openTasks>> | null = null;
  #numbers = 100;

  constructor(seed: number) {
    this.next = random(seed);
    this.isGrouped = seed % 2 === 1;
    const names = Array.from({ length: ROWS }, (_, n) => `Row ${n + 1}`);
    this.model = {
      lists: this.isGrouped ? [names.slice(0, 4), names.slice(4)] : [names],
      numbers: Object.fromEntries(names.map((name, n) => [name, n + 1])),
    };
  }

  pick<T>(all: readonly T[]): T {
    const [one] = all.slice(Math.floor(this.next() * all.length));
    if (one === undefined) throw new Error("nothing to pick from");
    return one;
  }

  get app() {
    if (this.#app === null) throw new Error("nothing is open yet");
    return this.#app;
  }

  async begin(): Promise<void> {
    const rows = Array.from({ length: ROWS }, (_, n) =>
      aRow(n + 1, { [points.id]: amount(n + 1), [status.id]: inOption(n < 4 ? todo : done) }),
    );
    const turn = (writes: string | null) =>
      new Promise<void>((go) => this.waiting.push({ go, writes }));
    const more: MockHandlers = {
      [VALUES]: async (call) => {
        await turn(this.app.server.row(call.path.page_id).title);
        const answer = await this.app.server.handlers[VALUES]?.(call);
        if (answer === undefined) throw new Error("no answer");
        this.#answered += 1;
        return answer;
      },
      [MOVE]: async (call) => {
        await turn(null);
        const answer = await this.app.server.handlers[MOVE]?.(call);
        if (answer === undefined) throw new Error("no answer");
        this.#answered += 1;
        return answer;
      },
    };
    const view = aView(1, { group_by: this.isGrouped ? status.id : null });
    this.#app = await openTasks(rows, { columns: [status, points], views: [view] }, { more });
    const around = (await screen.findByRole("grid", { name: "Tasks" })).parentElement;
    if (around !== null) act(() => setClientHeight(around, 800));
  }

  #cell(row: string, column: number): HTMLElement {
    const name = screen.getByRole("gridcell", { name: row });
    const cell = name.closest('[role="row"]')?.querySelectorAll('[role="gridcell"]')[column];
    if (!(cell instanceof HTMLElement)) throw new Error("no such cell");
    act(() => cell.focus());
    return cell;
  }

  moves(): void {
    const row = this.pick(this.#shown());
    const key = this.pick(["ArrowUp", "ArrowDown"] as const);
    const by = key === "ArrowUp" ? -1 : 1;
    fireEvent.keyDown(this.#cell(row, 0), { key, altKey: true });
    this.#went(row, moved(this.model, row, by));
    this.log.push(`${row} ${key}`);
  }

  /** What the table has to look like after a move, and how to take it back: behind the row that was above it. */
  #went(row: string, after: Model): void {
    const before = this.model;
    this.model = after;
    if (JSON.stringify(after.lists) === JSON.stringify(before.lists)) return;
    const list = before.lists.findIndex((one) => one.includes(row));
    const all = before.lists[list] ?? [];
    const above = all[all.indexOf(row) - 1];
    this.#asked += 1;
    this.done.push({ row, apply: (model) => placed(model, row, list, above) });
  }

  /** With the pointer, to the upper or the lower half of another row, in its own group or in the other one. */
  drags(): void {
    const row = this.pick(this.#shown());
    const over = this.pick(this.#shown().filter((one) => one !== row));
    const isBelow = this.next() < 0.5;
    const line = screen.getByRole("gridcell", { name: over }).closest<HTMLElement>('[role="row"]');
    const held = drag(screen.getByRole("gridcell", { name: row }));
    if (held === null || line === null) throw new Error("it cannot be dragged");
    held.over(line, { part: isBelow ? 1 : 0 });
    // Whatever the server says meanwhile, nothing moves until the row is let go.
    if (this.next() < 0.5) this.answers();
    held.drop();
    const into = this.model.lists.findIndex((list) => list.includes(over));
    const others = (this.model.lists[into] ?? []).filter((one) => one !== row);
    const above = isBelow ? over : others[others.indexOf(over) - 1];
    this.#went(row, placed(this.model, row, into, above));
    this.log.push(`${row} dragged ${isBelow ? "below" : "above"} ${over}`);
  }

  /** `not`: the row of which something is just taken back. */
  writes(not = ""): void {
    // Two numbers that one cell gets before the first one is stored are one change for the server, and one undo.
    const busy = [not, ...this.waiting.map(({ writes }) => writes)];
    const free = this.#shown().filter((one) => !busy.includes(one));
    if (free.length === 0) return;
    const row = this.pick(free);
    this.#numbers += 1;
    const number = this.#numbers;
    fireEvent.keyDown(this.#cell(row, 2), { key: "1" });
    const field = screen.getByRole("textbox", { name: `Points of ${row}` });
    fireEvent.change(field, { target: { value: String(number) } });
    fireEvent.keyDown(field, { key: "Enter" });
    const was = this.model.numbers[row] ?? 0;
    const set = (to: number) => (model: Model) => ({
      ...model,
      numbers: { ...model.numbers, [row]: to },
    });
    this.model = set(number)(this.model);
    this.#asked += 1;
    this.done.push({ row, apply: set(was) });
    this.log.push(`${row} = ${number}`);
  }

  /** Ctrl+Z, and something else is done before the answer to it is there. */
  async takesBack(isBusy: boolean): Promise<void> {
    await this.rests();
    const back = this.done.pop();
    if (back === undefined) return;
    fireEvent.keyDown(this.#cell(this.pick(this.#shown()), 0), { key: "z", ctrlKey: true });
    this.model = back.apply(this.model);
    this.#asked += 1;
    this.log.push("undo");
    await waitFor(() => expect(this.waiting).not.toHaveLength(0));
    if (isBusy) this.writes(back.row);
    await this.rests();
    await waitFor(() => this.isShown());
  }

  answers(): void {
    this.waiting.shift()?.go();
  }

  /** The names of the rows as they are drawn, list by list. */
  #shown = () =>
    [...document.querySelectorAll('[role="gridcell"][data-row]')].map(
      (one) => one.getAttribute("aria-label") ?? "",
    );

  /** All of them are in view, each once, as they have to be. */
  isShown(): void {
    expect(this.#shown(), this.log.join(", ")).toEqual(this.model.lists.flat());
  }

  /** Every answer is there, and the server has what the person has made of it. */
  async rests(): Promise<void> {
    const { server } = this.app;
    await waitFor(
      () => {
        this.answers();
        const has = this.model.lists.map((_, at) =>
          server.titles(
            this.isGrouped ? { view_id: aView(1).id, group: at === 0 ? todo.id : done.id } : {},
          ),
        );
        expect(has, this.log.join(", ")).toEqual(this.model.lists);
        const numberOf = (id: PageId) => plainText(valueIn(server.row(id).values, points.id));
        const numbers = [...server.rows.values()].map(({ row }) => [row.title, numberOf(row.id)]);
        expect(Object.fromEntries(numbers), this.log.join(", ")).toEqual(
          Object.fromEntries(
            Object.entries(this.model.numbers).map(([name, number]) => [name, String(number)]),
          ),
        );
        // The moves wait for each other: that none is here now does not say that none is to come.
        expect(this.#answered).toBe(this.#asked);
      },
      { timeout: 4000 },
    );
  }
}

async function step(world: World): Promise<void> {
  const dice = world.next();
  if (dice < 0.25) world.moves();
  else if (dice < 0.45) world.drags();
  else if (dice < 0.6) world.writes();
  else if (dice < 0.85) world.answers();
  else await world.takesBack(world.next() < 0.6);
  await act(() => Promise.resolve());
  if (dice < 0.6) world.isShown();
}

/** Many more of them: `VITE_ROUNDS=300`, and then others with `VITE_FROM=300`. */
const rounds = Number(import.meta.env["VITE_ROUNDS"] ?? 12);
const from = Number(import.meta.env["VITE_FROM"] ?? 0);

it.each(Array.from({ length: rounds }, (_, n) => from + n))(
  "rows are where somebody has moved them, at once and on the server, and one undo takes back one thing (%i)",
  async (seed) => {
    const world = new World(seed);
    await world.begin();
    for (let n = 0; n < 25; n += 1) {
      await step(world);
    }
    // Everything can be taken back, down to how it was at the beginning.
    while (world.done.length > 0) await world.takesBack(false);
    await world.rests();
    expect(screen.queryByText(/^Not changed back/)).toBeNull();
  },
);
