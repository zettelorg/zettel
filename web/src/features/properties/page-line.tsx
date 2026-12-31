import { useState } from "react";

import type { PageProperty, Person, PropertyValue } from "@/api/types";
import { isTicked } from "@/api/values";
import { cx, Icon } from "@/ui";

import { valueText } from "./format";
import { kinds } from "./kinds";
import { ValueEditor } from "./value-editor";
import { ValueView } from "./value-view";

export interface PageLineProps {
  property: PageProperty;
  editable: boolean;
  seen: readonly Person[];
  /** Whether it opens as soon as it is there: somebody has just added it. */
  isNew: boolean;
  onTyped: (text: string | null) => void;
  onSave: (next: PropertyValue | null) => void;
  onWrong: (typed: string, why: string) => void;
}

const cell =
  "relative flex min-h-row w-full min-w-0 items-center rounded-sm px-2.5 py-1 text-left text-sm";

/**
 * One property of a page: its name, and its value to press on. A press opens the editor in the place of the value, and the
 * focus is back on it when that is closed.
 */
export function PageLine({
  property,
  editable,
  seen,
  isNew,
  onTyped,
  onSave,
  onWrong,
}: PageLineProps) {
  const { name, kind, value } = property;
  const [isOpen, setOpen] = useState(isNew && kind !== "checkbox");
  const [box, setBox] = useState<HTMLElement | null>(null);
  const label = `${name}: ${valueText(value) || "empty"}`;
  const shown =
    value === null && kind !== "checkbox" ? (
      <span className="text-ink-faint">Empty</span>
    ) : (
      <ValueView value={value ?? { kind: "checkbox", ticked: false }} />
    );
  const close = () => {
    setOpen(false);
    box?.querySelector("button")?.focus();
  };
  return (
    <div className="flex items-start gap-1">
      <dt className="flex min-h-row w-32 shrink-0 items-center gap-2 text-sm text-ink-muted shell:w-40">
        <Icon icon={kinds[kind].icon} className="text-ink-faint" />
        <bdi className="truncate" title={name}>
          {name}
        </bdi>
      </dt>
      <dd ref={setBox} className="relative min-w-0 flex-1">
        {editable ? (
          <button
            type="button"
            {...(kind === "checkbox"
              ? { role: "checkbox", "aria-checked": isTicked(value), "aria-label": name }
              : { "aria-label": label, "aria-haspopup": "dialog" })}
            onClick={() =>
              kind === "checkbox"
                ? onSave({ kind: "checkbox", ticked: !isTicked(value) })
                : setOpen(true)
            }
            className={cx(cell, "hover:bg-hover", isOpen && "bg-hover")}
          >
            {shown}
          </button>
        ) : (
          <div className={cell}>{shown}</div>
        )}
        {isOpen && (
          <ValueEditor
            property={property}
            value={value}
            start={null}
            label={name}
            seen={seen}
            anchor={box}
            onTyped={onTyped}
            onSave={onSave}
            onWrong={onWrong}
            onEnd={close}
          />
        )}
      </dd>
    </div>
  );
}
