import { AppWindow } from "lucide-react";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, it } from "vitest";

import { HtmlIcon } from "./icon";

it("is the icon that the menus of the editor have for an HTML block", () => {
  expect(renderToStaticMarkup(<HtmlIcon />)).toBe(renderToStaticMarkup(<AppWindow />));
});
