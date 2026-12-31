import { useState, type KeyboardEvent } from "react";

import { readDay, today } from "@/api/days";
import type { Day, PropertyValue } from "@/api/types";
import { Button, Checkbox, PopoverAt, TextField } from "@/ui";

import type { Editing, Onward } from "./editing";

interface DateEditorProps extends Pick<Editing, "value" | "label" | "onSave" | "onEnd"> {
  anchor: Element | null;
}

/** What the two fields say together. The later day is the last one, whichever field it is in. */
function daysOf(first: Day | null, last: Day | null): PropertyValue | null {
  const [one, other] = [first ?? last, last ?? first];
  if (one === null || other === null) return null;
  const [day, end] = one <= other ? [one, other] : [other, one];
  return { kind: "date", day, last_day: day === end ? null : end };
}

/**
 * The day of a date, or the first and the last of several. The fields are those of the browser: they are in the order that the
 * person writes a date in, and a phone shows its own calendar for them.
 */
export function DateEditor({ value, label, anchor, onSave, onEnd }: DateEditorProps) {
  const was = value?.kind === "date" ? value : null;
  const [first, setFirst] = useState<Day | null>(was?.day ?? null);
  const [last, setLast] = useState<Day | null>(was?.last_day ?? null);
  const [isRange, setRange] = useState(was?.last_day != null);

  const end = (onward: Onward) => {
    onSave(daysOf(first, isRange ? last : null));
    onEnd(onward);
  };
  const set = (day: Day | null) => {
    onSave(day === null ? null : { kind: "date", day, last_day: null });
    onEnd("stay");
  };
  /** Enter in either field is the end of both. */
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key !== "Enter") return;
    event.preventDefault();
    end("down");
  };
  return (
    <PopoverAt
      anchor={anchor}
      aria-label={label}
      onClose={(how) => (how === "escape" ? onEnd("stay") : end("stay"))}
      className="w-64 p-3"
    >
      <div className="grid gap-2.5">
        <TextField
          type="date"
          label={isRange ? "First day" : "Day"}
          value={first ?? ""}
          onChange={(event) => setFirst(readDay(event.target.value))}
          onKeyDown={onKeyDown}
        />
        {isRange && (
          <TextField
            type="date"
            label="Last day"
            value={last ?? ""}
            onChange={(event) => setLast(readDay(event.target.value))}
            onKeyDown={onKeyDown}
          />
        )}
        <Checkbox label="Several days" checked={isRange} onCheckedChange={setRange} />
        <div className="flex gap-1.5">
          <Button size="sm" onClick={() => set(today())}>
            Today
          </Button>
          <Button size="sm" onClick={() => set(null)} disabled={first === null && was === null}>
            Clear
          </Button>
          <Button size="sm" variant="primary" className="ml-auto" onClick={() => end("stay")}>
            Done
          </Button>
        </div>
      </div>
    </PopoverAt>
  );
}
