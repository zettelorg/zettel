import type { MarkType, NodeType, Schema } from "@tiptap/pm/model";

import { TEXT_KINDS } from "../schema/kinds";
import { DOC_SCHEMA_VERSION } from "../schema/nodes";

/** An attribute without a default would have to be in every document. */
function defaults(attributes: NodeType["spec"]["attrs"] | null): Record<string, unknown> {
  return Object.fromEntries(
    Object.entries(attributes ?? {}).map(([name, spec]): [string, unknown] => [name, spec.default]),
  );
}

const describeNode = (type: NodeType) => ({
  group: type.spec.group ?? null,
  content: type.spec.content ?? "",
  marks: type.inlineContent && type.spec.marks === undefined,
  attributes: defaults(type.spec.attrs),
});

const describeMark = (type: MarkType, all: readonly MarkType[]) => ({
  attributes: defaults(type.spec.attrs),
  excludes: all.filter((other) => type.excludes(other)).map(({ name }) => name),
});

/** The schema as the server describes its own, `doc-schema.json`. */
export function describeSchema({ nodes, marks }: Schema) {
  const nodeTypes = Object.values(nodes).filter((type) => !type.isText);
  const markTypes = Object.values(marks);
  return {
    version: DOC_SCHEMA_VERSION,
    nodes: Object.fromEntries(nodeTypes.map((type) => [type.name, describeNode(type)])),
    marks: Object.fromEntries(markTypes.map((type) => [type.name, describeMark(type, markTypes)])),
    text_kinds: TEXT_KINDS,
  };
}
