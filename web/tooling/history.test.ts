import { Schema } from "@tiptap/pm/model";
import { EditorState } from "@tiptap/pm/state";
import { expect, it } from "vitest";

import * as stub from "../src/editor/noHistory.ts";
import { askedOf } from "./stand-ins.ts";

it("stands in for a history that nothing asks for more than this", () => {
  const asked = askedOf("history", ["prosemirror-history", "rope-sequence"]);
  expect(asked).toEqual(["closeHistory"]);
  expect(Object.keys(stub)).toEqual(["closeHistory"]);
});

it("leaves a transaction as it is", () => {
  const schema = new Schema({ nodes: { doc: { content: "text*" }, text: {} } });
  const { tr } = EditorState.create({ schema });
  const before = JSON.stringify(tr);
  expect(stub.closeHistory(tr)).toBe(tr);
  expect(JSON.stringify(tr)).toBe(before);
});
