import {
  Check,
  CloudOff,
  LoaderCircle,
  LogOut,
  TriangleAlert,
  type LucideIcon,
} from "lucide-react";
import { useEffect, useState } from "react";

import type { PageId, PresentPerson } from "@/api/types";
import { sessionEnded, useMe } from "@/app/session";
import { type SaveState, usePresence, useSaveState } from "@/editor";
import { NARROW_QUERY, useMediaQuery } from "@/lib/useMediaQuery";
import { AvatarGroup, type AvatarTone, Button, cx, Icon, Popover, VisuallyHidden } from "@/ui";

/** The tone of an avatar for each of the eight colours the server gives the people on a page. */
const TONES: readonly AvatarTone[] = [
  "cursor-1",
  "cursor-2",
  "cursor-3",
  "cursor-4",
  "cursor-5",
  "cursor-6",
  "cursor-7",
  "cursor-8",
];

const toneOf = ({ color }: PresentPerson): AvatarTone => TONES[color - 1] ?? "neutral";

/**
 * Who else has the page open, in the colours of their carets. Nothing while nobody has. Where the
 * top bar is short, one of them and how many more: the name of the page and its buttons need the room.
 */
export function PagePresence({ page }: { page: PageId }) {
  const me = useMe().user_id;
  const narrow = useMediaQuery(NARROW_QUERY);
  // Another tab of one's own is not somebody else.
  const others = usePresence(page).filter(({ user_id: id }) => id !== me);
  if (others.length === 0) return null;
  return (
    <AvatarGroup
      label="Also on this page"
      max={narrow ? 1 : 3}
      people={others.map((person) => ({ name: person.name, tone: toneOf(person) }))}
      className="shrink-0"
    />
  );
}

/** `note`: as faint as `quiet`, and said aloud once, since it is news. */
type Tone = "quiet" | "note" | "warn" | "danger";

interface Words {
  /** All of it, for the tooltip and for a screen reader. */
  full: string;
  icon: LucideIcon;
  tone: Tone;
}

const NOT_SAVED = "Not saved yet";

const NO_ROOM = "too many pages open";

const unsaved = {
  offline: `${NOT_SAVED}: no connection`,
  room: `${NOT_SAVED}: ${NO_ROOM}`,
  storage: `${NOT_SAVED}: the server cannot store changes`,
  slow: NOT_SAVED,
} as const satisfies Record<Extract<SaveState, { is: "unsaved" }>["why"], string>;

/**
 * Nothing of the person's is at risk. Without a connection they only need to know why the page
 * stands still. Without room they have something to do, which the page says above its text.
 */
const cutOff = {
  offline: {
    full: "No connection: you may not see what others write",
    icon: CloudOff,
    tone: "note",
  },
  room: { full: "Waiting: too many pages open", icon: CloudOff, tone: "warn" },
} as const satisfies Record<Extract<SaveState, { is: "cut_off" }>["why"], Words>;

const NOT_READ = "This page cannot be read";

/**
 * A page that has stopped says why in its own place, above the text. The bar says what became of the
 * person's changes, and nothing when all of them are stored. A page that cannot be read says so here
 * too: what is on screen is all that this tab has of it, and "not saved" is said only of what is.
 */
function stoppedWords({ why, unsent }: Extract<SaveState, { is: "stopped" }>): Words | null {
  const isRead = why !== "unreadable";
  if (unsent === null) return isRead ? null : { full: NOT_READ, icon: TriangleAlert, tone: "warn" };
  const full = isRead
    ? "These edits were not saved"
    : `${NOT_READ}, and your last edits were not saved`;
  return { full, icon: TriangleAlert, tone: "danger" };
}

/**
 * What the page says about its changes, or `null` when it has nothing to say. Whoever may only read
 * it has no changes, so nothing of theirs is "Saved". Everything else is still said: they may have
 * typed something before they lost the right to.
 */
export function saveWords(state: SaveState, writes: boolean): Words | null {
  switch (state.is) {
    case "opening":
      return null;
    case "saved":
      return writes ? { full: "Saved", icon: Check, tone: "quiet" } : null;
    case "saving":
      return { full: "Saving…", icon: LoaderCircle, tone: "quiet" };
    case "cut_off":
      return cutOff[state.why];
    case "signed_out":
      return { full: "You are signed out", icon: LogOut, tone: "warn" };
    case "unsaved":
      return { full: unsaved[state.why], icon: CloudOff, tone: "warn" };
    case "stopped":
      return stoppedWords(state);
  }
}

const tones: Record<Tone, string> = {
  quiet: "text-ink-faint",
  note: "text-ink-faint",
  warn: "text-warn",
  danger: "text-danger",
};

/**
 * What a screen reader is told. Not every "Saving…" and "Saved", which come with every word that is
 * typed: only that something is not saved, and that it is saved again after that.
 */
function useSpoken(words: Words | null, isSaved: boolean): string {
  const [spoken, setSpoken] = useState("");
  const trouble = words !== null && words.tone !== "quiet" ? words.full : null;
  // To whoever has nothing to save, that the trouble is over is nothing to say.
  const saved = isSaved ? (words?.full ?? "") : null;
  useEffect(() => {
    // A moment later, so that the place it is said in is there before the words are.
    const timer = setTimeout(() => {
      setSpoken((was) => trouble ?? (saved !== null && was !== "" ? saved : was));
    }, 0);
    return () => clearTimeout(timer);
  }, [trouble, saved]);
  return spoken;
}

/**
 * Whether what was typed is saved, in the top bar, where it is seen from anywhere on a long page.
 * It says "Saved" only once the server has confirmed every change, and only to whoever `writes`.
 */
export function SaveIndicator({ page, writes }: { page: PageId; writes: boolean }) {
  const state = useSaveState(page);
  const words = saveWords(state, writes);
  const spoken = useSpoken(words, state.is === "saved");
  const narrow = useMediaQuery(NARROW_QUERY);
  return (
    <>
      <VisuallyHidden>
        <span role="status">{spoken}</span>
      </VisuallyHidden>
      {words !== null && (narrow ? <Sign words={words} /> : <Sentence words={words} />)}
      {/* The way back in, where the page says that it is needed. */}
      {state.is === "signed_out" && (
        <Button size="sm" className="shrink-0" onClick={sessionEnded}>
          Sign in
        </Button>
      )}
    </>
  );
}

const mark = "flex shrink-0 items-center gap-1 px-1 text-xs whitespace-nowrap";

/** Where there is room: the sign and the words. */
function Sentence({ words }: { words: Words }) {
  return (
    <span data-save-state={words.tone} title={words.full} className={cx(mark, tones[words.tone])}>
      <Icon icon={words.icon} size="sm" />
      {words.full}
    </span>
  );
}

/**
 * On a phone, where the top bar has room for a sign and no more: while all is well the sign alone.
 * When something is not saved the sign is a button, and a tap on it says what is wrong.
 */
function Sign({ words }: { words: Words }) {
  if (words.tone === "quiet") {
    return (
      <span data-save-state={words.tone} title={words.full} className={cx(mark, tones.quiet)}>
        <Icon icon={words.icon} size="sm" label={words.full} />
      </span>
    );
  }
  return (
    <Popover
      aria-label="Whether this page is saved"
      align="end"
      trigger={
        <button
          type="button"
          data-save-state={words.tone}
          title={words.full}
          aria-label={words.full}
          className={cx(mark, "size-control justify-center rounded-sm", tones[words.tone])}
        >
          <Icon icon={words.icon} />
        </button>
      }
    >
      <p className="max-w-64 px-3 py-2 text-sm text-pretty text-ink">{words.full}</p>
    </Popover>
  );
}
