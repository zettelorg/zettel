import { useState, type KeyboardEvent } from "react";

import { readDay, today } from "@/api/days";
import type { Day, PropertyValue } from "@/api/types";
import { Button, Checkbox, PopoverAt, TextField } from "@/ui";

import type { Editing, Onward } from "./editing";
import { plainText } from "./format";
import { useGone } from "./use-gone";

interface DateEditorProps extends Pick<
  Editing,
  "value" | "label" | "onTyped" | "onSave" | "onGone" | "onEnd"
> {
  anchor: Element | null;
}

interface Days {
  first: Day | null;
  last: Day | null;
  isRange: boolean;
}

/** What the two fields say together. The later day is the last one, whichever field it is in. */
function daysOf({ first, last: second, isRange }: Days): PropertyValue | null {
  const last = isRange ? second : null;
  const [one, other] = [first ?? last, last ?? first];
  if (one === null || other === null) return null;
  const [day, end] = one <= other ? [one, other] : [other, one];
  return { kind: "date", day, last_day: day === end ? null : end };
}

/**
 * The day of a date, or the first and the last of several. The fields are those of the browser: they are in the order that the
 * person writes a date in, and a phone shows its own calendar for them.
 */
export function DateEditor(props: DateEditorProps) {
  const { value, label, anchor, onTyped, onSave, onGone, onEnd } = props;
  const was = value?.kind === "date" ? value : null;
  const [days, setDays] = useState<Days>({
    first: was?.day ?? null,
    last: was?.last_day ?? null,
    isRange: was?.last_day != null,
  });
  const { first, last, isRange } = days;
  // Somebody who only looks at the calendar changes nothing.
  const [isTouched, setTouched] = useState(false);
  useGone(onGone);

  const choose = (part: Partial<Days>) => {
    const next = { ...days, ...part };
    setDays(next);
    setTouched(true);
    onTyped(plainText(daysOf(next)));
  };
  const end = (onward: Onward) => {
    if (isTouched) onSave(daysOf(days));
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
      onClose={(how) => {
        if (how !== "escape") {
          end("stay");
          return;
        }
        onTyped(null);
        onEnd("stay");
      }}
      className="w-64 p-3"
    >
      <div className="grid gap-2.5">
        <TextField
          type="date"
          label={isRange ? "First day" : "Day"}
          value={first ?? ""}
          onChange={(event) => choose({ first: readDay(event.target.value) })}
          onKeyDown={onKeyDown}
        />
        {isRange && (
          <TextField
            type="date"
            label="Last day"
            value={last ?? ""}
            onChange={(event) => choose({ last: readDay(event.target.value) })}
            onKeyDown={onKeyDown}
          />
        )}
        <Checkbox
          label="Several days"
          checked={isRange}
          onCheckedChange={(isOn) => choose({ isRange: isOn })}
        />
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
