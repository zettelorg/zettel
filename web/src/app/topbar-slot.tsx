import { createContext, use, type ReactNode } from "react";
import { createPortal } from "react-dom";

const Target = createContext<HTMLElement | null>(null);

/** The shell says where its top bar takes a screen's content. */
export const TopbarSlotTarget = Target;

/**
 * Draws its children in the top bar of the shell, before the account menu: breadcrumbs, and the
 * actions of the screen. They are laid out in a row; give the part that may shrink `min-w-0
 * flex-1`. Outside the shell nothing is drawn.
 */
export function TopbarSlot({ children }: { children: ReactNode }) {
  const target = use(Target);
  return target === null ? null : createPortal(children, target);
}
