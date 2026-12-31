import type { CopyOffer } from "./copy-offer";
import type { OfferReason } from "./machine";

/**
 * Which offers are for a document that is given up. Apart from the code that reads documents: the
 * board asks this, and the board is there before the editor is fetched.
 */

const GIVEN_UP: ReadonlySet<OfferReason> = new Set<OfferReason>([
  "id_taken",
  "started_over",
  "restored",
  "forbidden",
  "gone",
  "gone_own",
  "gone_saved",
  "reloaded",
]);

/**
 * Whether an offer for this reason is made for a document that is given up with it: the text is
 * then nowhere else, and stays as it was. Else the document is still in the tab, and the offer
 * shows what of it is unsent now.
 */
export const givesUp = (why: OfferReason): boolean => GIVEN_UP.has(why);

/** Whether the offer holds the only copy of its text. */
export const isKept = ({ why }: Pick<CopyOffer, "why">): boolean => givesUp(why);

/**
 * Whether the offer holds something that was never saved, which is work of the tab: nothing takes
 * it away without a question. The text of a page that is gone was saved, if nothing was on its way.
 */
export const isUnsaved = (offer: Pick<CopyOffer, "why">): boolean =>
  isKept(offer) && offer.why !== "gone_saved";
