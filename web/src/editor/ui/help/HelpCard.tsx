import "./help.css";

import type { Editor } from "@tiptap/core";
import { X } from "lucide-react";
import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";

import { NARROW_QUERY, useMediaQuery } from "@/lib/useMediaQuery";
import { IconButton } from "@/ui";

import { floating, useFloating, type Where } from "../floating";
import { useCanEdit } from "../useCanEdit";
import { Agreeing } from "./Agreeing";
import { Choose } from "./Choose";
import type { HelpDesk, HelpPlace } from "./desk";
import { aboutIn } from "./drawing";
import { type About, aboutOf, placeNow } from "./followed";
import { type Asked, Outcome } from "./Outcome";
import type { Running, TextHelp, Wish } from "./talk";

/** Asks, tells what comes, and gives up whatever is on its way when the card goes. */
function useAsking(help: TextHelp, about: About) {
  const [asked, setAsked] = useState<Asked | null>(null);
  const running = useRef<Running | null>(null);
  useEffect(() => () => running.current?.leave(), []);
  const ask = (wish: Wish) => {
    running.current?.leave();
    setAsked({ wish, now: { is: "writing", blocks: [] } });
    const text = about.is === "marked" ? { blocks: about.blocks } : { before: about.before };
    running.current = help.ask(wish, text, (now) => setAsked({ wish, now }));
  };
  return {
    asked,
    ask,
    stop: () => running.current?.stop(),
    again: () => {
      running.current?.leave();
      setAsked(null);
    },
  };
}

function Work({
  editor,
  desk,
  place,
  about,
  onClose,
}: HelpCardProps & { about: About; onClose: () => void }) {
  const { asked, ask, stop, again } = useAsking(desk.help, about);
  const chosen = place.is === "below" ? place.task : null;
  // The menu has asked for it already, by the press that opened this.
  const begin = useRef(ask);
  useEffect(() => {
    if (chosen !== null) begin.current({ task: chosen });
  }, [chosen]);
  if (asked === null) return chosen === null && <Choose about={about} ask={ask} />;
  return (
    <Outcome
      editor={editor}
      about={about}
      asked={asked}
      onStop={stop}
      onAgain={() => ask(asked.wish)}
      onOther={again}
      onClose={onClose}
    />
  );
}

export interface HelpCardProps {
  editor: Editor;
  desk: HelpDesk;
  place: HelpPlace;
}

/**
 * Help with the text, beside it: what is to be done, the suggestion while it is written, and what
 * becomes of it. It belongs to the letters that were marked, wherever others move them meanwhile, and
 * it goes when the page may not be changed any more.
 */
export function HelpCard({ editor, desk, place }: HelpCardProps) {
  const [about] = useState(() => aboutOf(editor.state, place));
  const standing = useSyncExternalStore(desk.help.subscribe, desk.help.standing);
  const isNarrow = useMediaQuery(NARROW_QUERY);
  const mayEdit = useCanEdit(editor);
  const card = useRef<HTMLDivElement | null>(null);
  const close = useCallback(() => desk.open.set(null), [desk]);
  const isOver = about === null || standing.is === "off" || !mayEdit;
  useEffect(() => {
    if (isOver) close();
  }, [isOver, close]);
  useLayoutEffect(() => {
    aboutIn(editor).set(about);
    return () => aboutIn(editor).set(null);
  }, [editor, about]);
  // The keyboard goes back to the text, and is not lost with the card.
  useLayoutEffect(() => {
    const element = card.current;
    return () => {
      if (element?.contains(document.activeElement) && !editor.isDestroyed) editor.view.focus();
    };
  }, [editor]);
  // Without its text it stays with the caret, which is where that text was.
  const where = useCallback<Where>(
    (state) =>
      (about && placeNow(state, about)) ?? { from: state.selection.from, to: state.selection.to },
    [about],
  );
  const float = useFloating(editor, where);
  const attach = useCallback(
    (element: HTMLDivElement | null) => {
      card.current = element;
      const pressed = (event: KeyboardEvent) => {
        if (event.key !== "Escape") return;
        event.stopPropagation();
        close();
      };
      element?.addEventListener("keydown", pressed);
      const release = isNarrow ? undefined : float(element);
      return () => {
        element?.removeEventListener("keydown", pressed);
        release?.();
      };
    },
    [close, float, isNarrow],
  );
  if (isOver) return null;
  return (
    <div
      ref={attach}
      role="dialog"
      aria-label="Help with the text"
      tabIndex={-1}
      data-narrow={isNarrow ? "" : undefined}
      className={`${floating} hp-card`}
    >
      <div className="flex items-center justify-between gap-2">
        <h2 className="text-xs font-medium text-ink-muted">Help with the text</h2>
        <IconButton size="sm" icon={X} label="Close" onClick={close} />
      </div>
      {standing.is === "asks" ? (
        <Agreeing help={desk.help} />
      ) : (
        <Work editor={editor} desk={desk} place={place} about={about} onClose={close} />
      )}
    </div>
  );
}
