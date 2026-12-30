import type { Editor } from "@tiptap/core";
import * as Y from "yjs";

import { bodyOf } from "../collab/body";
import { caretPlace, isInsideCharacter, misplacedCaret } from "./caret";
import { Client, type ClientOptions, onLocalUpdate } from "./client";
import { Budget, LoopError } from "./limits";
import type { Network } from "./network";
import { type Operation, perform } from "./operations";
import { Oracle } from "./oracle";
import { Rng } from "./rng";
import { seedPage } from "./seed";
import { characters, type Step, tornIn, type Trace } from "./trace";

export type FailureClass =
  | "diverged"
  | "lost"
  | "duplicated"
  /** Something is missing that nobody has lost. Counted, and no failure. */
  | "excused"
  /** An operation did to a page what it must not do. */
  | "wrong"
  | "misplaced"
  | "invalid"
  | "livelock"
  | "crash"
  | "unmarked"
  | "scrambled"
  /** It is not where it was typed, although all around it is. */
  | "strayed"
  /** It is in a line of its own. Counted, and no failure. */
  | "apart"
  | "caret";

export interface Failure {
  class: FailureClass;
  /** The operations to blame, or what is wrong. */
  cause: string;
  detail: string;
}

/** Yjs has no way to say that two people moved the same text, so some copies remain. */
export const isSerious = ({ class: kind }: Pick<Failure, "class">): boolean =>
  !["duplicated", "excused", "apart"].includes(kind);

export type MakeNetwork = (clients: readonly Client[], page: Uint8Array) => Network;

const MAX_ROUNDS = 2000;
/** A trace takes well under a second, but the machine can be busy with something else. */
const MAX_MILLISECONDS = 30_000;

/**
 * Two comments on the same text have no fixed order: each client lists them as its own copy of Yjs
 * iterates them, and splits runs of text by that order. Only the set of marks matters.
 */
function canonical({ state }: Editor): string {
  const lines: string[] = [];
  let marks: string | null = null;
  state.doc.descendants((node, _pos, parent) => {
    if (!node.isText) {
      marks = null;
      lines.push(`${parent?.type.name ?? ""}>${node.type.name}${JSON.stringify(node.attrs)}`);
      return;
    }
    const own = JSON.stringify(node.marks.map((mark) => JSON.stringify(mark)).toSorted());
    if (own === marks) lines.push(`${lines.pop() ?? ""}${node.text ?? ""}`);
    else lines.push(own, node.text ?? "");
    marks = own;
  });
  return lines.join("\n");
}

/** The people of one trace, what is between them, and what they did. */
export class World {
  readonly clients: readonly Client[];
  readonly failures: Failure[] = [];
  private readonly oracle = new Oracle();
  private readonly network: Network;
  private readonly keepsBlocks: boolean;
  private readonly budget = new Budget(MAX_MILLISECONDS);
  private readonly hasAccents: boolean;
  private readonly newText: (length: number) => string;

  constructor(makeNetwork: MakeNetwork, { mix, blocks, clientIds, hasAccents }: Trace) {
    this.hasAccents = hasAccents === true;
    this.newText = characters("typing", { hasAccents: this.hasAccents });
    this.keepsBlocks = mix === "arranging";
    const page = seedPage(blocks);
    this.oracle.begin(blocks.map((block) => block.text).join(""));
    this.clients = clientIds.map((clientId, index) => this.openClient(page, { index, clientId }));
    this.network = makeNetwork(this.clients, page);
    for (const client of this.clients) {
      client.onOpen((doc) => this.budget.watch(doc));
      onLocalUpdate(client, (update) => this.network.send(client.index, update));
    }
  }

  /** Somebody whose page is looked at whenever something arrives. */
  private openClient(page: Uint8Array, options: ClientOptions): Client {
    const client = new Client(page, options);
    const receive = client.receive.bind(client);
    client.receive = (updates) => {
      const caret = caretPlace(client.editor.state);
      this.oracle.look(client, () => receive(updates));
      const wrong = caret && misplacedCaret(caret, client.editor.state);
      if (wrong) this.fail("caret", "it left its text", `client ${client.index}: ${wrong}`);
      this.checkCaret(client);
    };
    return client;
  }

  run(step: Step): void {
    this.budget.nextStep();
    switch (step.type) {
      case "operation":
        this.operate(step.client, step.operation);
        break;
      case "deliver":
        this.network.deliver(step.pick);
        break;
      case "connection":
        this.network.toggleConnection(step.client);
        break;
      case "settle":
        this.settle(step.seed);
        break;
    }
  }

  private checkCaret({ editor, index }: Client): void {
    if (!isInsideCharacter(editor.state)) return;
    this.fail("caret", "it is inside a character", `client ${index}`);
  }

  private operate(index: number, operation: Operation): void {
    const client = this.clients[index];
    if (!client) return;
    const newText = (length: number) => {
      const text = this.newText(length);
      this.oracle.add(text, index);
      return text;
    };
    const { name } = operation;
    const wrong = this.oracle.observe(client, name, () => perform(client, operation, newText));
    if (wrong.length > 0) this.fail("wrong", name, wrong.join(", "));
    this.checkCaret(client);
  }

  private fail(kind: FailureClass, cause: string, detail: string): void {
    this.failures.push({ class: kind, cause, detail });
  }

  settle(seed: number): void {
    const rng = new Rng(seed);
    this.network.reconnectAll();
    let rounds = 0;
    while (this.network.deliver(rng.next())) {
      this.budget.nextStep();
      if (++rounds > MAX_ROUNDS) throw new LoopError("repairs never settle");
    }
    const [first, ...others] = this.clients;
    if (first) this.check(first, others);
  }

  private check(first: Client, others: readonly Client[]): void {
    const page = canonical(first.editor);
    for (const { editor } of others) this.compare("documents differ", page, editor);
    for (const client of this.clients) this.checkClient(client);
    const { lost, duplicated, excused, unmarked, scrambled, strayed, apart } = this.oracle.judge(
      first,
      this.network.excused,
    );
    for (const char of unmarked) this.fail("unmarked", "typed in italics", char);
    for (const pair of scrambled) this.fail("scrambled", "typed next to each other", pair);
    for (const place of apart) this.fail("apart", "in a line of its own", place);
    for (const place of strayed) this.fail("strayed", "typed between two others", place);
    for (const [char, cause] of lost) this.fail("lost", cause, char);
    for (const [char, cause] of duplicated) this.fail("duplicated", cause, char);
    for (const cause of excused) this.fail("excused", cause, "");
    const [misplaced] = this.keepsBlocks ? this.oracle.misplaced(first) : [];
    if (misplaced !== undefined) this.fail("misplaced", "typed into another block", misplaced);
    this.checkReload(page, first);
  }

  private compare(cause: string, page: string, editor: Editor): void {
    const other = canonical(editor);
    if (other !== page) this.fail("diverged", cause, `${page}\n\n${other}`);
  }

  private checkClient({ editor, contentErrors, guard, index }: Client): void {
    try {
      editor.state.doc.check();
    } catch (error) {
      this.fail("invalid", "the page breaks the schema", `client ${index}: ${String(error)}`);
    }
    const [error] = contentErrors;
    if (error !== undefined) this.fail("invalid", error.slice(0, 80), contentErrors.join("; "));
    const broken = /[\p{Surrogate}\ufffd]/u.exec(editor.state.doc.textContent);
    if (broken) this.fail("invalid", "half an emoji", editor.state.doc.textContent);
    editor.state.doc.descendants((node) => {
      const torn = node.isTextblock ? tornIn(node.textContent, this.hasAccents) : [];
      if (torn.length > 0) this.fail("invalid", "a letter without its accent", torn.join(", "));
      return !node.isTextblock;
    });
    if (guard.isWaiting()) this.fail("invalid", "the document still waits", `client ${index}`);
    if (guard.held().length > 0) this.fail("lost", "held for good", JSON.stringify(guard.held()));
  }

  /** Somebody who opens the page now must see the same and write nothing. */
  private checkReload(page: string, { doc }: Client): void {
    const fresh = new Client(Y.encodeStateAsUpdate(doc), { index: 99, clientId: 9 });
    let writes = 0;
    fresh.doc.on("update", () => writes++);
    this.compare("a fresh client differs", page, fresh.editor);
    fresh.close();
    if (writes > 0) this.fail("invalid", "opening the page rewrites it", bodyOf(doc).toJSON());
  }

  destroy(): void {
    this.clients.forEach((client) => client.close());
  }
}

/** Runs the whole trace, or up to the first step after which something is wrong. */
export function runTrace(makeNetwork: MakeNetwork, trace: Trace): Failure[] {
  const world = new World(makeNetwork, trace);
  try {
    for (const step of trace.steps) {
      world.run(step);
      if (world.failures.some(isSerious)) return world.failures;
    }
    world.settle(trace.seed);
  } catch (error) {
    const detail = error instanceof Error ? (error.stack ?? error.message) : String(error);
    const kind = error instanceof LoopError ? "livelock" : "crash";
    world.failures.push({ class: kind, cause: String(error), detail });
  } finally {
    world.destroy();
  }
  return world.failures;
}
