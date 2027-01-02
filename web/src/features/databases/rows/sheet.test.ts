import { expect, it, onTestFinished } from "vitest";

import { DatabaseServer } from "@/test/databases/server";
import { aRow } from "@/test/databases/things";
import { ALL } from "./model";
import { Sheet } from "./sheet";

const numbers = (from: number, to: number) =>
  Array.from({ length: to - from + 1 }, (_, n) => from + n);
const ids = (...all: number[]) => all.map((n) => aRow(n).id);

const noWrites = {
  view: () => ({ pending: new Map(), unsaved: [] }),
  subscribe: () => () => undefined,
};

it("says that a row is not read when the view is left before it comes", async () => {
  const sheet = new Sheet({}, () => new Promise(() => undefined), noWrites);
  const close = sheet.open();
  const reading = sheet.read(ALL, 4);
  close();
  expect(await reading).toBe(false);
  expect(await sheet.read(ALL, 4)).toBe(false);
});

it("gets longer while a row is dragged far down, and nothing in it moves before the row is let go", async () => {
  const server = new DatabaseServer(numbers(1, 6).map((n) => aRow(n)));
  const sheet = new Sheet(
    {},
    (asked) => Promise.resolve(server.search({ ...asked, limit: 3 })),
    noWrites,
  );
  onTestFinished(sheet.open());
  await sheet.rows.settled();
  const shown = () => sheet.view().sets[0]?.ids;
  expect(shown()).toEqual(ids(1, 2, 3));

  sheet.freeze(true);
  await sheet.read(ALL, 4);
  expect(shown()).toEqual(ids(...numbers(1, 6)));

  server.rows.delete(aRow(2).id);
  sheet.rows.changed(ids(2));
  await sheet.rows.settled();
  expect(shown()).toEqual(ids(...numbers(1, 6)));
  sheet.freeze(false);
  expect(shown()).toEqual(ids(1, 3, 4, 5, 6));
});
