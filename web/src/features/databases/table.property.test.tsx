import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { expect, it, vi } from "vitest";

import type { PageId, Property } from "@/api/types";
import { plainText } from "@/features/properties";
import { apiFailure, type MockHandlers } from "@/test/api-mock";
import { drag } from "@/test/drag";
import { random } from "@/test/random";

import { openTasks } from "./testing/open";
import type { DatabaseServer } from "@/test/databases/server";
import { amount, aRow, aView, notes, points, tasks, words } from "@/test/databases/things";

vi.mock("@atlaskit/pragmatic-drag-and-drop/element/adapter", async () => {
  const { fakeAdapter } = await import("@/test/drag");
  return fakeAdapter;
});

const W = "/api/workspaces/{workspace_id}";
const VALUES = `PATCH ${W}/pages/{page_id}/properties` as const;

/** Something that was typed in a cell, and that must be seen or stored from then on. */
interface Typed {
  cell: string;
  text: string;
}

interface Open {
  cell: string;
  column: Property;
  text: string | null;
}

type Outcome = "ok" | "refused" | "lost";

/** Somebody who writes in a table, a server that takes its time, and others who change that table under their hands. */
class World {
  readonly next: () => number;
  readonly waiting: { page: PageId; settle: (how: Outcome) => void }[] = [];
  readonly stored = new Set<string>();
  readonly log: string[] = [];
  owed: Typed[] = [];
  open: Open | null = null;
  #texts = 100;
  #rows = 10;
  #app: Awaited<ReturnType<typeof openTasks>> | null = null;

  constructor(seed: number) {
    this.next = random(seed);
  }

  pick<T>(all: readonly T[]): T {
    const [one] = all.slice(Math.floor(this.next() * all.length));
    if (all.length === 0 || one === undefined) throw new Error("nothing to pick from");
    return one;
  }

  get server(): DatabaseServer {
    if (this.#app === null) throw new Error("nothing is open yet");
    return this.#app.server;
  }

  async begin(): Promise<void> {
    const rows = [1, 2, 3].map((n) =>
      aRow(n, { [points.id]: amount(n), [notes.id]: words("old") }),
    );
    const slow: NonNullable<MockHandlers[typeof VALUES]> = async (call) => {
      const how = await new Promise<Outcome>((settle) =>
        this.waiting.push({ page: call.path.page_id, settle }),
      );
      if (how === "refused") return apiFailure("forbidden", { message: "you may not" });
      const answer = await this.server.handlers[VALUES]?.(call);
      for (const { row } of this.server.rows.values())
        for (const { property_id, value } of row.values)
          this.stored.add(`${row.id}:${property_id}=${plainText(value)}`);
      return how === "lost" || answer === undefined ? apiFailure("internal") : answer;
    };
    const views = [aView(1), aView(2, { name: "Second" })];
    this.#app = await openTasks(
      rows,
      { columns: [notes, points], views },
      { more: { [VALUES]: slow } },
    );
    await screen.findByRole("grid", { name: "Tasks" });
  }

  #say(event: Parameters<NonNullable<typeof this.app>["say"]>[0]): void {
    act(() => this.#app?.say(event));
  }

  get app() {
    return this.#app;
  }

  #field = () => screen.queryByRole("textbox", { name: /^(?:Notes|Points) of / });

  /** Opens a cell, wherever somebody was before: a field that they were in is left by that. */
  begins(): void {
    const all = [...document.querySelectorAll<HTMLElement>("[data-row]")];
    if (all.length === 0) return;
    const name = this.pick(all);
    const at = this.pick([0, 1]);
    const box = name.closest('[role="row"]')?.querySelectorAll<HTMLElement>('[role="gridcell"]')[
      at + 1
    ];
    const column = at === 0 ? notes : points;
    if (
      box === undefined ||
      (at === 1 && screen.queryByRole("columnheader", { name: "Points" }) === null)
    )
      return;
    this.#ends("leave");
    act(() => box.focus());
    fireEvent.pointerUp(box, { button: 0 });
    const cell = `${name.dataset["row"]}:${column.id}`;
    this.open = this.#field() === null ? null : { cell, column, text: null };
  }

  types(isNonsense: boolean): void {
    const field = this.#field();
    if (field === null || this.open === null) return;
    this.#texts += 1;
    const isNumber = this.open.column === points;
    const text = isNumber && !isNonsense ? String(this.#texts) : `word${this.#texts}`;
    const { cell, text: before } = this.open;
    this.owed = this.owed.filter((one) => one.cell !== cell || one.text !== before);
    fireEvent.change(field, { target: { value: text } });
    this.open.text = text;
    this.owed.push({ cell, text });
  }

  #ends(how: "leave" | "Enter" | "Tab" | "Escape"): void {
    const field = this.#field();
    const { open } = this;
    if (field === null || open === null) return;
    if (how === "leave") act(() => field.blur());
    else fireEvent.keyDown(field, { key: how });
    const { cell, text } = open;
    if (this.#field() !== null && how !== "leave") return;
    this.open = null;
    if (text === null) return;
    const isMine = (one: Typed) => one.cell === cell;
    if (how === "Escape") this.owed = this.owed.filter((one) => !isMine(one) || one.text !== text);
    // A value takes the place of what the cell had, and nonsense only that of other nonsense.
    else this.#letsOverwritten(cell, text);
  }

  #letsOverwritten(cell: string, text: string): void {
    const isNonsense = (one: string) => cell.endsWith(points.id) && one.startsWith("word");
    this.owed = this.owed.filter(
      (one) =>
        one.cell !== cell ||
        one.text === text ||
        (isNonsense(text) && !isNonsense(one.text)) ||
        this.#isShown(one),
    );
  }

  ends = () => this.#ends(this.pick(["leave", "Enter", "Tab", "Tab", "Escape"]));

  answers(): void {
    this.waiting.shift()?.settle(this.pick(["ok", "ok", "ok", "refused", "lost"]));
  }

  /** Somebody else changes the table. */
  others(): void {
    const { server } = this;
    const row = this.pick<PageId>([...server.rows.keys()]);
    switch (this.pick(["row above", "row above", "trash", "value", "column", "layout"] as const)) {
      case "row above": {
        this.#rows += 1;
        const made = aRow(this.#rows);
        server.rows.set(made.id, { row: made, at: -this.#rows });
        this.#say({ type: "pages_changed", page_ids: [made.id] });
        return;
      }
      case "trash":
        if (server.rows.size < 2) return;
        server.rows.delete(row);
        this.#say({ type: "pages_removed", page_ids: [row] });
        return;
      case "value":
        server.setValue(row, notes, words("theirs"));
        this.#say({ type: "values_changed", page_ids: [row] });
        return;
      case "column":
        this.#changes({ hidden: server.database.views[0]?.hidden.length === 0 ? [points.id] : [] });
        return;
      case "layout": {
        const isTable = server.database.views[0]?.layout === "table";
        this.#changes({ layout: isTable ? "calendar" : "table" });
        return;
      }
    }
  }

  #changes(change: Partial<ReturnType<typeof aView>>): void {
    const { server } = this;
    const views = server.database.views.map((view) => ({ ...view, ...change }));
    server.database = { ...server.database, views };
    this.#say({ type: "properties_changed", database_ids: [tasks.id] });
  }

  goes(): void {
    this.#ends("leave");
    fireEvent.click(this.pick(screen.getAllByRole("tab")));
  }

  /** Takes a row, holds it while others go on, and lets it go over another line or gives it up. */
  drags(): void {
    // A press on the name of a row leaves the field that somebody is in.
    this.#ends("leave");
    const all = () => [...document.querySelectorAll<HTMLElement>("main [data-row]")];
    if (all().length === 0) return;
    const held = drag(this.pick(all()));
    for (let n = this.pick([0, 1, 2]); n > 0; n -= 1) {
      if (this.next() < 0.5) this.answers();
      else this.others();
    }
    const line = all().length === 0 ? null : this.pick(all()).closest<HTMLElement>('[role="row"]');
    if (held !== null && line !== null) held.over(line, { part: this.pick([0, 1]) });
    if (this.next() < 0.8) held?.drop();
    else held?.cancel();
  }

  decides(): void {
    // A press beside a field leaves it.
    this.#ends("leave");
    const list = screen.queryByRole("list", { name: "Values that are not saved" });
    const item = list?.firstElementChild;
    if (!(item instanceof HTMLElement)) return;
    const button = this.pick(within(item).getAllByRole("button"));
    const seen = this.owed.filter((one) => item.textContent.includes(one.text));
    fireEvent.click(button);
    if (/^(?:Discard|Keep theirs|Leave it)$/.test(button.textContent))
      this.owed = this.owed.filter((one) => !seen.includes(one));
    else for (const one of seen) this.#letsOverwritten(one.cell, one.text);
  }

  #isSeen({ cell, text }: Typed): boolean {
    if (this.stored.has(`${cell}=${text}`)) return true;
    // A layout without this column shows nothing of it until the answer is there. What comes after goes out by then.
    if (this.waiting.some(({ page }) => cell.startsWith(page))) return true;
    return this.#isShown({ cell, text });
  }

  #isShown({ text }: Typed): boolean {
    const field = this.#field();
    const isInField = field instanceof HTMLTextAreaElement && field.value === text;
    const shown = [...document.querySelectorAll('main [role="gridcell"], main li')];
    return isInField || shown.some((one) => new RegExp(`\\b${text}\\b`).test(one.textContent));
  }

  hidden = () => this.owed.filter((one) => !this.#isSeen(one));
}

const events: readonly [often: number, name: string, happens: (world: World) => void][] = [
  [8, "opens", (world) => world.begins()],
  [6, "types", (world) => world.types(false)],
  [2, "nonsense", (world) => world.types(true)],
  [6, "ends", (world) => world.ends()],
  [6, "answer", (world) => world.answers()],
  [5, "others", (world) => world.others()],
  [1, "another view", (world) => world.goes()],
  [2, "decides", (world) => world.decides()],
  [3, "drags", (world) => world.drags()],
];
const each = events.flatMap(([often, name, happens]) =>
  Array.from({ length: often }, () => [name, happens] as const),
);
/** Many more of them: `VITE_ROUNDS=300`, and then others with `VITE_FROM=300`. */
const rounds = Number(import.meta.env["VITE_ROUNDS"] ?? 20);
const from = Number(import.meta.env["VITE_FROM"] ?? 0);

it.each(Array.from({ length: rounds }, (_, n) => from + n))(
  "what somebody types in a table is seen until it is stored, whatever others do to it (%i)",
  async (seed) => {
    const world = new World(seed);
    await world.begin();
    for (let n = 0; n < 40; n += 1) {
      const [name, happens] = world.pick(each);
      happens(world);
      world.log.push(name);
      await waitFor(() => expect(world.hidden(), `${n}: ${world.log.join(", ")}`).toEqual([]), {
        timeout: 2000,
      });
    }
    // Nobody is left waiting when the test ends.
    while (world.waiting.length > 0) {
      world.answers();
      await act(() => Promise.resolve());
    }
  },
);
