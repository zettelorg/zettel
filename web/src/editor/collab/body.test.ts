import { expect, it } from "vitest";
import * as Y from "yjs";

import { createBody } from "./body";

it("a second document never gets the client id of the first", () => {
  const ids = [7, 7, 8];
  const create = () => Object.assign(new Y.Doc(), { clientID: ids.shift() ?? 0 });
  const first = createBody(null, create);
  expect(first.clientID).toBe(7);
  expect(createBody(first, create).clientID).toBe(8);
});
