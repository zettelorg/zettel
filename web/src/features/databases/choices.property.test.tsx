import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { expect, it } from "vitest";

import type { Property, PropertyOption, PropertyValue } from "@/api/types";
import { valueIn } from "@/api/values";
import { apiFailure, type MockHandlers } from "@/test/api-mock";
import { testId } from "@/test/ids";
import { random } from "@/test/random";

import { openTasks } from "./testing/open";
import { aRow, doing, done, status, todo } from "@/test/databases/things";

const W = "/api/workspaces/{workspace_id}";
const VALUES = `PATCH ${W}/pages/{page_id}/properties` as const;
const MAKE = `POST ${W}/properties/{property_id}/options` as const;

const areas: Property = {
  ...status,
  id: testId("PropertyId", 11),
  name: "Areas",
  kind: "multi_select",
};
const row = aRow(1);

const namesIn = (value: PropertyValue | null): string[] =>
  value?.kind === "select"
    ? [value.option.name]
    : value?.kind === "multi_select"
      ? value.options.map(({ name }: PropertyOption) => name).sort()
      : [];

/** What somebody has chosen in one cell, whatever is still on its way. */
interface Cell {
  column: Property;
  has: string[];
  /** In a cell for one thing, the last option that they wanted and that is not made yet. */
  wanted: string | null;
}

/** Somebody who chooses options in two cells, one for several and one for a single one, while new options take their time. */
class World {
  readonly next: () => number;
  readonly cells: readonly Cell[] = [areas, status].map((column) => ({
    column,
    has: [],
    wanted: null,
  }));
  readonly waiting: (() => void)[] = [];
  readonly making: { name: string; cell: Cell; answer: (isMade: boolean) => void }[] = [];
  readonly log: string[] = [];
  #open: Cell | null = null;
  #names = 0;
  #app: Awaited<ReturnType<typeof openTasks>> | null = null;

  constructor(seed: number) {
    this.next = random(seed);
  }

  pick<T>(all: readonly T[]): T {
    const [one] = all.slice(Math.floor(this.next() * all.length));
    if (one === undefined) throw new Error("nothing to pick from");
    return one;
  }

  async begin(): Promise<void> {
    const more: MockHandlers = {
      [MAKE]: async (call) => {
        const cell = this.cells.find(({ column }) => column.id === call.path.property_id);
        const { name } = call.body;
        const isMade = await new Promise<boolean>((answer) => {
          if (cell !== undefined) this.making.push({ name, cell, answer });
        });
        const made = isMade ? await this.#app?.server.handlers[MAKE]?.(call) : undefined;
        return made ?? apiFailure("conflict", { message: "there are 500 options" });
      },
      [VALUES]: async (call) => {
        await new Promise<void>((go) => this.waiting.push(go));
        const answer = await this.#app?.server.handlers[VALUES]?.(call);
        if (answer === undefined) throw new Error("no answer");
        return answer;
      },
    };
    this.#app = await openTasks([row], { columns: [areas, status] }, { more });
    await screen.findByRole("grid", { name: "Tasks" });
  }

  #field = () =>
    screen.queryByRole<HTMLInputElement>("combobox", { name: /^(?:Areas|Status) of Row 1$/ });

  async #does(act_: () => void): Promise<void> {
    await act(async () => {
      act_();
      await Promise.resolve();
    });
  }

  async opens(): Promise<void> {
    await this.closes();
    const cell = this.pick(this.cells);
    const grid = screen.getByRole("grid", { name: "Tasks" });
    const box = within(grid)
      .getAllByRole("row")[1]
      ?.querySelectorAll<HTMLElement>('[role="gridcell"]')[this.cells.indexOf(cell) + 1];
    if (box === undefined) throw new Error("no such cell");
    act(() => box.focus());
    await this.#does(() => fireEvent.pointerUp(box, { button: 0 }));
    this.#open = this.#field() === null ? null : cell;
    this.log.push(`open ${cell.column.name}`);
  }

  async closes(): Promise<void> {
    const field = this.#field();
    if (field !== null) await this.#does(() => fireEvent.keyDown(field, { key: "Escape" }));
    this.#open = null;
  }

  async #enters(name: string): Promise<void> {
    const field = this.#field();
    if (field === null) return;
    fireEvent.change(field, { target: { value: name } });
    await this.#does(() => fireEvent.keyDown(field, { key: "Enter" }));
    this.log.push(name);
  }

  async chooses(): Promise<void> {
    const cell = this.#open;
    if (cell === null || this.#field() === null) return;
    const { name } = this.pick([todo, doing, done]);
    const isThere = cell.has.includes(name);
    // Whoever says a name wants it there. A press on what is chosen takes it out.
    const isPressed = this.next() < 0.5;
    if (isPressed) {
      const field = this.#field();
      if (field !== null) fireEvent.change(field, { target: { value: "" } });
      await this.#does(() => fireEvent.click(screen.getByRole("option", { name })));
      this.log.push(`press ${name}`);
    } else await this.#enters(name);
    const isIn = isPressed && cell.has.includes(name);
    const others = cell.column === areas ? cell.has.filter((one) => one !== name) : [];
    cell.has = isIn ? others : [...others, name];
    // To say what is there already is no change, and a new option that comes later is still wanted.
    if (isPressed || !isThere) cell.wanted = null;
    if (cell.column === status) this.#open = null;
  }

  async makes(): Promise<void> {
    const cell = this.#open;
    if (cell === null || this.#field() === null) return;
    this.#names += 1;
    const name = `New ${this.#names}`;
    await this.#enters(name);
    // A second press makes no second one.
    await this.#enters(name);
    cell.wanted = name;
    if (this.next() < 0.5) this.types();
  }

  /** What is typed for the next one is not taken away by what is on its way. */
  types(): void {
    const field = this.#field();
    if (field !== null) fireEvent.change(field, { target: { value: "Do" } });
  }

  async isMade(isMade: boolean): Promise<void> {
    const [one] = this.making.splice(Math.floor(this.next() * this.making.length), 1);
    if (one === undefined) return;
    const { cell, name } = one;
    const field = this.#field();
    const typed = field?.value === "Do";
    one.answer(isMade);
    this.log.push(`${isMade ? "made" : "refused"} ${name}`);
    const isWanted = cell.column === areas || cell.wanted === name;
    if (isMade && isWanted) cell.has = cell.column === areas ? [...cell.has, name] : [name];
    await act(() => new Promise((rest) => setTimeout(rest, 0)));
    if (typed && this.#field() !== null) expect(this.#field()?.value).toBe("Do");
    if (this.#field() === null) this.#open = null;
  }

  answers(): void {
    this.waiting.shift()?.();
  }

  async rests(): Promise<void> {
    while (this.making.length > 0) await this.isMade(true);
    await waitFor(
      () => {
        this.answers();
        const values = this.#app?.server.row(row.id).values ?? [];
        for (const { column, has } of this.cells)
          expect(namesIn(valueIn(values, column.id)), this.log.join(", ")).toEqual(has.toSorted());
        expect(this.waiting).toHaveLength(0);
      },
      { timeout: 3000 },
    );
  }
}

async function step(world: World): Promise<void> {
  const dice = world.next();
  if (dice < 0.25) await world.opens();
  else if (dice < 0.5) await world.chooses();
  else if (dice < 0.7) await world.makes();
  else if (dice < 0.85) await world.isMade(world.next() < 0.8);
  else world.answers();
}

/** Many more of them: `VITE_ROUNDS=300`, and then others with `VITE_FROM=300`. */
const rounds = Number(import.meta.env["VITE_ROUNDS"] ?? 20);
const from = Number(import.meta.env["VITE_FROM"] ?? 0);

it.each(Array.from({ length: rounds }, (_, n) => from + n))(
  "what somebody chooses is there in the end, however long a new option takes (%i)",
  async (seed) => {
    const world = new World(seed);
    await world.begin();
    for (let n = 0; n < 30; n += 1) await step(world);
    await world.rests();
    expect(screen.queryByRole("list", { name: "Values that are not saved" })).toBeNull();
  },
);
