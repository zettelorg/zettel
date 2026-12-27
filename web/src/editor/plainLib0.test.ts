import { afterEach, expect, it, vi } from "vitest";

import * as stub from "./plainLib0";

afterEach(() => vi.restoreAllMocks());

it("gives the document, and says a message without its colours", () => {
  const log = vi.spyOn(console, "log").mockReturnValue(undefined);
  const warned = vi.spyOn(console, "warn").mockReturnValue(undefined);
  stub.print(stub.ORANGE, stub.BOLD, "[yjs] ", stub.UNBOLD, stub.RED, "Changed", 3);
  stub.warn("Invalid access");
  expect(stub.doc).toBe(document);
  expect(log).toHaveBeenCalledWith("[yjs] ", "Changed", 3);
  expect(warned).toHaveBeenCalledWith("Invalid access");
});
