import { expect } from "vitest";

import { joinBackward } from "../flat/text";
import { turnInto } from "../flat/turnInto";
import { type Client, select, stopCapturing } from "./client";
import { Pair, runAt } from "./pair";
import { block } from "./seed";

export const undo = (client: Client) => client.editor.commands.undo();
export const redo = (client: Client) => client.editor.commands.redo();

/** Deletes some letters of a line, as a step of its own. */
export const cut = (client: Client, line: number, from: number, to: number) => {
  stopCapturing(client);
  select(client, line, from, to);
  client.editor.commands.deleteSelection();
  stopCapturing(client);
};

/** Everybody sees and has stored what has been done. */
export function stored(pair: Pair): void {
  pair.sync();
  for (const { guard } of [pair.a, pair.b]) guard.stored();
}

/** Bob's change of the line leaves the words twice when Ana takes hers back. */
export function twice(...others: string[]): Pair {
  const more = others.map((text, index) => block(`z${index}`, text));
  const pair = new Pair([block("x", "Milk"), block("y", "and eggs"), ...more]);
  runAt(pair.a, 1, 0, joinBackward);
  stopCapturing(pair.a);
  pair.sync();
  runAt(pair.b, 0, 0, turnInto({ kind: "code" }));
  pair.sync();
  undo(pair.a);
  stored(pair);
  expect(pair.merged()).toBe(["codeBlock:Milkand eggs", "and eggs", ...others].join(" | "));
  return pair;
}
