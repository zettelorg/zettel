import { useEffect, useId, useState, type KeyboardEvent, type RefObject } from "react";

import { useControllable } from "@/lib/useControllable";

import { offerKey, offersFor, type Offer, type Offering } from "./offers";

export interface PickerOptions extends Omit<Offering, "typed"> {
  /** What the field holds, for an owner that keeps it. Without it the field does by itself. */
  typed?: string | undefined;
  onTyped?: ((typed: string) => void) | undefined;
  onPick: (offer: Offer) => void;
  /**
   * Backspace was pressed once in the empty field. Not while the key is held down: clearing what
   * was typed with it must not go on into the tags.
   */
  onBackspace?: (() => void) | undefined;
  /** Anything else was done in the field: another key, a letter, or the focus left. */
  onElse?: (() => void) | undefined;
}

/** Which end of the field the list hangs from: the one with room for it. */
type Side = "start" | "end";

/** The width the list is drawn with, in px, for deciding where it has room. */
const LIST_WIDTH = 256;

/** Where the list has room: it hangs from the start of the field unless it would leave the window. */
function sideWithRoom(field: HTMLElement | null): Side {
  if (field === null) return "start";
  const { left, right } = field.getBoundingClientRect();
  const isRtl = getComputedStyle(field).direction === "rtl";
  const room = isRtl ? right : document.documentElement.clientWidth - left;
  return room < LIST_WIDTH && room > 0 ? "end" : "start";
}

/** The place after `active` in the direction of `by`, around the ends. Nothing in an empty list. */
function moved(active: number | null, by: 1 | -1, count: number): number | null {
  if (count === 0) return null;
  if (active === null) return by === 1 ? 0 : count - 1;
  return (active + by + count) % count;
}

/**
 * The place of the offer that is marked. The mark is kept by what it is on, not by its place: the
 * list changes by itself when somebody else makes a tag, and Enter must take what was marked.
 * Without a mark, or when the marked one is gone, it is the first, once something is typed.
 */
function activeIn(offers: readonly Offer[], marked: string | null, typed: string): number | null {
  const at = marked === null ? -1 : offers.findIndex((offer) => offerKey(offer) === marked);
  if (at >= 0) return at;
  return typed.trim() === "" || offers.length === 0 ? null : 0;
}

/**
 * What the field of a tag picker does: what it offers for what was typed, which offer the arrow
 * keys are on, and when one is chosen. The focus never leaves the field, so that one tag can be
 * typed after another: Enter takes the offer and empties the field.
 */
export function usePicker(
  { onPick, onBackspace, onElse, typed: held, onTyped, ...offering }: PickerOptions,
  frame: RefObject<HTMLElement | null>,
) {
  const listId = useId();
  const [typed, setTyped] = useControllable(held, "", onTyped);
  const [open, setOpen] = useState(false);
  const [side, setSide] = useState<Side>("start");
  // What the arrows are on, or `null` while they have not been used.
  const [marked, setMarked] = useState<string | null>(null);
  const { offers, note } = offersFor({ ...offering, typed });
  const isOpen = open && (offers.length > 0 || note !== null);
  const active = activeIn(offers, marked, typed);

  // A window that changes its width while the list is open moves the field under it.
  useEffect(() => {
    if (!isOpen) return undefined;
    const measure = () => setSide(sideWithRoom(frame.current));
    window.addEventListener("resize", measure);
    return () => window.removeEventListener("resize", measure);
  }, [isOpen, frame]);

  /** Opens the list where it has room, measured now: the field moves as tags are added. */
  const show = () => {
    setSide(sideWithRoom(frame.current));
    setOpen(true);
  };
  const type = (text: string) => {
    setTyped(text);
    setMarked(null);
    show();
    onElse?.();
  };
  /** Marks the offer at a place, if there is one. */
  const mark = (at: number | null) => {
    const offer = at === null ? undefined : offers[at];
    setMarked(offer === undefined ? null : offerKey(offer));
  };
  const pick = (offer: Offer) => {
    // The field is free first: whoever takes the offer may have another name for it.
    type("");
    onPick(offer);
  };
  const close = () => {
    setOpen(false);
    setMarked(null);
  };

  const keys: Partial<Record<string, (event: KeyboardEvent) => void>> = {
    ArrowDown: (event) => {
      event.preventDefault();
      show();
      mark(moved(isOpen ? active : null, 1, offers.length));
    },
    ArrowUp: (event) => {
      event.preventDefault();
      show();
      mark(moved(isOpen ? active : null, -1, offers.length));
    },
    Enter: (event) => {
      const offer = isOpen && active !== null ? offers[active] : undefined;
      if (offer === undefined) return;
      event.preventDefault();
      pick(offer);
    },
    Escape: (event) => {
      if (!isOpen && typed === "") return;
      // The list closes, and what was typed goes with it. A dialog around the field stays.
      event.stopPropagation();
      setTyped("");
      close();
    },
    Backspace: (event) => {
      if (typed === "" && !event.repeat) onBackspace?.();
    },
  };

  return {
    listId,
    typed,
    offers,
    note,
    active,
    side,
    isOpen,
    optionId: (at: number) => `${listId}-${at}`,
    type,
    pick,
    close,
    open: show,
    point: mark,
    /** The focus has left the field. */
    leave: () => {
      close();
      onElse?.();
    },
    onKeyDown: (event: KeyboardEvent) => {
      // While a word is being composed, its keys belong to the input method.
      if (event.nativeEvent.isComposing) return;
      if (event.key !== "Backspace") onElse?.();
      keys[event.key]?.(event);
    },
  };
}
