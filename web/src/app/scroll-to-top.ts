import type { AnyRouter } from "@tanstack/react-router";

/**
 * What the build puts in the place of the router's own scroll restoration (`vite.config.ts`), which
 * can also remember how far each thing on each screen was scrolled. The app never asks it for that:
 * a page, a list and a table each know their own place. What the router does without being asked is
 * here: another screen begins at its top, unless its link says `resetScroll={false}`.
 *
 * For an address with something behind the `#` the window stays. Whatever such an address names, a
 * mention or a thread of comments, its screen finds itself and brings into view (`lib/focus.ts`): none
 * is the `id` of an element. `scroll-to-top.test.ts` compares this with the router's own.
 */
export function setupScrollRestoration(router: AnyRouter): void {
  const scroll = router._scroll;
  if (scroll.r === true) return;
  scroll.r = true;
  router.subscribe("onRendered", ({ toLocation }) => {
    const goesToTop = scroll.n;
    scroll.n = true;
    scroll.h = false;
    if (goesToTop && toLocation.hash === "") window.scrollTo({ top: 0, left: 0 });
  });
}
