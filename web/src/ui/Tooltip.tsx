import { Tooltip as BaseTooltip } from "@base-ui/react/tooltip";
import { cloneElement, type ReactElement, type ReactNode } from "react";

import { overlayLayer, type PopupAlign, type PopupSide } from "./recipes";

/** A plain element, or one that has a `trigger` of its own and is opened by it. */
interface TargetProps {
  trigger?: ReactElement<TargetProps>;
}

type TriggerProps = Omit<BaseTooltip.Trigger.Props, "render" | "children" | "content">;

export interface TooltipProps extends TriggerProps {
  /** A few words. A tooltip never holds the only copy of something the user needs. */
  content: ReactNode;
  /** A key combination shown after the text: "Ctrl K". */
  shortcut?: string;
  /**
   * The element the tooltip describes. It must be focusable, so keyboard users get it too. It may
   * also be something with a `trigger` of its own (a `Menu`, a `Dialog`, a `Popover`): the tooltip
   * then goes on that trigger.
   */
  children: ReactElement<TargetProps>;
  side?: PopupSide;
  align?: PopupAlign;
  defaultOpen?: boolean;
}

/**
 * A label shown on hover and on keyboard focus. Escape hides it.
 *
 * It can be the trigger of something else: `<Menu trigger={<Tooltip content="More"><IconButton
 * … /></Tooltip>} />` works, because every other prop and the ref pass through to the child. So
 * do `DialogClose` and `PopoverClose`, in either order. Around the menu instead of around its
 * trigger it works too, and means the same. Around a dialog that has no trigger there is
 * nothing to point at, and no tooltip.
 *
 * A disabled button gets no hover or focus, so its tooltip never shows. To say why a control is
 * unavailable, give the button `focusableWhenDisabled`.
 */
export function Tooltip({
  content,
  shortcut,
  children,
  side = "bottom",
  align = "center",
  defaultOpen = false,
  ...trigger
}: TooltipProps) {
  // A menu or a dialog is not an element to point at; its trigger is.
  const opener = children.props.trigger;
  if (opener !== undefined) {
    const described = (
      <Tooltip
        {...trigger}
        content={content}
        side={side}
        align={align}
        defaultOpen={defaultOpen}
        {...(shortcut !== undefined && { shortcut })}
      >
        {opener}
      </Tooltip>
    );
    return cloneElement(children, { trigger: described });
  }
  return (
    <BaseTooltip.Root defaultOpen={defaultOpen}>
      <BaseTooltip.Trigger {...trigger} render={children} />
      <BaseTooltip.Portal>
        <BaseTooltip.Positioner side={side} align={align} sideOffset={6} className={overlayLayer}>
          <BaseTooltip.Popup className="flex max-w-[min(20rem,var(--available-width))] origin-(--transform-origin) items-baseline gap-2 rounded-sm bg-ink px-2 py-1 text-xs font-medium text-pretty text-canvas shadow-md transition-[opacity,scale] duration-(--dur-fast) data-starting-style:scale-[0.96] data-starting-style:opacity-0 data-ending-style:opacity-0">
            <span className="min-w-0 wrap-anywhere">{content}</span>
            {shortcut !== undefined && (
              <span className="shrink-0 font-mono text-2xs opacity-70">{shortcut}</span>
            )}
          </BaseTooltip.Popup>
        </BaseTooltip.Positioner>
      </BaseTooltip.Portal>
    </BaseTooltip.Root>
  );
}

/** Shares one hover delay between the tooltips under it: once one is open, the next is instant. */
export function TooltipProvider({ children }: { children: ReactNode }) {
  return (
    <BaseTooltip.Provider delay={500} closeDelay={0} timeout={400}>
      {children}
    </BaseTooltip.Provider>
  );
}
