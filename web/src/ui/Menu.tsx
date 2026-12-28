import { Menu as BaseMenu } from "@base-ui/react/menu";
import { Check, ChevronRight } from "lucide-react";
import type { LucideIcon } from "lucide-react";
import type { ReactElement, ReactNode } from "react";

import { cx } from "./cx";
import { Icon } from "./Icon";
import { rootOpenProps, type OpenState } from "./open";
import {
  menuLabel,
  menuRow,
  menuSeparator,
  overlayLayer,
  popupMotion,
  popupSurface,
  type PopupAlign,
  type PopupSide,
} from "./recipes";

export const menuPopup = cx(
  popupSurface,
  popupMotion,
  // Never wider than the room beside the anchor: a long title is cut with an ellipsis.
  "max-h-(--available-height) max-w-[min(24rem,var(--available-width))] min-w-44 overflow-y-auto p-1",
);

export type MenuProps = OpenState & {
  /** The element that opens the menu, usually a `Button` or an `IconButton`. */
  trigger: ReactElement;
  /** `MenuItem`, `MenuSub`, `MenuGroup`, `MenuSeparator`, `MenuCheckboxItem`. */
  children: ReactNode;
  side?: PopupSide;
  align?: PopupAlign;
};

/**
 * A list of actions behind a button. Arrow keys move, typing a letter jumps to an item, Enter
 * runs it, and Escape closes the menu and returns focus to the trigger.
 */
export function Menu({
  trigger,
  children,
  side = "bottom",
  align = "start",
  open,
  defaultOpen,
  onOpenChange,
}: MenuProps) {
  return (
    <BaseMenu.Root {...rootOpenProps({ open, defaultOpen, onOpenChange })}>
      <BaseMenu.Trigger render={trigger} />
      <BaseMenu.Portal>
        <BaseMenu.Positioner
          side={side}
          align={align}
          sideOffset={4}
          className={cx(overlayLayer, "outline-none")}
        >
          <BaseMenu.Popup className={menuPopup}>{children}</BaseMenu.Popup>
        </BaseMenu.Positioner>
      </BaseMenu.Portal>
    </BaseMenu.Root>
  );
}

export type MenuItemTone = "default" | "danger";

export interface MenuItemProps extends Omit<BaseMenu.Item.Props, "className"> {
  icon?: LucideIcon;
  /**
   * The key combination, as shown: "Ctrl D". It is decoration for the eye; where the shortcut
   * really works, also pass `aria-keyshortcuts` ("Control+D").
   */
  shortcut?: string;
  tone?: MenuItemTone;
  className?: string | undefined;
}

interface RowContentProps {
  icon?: LucideIcon | undefined;
  shortcut?: string | undefined;
  children: ReactNode;
}

function RowContent({ icon, shortcut, children }: RowContentProps) {
  return (
    <>
      {icon && <Icon icon={icon} className="text-ink-muted in-data-[tone=danger]:text-danger" />}
      <span className="min-w-0 flex-1 truncate">{children}</span>
      {shortcut !== undefined && (
        <span aria-hidden="true" className="pl-4 font-mono text-2xs text-ink-muted">
          {shortcut}
        </span>
      )}
    </>
  );
}

export function MenuItem({
  icon,
  shortcut,
  tone = "default",
  className,
  children,
  ...props
}: MenuItemProps) {
  return (
    <BaseMenu.Item
      {...props}
      data-tone={tone}
      className={cx(menuRow, tone === "danger" && "text-danger", className)}
    >
      <RowContent icon={icon} shortcut={shortcut}>
        {children}
      </RowContent>
    </BaseMenu.Item>
  );
}

export interface MenuCheckboxItemProps extends Omit<BaseMenu.CheckboxItem.Props, "className"> {
  shortcut?: string;
  className?: string | undefined;
}

/** An item that toggles a setting and keeps the menu open. */
export function MenuCheckboxItem({
  shortcut,
  className,
  children,
  ...props
}: MenuCheckboxItemProps) {
  return (
    <BaseMenu.CheckboxItem {...props} className={cx(menuRow, className)}>
      <span className="grid size-4 shrink-0 place-items-center text-accent-text">
        <BaseMenu.CheckboxItemIndicator>
          <Icon icon={Check} size="sm" />
        </BaseMenu.CheckboxItemIndicator>
      </span>
      <RowContent shortcut={shortcut}>{children}</RowContent>
    </BaseMenu.CheckboxItem>
  );
}

export interface MenuSubProps {
  /** The text of the item that opens the submenu. */
  label: ReactNode;
  icon?: LucideIcon;
  disabled?: boolean;
  /** The submenu's items. */
  children: ReactNode;
}

/** An item that opens a nested menu, on hover, on Enter and on the right arrow key. */
export function MenuSub({ label, icon, disabled = false, children }: MenuSubProps) {
  return (
    <BaseMenu.SubmenuRoot disabled={disabled}>
      <BaseMenu.SubmenuTrigger className={cx(menuRow, "data-popup-open:bg-hover")}>
        <RowContent icon={icon}>{label}</RowContent>
        <Icon icon={ChevronRight} size="sm" className="text-ink-muted" />
      </BaseMenu.SubmenuTrigger>
      <BaseMenu.Portal>
        <BaseMenu.Positioner
          sideOffset={-2}
          alignOffset={-5}
          className={cx(overlayLayer, "outline-none")}
        >
          <BaseMenu.Popup className={menuPopup}>{children}</BaseMenu.Popup>
        </BaseMenu.Positioner>
      </BaseMenu.Portal>
    </BaseMenu.SubmenuRoot>
  );
}

export function MenuGroup({ label, children }: { label: string; children: ReactNode }) {
  return (
    <BaseMenu.Group>
      <BaseMenu.GroupLabel className={menuLabel}>{label}</BaseMenu.GroupLabel>
      {children}
    </BaseMenu.Group>
  );
}

/**
 * Words in a menu that are no choice, such as who last changed what the menu is about. The arrow
 * keys pass them by, so they never hold the only copy of something.
 */
export function MenuNote({ children }: { children: ReactNode }) {
  return (
    <BaseMenu.Group>
      <BaseMenu.GroupLabel className="px-2 pt-1 pb-1.5 text-xs text-ink-muted">
        {children}
      </BaseMenu.GroupLabel>
    </BaseMenu.Group>
  );
}

export function MenuSeparator() {
  return <BaseMenu.Separator className={menuSeparator} />;
}
