import { ContextMenu as BaseContextMenu } from "@base-ui/react/context-menu";
import type { ReactNode } from "react";

import { cx } from "./cx";
import { menuPopup } from "./Menu";
import { overlayLayer } from "./recipes";

export interface ContextMenuProps {
  /** The menu's items: the same `MenuItem`, `MenuSub` and so on that `Menu` takes. */
  menu: ReactNode;
  /** The area that opens the menu on right click, on Shift+F10 and on a long press. */
  children: ReactNode;
  onOpenChange?: (open: boolean) => void;
  /**
   * `false` when the owner gives focus to something itself as the menu closes. Otherwise the menu
   * gives it back, once it is gone, to what had it before.
   */
  returnFocus?: boolean;
  className?: string;
}

/**
 * A menu at the pointer. Everything in it must also be reachable another way, such as a "more"
 * button on the row, because a context menu is hard to discover.
 */
export function ContextMenu({
  menu,
  children,
  onOpenChange,
  returnFocus = true,
  className,
}: ContextMenuProps) {
  return (
    <BaseContextMenu.Root onOpenChange={(next) => onOpenChange?.(next)}>
      <BaseContextMenu.Trigger className={className}>{children}</BaseContextMenu.Trigger>
      <BaseContextMenu.Portal>
        <BaseContextMenu.Positioner className={cx(overlayLayer, "outline-none")}>
          <BaseContextMenu.Popup finalFocus={returnFocus} className={menuPopup}>
            {menu}
          </BaseContextMenu.Popup>
        </BaseContextMenu.Positioner>
      </BaseContextMenu.Portal>
    </BaseContextMenu.Root>
  );
}
