import { type Client, undoManagerOf } from "./client";
import { countCharacters, missing } from "./entries";
import { isEqualLetter } from "./tally";
import type { Trace } from "./trace";
import { type MakeNetwork, World } from "./world";

const pageOf = ({ editor }: Client): string => editor.state.doc.toString();

/**
 * Everybody edits in turn and sees what the others do. Then each of them undoes once and does that
 * again. Returns whose page has other text than before, and which.
 */
export function changedByRoundTrip(makeNetwork: MakeNetwork, trace: Trace): string[] {
  const world = new World(makeNetwork, trace);
  const changed: string[] = [];
  try {
    for (const step of trace.steps) {
      if (step.type !== "operation") continue;
      world.run(step);
      world.settle(trace.seed);
    }
    for (const client of world.clients) {
      const { redoStack } = undoManagerOf(client);
      const [before, page, undone] = [
        countCharacters(client.editor.state.doc),
        pageOf(client),
        redoStack.length,
      ];
      // A letter that is there twice already can be there once afterwards.
      if ([...before].some(([char, count]) => count > 1 && !isEqualLetter(char))) continue;
      client.editor.commands.undo();
      world.settle(trace.seed);
      // Others have changed what there was to undo, so nothing can be done again.
      if (undoManagerOf(client).redoStack.length !== undone + 1) continue;
      client.editor.commands.redo();
      // With nothing left to do again, it goes on to what was undone before.
      if (undoManagerOf(client).redoStack.length !== undone) continue;
      world.settle(trace.seed);
      const after = countCharacters(client.editor.state.doc);
      if (missing(before, after).size + missing(after, before).size === 0) continue;
      changed.push(`client ${client.index}: ${page} -> ${pageOf(client)}`);
    }
  } finally {
    world.destroy();
  }
  return changed;
}
