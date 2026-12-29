import { type LucideIcon, PanelTop, Play } from "lucide-react";

import { LINK_SHOWS, type LinkShow } from "../../../schema/kinds";
import { embedOf } from "../embed/embedOf";
import { type LinkShows, OFFER, type Offers } from "./links";

/**
 * Somebody has just asked for a link to be shown: the server is asked what it leads to, unless it
 * was asked before or shows no previews. A player has the picture from that, too.
 */
export function wantPreview(links: LinkShows, href: string): void {
  const [offers, previews] = [links.offers.get(), links.previews.get()];
  const isOffered = offers.is === "here" && offers.value.link_previews === "on";
  const isKnown = previews.is === "here" && previews.value.has(href);
  if (isOffered && !isKnown) links.ask(href);
}

/** What a link can be shown as on this server, beside what it is shown as now. */
export function otherShows(offers: Offers, href: string, now: LinkShow | null): LinkShow[] {
  const can: Record<LinkShow, boolean> = { link_preview: true, embed: embedOf(href) !== null };
  return LINK_SHOWS.filter((show) => show !== now && can[show] && offers[OFFER[show]] === "on");
}

export const SHOW_AS: Record<LinkShow, string> = {
  link_preview: "Show as preview",
  embed: "Show as embed",
};

export const SHOW_ICONS: Record<LinkShow, LucideIcon> = { link_preview: PanelTop, embed: Play };
