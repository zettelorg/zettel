import { act, createEvent, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { expect, it } from "vitest";

import { readDay } from "@/api/days";
import type { Property, PropertyValue } from "@/api/types";
import { sayValue, valueIn } from "@/api/values";
import { testId } from "@/test/ids";
import { random } from "@/test/random";

import { openTasks } from "./testing/open";
import { amount, aRow, due, notes, points, tasks, words } from "@/test/databases/things";

const site: Property = {
  id: testId("PropertyId", 20),
  name: "Site",
  kind: "url",
  home: "database",
  database_id: tasks.id,
};
const columns = [notes, points, site, due];
const row = aRow(1);

function days(first: string, last: string | null): PropertyValue {
  const [day, last_day] = [readDay(first), last === null ? null : readDay(last)];
  if (day === null) throw new Error("no day");
  return { kind: "date", day, last_day };
}

/** What can be typed for a column: values, and beginnings of one. */
const texts: Record<string, { whole: readonly string[]; begun: readonly string[] }> = {
  [notes.id]: { whole: ["a word"], begun: [] },
  [points.id]: { whole: ["12"], begun: ["1-", "x"] },
  [site.id]: { whole: ["https://example.org/b"], begun: ["https://", "two words"] },
  [due.id]: { whole: ["2026-06-01"], begun: ["2026-06", "20"] },
};

type Way = "Enter" | "Escape" | "beside";

/** Somebody who begins things in cells, and leaves them as they are. */
class World {
  readonly next: () => number;
  readonly log: string[] = [];
  readonly has = new Map<string, string>();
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
    this.#app = await openTasks([row], { columns });
    const { server } = this.#app;
    server.setValue(row.id, notes, words("old"));
    server.setValue(row.id, points, amount(7));
    server.setValue(row.id, site, { kind: "url", url: "https://example.org/a" });
    server.setValue(
      row.id,
      due,
      this.next() < 0.5 ? days("2026-05-01", "2026-05-03") : days("2026-05-01", null),
    );
    for (const column of columns) this.has.set(column.id, this.stored(column));
    act(() => this.#app?.say({ type: "values_changed", page_ids: [row.id] }));
    await screen.findByText("old");
  }

  stored = ({ id }: Property): string =>
    JSON.stringify(sayValue(valueIn(this.#app?.server.row(row.id).values ?? [], id)));

  async #does(change: () => void): Promise<void> {
    await act(async () => {
      change();
      await Promise.resolve();
    });
  }

  /** Opens a cell, with the key that somebody has typed there, or with what is in it. */
  async #opens(column: Property, letter: string | null): Promise<void> {
    const grid = screen.getByRole("grid", { name: "Tasks" });
    const cells = within(grid)
      .getAllByRole("row")[1]
      ?.querySelectorAll<HTMLElement>('[role="gridcell"]');
    const cell = cells?.[columns.indexOf(column) + 1];
    if (cell === undefined) throw new Error("no such cell");
    act(() => cell.focus());
    const isPressed = letter === null && this.next() < 0.5;
    await this.#does(() =>
      isPressed
        ? fireEvent.pointerUp(cell, { button: 0 })
        : fireEvent.keyDown(cell, { key: letter ?? "Enter" }),
    );
  }

  async #ends(field: HTMLElement, way: Way): Promise<void> {
    this.log.push(way);
    if (way !== "beside") await this.#does(() => fireEvent.keyDown(field, { key: way }));
    else {
      const other = screen.getByRole("textbox", { name: "Title" });
      await this.#does(() => {
        fireEvent.pointerDown(other);
        fireEvent.mouseDown(other);
        other.focus();
        fireEvent.click(other);
      });
      expect(other, this.log.join(", ")).toHaveFocus();
    }
  }

  async writes(): Promise<void> {
    const column = this.pick(columns);
    const isLetter = column === due || this.next() < 0.5;
    const { whole, begun } = texts[column.id] ?? { whole: [], begun: [] };
    const text = this.pick([...whole, ...begun, ""]);
    await this.#opens(column, isLetter ? "2" : null);
    const field = screen.queryByRole("textbox", { name: `${column.name} of Row 1` });
    if (field === null) throw new Error(`${column.name} does not open: ${this.log.join(", ")}`);
    fireEvent.change(field, { target: { value: text } });
    this.log.push(`${column.name} ${isLetter ? "over" : "in"} “${text}”`);
    const way = this.pick(["Enter", "Escape", "beside"] as const);
    await this.#ends(field, way);
    if (way !== "Escape" && whole.includes(text)) this.has.set(column.id, this.#said(column, text));
    // Whoever has seen what is there and empties the field means that.
    if (way !== "Escape" && text === "" && !isLetter) this.has.set(column.id, '""');
    await this.#isLeft(way !== "Escape" && begun.includes(text), field);
  }

  #said = (column: Property, text: string) =>
    column === points ? String(Number(text)) : JSON.stringify(text);

  /** Begins another date in the calendar, or takes a part of it away. */
  async dates(): Promise<void> {
    await this.#opens(due, null);
    const dialog = await screen.findByRole("dialog", { name: "Due of Row 1" });
    const was = this.has.get(due.id) ?? '""';
    if (this.next() < 0.2 && was !== '""') {
      this.log.push("Clear");
      await this.#does(() =>
        fireEvent.click(within(dialog).getByRole("button", { name: "Clear" })),
      );
      this.has.set(due.id, '""');
      return;
    }
    const fields = within(dialog).getAllByLabelText(/^(?:Day|First day|Last day)$/);
    const field = this.pick(fields);
    const day = this.pick(["2026-05-02", "", "half"]);
    this.log.push(`${field.getAttribute("type") ?? ""} “${day}” of ${was}`);
    if (day === "half") {
      // A browser has no value then, and says only that the field is not right.
      Object.defineProperty(field, "validity", { value: { badInput: true }, configurable: true });
      fireEvent(field, createEvent.keyUp(field, { key: "0" }));
      fireEvent.change(field, { target: { value: "" } });
    } else fireEvent.change(field, { target: { value: day } });
    const way = this.pick(["Enter", "Escape", "beside"] as const);
    await this.#ends(field, way);
    const isNothing = was === '""' && day === "";
    if (way !== "Escape" && day === "2026-05-02") {
      const [first = "", last] = was.replaceAll('"', "").split("/");
      const both = [
        fields.indexOf(field) === 0 ? day : first,
        last && field === fields[1] ? day : last,
      ];
      this.has.set(
        due.id,
        JSON.stringify([...new Set(both.filter((one) => one))].sort().join("/")),
      );
    }
    await this.#isLeft(way !== "Escape" && day !== "2026-05-02" && !isNothing, field);
  }

  /** What is unfinished is said: in its field, or beside the table once somebody has gone. */
  async #isLeft(isUnfinished: boolean, field: HTMLElement): Promise<void> {
    if (isUnfinished && field.isConnected) {
      expect(screen.getByRole("alert"), this.log.join(", ")).toBeInTheDocument();
      await this.#ends(field, "beside");
    }
    const list = screen.queryByRole("list", { name: "Values that are not saved" });
    if (!isUnfinished) {
      expect(list, this.log.join(", ")).toBeNull();
      return;
    }
    expect(list?.textContent, this.log.join(", ")).toContain("was not saved");
    for (const button of screen.getAllByRole("button", { name: "Discard" }))
      await this.#does(() => fireEvent.click(button));
  }

  async isThere(): Promise<void> {
    await waitFor(
      () => {
        for (const column of columns)
          expect(this.stored(column), `${column.name}: ${this.log.join(", ")}`).toBe(
            this.has.get(column.id),
          );
      },
      { timeout: 2000 },
    );
  }
}

/** Many more of them: `VITE_ROUNDS=300`, and then others with `VITE_FROM=300`. */
const rounds = Number(import.meta.env["VITE_ROUNDS"] ?? 15);
const from = Number(import.meta.env["VITE_FROM"] ?? 0);

it.each(Array.from({ length: rounds }, (_, n) => from + n))(
  "a value goes only if somebody takes it away or puts a whole one in its place (%i)",
  async (seed) => {
    const world = new World(seed);
    await world.begin();
    for (let n = 0; n < 15; n += 1) {
      await (world.next() < 0.5 ? world.writes() : world.dates());
      await world.isThere();
    }
  },
);
