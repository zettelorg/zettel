import { createContext, use, type ReactNode } from "react";
import { createPortal } from "react-dom";

/** The places of the sidebar a screen can fill: the row of "New page", and the pages below it. */
export type SidebarPlace = "actions" | "tree";

/** Where each place is in the page right now, or `null` while the sidebar is not drawn. */
export type SidebarTargets = Readonly<Record<SidebarPlace, HTMLElement | null>>;

const Targets = createContext<SidebarTargets>({ actions: null, tree: null });

/** The shell says where the places are. */
export const SidebarSlotTargets = Targets;

export interface SidebarSlotProps {
  place: SidebarPlace;
  children: ReactNode;
}

/**
 * Draws its children in the sidebar of the shell, from wherever it is rendered itself:
 *
 *     <SidebarSlot place="tree"><PageTree /></SidebarSlot>
 *
 * State belongs in the component that renders the slot, which stays. The sidebar does not: on a
 * narrow screen it is a drawer that exists only while it is open, and the children with it.
 * Outside the shell, and in a sidebar without the place, nothing is drawn.
 */
export function SidebarSlot({ place, children }: SidebarSlotProps) {
  const target = use(Targets)[place];
  return target === null ? null : createPortal(children, target);
}
