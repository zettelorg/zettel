import { expect, it, vi } from "vitest";

import { answer } from "./answer";

const wanted = (source: string) => ({ source, variables: {} });

it("a failure that is none of the source is told as what draws being lost, never as a mistake in it", async () => {
  const library = await import("mermaid");
  vi.spyOn(library.default, "render").mockRejectedValueOnce(new TypeError("Failed to fetch"));
  expect(await answer(wanted("flowchart LR\nA --> B"))).toEqual({
    is: "mistaken",
    mistake: { is: "lost" },
  });
});

it("a picture comes with its size and its kind, and a mistake in the source with the line", async () => {
  const drawn = await answer(wanted("flowchart LR\nA --> B"));
  expect(drawn).toMatchObject({ is: "drawn", raw: { kind: "flowchart-v2" } });
  expect(drawn.is === "drawn" && drawn.raw.svg).toMatch(/^<svg /);
  expect(drawn.is === "drawn" && drawn.raw.width).toBeGreaterThan(0);
  const mistaken = await answer(wanted("sequenceDiagram\nAna->>Bob Hi"));
  expect(mistaken).toMatchObject({ is: "mistaken", mistake: { is: "source" } });
  expect(
    mistaken.is === "mistaken" && mistaken.mistake.is === "source" && mistaken.mistake.words,
  ).toMatch(/^Line 2: /);
});
