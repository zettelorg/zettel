import { act, fireEvent, screen, waitFor } from "@testing-library/react";
import { expect, it, onTestFinished, vi } from "vitest";

import { readDay } from "@/api/days";
import type { PropertyValue, Row } from "@/api/types";
import { valueIn } from "@/api/values";
import { apiFailure, type MockHandlers } from "@/test/api-mock";
import { random } from "@/test/random";

import { openTasks } from "./testing/open";
import { aRow, aView, doing, done, due, inOption, status, todo } from "@/test/databases/things";

const W = "/api/workspaces/{workspace_id}";
const MOVE = `PATCH ${W}/databases/{page_id}/rows/{row_page_id}` as const;
const VALUES = `PATCH ${W}/pages/{page_id}/properties` as const;

const ARROWS = ["ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight"] as const;
const groups = [todo, doing, done];

type Pick = <T>(all: readonly T[]) => T;
const picker =
  (next: () => number): Pick =>
  (all) => {
    const [one] = all.slice(Math.floor(next() * all.length));
    if (one === undefined) throw new Error("nothing to pick from");
    return one;
  };

const press = async (key: string) => {
  const at = document.activeElement ?? document.body;
  await act(async () => {
    fireEvent.keyDown(at, { key });
    await Promise.resolve();
  });
};

/** What is not there by then does not come. */
const WAIT = { timeout: 3000 };

/** What somebody carries with the keys. */
const held = () => document.querySelector("[data-card][aria-pressed], [data-entry][aria-pressed]");

/** Many more of them: `VITE_ROUNDS=300`, and then others with `VITE_FROM=300`. */
const rounds = Number(import.meta.env["VITE_ROUNDS"] ?? 12);
const from = Number(import.meta.env["VITE_FROM"] ?? 0);
const seeds = Array.from({ length: rounds }, (_, n) => from + n);

type App = Awaited<ReturnType<typeof openTasks>>;

/** A server that refuses some of the changes: then what was carried goes back. */
async function open(next: () => number, ...[rows, changes]: Parameters<typeof openTasks>) {
  let app: App | null = null;
  let refused = 0;
  const some = (route: typeof MOVE | typeof VALUES): MockHandlers => ({
    [route]: (call: never) => {
      if (next() < 0.3) {
        refused += 1;
        return apiFailure("forbidden", { message: "not this one" });
      }
      return app?.server.handlers[route]?.(call);
    },
  });
  app = await openTasks(rows, changes, { more: { ...some(MOVE), ...some(VALUES) } });
  return { ...app, refused: () => refused };
}

type Opened = Awaited<ReturnType<typeof open>>;

/** A board on which somebody goes about with the keys, and folds columns. */
class Board {
  readonly next: () => number;
  readonly pick: Pick;
  readonly rows: Row[];
  readonly log: string[] = [];

  constructor(seed: number) {
    this.next = random(seed);
    this.pick = picker(this.next);
    this.rows = Array.from({ length: 7 }, (_, n) =>
      aRow(n + 1, { [status.id]: inOption(this.pick(groups)) }),
    );
  }

  async begin() {
    const folded = groups.filter(() => this.next() < 0.5).map(({ id }) => id);
    this.log.push(`${folded.length} are folded`);
    const view = aView(1, { layout: "board", group_by: status.id, folded });
    const app = await open(this.next, this.rows, { columns: [status], views: [view] });
    await screen.findAllByRole("button", { name: /^(Unf|F)old To do/ });
    return app;
  }

  stops = () => [...document.querySelectorAll<HTMLElement>('[data-card][tabindex="0"]')];

  /** Tab reaches one card, if there is any on the screen. */
  isReached(): void {
    const isAny = document.querySelector("[data-card]") !== null;
    expect(this.stops(), this.log.join(", ")).toHaveLength(isAny ? 1 : 0);
  }

  /** The keyboard is on a card, whatever has become of its column. */
  isOn(card: string | null): void {
    const at = document.activeElement;
    expect(at, this.log.join(", ")).toHaveAttribute("data-card");
    if (card !== null) expect(at, this.log.join(", ")).toHaveAttribute("data-card", card);
  }

  async comesIn(): Promise<void> {
    const [stop] = this.stops();
    if (this.next() < 0.5 && stop !== undefined) {
      act(() => stop.focus());
      return;
    }
    const button = this.pick(screen.getAllByRole("button", { name: /^(Unf|F)old / }));
    this.log.push(button.getAttribute("aria-label") ?? "");
    act(() => button.focus());
    await act(async () => {
      fireEvent.click(button);
      await Promise.resolve();
    });
  }

  async presses({ server, refused }: Opened): Promise<void> {
    const was = held();
    const key = this.pick([...ARROWS, ...ARROWS, " ", " ", "Escape"]);
    const column = was?.closest("section")?.getAttribute("aria-label") ?? "";
    const [id, before] = [was?.getAttribute("data-card") ?? null, refused()];
    this.log.push(key);
    await press(key);
    this.isOn(id);
    const row = this.rows.find((one) => one.id === id);
    if (row === undefined || key !== " ") return;
    // The server has the column in which it was put down, if it lets it go.
    await waitFor(() => {
      const value = valueIn(server.row(row.id).values, status.id);
      const name = value?.kind === "select" ? value.option.name : "No Status";
      if (refused() === before) expect(column, this.log.join(", ")).toContain(`${name}, `);
    }, WAIT);
    this.isOn(id);
  }
}

it.each(seeds)(
  "a card has the keyboard wherever it is carried, also into folded columns, and Tab reaches one (%i)",
  async (seed) => {
    const board = new Board(seed);
    const app = await board.begin();
    board.isReached();
    for (let n = 0; n < 40; n += 1) {
      const isInside = document.activeElement?.matches("[data-card]") === true;
      if (!isInside || (held() === null && board.next() < 0.1)) await board.comesIn();
      else await board.presses(app);
      board.isReached();
    }
  },
);

function on(first: string, last: string | null): PropertyValue {
  const [day, last_day] = [readDay(first), last === null ? null : readDay(last)];
  if (day === null) throw new Error("no day");
  return { kind: "date", day, last_day };
}

it.each(seeds)(
  "a row has the keyboard on whatever day it is carried to, and its day has it where there is no room (%i)",
  async (seed) => {
    vi.useFakeTimers({ toFake: ["Date"], now: new Date(2026, 11, 10, 12) });
    onTestFinished(() => void vi.useRealTimers());
    const next = random(seed);
    const pick = picker(next);
    const rows = Array.from({ length: 9 }, (_, n) => {
      const day = 8 + Math.floor(next() * 5);
      const last = next() < 0.3 ? `2026-12-${day + 6}` : null;
      return aRow(n + 1, { [due.id]: on(`2026-12-${String(day).padStart(2, "0")}`, last) });
    });
    const view = aView(1, { layout: "calendar", date_property: due.id });
    await open(next, rows, { columns: [due], views: [view] });
    await screen.findByRole("grid", { name: "Tasks" });
    await waitFor(() => expect(document.querySelector("[data-entry]")).not.toBeNull());
    const log: string[] = [];
    const isKept = () => {
      expect(document.activeElement?.closest("[data-day]"), log.join(", ")).not.toBeNull();
      expect(document.querySelectorAll('[data-day][tabindex="0"]')).toHaveLength(1);
    };
    for (let n = 0; n < 30; n += 1) {
      const was = held();
      const isInside = document.activeElement?.matches("[data-entry]") === true;
      if (was === null && (!isInside || next() < 0.1)) {
        const places = document.querySelectorAll<HTMLElement>("[data-day] [data-entry]");
        // All of them can have been carried to other weeks.
        if (places.length === 0) return;
        const place = pick([...places]);
        log.push(place.getAttribute("aria-label") ?? "");
        act(() => place.focus());
        continue;
      }
      const key = was === null ? " " : pick([...ARROWS, ...ARROWS, " ", "Escape"]);
      log.push(key);
      await press(key);
      if (was !== null && ARROWS.some((one) => one === key)) {
        expect(document.activeElement, log.join(", ")).toBe(held());
        expect(held()?.getAttribute("data-entry")).toBe(was.getAttribute("data-entry"));
      }
      // In other weeks the day takes over with the next picture.
      await waitFor(isKept, WAIT);
    }
  },
);
