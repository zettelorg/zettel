import type { Command } from "@tiptap/pm/state";
import { afterEach, expect } from "vitest";
import * as Y from "yjs";

import { displayKind } from "../schema/kinds";
import { Client, type ClientOptions, onLocalUpdate, run, select } from "./client";
import { type SeedBlock, seedPage } from "./seed";

const open: Client[] = [];

/** Closes everything `openClient` and `Pair` opened, after each test of the file that calls it. */
export function closeClientsAfterEach(): void {
  afterEach(closeClients);
}

/** For a test that opens very many. */
export function closeClients(): void {
  for (const client of open.splice(0)) client.close();
}

export function openClient(page: Uint8Array, options?: ClientOptions): Client {
  const client = new Client(page, options);
  open.push(client);
  return client;
}

export const openBlocks = (blocks: readonly SeedBlock[], options?: ClientOptions): Client =>
  openClient(seedPage(blocks), options);

/** One line per block, `>` for each level it is shown at, and its kind unless it is a paragraph. */
export function outline({ editor }: Client): string {
  const lines: string[] = [];
  editor.state.doc.descendants((node) => {
    if (!node.isTextblock) return true;
    const kind = node.type.name === "textBlock" ? displayKind(node.attrs["kind"]) : node.type.name;
    const indent = ">".repeat(Number(node.attrs["indent"] ?? 0));
    lines.push(`${indent}${kind === "paragraph" ? "" : `${kind}:`}${node.textContent}`);
    return false;
  });
  return lines.join(" | ");
}

/** Puts the caret somewhere and runs a command that has to apply there. */
export function runAt(client: Client, line: number, offset: number, command: Command): void {
  select(client, line, offset);
  expect(run(client, command)).toBe(true);
}

/** Two people on one page. Each edits alone until `sync`, when each gets what the other did. */
export class Pair {
  readonly a: Client;
  readonly b: Client;
  private readonly outbox: { a: Uint8Array[]; b: Uint8Array[] } = { a: [], b: [] };

  constructor(blocks: readonly SeedBlock[], { without = [] }: Pick<ClientOptions, "without"> = {}) {
    const page = seedPage(blocks);
    this.a = openClient(page, { index: 0, clientId: 100, without });
    this.b = openClient(page, { index: 1, clientId: 200, without });
    onLocalUpdate(this.a, (bytes) => this.outbox.a.push(bytes));
    onLocalUpdate(this.b, (bytes) => this.outbox.b.push(bytes));
  }

  /**
   * One change after another, or all at once as after an interruption. `asOne`: the changes of each as one
   * update, as a page sends them that are made within a moment.
   */
  sync({ asBatch = false, asOne = false } = {}): void {
    while (this.outbox.a.length + this.outbox.b.length > 0) {
      const take = (own: Uint8Array[]) => {
        const all = own.splice(0);
        return asOne && all.length > 0 ? [Y.mergeUpdates(all)] : all;
      };
      const [fromA, fromB] = [take(this.outbox.a), take(this.outbox.b)];
      for (const batch of asBatch ? [fromA] : fromA.map((one) => [one])) this.b.receive(batch);
      for (const batch of asBatch ? [fromB] : fromB.map((one) => [one])) this.a.receive(batch);
    }
  }

  /** What both see in the end, which has to be the same. */
  merged(): string {
    this.sync();
    const mine = outline(this.a);
    expect(outline(this.b)).toBe(mine);
    return mine;
  }
}
