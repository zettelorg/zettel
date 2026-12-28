import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";

import { AppIcon } from "./AppIcon";
import { full, paints, pathOf, type Shape } from "./drawing";

/** The shapes of a drawing in SVG, each with its attributes, as a file has them or as React writes them. */
function shapes(markup: string): Record<string, string>[] {
  return [...markup.matchAll(/<(rect|circle|path)\s([^>]*?)\/?>/g)].map(([, tag, attributes]) => {
    const shape: Record<string, string> = { tag: tag ?? "" };
    for (const [, name, value] of (attributes ?? "").matchAll(/([a-z-]+)="([^"]*)"/g)) {
      if (name !== undefined && value !== undefined) shape[name] = value;
    }
    return shape;
  });
}

/** Without what a file says by saying nothing: that a shape begins in the corner, and hides nothing. */
function plain(shape: Record<string, string>): Record<string, string> {
  const said = Object.entries(shape).filter(
    ([name, value]) =>
      !(/^(?:fill|stroke)-opacity$/.test(name) && value === "1") &&
      !(/^[xy]$/.test(name) && value === "0"),
  );
  return Object.fromEntries(said);
}

/** What the drawing says of a shape, as the attributes of its element, with the tokens of the theme. */
function said(shape: Shape): Record<string, string> {
  const { token, strength } = paints[shape.part];
  const colour = `var(--${token})`;
  switch (shape.kind) {
    case "box":
      return plain({
        tag: "rect",
        x: String(shape.x),
        y: String(shape.y),
        width: String(shape.side),
        height: String(shape.side),
        rx: String(shape.corner),
        fill: colour,
        "fill-opacity": String(strength),
      });
    case "disc":
      return plain({
        tag: "circle",
        cx: String(shape.cx),
        cy: String(shape.cy),
        r: String(shape.r),
        fill: colour,
        "fill-opacity": String(strength),
      });
    case "line":
      return plain({
        tag: "path",
        d: pathOf(shape),
        fill: "none",
        stroke: colour,
        "stroke-opacity": String(strength),
        "stroke-width": String(shape.width),
        "stroke-linejoin": "round",
      });
  }
}

describe("AppIcon", () => {
  const drawn = renderToStaticMarkup(<AppIcon />);

  /**
   * The files that a browser shows in its tab are made from the same drawing, and
   * `tooling/icons.test.ts` holds them to it. So what is drawn here is what is in those files, in
   * the colours of the theme.
   */
  it("draws every shape of the drawing, with the tokens of the theme", () => {
    expect(shapes(drawn).map(plain)).toEqual(full.shapes.map(said));
  });

  it("has no colour of its own, and the system's where somebody asked for those", () => {
    expect(drawn).not.toMatch(/#[0-9a-f]{3,8}\b|rgb\(/i);
    expect(drawn).toContain("forced-colors:[--accent:CanvasText]");
    expect(drawn).toContain("forced-colors:[--on-accent:Canvas]");
  });

  it("is named only where it is asked to be", () => {
    expect(drawn).toContain('aria-hidden="true"');
    const named = renderToStaticMarkup(<AppIcon label="Zettel" />);
    expect(named).toContain('role="img" aria-label="Zettel"');
    expect(named).not.toContain("aria-hidden");
  });
});
