import { Check, Copy, TriangleAlert, X } from "lucide-react";
import { useRef, useSyncExternalStore } from "react";

import { Button, Dialog, DialogClose, Icon, IconButton, TextArea, VisuallyHidden } from "@/ui";

import { board, type Leaving } from "./board";
import { copiedWords, useCopying } from "./copying";
import type { CopyOffer, UnsentText } from "./copy-offer";
import { isKept } from "./given-up";
import type { OfferReason } from "./machine";

const NOT_SAVED = "These edits were not saved";
const NOT_SAVED_TEXT = "Text that was not saved";
/**
 * Said of whatever screen is shown, so not "this page". And with the other reason for which a page
 * is not found: the server does not tell the two apart.
 */
const NO_PAGE = "A page that was open here does not exist any more, or you may not see it";

/** Why the text is shown, and what to do with it. */
const words = {
  signed_out: {
    title: "You were signed out before this was saved",
    text: "Copy it if you need it elsewhere. It is still on the page, and is saved when you sign in again.",
  },
  id_taken: {
    title: NOT_SAVED,
    text: "The page had to be loaded anew, and they are not on it any more. Copy them, and add them to the page again.",
  },
  started_over: {
    title: NOT_SAVED,
    text: "The page was loaded anew while you were typing, and they are not on it any more. Copy them, and add them to the page again.",
  },
  restored: {
    title: "This page was restored to an earlier state. Your copy has text it does not have",
    text: "This is the page as you had it. Copy what you want to keep, and add it to the page again.",
  },
  refused: {
    title: NOT_SAVED,
    text: "The server does not take changes from you on this page at the moment. They are still in this tab. Copy them if you need them elsewhere.",
  },
  invalid: {
    title: NOT_SAVED,
    text: "The page has stopped saving. Copy them before you reload it.",
  },
  update_too_large: {
    title: NOT_SAVED,
    text: "A change was too large for the server. Copy them before you reload the page.",
  },
  document_full: {
    title: NOT_SAVED,
    text: "The page has no room for more. Copy them before you reload it.",
  },
  too_large: {
    title: NOT_SAVED,
    text: "The page has no room for more. Copy them before you reload it.",
  },
  too_large_here: {
    title: NOT_SAVED,
    text: "The page is larger than this server can open. Copy them before you close it.",
  },
  forbidden: {
    title: NOT_SAVED,
    text: "You can no longer open the page they were typed on. This is what the server did not get.",
  },
  gone: {
    title: NOT_SAVED,
    text: "You can no longer open the page they were typed on. This is what the server did not get.",
  },
  gone_own: {
    title: NO_PAGE,
    text: "This is its text as this tab had it, with what was never saved. Copy what you need.",
  },
  gone_saved: {
    title: NO_PAGE,
    text: "This is its text as this tab had it. Copy what you need.",
  },
  reloaded: {
    title: "These edits may not have been saved",
    text: "The page was loaded anew, or its tab went, before the server had said that it has them. If they are not on the page, copy them, and add them again.",
  },
  unreadable: {
    title: NOT_SAVED,
    text: "The text of the page cannot be read at the moment. This is what the server did not get.",
  },
  other_schema: {
    title: NOT_SAVED,
    text: "Zettel was updated, and this tab can no longer save to the page. Copy them before you reload.",
  },
} as const satisfies Record<OfferReason, { title: string; text: string }>;

/**
 * "3 other changes may not have been saved": there are no words to show for them. Not "were not":
 * of a deletion that was on its way when the connection broke, nothing tells whether it arrived.
 */
export function othersLine(others: number): string | null {
  if (others === 0) return null;
  const what = others === 1 ? "1 other change" : `${others} other changes`;
  return `${what} may not have been saved: text that was moved, deleted or formatted.`;
}

/** As many lines as the text has, within what a panel has room for. */
const rowsFor = (text: string): number => Math.min(Math.max(text.split("\n").length, 2), 8);

/** The words that were not saved, to read, to select and to copy. */
function Unsent({ unsent, label }: { unsent: UnsentText; label: string }) {
  const box = useRef<HTMLTextAreaElement>(null);
  const { outcome, copy } = useCopying(() => box.current?.select());
  const others = othersLine(unsent.others);
  return (
    <div className="flex min-w-0 flex-col gap-2">
      {unsent.text !== "" && (
        <>
          <TextArea
            ref={box}
            label={label}
            hideLabel
            readOnly
            dir="auto"
            rows={rowsFor(unsent.text)}
            value={unsent.text}
          />
          <div className="flex items-center gap-3">
            <Button
              variant="primary"
              size="sm"
              iconStart={<Icon icon={outcome === "copied" ? Check : Copy} />}
              onClick={() => void copy(unsent.text)}
            >
              Copy text
            </Button>
            <p role="status" className="text-xs text-ink-muted">
              {copiedWords[outcome]}
            </p>
          </div>
        </>
      )}
      {others !== null && <p className="text-xs text-ink-muted">{others}</p>}
    </div>
  );
}

/** What the box of an offer holds. Of an own page that is gone it is all of it, saved or not. */
const boxOf = ({ why }: CopyOffer): string =>
  why === "gone_own" || why === "gone_saved" ? "Text of the page" : NOT_SAVED_TEXT;

/** What the offers are, in a word. Text that was saved before its page went is not called unsaved. */
const nameOf = (offers: readonly CopyOffer[]): string =>
  offers.every(({ why }) => why === "gone_saved") ? "Text of a page that is gone" : NOT_SAVED_TEXT;

function Offer({ offer }: { offer: CopyOffer }) {
  const { title, text } = words[offer.why];
  return (
    <section
      aria-label={title}
      className="mx-auto flex w-full max-w-measure animate-rise flex-col gap-2.5 rounded-md bg-warn-soft p-3.5 text-sm"
    >
      <div className="flex items-start gap-3">
        <Icon icon={TriangleAlert} className="mt-0.5 text-warn" />
        <div className="min-w-0 flex-1">
          <h2 className="font-semibold text-pretty text-ink">{title}</h2>
          <p className="mt-0.5 text-pretty text-ink-muted">{text}</p>
        </div>
        <IconButton
          icon={X}
          // Only text whose document is gone goes with the offer. The other is still on its page.
          label={isKept(offer) ? "Close, and drop this text" : "Close"}
          size="sm"
          onClick={() => board.closeOffer(offer.id)}
        />
      </div>
      <Unsent unsent={offer} label={boxOf(offer)} />
    </section>
  );
}

const files = (count: number): string => (count === 1 ? "1 file is" : `${count} files are`);

/** What is not saved and has no words to show: files on their way, and whatever other tabs have. */
export function waitingFor({
  uploads,
  elsewhere,
}: Pick<Leaving, "uploads" | "elsewhere">): string[] {
  const lines: string[] = [];
  if (uploads > 0) lines.push(`${files(uploads)} still on the way to the server.`);
  if (elsewhere.pages > 0) {
    lines.push("Another tab of this browser has changes that are not saved yet.");
  }
  if (elsewhere.uploads > 0) {
    lines.push(`In another tab, ${files(elsewhere.uploads)} still on the way to the server.`);
  }
  if (elsewhere.silent > 0) {
    lines.push("Another tab has changes that are not saved yet, and it does not answer.");
  }
  return lines;
}

interface Asking {
  title: string;
  description: string;
  stay: string;
  go: string;
}

/** What ends for the person, with what is not saved. */
const ending = {
  sign_out: {
    stay: "Stay signed in",
    go: "Sign out now",
    waiting:
      "You are signed out as soon as it is. If you sign out now, what is not saved is gone from this browser.",
    stuck:
      "It cannot be saved any more, and after signing out it is gone from this browser. Copy what you need first.",
  },
  delete_account: {
    stay: "Keep my account",
    go: "Delete it now",
    waiting:
      "Your account is deleted as soon as it is. If you delete it now, what is not saved is gone.",
    stuck:
      "It cannot be saved any more, and it is gone with your account. Copy what you need first.",
  },
} as const;

/** The words of the question, by what the person is about to do and whether waiting can help. */
export function askingWords({ way, waits }: Pick<Leaving, "way" | "waits">): Asking {
  if (way === "sign_in") {
    return {
      title: "Changes of somebody else are not saved",
      description:
        "They were made in this browser before you signed in. If you go on, they are gone from it.",
      stay: "Not now",
      go: "Sign in, and drop them",
    };
  }
  const words = ending[way];
  const title = waits ? "Not everything is saved yet" : "This is not saved";
  return { ...words, title, description: waits ? words.waiting : words.stuck };
}

/**
 * The question before what is unsaved goes from the browser, here or in another tab. While something
 * may still be saved it is a wait that ends by itself. The person can go all the same, or stay.
 */
function LeavingDialog({ leaving }: { leaving: Leaving }) {
  const stay = useRef<HTMLButtonElement>(null);
  const asking = askingWords(leaving);
  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open) leaving.decide(false);
      }}
      title={asking.title}
      description={asking.description}
      initialFocus={stay}
      footer={
        <>
          <DialogClose>
            <Button ref={stay}>{asking.stay}</Button>
          </DialogClose>
          <Button variant="danger" onClick={() => leaving.decide(true)}>
            {asking.go}
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-4">
        {leaving.unsent.map((unsent, at) => (
          // A page can be here twice: with what it has unsent now, and with text of before.
          <Unsent key={`${unsent.page} ${at}`} unsent={unsent} label="Text that is not saved" />
        ))}
        {/* Said anew when it changes: a file arrives, another tab is done. */}
        <div role="status" className="flex flex-col gap-1 text-sm text-ink empty:hidden">
          {waitingFor(leaving).map((line) => (
            <p key={line}>{line}</p>
          ))}
        </div>
      </div>
    </Dialog>
  );
}

const offersNow = () => board.offers();
const leavingNow = () => board.leaving();

/**
 * Unsent text, on screen until the person closes it. It stands above whatever screen is shown, since
 * the page it was typed on may not be there any more, and stays there while that screen scrolls. It
 * takes room of its own and covers nothing: what the page says about itself is still to be read. It
 * does not take the focus, which may be in the text somebody is typing. A screen reader is told that
 * it is there.
 */
export function Notices() {
  const offers = useSyncExternalStore(board.subscribe, offersNow);
  return (
    <>
      <VisuallyHidden>
        <span role="status">
          {offers.length > 0 && `${nameOf(offers)} is shown above the page, ready to copy.`}
        </span>
      </VisuallyHidden>
      {offers.length > 0 && (
        <div
          role="region"
          aria-label={nameOf(offers)}
          className="sticky top-0 z-10 flex max-h-[70dvh] flex-col gap-2 overflow-y-auto bg-canvas px-gutter py-3"
        >
          {offers.map((offer) => (
            <Offer key={offer.id} offer={offer} />
          ))}
        </div>
      )}
    </>
  );
}

/** The question before what is unsaved goes from the browser. It is asked over any screen. */
export function Questions() {
  const leaving = useSyncExternalStore(board.subscribe, leavingNow);
  return leaving === null ? null : <LeavingDialog leaving={leaving} />;
}
