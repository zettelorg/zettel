import { describe, expect, it } from "vitest";

import { fieldText } from "./form";

describe("the text of a submitted field", () => {
  it("is what was typed, and empty for a field the form does not have", () => {
    const data = new FormData();
    data.set("email", " ana@example.org ");
    expect(fieldText(data, "email")).toBe(" ana@example.org ");
    expect(fieldText(data, "password")).toBe("");
  });
});
