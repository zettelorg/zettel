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

import { focusStill } from "@/lib/focus";
import { focusText } from "../../focusText";
import { floating, useFloating, type Where } from "../floating";
import { useCanEdit } from "../useCanEdit";
import { Agreeing } from "./Agreeing";
import { Choose } from "./Choose";
import type { HelpDesk, HelpPlace, HelpPress } from "./desk";
import { aboutIn } from "./drawing";
import { type About, aboutOf, placeNow } from "./followed";
import { type Asked, Outcome } from "./Outcome";
import type { Running, TextHelp, Wish } from "./talk";

const nothingYet = (wish: Wish): Asked => ({ wish, now: { is: "writing", blocks: [] } });

/** Asks, tells what comes, and gives up whatever is on its way when the card goes. */
function useAsking(help: TextHelp, about: About, chosen: Wish | null) {
  const [asked, setAsked] = useState<Asked | null>(chosen && nothingYet(chosen));
  const running = useRef<Running | null>(null);
  useEffect(() => () => running.current?.leave(), []);
  const ask = (wish: Wish): Promise<void> => {
    running.current?.leave();
    setAsked(nothingYet(wish));
    const text = about.is === "marked" ? { blocks: about.blocks } : { before: about.before };
    const taken = new Promise<void>((resolve, reject) => {
      running.current = help.ask(wish, text, (now) => {
        setAsked({ wish, now });
        // The first thing that is heard: the server has begun it, or says why not.
        if (now.is === "ended" && now.blocks.length === 0) reject(new Error(now.why));
        else resolve();
      });
    });
    // Why there is none stands in the card.
    taken.catch(() => undefined);
    return taken;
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

interface WorkProps {
  editor: Editor;
  desk: HelpDesk;
  place: HelpPlace;
  about: About;
  onClose: () => void;
}

function Work({ editor, desk, place, about, onClose }: WorkProps) {
  // The menu has asked for it already, by the press that opened this.
  const [chosen] = useState<Wish | null>(
    place.is === "below" && place.task !== null ? { task: place.task } : null,
  );
  const { asked, ask, stop, again } = useAsking(desk.help, about, chosen);
  const begin = useRef(ask);
  useEffect(() => {
    if (chosen !== null) void begin.current(chosen);
  }, [chosen]);
  if (asked === null) return <Choose about={about} ask={ask} />;
  return (
    <Outcome
      editor={editor}
      names={desk.names}
      about={about}
      asked={asked}
      onStop={stop}
      onAgain={() => void ask(asked.wish)}
      onOther={again}
      onClose={onClose}
    />
  );
}

/**
 * Keeps the card at the bottom of what can be seen. On some phones the keyboard lies over the window, and what is at the
 * bottom of that is behind it.
 */
function keepAtBottom(element: HTMLElement): () => void {
  const seen = window.visualViewport;
  Object.assign(element.style, { top: "", left: "", visibility: "" });
  if (!seen) return () => undefined;
  const put = () => {
    const covered = Math.max(0, window.innerHeight - seen.offsetTop - seen.height);
    element.style.setProperty("--hp-covered", `${covered}px`);
  };
  put();
  seen.addEventListener("resize", put);
  seen.addEventListener("scroll", put);
  return () => {
    seen.removeEventListener("resize", put);
    seen.removeEventListener("scroll", put);
  };
}

export interface HelpCardProps {
  editor: Editor;
  desk: HelpDesk;
  press: HelpPress;
}

/**
 * Help with the text, beside it: what is to be done, the suggestion while it is written, and what
 * becomes of it. It belongs to the letters that were marked, wherever others move them meanwhile, and
 * it goes when the page may not be changed any more.
 */
export function HelpCard({ editor, desk, press }: HelpCardProps) {
  const { place } = press;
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
    // What draws the card can take a while to come, and somebody may be typing by then.
    if (editor.state.doc === press.page) focusStill(element);
    return () => {
      if (element?.contains(document.activeElement) && !editor.isDestroyed) focusText(editor);
    };
  }, [editor, press]);
  // From the page nothing else leads here without a mouse.
  useEffect(() => {
    const { enter } = desk;
    const go = () => {
      const first = card.current?.querySelector<HTMLElement>(
        ".hp-text, textarea, .hp-choices button",
      );
      focusStill(first ?? card.current);
    };
    enter.set(go);
    return () => {
      if (enter.get() === go) enter.set(null);
    };
  }, [desk]);
  // Without its text it stays with the caret, which is where that text was.
  const where = useCallback<Where>(
    (state) =>
      (about && placeNow(state, about)) ?? { from: state.selection.from, to: state.selection.to },
    [about],
  );
  const float = useFloating(editor, where, "below", { stays: true });
  const attach = useCallback(
    (element: HTMLDivElement | null) => {
      card.current = element;
      const pressed = (event: KeyboardEvent) => {
        if (event.key !== "Escape") return;
        event.stopPropagation();
        close();
      };
      element?.addEventListener("keydown", pressed);
      const release = element && isNarrow ? keepAtBottom(element) : float(element);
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
