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
import { AvatarGroup, type AvatarTone, Button, cx, Icon, VisuallyHidden } from "@/ui";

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

type Tone = "quiet" | "warn" | "danger";

interface Words {
  /** All of it, for the tooltip and for a screen reader. */
  full: string;
  /** What fits next to the name of the page on a narrow screen: `null` for the sign alone. */
  short: string | null;
  icon: LucideIcon;
  tone: Tone;
}

const NOT_SAVED = "Not saved yet";

const unsaved = {
  offline: `${NOT_SAVED}: no connection`,
  storage: `${NOT_SAVED}: the server cannot store changes`,
  slow: NOT_SAVED,
} as const satisfies Record<Extract<SaveState, { is: "unsaved" }>["why"], string>;

/** What the page says about its changes, or `null` when it has nothing to say. */
export function saveWords(state: SaveState): Words | null {
  switch (state.is) {
    case "opening":
      return null;
    case "saved":
      return { full: "Saved", short: null, icon: Check, tone: "quiet" };
    case "saving":
      return { full: "Saving…", short: null, icon: LoaderCircle, tone: "quiet" };
    case "signed_out":
      return { full: "You are signed out", short: null, icon: LogOut, tone: "warn" };
    case "unsaved":
      return { full: unsaved[state.why], short: NOT_SAVED, icon: CloudOff, tone: "warn" };
    case "stopped":
      // A page that has stopped with everything stored says why in its own place, above the text.
      if (state.unsent === null) return null;
      return {
        full: "These edits were not saved",
        short: "Not saved",
        icon: TriangleAlert,
        tone: "danger",
      };
  }
}

const tones: Record<Tone, string> = {
  quiet: "text-ink-faint",
  warn: "text-warn",
  danger: "text-danger",
};

/**
 * What a screen reader is told. Not every "Saving…" and "Saved", which come with every word that is
 * typed: only that something is not saved, and that it is saved again after that.
 */
function useSpoken(words: Words | null): string {
  const [spoken, setSpoken] = useState("");
  const trouble = words !== null && words.tone !== "quiet" ? words.full : null;
  const isSaved = words?.full === "Saved";
  useEffect(() => {
    // A moment later, so that the place it is said in is there before the words are.
    const timer = setTimeout(() => {
      setSpoken((was) => trouble ?? (isSaved && was !== "" ? "Saved" : was));
    }, 0);
    return () => clearTimeout(timer);
  }, [trouble, isSaved]);
  return spoken;
}

/**
 * Whether what was typed is saved, in the top bar, where it is seen from anywhere on a long page.
 * It says "Saved" only once the server has confirmed every change.
 */
export function SaveIndicator({ page }: { page: PageId }) {
  const state = useSaveState(page);
  const words = saveWords(state);
  const spoken = useSpoken(words);
  return (
    <>
      <VisuallyHidden>
        <span role="status">{spoken}</span>
      </VisuallyHidden>
      {words !== null && (
        <span
          data-save-state={words.tone}
          title={words.full}
          className={cx(
            "flex min-w-0 shrink items-center gap-1 px-1 text-xs whitespace-nowrap",
            tones[words.tone],
          )}
        >
          <Icon icon={words.icon} size="sm" className="shrink-0" />
          {words.short !== null && <span className="truncate shell:hidden">{words.short}</span>}
          <span className="hidden truncate shell:inline">{words.full}</span>
        </span>
      )}
      {/* The way back in, where the page says that it is needed. */}
      {state.is === "signed_out" && (
        <Button size="sm" className="shrink-0" onClick={sessionEnded}>
          Sign in
        </Button>
      )}
    </>
  );
}
