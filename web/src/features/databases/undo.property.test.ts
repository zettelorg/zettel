import { describe, expect, it, onTestFinished, vi } from "vitest";

import { ApiError } from "@/api/errors";
import type { PageId } from "@/api/types";
import { DatabaseServer } from "@/test/databases/server";
import { aDatabase, aRow, tasks } from "@/test/databases/things";
import { testId } from "@/test/ids";
import { random } from "@/test/random";
import { aPage } from "@/test/workspace";

import { Desk } from "./desk";
import type { Undone } from "./history";
import { requestsOf } from "./requests";
import { ALL } from "./rows/model";
import type { Sheet } from "./rows/sheet";

const ROWS = [1, 2, 3, 4, 5, 6];
const refused = new ApiError(403, "no", {
  code: "forbidden",
  message: "no",
  field: null,
  made: null,
});
const lost = new TypeError("fetch failed");

/** A request on its way. `end` lets its answer arrive, or a refusal, or has it fail without an answer. */
interface Flight {
  isChange: boolean;
  end: (error: Error | null) => void;
}

/** Everything that can go on by itself has gone on by then. */
const rest = () => vi.advanceTimersByTimeAsync(0);

/**
 * Somebody who moves rows, changes the view, leaves it, and takes back what they did, on a network that answers each request
 * when it likes, in any order, or never.
 */
class World {
  readonly next: () => number;
  readonly desk: Desk;
  readonly flights: Flight[] = [];
  readonly shown: { sheet: Sheet; close: () => void }[] = [];
  readonly undone: { said: Undone | null }[] = [];
  readonly moves: { isOver: boolean }[] = [];
  readonly log: string[] = [];

  constructor(seed: number) {
    this.next = random(seed);
    const server = new DatabaseServer(ROWS.map((n) => aRow(n)));
    const was = { after_page_id: aRow(6).id };
    this.desk = new Desk(aDatabase(), {
      ...requestsOf(testId("WorkspaceId", 1), tasks.id),
      search: (asked) => this.#ask(false, () => server.search(asked)),
      move: (page) => this.#ask(true, () => ({ ...aPage(server.row(page)), values: [], was })),
      moveMany: (pages) => this.#ask(true, () => this.#moved(pages)),
      moveBack: ({ page_ids }) => this.#ask(true, () => this.#moved(page_ids)),
    });
  }

  #moved = (page_ids: readonly PageId[]) => ({
    now: [],
    went_along: [],
    readers: [],
    was: [{ page_ids: [...page_ids], parent_page_id: tasks.id }],
  });

  #ask<Answer>(isChange: boolean, answer: () => Answer): Promise<Answer> {
    return new Promise((resolve, reject) => {
      const end = (error: Error | null) => {
        this.flights.splice(this.flights.indexOf(flight), 1);
        if (error === null) resolve(answer());
        else reject(error);
      };
      const flight = { isChange, end };
      this.flights.push(flight);
    });
  }

  pick<T>(all: readonly T[]): T | undefined {
    return all[Math.floor(this.next() * all.length)];
  }

  show(): void {
    const sheet = this.desk.sheet({});
    this.shown.push({ sheet, close: this.desk.show(sheet) });
  }

  /** Lets one request end, in one of the ways in which one does. */
  end(flight: Flight | undefined): void {
    const how = this.next();
    flight?.end(how < 0.6 ? null : how < 0.8 ? lost : refused);
  }

  #move(isMany: boolean): void {
    const sheet = this.pick(this.shown)?.sheet;
    const first = Math.floor(this.next() * 4) + 1;
    const spot = this.next() < 0.5 ? "start" : "end";
    if (sheet === undefined) return;
    const moving = isMany
      ? this.desk.moveMany(sheet, [aRow(first).id, aRow(first + 1).id], ALL, spot)
      : this.desk.move(sheet, aRow(first).id, {
          set: ALL,
          to: null,
          from: null,
          spot,
          isOrdered: true,
        });
    const one = { isOver: false };
    this.moves.push(one);
    const over = () => {
      one.isOver = true;
    };
    moving.then(over, over);
  }

  #takeBack(how: "undo" | "redo"): void {
    const one: { said: Undone | null } = { said: null };
    this.undone.push(one);
    void this.desk.history[how]().then((said) => {
      one.said = said;
    });
  }

  readonly acts: Record<string, () => void> = {
    "shows another view": () => this.show(),
    "changes the view": () => this.pick(this.shown)?.sheet.turn({ sorts: [] }),
    "leaves a view": () => {
      const one = this.pick(this.shown);
      if (one === undefined) return;
      one.close();
      this.shown.splice(this.shown.indexOf(one), 1);
    },
    "moves a row": () => this.#move(false),
    "moves rows": () => this.#move(true),
    undo: () => this.#takeBack("undo"),
    redo: () => this.#takeBack("redo"),
    "an answer": () => this.end(this.pick(this.flights)),
    "another answer": () => this.end(this.pick(this.flights)),
    "somebody else writes": () => this.desk.changed([aRow(2).id]),
  };
}

const rounds = Number(import.meta.env["VITE_ROUNDS"] ?? 150);
const from = Number(import.meta.env["VITE_FROM"] ?? 0);

describe("whoever moves rows and takes it back", () => {
  it.each(Array.from({ length: rounds }, (_, n) => n + from))(
    "hears of every undo, whatever becomes of the view and of its rows (%i)",
    async (seed) => {
      vi.useFakeTimers();
      onTestFinished(() => void vi.useRealTimers());
      const world = new World(seed);
      world.show();
      await rest();
      world.flights[0]?.end(null);
      await rest();
      for (let turn = 0; turn < 30; turn += 1) {
        const [name, act] = world.pick(Object.entries(world.acts)) ?? [];
        world.log.push(name ?? "");
        act?.();
        await rest();
      }
      // The changes come to an end, each in some way. Rows that somebody asks for need not.
      for (;;) {
        const change = world.flights.find(({ isChange }) => isChange);
        if (change === undefined) break;
        world.end(change);
        await rest();
      }
      const silent = world.undone.filter(({ said }) => said === null);
      expect(silent, world.log.join(", ")).toHaveLength(0);
      for (const { close } of world.shown) close();
      await rest();
      expect(
        world.moves.filter(({ isOver }) => !isOver),
        world.log.join(", "),
      ).toHaveLength(0);
    },
  );
});
