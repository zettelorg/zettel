import { useRef, useState, type KeyboardEvent } from "react";

import { readDay, today } from "@/api/days";
import type { Day } from "@/api/types";
import { Button, Checkbox, FormError, PopoverAt, TextField } from "@/ui";

import type { Editing, Onward } from "./editing";
import { plainText } from "./format";
import { readValue } from "./read";
import { useGone } from "./use-gone";

interface DateEditorProps extends Pick<
  Editing,
  "value" | "label" | "onTyped" | "onSave" | "onWrong" | "onGone" | "onEnd"
> {
  anchor: Element | null;
}

interface Days {
  first: Day | null;
  last: Day | null;
  isRange: boolean;
}

/** A day that is not there, or of which only a part is. */
const MISSING = "…";

/**
 * What the two fields say, as somebody would type it: so what is unfinished is no date here, as it is none in the field for text, and never
 * a shorter one. The later day is the last one, whichever field it is in.
 */
function textOf({ first, last, isRange }: Days): string {
  if (!isRange) return first ?? MISSING;
  if (first === null || last === null) return `${first ?? MISSING} – ${last ?? MISSING}`;
  const [day, end] = first <= last ? [first, last] : [last, first];
  return plainText({ kind: "date", day, last_day: day === end ? null : end });
}

/**
 * The day of a date, or the first and the last of several. The fields are those of the browser: they are in the order that the
 * person writes a date in, and a phone shows its own calendar for them.
 */
export function DateEditor(props: DateEditorProps) {
  const { value, label, anchor, onTyped, onSave, onWrong, onGone, onEnd } = props;
  const was = value?.kind === "date" ? value : null;
  const [days, setDays] = useState<Days>({
    first: was?.day ?? null,
    last: was?.last_day ?? null,
    isRange: was?.last_day != null,
  });
  const { first, last, isRange } = days;
  // Somebody who only looks at the calendar changes nothing.
  const [isTouched, setTouched] = useState(false);
  const [why, setWhy] = useState<string | null>(null);
  const fields = useRef<HTMLDivElement>(null);
  useGone(onGone);

  const choose = (part: Partial<Days>) => {
    const next = { ...days, ...part };
    setDays(next);
    setTouched(true);
    setWhy(null);
    onTyped(textOf(next));
  };
  /** A browser says nothing of a day of which only a part is typed, but that the field is not right. */
  const isBegun = () =>
    [...(fields.current?.querySelectorAll("input") ?? [])].some((field) => field.validity.badInput);
  const end = (onward: Onward) => {
    const isEmpty = was === null && first === null && last === null;
    if (isBegun() || (isTouched && !isEmpty)) {
      const text = textOf(days);
      const read = readValue(text, { kind: "date" }, { people: [], tags: [] });
      if (read.is === "value") onSave(read.value);
      else {
        const wrong = read.is === "wrong" ? read.why : "";
        // Whoever is still here can make a date of it. Otherwise it is kept and said.
        if (onward !== "away") {
          setWhy(wrong);
          return;
        }
        onWrong(text, wrong);
      }
    } else onTyped(null);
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
  /** What is begun is kept from then on, also if somebody takes the cell away. */
  const onKeyUp = () => {
    if (isBegun()) onTyped(textOf(days));
  };
  return (
    <PopoverAt
      anchor={anchor}
      aria-label={label}
      onClose={(how) => {
        if (how !== "escape") {
          end("away");
          return;
        }
        onTyped(null);
        onEnd("stay");
      }}
      className="w-64 p-3"
    >
      <div ref={fields} className="grid gap-2.5">
        <TextField
          type="date"
          label={isRange ? "First day" : "Day"}
          value={first ?? ""}
          onChange={(event) => choose({ first: readDay(event.target.value) })}
          onKeyDown={onKeyDown}
          onKeyUp={onKeyUp}
        />
        {isRange && (
          <TextField
            type="date"
            label="Last day"
            value={last ?? ""}
            onChange={(event) => choose({ last: readDay(event.target.value) })}
            onKeyDown={onKeyDown}
            onKeyUp={onKeyUp}
          />
        )}
        <Checkbox
          label="Several days"
          checked={isRange}
          onCheckedChange={(isOn) => choose({ isRange: isOn })}
        />
        {why !== null && <FormError>{why}</FormError>}
        <div className="flex gap-1.5">
          <Button size="sm" onClick={() => set(today())}>
            Today
          </Button>
          <Button size="sm" onClick={() => set(null)} disabled={!isTouched && was === null}>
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
