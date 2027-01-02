import { createContext, use, useEffect, useId, useRef, type ReactNode } from "react";
import { createPortal } from "react-dom";

/** Where the shell draws a panel, and how a screen asks for the room. */
export interface PanelPlace {
  /** The room of the panel in the page, or `null` while the shell has none. */
  target: HTMLElement | null;
  /** Who has the room: the one that asked for it last. */
  shown: string | null;
  /** Asks for the room under this name, and gives back how to give it up. */
  show: (id: string, label: string, width: PanelWidth) => () => void;
}

/** `wide` is for a whole page beside the screen, and `usual` for a list of short things. */
export type PanelWidth = "usual" | "wide";

const Place = createContext<PanelPlace | null>(null);

/** The shell says where its panel is. */
export const PanelSlotPlace = Place;

export interface PanelSlotProps {
  /** What the panel is called as a part of the page: "Comments". */
  label: string;
  width?: PanelWidth;
  /**
   * Another value each time that somebody asks for what is in it. It can be there already and covered by something that came
   * later, and then the press has to bring it to the front.
   */
  asked?: unknown;
  /** Something else has asked for the room since, and is shown there. */
  onCovered?: () => void;
  children: ReactNode;
}

/**
 * Draws its children in the panel of the shell, beside the screen on a wide window and as a sheet
 * under it on a narrow one, for as long as it is rendered: the shell has no panel without one.
 *
 *     {open && <PanelSlot label="Comments"><Threads /></PanelSlot>}
 *
 * State belongs in the component that renders the slot. There is room for one panel: of several the
 * one that came last is drawn, and the one before it again when that is gone. Outside the shell
 * nothing is drawn.
 */
export function PanelSlot({ label, width = "usual", asked, onCovered, children }: PanelSlotProps) {
  const id = useId();
  const place = use(Place);
  const show = place?.show;
  useEffect(() => show?.(id, label, width), [show, id, label, width, asked]);
  const isShown = place?.shown === id;
  const wasShown = useRef(false);
  useEffect(() => {
    if (wasShown.current && !isShown && place?.shown != null) onCovered?.();
    wasShown.current = isShown;
  }, [isShown, place?.shown, onCovered]);
  const target = isShown ? place.target : null;
  return target === null ? null : createPortal(children, target);
}
