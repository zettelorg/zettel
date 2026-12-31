import { Fragment } from "@tiptap/pm/model";
import { expect, it } from "vitest";

import { notedBlocks, notedPieces, piecesOf, schema } from "../fuzz/page";
import { asArrived, asCopy } from "./copy";
import { madeId } from "./ids";

const noted = () => Fragment.fromJSON(schema, notedBlocks);

it("has the words and their looks, no comment, and each mention as a new one", () => {
  const original = noted();
  let made = 0;
  const copy = asCopy(original, () => madeId(`new${made++}`));
  // The words around the bold one are whole again: nothing says where the comment was.
  expect(piecesOf(copy.firstChild ?? undefined)).toEqual(["buy ", "eggs:bold", " with ", "@new0"]);
  expect(copy.firstChild?.lastChild?.attrs["userId"]).toBe(
    original.firstChild?.lastChild?.attrs["userId"],
  );
  expect(copy.child(1).eq(original.child(1))).toBe(true);
  expect(copy.firstChild?.attrs).toEqual(original.firstChild?.attrs);
  // What it was made of is as it was.
  expect(piecesOf(original.firstChild ?? undefined)).toEqual(notedPieces);
  expect(original.eq(noted())).toBe(true);
});

it("joins the pieces that only comments held apart, in a table as anywhere", () => {
  const comment = (threadId: string) => schema.mark("comment", { threadId });
  const [one, two] = [comment("one"), comment("two")];
  const words = [
    schema.text("a", [one]),
    schema.text("b", [one, two]),
    schema.text("c", [two]),
    schema.text("d"),
  ];
  const cell = schema.node("tableCell", null, words);
  const table = schema.node("table", { id: "t" }, [schema.node("tableRow", null, [cell])]);
  const copy = asCopy(Fragment.from(table));
  const copied = copy.firstChild?.firstChild?.firstChild;
  expect(piecesOf(copied ?? undefined)).toEqual(["abcd"]);
  expect(copy.firstChild?.attrs["id"]).toBe("t");
});

it("gives a mention an id that no other has", () => {
  const ids = new Set<unknown>();
  for (let n = 0; n < 50; n++) ids.add(asCopy(noted()).firstChild?.lastChild?.attrs["id"]);
  expect(ids.size).toBe(50);
  for (const id of ids) expect(id).toMatch(/^[0-9a-z]{12}$/);
});

it("lets what arrives keep a mention that the page has not, and only once", () => {
  const [line] = noted().content;
  if (line === undefined) throw new Error("no line");
  const ids = (content: Fragment) => content.content.map((it) => piecesOf(it).at(-1));
  const empty = schema.topNodeType.createAndFill();
  const has = schema.topNodeType.create(null, [line]);
  if (empty === null) throw new Error("no page");
  let made = 0;
  const createId = () => madeId(`new${made++}`);
  const twice = Fragment.from([line, line]);
  expect(ids(asArrived(twice, empty, createId))).toEqual(["@m1", "@new0"]);
  expect(ids(asArrived(twice, has, createId))).toEqual(["@new1", "@new2"]);
  expect(piecesOf(asArrived(twice, empty).firstChild ?? undefined).join()).not.toContain("comment");
});
