import { Menu as BaseMenu } from "@base-ui/react/menu";
import { Check, type LucideIcon } from "lucide-react";
import type { ReactNode } from "react";

import { cx } from "./cx";
import { Icon } from "./Icon";
import { menuRow } from "./recipes";

export interface MenuChoiceProps<Value extends string> {
  value: Value;
  /** What each of them is called, with a sign if it has one. */
  options: readonly { value: Value; label: ReactNode; icon?: LucideIcon }[];
  onChoose: (value: Value) => void;
}

/** One of several, in a menu: the one that is chosen now has a tick. A press chooses, and closes the menu. */
export function MenuChoice<Value extends string>({
  value,
  options,
  onChoose,
}: MenuChoiceProps<Value>) {
  return (
    <BaseMenu.RadioGroup value={value}>
      {options.map(({ value: one, label, icon }) => (
        <BaseMenu.RadioItem
          key={one}
          value={one}
          closeOnClick
          onClick={() => {
            if (one !== value) onChoose(one);
          }}
          className={cx(menuRow)}
        >
          {icon !== undefined && <Icon icon={icon} className="text-ink-muted" />}
          <span className="min-w-0 flex-1 truncate">{label}</span>
          <span className="grid size-4 shrink-0 place-items-center text-accent-text">
            <BaseMenu.RadioItemIndicator>
              <Icon icon={Check} size="sm" />
            </BaseMenu.RadioItemIndicator>
          </span>
        </BaseMenu.RadioItem>
      ))}
    </BaseMenu.RadioGroup>
  );
}
