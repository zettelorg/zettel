import { getSchema } from "@tiptap/core";
import { expect, it } from "vitest";

import { TEXT_HOLDERS } from "../collab/textSlots";
import { parseWebLink } from "@/api/href";

import { parseHref } from "../schema/href";
import { schemaExtensions } from "../schema/nodes";
import { describeSchema } from "./describe";

/** The server's side of what both have to agree on. */
const generated = import.meta.glob<unknown>("./generated/{doc-schema,hrefs}.json", {
  eager: true,
  import: "default",
});

const schema = getSchema(schemaExtensions);

it("the editor has the schema of the server", () => {
  expect(describeSchema(schema)).toEqual(generated["./generated/doc-schema.json"]);
});

it("the editor and the server allow the same addresses", () => {
  const cases: unknown = generated["./generated/hrefs.json"];
  if (!Array.isArray(cases)) throw new Error("A list was expected");
  expect(cases.length).toBeGreaterThan(50);
  const ours = cases.map((entry: unknown) => {
    const address: unknown = Object.entries(entry ?? {}).find(([name]) => name === "address")?.[1];
    return {
      address,
      allowed: parseHref(address) !== null,
      web: parseWebLink(address) !== null,
    };
  });
  expect(ours).toEqual(cases);
});

it("every node with text or inline nodes in it gets a text to hold them", () => {
  const holders = Object.values(schema.nodes).filter((type) => type.inlineContent);
  expect(holders.map(({ name }) => name).toSorted()).toEqual([...TEXT_HOLDERS].toSorted());
});
