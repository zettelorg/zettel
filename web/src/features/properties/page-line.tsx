import { useEffect, useRef, useState } from "react";

import type { PageId, PageProperty, Person, PropertyValue } from "@/api/types";
import { isTicked } from "@/api/values";
import { cx, Icon } from "@/ui";

import { focusStill } from "@/lib/focus";
import { kinds } from "./kinds";
import { type CellAt, cellOf } from "./change";
import type { Onward } from "./editing";
import { useCellEditing } from "./use-cell-editing";
import { ValueEditor, type ValueEditorProps } from "./value-editor";
import { ValueView } from "./value-view";
import type { ValueWrites } from "./writes";

export interface PageLineProps {
  property: PageProperty;
  editable: boolean;
  seen: readonly Person[];
  /** Whether it opens as soon as it is there: somebody has just added it. */
  isNew: boolean;
  writes: ValueWrites;
  page: PageId;
}

const cell =
  "relative flex min-h-row w-full min-w-0 items-center rounded-sm px-2.5 py-1 text-left text-sm";

type LineEditorProps = Pick<ValueEditorProps, "property" | "seen" | "anchor" | "onEnd"> & {
  writes: ValueWrites;
  at: CellAt;
  now: () => PropertyValue | null;
};

function LineEditor({ writes, at, ...props }: LineEditorProps) {
  const [value] = useState(at.base);
  const heard = useCellEditing(writes, at);
  const { name } = props.property;
  return <ValueEditor {...props} {...heard} value={value} start={null} label={name} />;
}

/**
 * One property of a page: its name, and its value to press on. A press opens the editor in the place of the value, and the
 * focus is back on it when that is closed.
 */
export function PageLine({ property, editable, seen, isNew, writes, page }: PageLineProps) {
  const { name, kind, value } = property;
  const at = { page, column: property.id, kind, base: value };
  const [isOpen, setOpen] = useState(isNew && kind !== "checkbox");
  const [box, setBox] = useState<HTMLElement | null>(null);
  const shown =
    value === null && kind !== "checkbox" ? (
      <span className="text-ink-faint">Empty</span>
    ) : (
      <ValueView value={value ?? { kind: "checkbox", ticked: false }} isReached={!editable} />
    );
  const latest = useRef(value);
  useEffect(() => {
    latest.current = value;
  }, [value]);
  const now = () => {
    const written = writes.view().pending.get(cellOf(page, property.id));
    return written === undefined ? latest.current : written;
  };
  const close = (onward: Onward) => {
    setOpen(false);
    if (onward !== "away") focusStill(box?.querySelector("button"));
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
              : { "aria-haspopup": "dialog" })}
            onClick={() =>
              kind === "checkbox"
                ? void writes.write({ ...at, next: { kind: "checkbox", ticked: !isTicked(value) } })
                : setOpen(true)
            }
            className={cx(cell, "hover:bg-hover", isOpen && "bg-hover")}
          >
            <span className="sr-only">{name}: </span>
            {shown}
          </button>
        ) : (
          <div className={cell}>{shown}</div>
        )}
        {isOpen && (
          <LineEditor
            property={property}
            seen={seen}
            anchor={box}
            writes={writes}
            at={at}
            now={now}
            onEnd={close}
          />
        )}
      </dd>
    </div>
  );
}
