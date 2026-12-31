import type { PageId } from "@/api/types";

import { uploadsOf } from "../ui/files/lazy";
import { board, type UnsavedWork, type UnsentPage } from "./board";
import type { UnsentLines } from "./copy-offer";
import { isUnsaved } from "./given-up";
import type { Session } from "./session";

/**
 * The one place that knows what a tab has that is typed or added and not stored. Everything that
 * could take it away asks here: the browser before the tab closes, the pool before it makes room,
 * the question before signing out, and the other tabs of the browser.
 *
 * It is of four kinds: changes in a document that is still in the tab, text on offer whose
 * document was given up, which is nowhere else, files on their way to the server, and what somebody else
 * holds (`board.hold`), such as a comment that waits for its page.
 */

/**
 * Whether the changes of a page view are dealt with although they are not stored: the page has
 * stopped for good, so they never will be, and the person has put away the offer that said so. An
 * offer that was put away before the page stopped promised something else: that it would go on.
 */
function isHandled(session: Session): boolean {
  const { phase } = session.view;
  if (phase.is !== "stopped") return false;
  return board.putAway(session.page, session.document.clientID) === phase.why;
}

/** What was typed late is in a document that will never send it, and in no offer yet. */
const typedLate = (session: Session): boolean => session.late.unsent !== null;

const hasUnsent = (session: Session): boolean =>
  typedLate(session) || (session.hasUnsent && !isHandled(session));

const uploading = (session: Session): number => uploadsOf(session.document).pending();

/** Whether a page view holds work: it is then never closed to make room. */
export const hasWork = (session: Session): boolean => hasUnsent(session) || uploading(session) > 0;

/** The offers whose text is nowhere else. */
const kept = () => board.offers().filter(isUnsaved);

/** Everything unsent of the tab in words, for copying: of its documents, then of its kept offers. */
export function unsentOf(sessions: readonly Session[]): UnsentPage[] {
  const open = sessions.flatMap((session) => {
    const unsent = session.late.unsent ?? (hasUnsent(session) ? session.unsent : null);
    return unsent === null ? [] : [{ page: session.page, ...unsent }];
  });
  const offered = kept().map(({ page, text, others }) => ({ page, text, others }));
  return [...open, ...offered, ...board.held()];
}

/** Words of a page that are not stored, as they are written down in case the tab goes. */
export type WordsToKeep =
  /** In a document that still sends them: a later one can tell what of them arrived. */
  | ({ are: "sending" } & UnsentLines)
  /** Of a document that was given up. They are on no page, whatever that says. */
  | { are: "given_up"; text: string };

/** Everything of `unsentOf` that has words, for that. */
export function wordsToKeep(sessions: readonly Session[]): { page: PageId; words: WordsToKeep }[] {
  const sending = sessions.flatMap((session) => {
    const lines = hasUnsent(session) ? session.offering.lines : null;
    return lines ? [{ page: session.page, words: { are: "sending", ...lines } as const }] : [];
  });
  const typedLast = sessions.map(({ page, late }) => ({ page, text: late.unsent?.text ?? "" }));
  const givenUp = [...typedLast, ...kept()].flatMap(({ page, text }) =>
    text === "" ? [] : [{ page, words: { are: "given_up", text } as const }],
  );
  return [...sending, ...givenUp];
}

/** How much the tab has, in numbers, as another tab is told. */
export function workOf(sessions: readonly Session[]): UnsavedWork {
  const unsent = new Set(sessions.filter(hasUnsent).map(({ page }) => page));
  const others = new Set(board.held().flatMap(({ page }) => (unsent.has(page) ? [] : [page])));
  return {
    pages: unsent.size + kept().length + others.size,
    uploads: sessions.reduce((sum, session) => sum + uploading(session), 0),
  };
}

/**
 * Whether waiting can still save something of the tab: a file is on its way, or a document has
 * changes and a page view that may yet send them. Text on offer and a stopped page never get there.
 */
export function mayStillSave(sessions: readonly Session[]): boolean {
  const isOpen = ({ page }: { page: PageId }) => {
    const session = sessions.find((one) => one.page === page);
    // A page that is still unsaved says below whether it ever will be.
    return session === undefined || !hasUnsent(session);
  };
  if (board.held().some(isOpen)) return true;
  return sessions.some((session) => {
    const { phase, save } = session.view;
    const sends = hasUnsent(session) && phase.is !== "stopped" && save.is !== "signed_out";
    return sends || uploading(session) > 0;
  });
}
