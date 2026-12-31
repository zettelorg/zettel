import { getSchema } from "@tiptap/core";
import { Fragment } from "@tiptap/pm/model";
import { describe, expect, it } from "vitest";

import { schemaExtensions } from "../../schema/nodes";
import { Rng } from "../../fuzz/rng";
import { compare, piecesOf } from "./pieces";

const schema = getSchema(schemaExtensions);
const line = (text: string) =>
  piecesOf(text === "" ? Fragment.empty : Fragment.from(schema.text(text)));

/** What the old line is once the changes are made, from the last to the first. */
function changed(old: string, now: string): string {
  const { changes } = compare(line(old), line(now));
  const words = line(old).map(({ node }) => node.text ?? "");
  for (const { from, to, pieces } of changes.toReversed())
    words.splice(from, to - from, ...pieces.map(({ node }) => node.text ?? ""));
  return words.join("");
}

describe("two lines", () => {
  it("are compared by their words", () => {
    const { kept, changes } = compare(line("Teh plan is good."), line("The plan is very good."));
    expect(kept).toHaveLength(7);
    expect(changes).toHaveLength(2);
  });

  it("become the other one by the changes, whatever they are", () => {
    const words = ["a", "b", "plan", " ", ".", "été", "漢字", "👩‍💻", ""];
    const random = new Rng(7);
    for (let turn = 0; turn < 300; turn++) {
      const some = () => Array.from({ length: random.int(9) }, () => random.pick(words)).join("");
      const [old, now] = [some(), some()];
      expect(changed(old, now), JSON.stringify([old, now])).toBe(now);
    }
  });

  it("that are too long to compare are changed as one", () => {
    const long = (word: string) => `${word} `.repeat(3000);
    expect(changed(`x ${long("a")} y`, `x ${long("b")} y`)).toBe(`x ${long("b")} y`);
  });
});
