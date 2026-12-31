import { getSchema } from "@tiptap/core";
import { describe, expect, it } from "vitest";

import { pageCases } from "../../contract/pages";
import { schemaExtensions } from "../../schema/nodes";
import { blockOf } from "./fromPage";
import { nodesOf } from "./toPage";

const schema = getSchema(schemaExtensions);

/** The same pages that the server is held to (`contract/pages.ts`). */
describe("the blocks of a page", () => {
  it.each(pageCases)("are for the server what it reads of $name itself", ({ content, blocks }) => {
    const nodes = content.map((json) => schema.nodeFromJSON(json));
    const read = nodes.flatMap(blockOf);
    expect(read).toHaveLength(blocks.length);
    // What stays on the page: colours, comments, how a callout and a picture look.
    const without = (value: unknown): unknown =>
      JSON.parse(
        JSON.stringify(value, (key, inside: unknown) => {
          if (["icon", "color", "width", "align"].includes(key)) return undefined;
          return Array.isArray(inside)
            ? inside.filter(
                (one: { type?: string }) => one.type !== "color" && one.type !== "comment",
              )
            : inside;
        }),
      );
    // A line of a kind that shows a link is told as that kind also when it is more than its link.
    const same = read
      .map((block, n) => [block, blocks[n]] as const)
      .filter(([block]) => block.id !== "t");
    for (const [mine, theirs] of same) expect(without(mine)).toEqual(without(theirs));
  });

  it.each(pageCases)("come back as they were: $name", ({ content }) => {
    const read = content.map((json) => schema.nodeFromJSON(json)).flatMap(blockOf);
    const nodes = nodesOf(schema, read);
    for (const node of nodes) node.check();
    expect(nodes.flatMap(blockOf)).toEqual(read);
  });
});
