import { Schema } from "@tiptap/pm/model";
import { EditorState } from "@tiptap/pm/state";
import { expect, it } from "vitest";

import * as stub from "../src/editor/noLists.ts";
import { askedOf } from "./stand-ins.ts";

it("stands in for commands of lists that nothing asks for more than this", () => {
  const asked = askedOf("schema-list", ["prosemirror-schema-list"]);
  expect(asked).toEqual(["liftListItem", "sinkListItem", "wrapInList"]);
  expect(Object.keys(stub).toSorted()).toEqual(asked);
});

it("has commands that never apply", () => {
  const schema = new Schema({ nodes: { doc: { content: "text*" }, text: {} } });
  const state = EditorState.create({ schema });
  const type = schema.topNodeType;
  const commands = [stub.liftListItem(type), stub.sinkListItem(type), stub.wrapInList(type)];
  expect(commands.map((command) => command(state))).toEqual([false, false, false]);
});
