import { type OfGroup, sayMove, valueAfter } from "@/api/rows";
import type { GroupKey, PageId, PropertyId, SaidValue } from "@/api/types";

import { holdTab, leftBy, type MoveTo, spotOf } from "./desk-parts";
import type { History, Step } from "./history";
import type { Requests } from "./requests";
import type { Sheet } from "./rows/sheet";
import type { Spot } from "./rows/shown";
import type { Hears, Steps } from "./steps";

/** What the moves need of the desk around them. */
export interface Around extends Hears {
  database: PageId;
  pageOf: (id: PageId) => PageId | null;
  /** The moment at which the person does something, for the order of what can be taken back. */
  begins: () => ReturnType<History["now"]>;
  did: (step: Step, at: ReturnType<History["now"]>) => void;
  /** Has an undo wait for it. */
  does: (sent: Promise<void>) => Promise<void>;
}

/**
 * Rows that the person puts somewhere else. Each is there at once, and stays while it is on its way. They are sent in the order
 * in which the person has made them, because each says what the row goes after.
 */
export class RowMoves {
  readonly #requests: Requests;
  readonly #steps: Steps;
  readonly #around: Around;
  /** The last move of each row that is on its way, with what the row has of the property after it. */
  readonly #moving = new Map<PageId, { to?: PropertyId; now?: SaidValue }>();
  #moved: Promise<unknown> = Promise.resolve();

  constructor(requests: Requests, steps: Steps, around: Around) {
    this.#requests = requests;
    this.#steps = steps;
    this.#around = around;
  }

  /** Takes a row into another group, or to another place, or both, as one change. */
  async one(sheet: Sheet, id: PageId, { set, to, from, spot, isOrdered }: MoveTo): Promise<void> {
    const { pageOf, begins, landed, did } = this.#around;
    const page = pageOf(id);
    const row = sheet.view().rowOf(id);
    if (page === null || row === undefined) return;
    const into = to === null ? null : { ...to, seen: this.#seenBy(id, to) };
    const mine =
      into === null || from === null ? {} : { to: into.property.id, now: valueAfter(into, from) };
    const at = begins();
    this.#moving.set(id, mine);
    sheet.fix({ id, page, set, goneFrom: leftBy(from, to), spot, row, isMoving: true });
    const place = this.#placeOf(spot);
    const send = async () => {
      const said = sayMove(into, from, isOrdered ? place : null);
      const { was, values, title: name } = await this.#requests.move(page, said);
      landed(page, { title: name, values });
      if (was !== undefined)
        did(this.#steps.place(page, was, `the place of “${name || "Untitled"}”`), at);
    };
    await this.#sent(sheet, send, row.title, [{ id, page, mine }]);
  }

  /** Puts rows somewhere else in their list, one behind the other. */
  async several(
    sheet: Sheet,
    ids: readonly PageId[],
    { set, spot }: { set: GroupKey; spot: Spot },
  ): Promise<void> {
    const { pageOf, begins, changed, did } = this.#around;
    const { rowOf } = sheet.view();
    const rows = ids.flatMap((id) => {
      const [page, row] = [pageOf(id), rowOf(id)];
      return page === null || row === undefined ? [] : [{ id, page, row, mine: {} }];
    });
    if (rows.length === 0) return;
    const at = begins();
    const place = this.#placeOf(spot);
    let above = spot;
    for (const { id, page, row, mine } of rows) {
      this.#moving.set(id, mine);
      sheet.fix({ id, page, set, goneFrom: [], spot: above, row, isMoving: true });
      above = { after: id };
    }
    const pages = rows.map(({ page }) => page);
    const send = async () => {
      const { was } = await this.#requests.moveMany(pages, place);
      changed(pages);
      const back = this.#steps.places(was, `the place of ${pages.length} rows`);
      if (back !== null) did(back, at);
    };
    await this.#sent(sheet, send, `${pages.length} rows`, rows);
  }

  #placeOf = (spot: Spot) =>
    spotOf(spot, typeof spot === "object" ? this.#around.pageOf(spot.after) : null);

  /** Sends a move once those before it have been answered. */
  async #sent(
    sheet: Sheet,
    send: () => Promise<void>,
    title: string,
    rows: readonly { id: PageId; page: PageId; mine: object }[],
  ): Promise<void> {
    const sent = this.#moved.then(send);
    this.#moved = sent.catch(() => undefined);
    holdTab(sent, this.#around.database, title);
    let isBack = false;
    try {
      await this.#around.does(sent);
      await sheet.rows.settled();
    } catch (error) {
      isBack = true;
      // They can be others by now: the person sees what is there.
      this.#around.changed(rows.map(({ page }) => page));
      throw error;
    } finally {
      for (const { id, page, mine } of rows) {
        if (this.#moving.get(id) === mine) this.#arrived(sheet, id, { page, isBack });
      }
    }
  }

  /** The last move of a row has its answer. `isBack`: it is not there after all, also for whoever is in it. */
  #arrived(sheet: Sheet, id: PageId, { page, isBack }: { page: PageId; isBack: boolean }): void {
    this.#moving.delete(id);
    sheet.release(id);
    if (isBack) void sheet.placeAnew(page);
  }

  /** What a move replaces: what the person saw, or has made of it with a move that is still on its way. */
  #seenBy(id: PageId, to: OfGroup): SaidValue {
    const before = this.#moving.get(id);
    return before?.to === to.property.id && before.now !== undefined ? before.now : to.seen;
  }
}
