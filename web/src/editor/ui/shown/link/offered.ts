import { Extension } from "@tiptap/core";
import { Plugin } from "@tiptap/pm/state";

import { linkShowOf } from "../../../schema/kinds";
import { type LinkShows, OFFER } from "./links";

const unheard = (): void => undefined;

/**
 * Whether the menu of blocks offers a kind of text: one that shows a link is offered only where the
 * server shows that, and has said so. Every other kind is.
 */
export const offersKind =
  (links: LinkShows | null) =>
  (kind: unknown): boolean => {
    const show = linkShowOf(kind);
    if (show === null) return true;
    const offers = links?.offers.get();
    return offers?.is === "here" && offers.value[OFFER[show]] === "on";
  };

/**
 * Asks the server what it shows of links when the page opens, so that the menu of blocks knows by
 * the time it is asked. It is one small answer, the same for every page, and kept for a while.
 */
export const LinkOffers = Extension.create<{ links: LinkShows | null }>({
  name: "linkOffers",
  addOptions: () => ({ links: null }),
  addProseMirrorPlugins() {
    const { links } = this.options;
    if (links === null) return [];
    return [new Plugin({ view: () => ({ destroy: links.offers.subscribe(unheard) }) })];
  },
});
