import { describe, expect, it } from "vitest";

import type { PageId, PageNode, TreePage } from "@/api/types";
import { testId } from "@/test/ids";

import { buildTree, parentKey, parentOf, type Tree } from "./model";
import { placeholder, type PendingOp } from "./pending";
import { TreeStore } from "./store";
import type { Ticket } from "./sync";
import { aChild, aNode } from "./testing";

/** A small random number generator with a seed, so that a failure can be run again. */
function random(seed: number) {
  let state = seed;
  return () => {
    state = (state + 0x6d2b79f5) | 0;
    let t = Math.imul(state ^ (state >>> 15), 1 | state);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

type SocketEvent =
  | { type: "ready" | "resync" | "tree_changed" | "access_changed" }
  | { type: "pages_changed" | "pages_removed"; ids: PageId[] };

/** A request on its way: the server reads when `read` runs, and the answer arrives with `deliver`. */
interface Flight {
  read: (() => void) | null;
  deliver: () => void;
  fail: () => void;
}

const PAGES = 9;
const PART = 4;

/**
 * A server, a socket and a network in which everything may be late: an answer is read at one
 * moment and arrives at another, in any order, and events come in order but whenever they like.
 */
class World {
  readonly next: () => number;
  /** What the reader can open, as the server has it. */
  readonly server = new Map<PageId, PageNode>();
  socket: SocketEvent[] = [{ type: "ready" }];
  readonly flights: Flight[] = [];
  readonly timers: (() => void)[] = [];
  readonly mutations: { op: PendingOp; ticket: Ticket; flight: Flight }[] = [];
  revision = 0;
  made = 0;
  readonly store: TreeStore;

  constructor(seed: number) {
    this.next = random(seed);
    this.store = new TreeStore(
      {
        part: (after) => this.#request(() => this.#part(after)),
        pages: (ids) => this.#request(() => ids.flatMap((id) => this.server.get(id) ?? [])),
        spaces: () => this.#request(() => []),
      },
      {
        gone: () => undefined,
        saved: () => undefined,
        spaces: () => undefined,
        appeared: () => undefined,
      },
      (retry) => this.timers.push(retry),
    );
    for (let n = 1; n <= PAGES; n += 1) if (this.next() < 0.6) this.#write(n);
  }

  pick<T>(items: readonly T[]): T | undefined {
    return items[Math.floor(this.next() * items.length)];
  }

  #request<T>(read: () => T): Promise<T> {
    return new Promise((resolve, reject) => {
      let answer: T | undefined;
      const flight: Flight = {
        read: () => {
          answer = read();
          flight.read = null;
        },
        deliver: () => {
          if (flight.read !== null) flight.read();
          if (answer !== undefined) resolve(answer);
        },
        fail: () => reject(new Error("the network failed")),
      };
      this.flights.push(flight);
    });
  }

  #part(after: PageId | null): TreePage {
    const ids = [...this.server.keys()].sort().filter((id) => after === null || id > after);
    const pages = ids.slice(0, PART).flatMap((id) => this.server.get(id) ?? []);
    return { items: pages, next: ids.length > PART ? (pages.at(-1)?.id ?? null) : null };
  }

  /** Page `n` as somebody just changed it: a new title, and maybe a new place. */
  #write(n: number): PageNode {
    this.revision += 1;
    const title = `Page ${n}, revision ${this.revision}`;
    const parent = Math.floor(this.next() * n);
    const node = parent === 0 ? aNode(n, { title }) : aChild(n, parent, { title });
    this.server.set(node.id, node);
    return node;
  }

  commitChange(): void {
    const node = this.#write(1 + Math.floor(this.next() * PAGES));
    this.socket.push({ type: "pages_changed", ids: [node.id] });
  }

  commitRemoval(): void {
    const id = this.pick([...this.server.keys()]);
    if (id === undefined) return;
    this.server.delete(id);
    this.socket.push({ type: "pages_removed", ids: [id] });
  }

  /** A change too large to list, or a change to what the reader may open. */
  commitMany(): void {
    for (let n = 1; n <= PAGES; n += 1) {
      if (this.next() < 0.3) this.#write(n);
      else if (this.next() < 0.2) this.server.delete(testId("PageId", n));
    }
    this.socket.push({ type: this.next() < 0.5 ? "tree_changed" : "access_changed" });
  }

  hear(): void {
    const event = this.socket.shift();
    if (event === undefined) return;
    switch (event.type) {
      case "ready": {
        this.store.reload();
        return;
      }
      case "resync":
      case "tree_changed":
      case "access_changed": {
        this.store.changedMuch();
        return;
      }
      case "pages_changed": {
        this.store.changed(event.ids);
        return;
      }
      case "pages_removed": {
        this.store.removed(event.ids);
        return;
      }
    }
  }

  /** The connection is lost with whatever it still carried, and a new one says `ready`. */
  reconnect(): void {
    this.socket = [{ type: this.next() < 0.5 ? "ready" : "resync" }];
  }

  async take(from: Flight[], how: "deliver" | "fail"): Promise<void> {
    const at = Math.floor(this.next() * from.length);
    const [flight] = from.splice(at, 1);
    flight?.[how]();
    await this.follow();
  }

  /** What follows an answer or a wait runs before anything else happens in the world. */
  async follow(): Promise<void> {
    for (let turn = 0; turn < 20; turn += 1) await Promise.resolve();
  }

  /** The wait before another attempt is over. */
  async later(): Promise<void> {
    this.timers.shift()?.();
    await this.follow();
  }

  serverReads(): void {
    this.pick(this.flights.filter((flight) => flight.read !== null))?.read?.();
  }

  /** The person renames a page: shown at once, and sent. The server takes it or refuses it. */
  mutate(): void {
    const id = this.pick([...this.store.view().tree.byId.keys()]);
    if (id === undefined) return;
    const op: PendingOp = { op: "rename", page: id, title: `Mine ${this.revision}` };
    this.store.begin(op);
    const ticket = this.store.ticket();
    const refused = this.next() < 0.3;
    void this.#request(() => {
      const before = this.server.get(id);
      if (refused || before === undefined) return null;
      const node = { ...before, title: op.title };
      this.server.set(id, node);
      this.socket.push({ type: "pages_changed", ids: [id] });
      return node;
    }).then(
      (node) =>
        node === null ? this.store.fail(op, ticket) : this.store.settle(op, ticket, [node], []),
      () => this.store.fail(op, ticket),
    );
  }

  /**
   * The person makes a page: its placeholder shows at once, and the server gives the page an id
   * of its own, which the socket may tell of before the answer is there.
   */
  make(): void {
    const parent = { in: "space", space_id: testId("SpaceId", 1) } as const;
    const node = placeholder(this.store.view().tree, parent, "");
    const op: PendingOp = { op: "create", node, parent, order: { to: "last" } };
    this.store.begin(op);
    const ticket = this.store.ticket();
    const refused = this.next() < 0.3;
    void this.#request(() => {
      if (refused) return null;
      this.made += 1;
      const made = aNode(PAGES + this.made, { title: `Made ${this.made}` });
      this.server.set(made.id, made);
      this.socket.push({ type: "pages_changed", ids: [made.id] });
      return made;
    }).then(
      (made) =>
        made === null ? this.store.fail(op, ticket) : this.store.settle(op, ticket, [made], []),
      () => this.store.fail(op, ticket),
    );
  }

  /** What can happen next, each with how likely it is. */
  readonly happenings: readonly (readonly [number, () => void | Promise<void>])[] = [
    [0.12, () => this.commitChange()],
    [0.06, () => this.commitRemoval()],
    [0.03, () => this.commitMany()],
    [0.23, () => this.hear()],
    [0.15, () => this.serverReads()],
    [0.22, () => this.take(this.flights, "deliver")],
    [0.04, () => this.take(this.flights, "fail")],
    [0.03, () => this.reconnect()],
    [0.04, () => this.mutate()],
    [0.04, () => this.make()],
    [0.04, () => this.later()],
  ];

  async step(): Promise<void> {
    let roll = this.next();
    const happening = this.happenings.find(([chance]) => (roll -= chance) < 0);
    await happening?.[1]();
  }

  /** Everything that is still on its way arrives, and nothing new happens. */
  async settle(): Promise<void> {
    for (let turn = 0; turn < 500; turn += 1) {
      if (this.socket.length > 0) this.hear();
      else if (this.flights.length > 0) await this.take(this.flights, "deliver");
      else if (this.timers.length > 0) await this.later();
      else return;
    }
    throw new Error("the world never came to rest");
  }
}

/** Every list of siblings of a tree, as text. */
function lists(tree: Tree): Record<string, string[]> {
  const all: Record<string, string[]> = {};
  for (const node of tree.byId.values()) {
    const parent = parentOf(node);
    all[parentKey(parent)] = tree.childrenOf(parent).map(({ id, title }) => `${id} ${title}`);
  }
  return all;
}

describe("the tree, whatever the order of events and answers", () => {
  it.each(Array.from({ length: 1000 }, (_, seed) => seed + 1))(
    "ends as the server has it (seed %i)",
    async (seed) => {
      const world = new World(seed);
      for (let step = 0; step < 80; step += 1) await world.step();
      await world.settle();

      const view = world.store.view();
      expect(view.loaded).toBe(true);
      expect(view.ops).toEqual([]);
      expect(lists(view.tree)).toEqual(lists(buildTree(world.server.values())));
      expect(view.tree.byId.size).toBe(world.server.size);
    },
  );
});
