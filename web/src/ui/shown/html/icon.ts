import { createLucideIcon } from "lucide-react";

/**
 * The icon in the head of an HTML block. It is `AppWindow` of the icon library, drawn here once more
 * (`icon.test.tsx` compares the two): the editor has that icon in its own file for its menus, and a
 * reader, who has no editor, would have it cut out of there into one more file for everybody.
 *
 * Do not replace this by the icon of the library: the name of that one more file would be in the
 * first file that everybody loads, which is a few bytes below its cap (`web/scripts/bundle-size.ts`),
 * and `mise run check:bundle` would fail.
 */
export const HtmlIcon = createLucideIcon({
  name: "app-window",
  size: 24,
  node: [
    ["rect", { x: "2", y: "4", width: "20", height: "16", rx: "2", key: "frame" }],
    ["path", { d: "M14 4v4", key: "second" }],
    ["path", { d: "M18 4v4", key: "first" }],
    ["path", { d: "M2 8h20", key: "bar" }],
  ],
});
