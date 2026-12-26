import { Tabs as BaseTabs } from "@base-ui/react/tabs";
import { createContext, use } from "react";

import { cx } from "./cx";

export type TabsVariant = "underline" | "pill";

const VariantContext = createContext<TabsVariant>("underline");

const lists: Record<TabsVariant, string> = {
  underline: "gap-1 border-b border-line",
  pill: "gap-0.5",
};

const tabs: Record<TabsVariant, string> = {
  underline:
    "-mb-px h-control-lg border-b-2 border-transparent px-2.5 text-sm hover:text-ink data-active:border-accent-text data-active:font-semibold data-active:text-ink",
  pill: "h-control-sm rounded-sm px-2 text-xs hover:bg-hover hover:text-ink data-active:bg-hover data-active:font-semibold data-active:text-ink",
};

type TabValue = NonNullable<BaseTabs.Root.Props["value"]>;
type TabChange = NonNullable<BaseTabs.Root.Props["onValueChange"]>;

/** Its owner holds the selected tab, and then must take the changes, or it holds its own. */
type TabsState =
  | { value: TabValue; onValueChange: TabChange; defaultValue?: undefined }
  | { value?: undefined; defaultValue?: TabValue; onValueChange?: TabChange };

export type TabsProps = Omit<
  BaseTabs.Root.Props,
  "className" | "value" | "defaultValue" | "onValueChange"
> &
  TabsState & {
    /** `underline` for the views of a page, `pill` for a small switch inside a panel. */
    variant?: TabsVariant;
    className?: string | undefined;
  };

/** `Tabs` > `TabList` > `Tab`, then one `TabPanel` per tab, matched by `value`. */
export function Tabs({ variant = "underline", className, ...props }: TabsProps) {
  return (
    <VariantContext value={variant}>
      <BaseTabs.Root {...props} className={cx("flex min-w-0 flex-col", className)} />
    </VariantContext>
  );
}

/** A list of tabs has a name, so a screen reader can say which set of tabs it is in. */
type TabListNaming =
  | { "aria-label": string; "aria-labelledby"?: undefined }
  | { "aria-label"?: undefined; "aria-labelledby": string };

export type TabListProps = Omit<
  BaseTabs.List.Props,
  "className" | "aria-label" | "aria-labelledby"
> &
  TabListNaming & { className?: string | undefined };

/** Arrow keys move between tabs, and Home and End jump to the first and last. */
export function TabList({ className, ...props }: TabListProps) {
  const variant = use(VariantContext);
  return (
    <BaseTabs.List
      {...props}
      className={cx("flex items-center overflow-x-auto", lists[variant], className)}
    />
  );
}

export interface TabProps extends Omit<BaseTabs.Tab.Props, "className"> {
  className?: string | undefined;
}

export function Tab({ className, ...props }: TabProps) {
  const variant = use(VariantContext);
  return (
    <BaseTabs.Tab
      {...props}
      className={cx(
        "inline-flex shrink-0 items-center gap-1.5 whitespace-nowrap text-ink-muted -outline-offset-2 transition-colors select-none data-disabled:cursor-not-allowed data-disabled:opacity-50",
        tabs[variant],
        className,
      )}
    />
  );
}

export interface TabPanelProps extends Omit<BaseTabs.Panel.Props, "className"> {
  className?: string | undefined;
}

export function TabPanel({ className, ...props }: TabPanelProps) {
  return <BaseTabs.Panel {...props} className={cx("min-w-0 outline-offset-2", className)} />;
}
