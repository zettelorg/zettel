import { createContext, use, useEffect, type ReactNode } from "react";
import { createPortal } from "react-dom";

/** Where the shell draws a panel, and how a screen asks for the room. */
export interface PanelPlace {
  /** The room of the panel in the page, or `null` while the shell has none. */
  target: HTMLElement | null;
  /** Asks for the room under this name, and gives back how to give it up. */
  show: (label: string, width: PanelWidth) => () => void;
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
  children: ReactNode;
}

/**
 * Draws its children in the panel of the shell, beside the screen on a wide window and as a sheet
 * under it on a narrow one, for as long as it is rendered: the shell has no panel without one.
 *
 *     {open && <PanelSlot label="Comments"><Threads /></PanelSlot>}
 *
 * State belongs in the component that renders the slot. One screen shows one panel at a time.
 * Outside the shell nothing is drawn.
 */
export function PanelSlot({ label, width = "usual", children }: PanelSlotProps) {
  const place = use(Place);
  const show = place?.show;
  useEffect(() => show?.(label, width), [show, label, width]);
  const target = place?.target ?? null;
  return target === null ? null : createPortal(children, target);
}
