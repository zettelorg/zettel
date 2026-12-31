import { ChevronDown, X } from "lucide-react";
import { useState } from "react";

import { readDay } from "@/api/days";
import type { OwnSetup } from "@/api/rows";
import type { Fits, Property, RowTest, SaidValue } from "@/api/types";
import { thingsIn } from "@/api/values";
import { kinds, numbers, readValue, useSource, ValueEditor, valueOf } from "@/features/properties";
import { Button, Icon, IconButton, Menu, MenuItem, Select, TextField } from "@/ui";

import { useShown } from "../context";
import { aboutIn, besideText, firstTest, testBy, wayOf, waysFor } from "./tests";

interface BesideProps {
  test: RowTest;
  property: Property | null;
  onValue: (value: SaidValue) => void;
}

/** The things that a test names, chosen from the same list as in a cell. */
function Things({ test, property, onValue }: BesideProps & { property: Property }) {
  const [box, setBox] = useState<HTMLElement | null>(null);
  const [isOpen, setOpen] = useState(false);
  // However many a cell holds, a test can name several.
  const several = {
    ...property,
    kind: property.kind === "select" ? "multi_select" : property.kind,
  } as const;
  const { items } = useSource(property, "", []);
  const ids = (Array.isArray(test.value) ? test.value : [test.value]).map(String);
  const value = valueOf(
    several.kind,
    items.filter(({ id }) => ids.includes(id)),
    null,
  );
  const names = besideText(
    test,
    property,
    (id) => items.find((item) => item.id === id)?.name ?? "…",
  );
  return (
    <div ref={setBox} className="min-w-0">
      <Button
        aria-label={`Compare ${property.name} with: ${names || "Choose…"}`}
        onClick={() => setOpen(true)}
        className="w-full justify-between"
        iconEnd={<Icon icon={ChevronDown} size="sm" />}
      >
        <span className="flex-1 truncate text-left">{names || "Choose…"}</span>
      </Button>
      {isOpen && (
        <ValueEditor
          property={several}
          value={value}
          start={null}
          label={`What to compare ${property.name} with`}
          seen={[]}
          anchor={box}
          mayMake={false}
          onTyped={() => undefined}
          onGone={() => undefined}
          onWrong={() => undefined}
          onSave={(next) => onValue(next === null ? [] : [...(thingsIn(next) ?? [])])}
          onEnd={() => {
            setOpen(false);
            box?.querySelector("button")?.focus();
          }}
        />
      )}
    </div>
  );
}

/** What stands behind the comparison, if it needs something. */
function Beside({ test, property, onValue }: BesideProps) {
  const beside = wayOf(property, test)?.beside ?? "nothing";
  const label = "Compared with";
  // What is typed goes on when it says something: half a number is none.
  const [typed, setTyped] = useState(() =>
    typeof test.value === "number" ? numbers.write(test.value) : String(test.value ?? ""),
  );
  switch (beside) {
    case "nothing":
      return null;
    case "things":
      return property === null ? null : (
        <Things test={test} property={property} onValue={onValue} />
      );
    case "day":
      return (
        <TextField
          type="date"
          label={label}
          hideLabel
          value={typed}
          onChange={(event) => {
            setTyped(event.target.value);
            onValue(readDay(event.target.value) ?? "");
          }}
        />
      );
    case "text":
    case "number":
      return (
        <TextField
          label={label}
          hideLabel
          inputMode={beside === "number" ? "decimal" : "text"}
          value={typed}
          onChange={(event) => {
            const text = event.target.value;
            setTyped(text);
            if (beside === "text" || property === null) onValue(text.trim());
            else {
              const read = readValue(text, property, { people: [], tags: [] });
              const number =
                read.is === "value" && read.value?.kind === "number" ? read.value.number : "";
              onValue(number);
            }
          }}
        />
      );
  }
}

interface TestRowProps {
  test: RowTest;
  onChange: (test: RowTest) => void;
  onRemove: () => void;
}

function TestRow({ test, onChange, onRemove }: TestRowProps) {
  const { database } = useShown();
  const property = aboutIn(database, test);
  if (property === undefined) {
    return (
      <li className="flex items-center gap-2 text-sm text-ink-muted">
        <span className="flex-1">A filter that was set by a program</span>
        <IconButton icon={X} size="sm" label="Remove this filter" onClick={onRemove} />
      </li>
    );
  }
  const way = wayOf(property, test);
  const name = property?.name ?? "Name";
  return (
    <li className="db-test">
      <Select
        label="Column"
        hideLabel
        value={property?.id ?? "title"}
        options={[
          { value: "title", label: "Name" },
          ...database.columns.map((column) => ({ value: column.id, label: column.name })),
        ]}
        onValueChange={(id) =>
          onChange(firstTest(database.columns.find((one) => one.id === id) ?? null))
        }
      />
      <Select
        label={`How to compare ${name}`}
        hideLabel
        value={way?.id ?? null}
        options={waysFor(property).map(({ id, label }) => ({ value: id, label }))}
        onValueChange={(id) => {
          const next = waysFor(property).find((one) => one.id === id);
          if (next !== undefined) onChange(testBy(property, next, test));
        }}
      />
      <div className="db-beside">
        <Beside
          key={`${property?.id ?? ""}:${way?.beside ?? ""}`}
          test={test}
          property={property}
          onValue={(value) => onChange({ ...test, value })}
        />
      </div>
      <IconButton icon={X} label={`Remove the filter of ${name}`} onClick={onRemove} />
    </li>
  );
}

/** "Add a filter": which column it is about. */
export function ColumnChoice({
  label,
  columns,
  onPick,
}: {
  label: string;
  columns: readonly (Property | null)[];
  onPick: (property: Property | null) => void;
}) {
  return (
    <Menu trigger={<Button size="sm">{label}</Button>}>
      {columns.map((property) => (
        <MenuItem
          key={property?.id ?? "title"}
          icon={kinds[property?.kind ?? "text"].icon}
          onClick={() => onPick(property)}
        >
          {property?.name ?? "Name"}
        </MenuItem>
      ))}
    </Menu>
  );
}

/** A test has no name of its own. It gets one here, and keeps it when it is changed: what is typed in it is its own. */
const names = new WeakMap<RowTest, number>();
let lastName = 0;
function nameOf(test: RowTest): number {
  const name = names.get(test) ?? (lastName += 1);
  names.set(test, name);
  return name;
}

export interface FiltersProps {
  tests: readonly RowTest[];
  fits: Fits;
  /** Filters in brackets, which only a program sets. They stay as they are. */
  others: number;
  onChange: (own: OwnSetup) => void;
}

/** The filters of a view, each as a sentence that can be changed. A row is shown if it fits all of them, or any. */
export function Filters({ tests, fits, others, onChange }: FiltersProps) {
  const { database } = useShown();
  const replace = (at: number, test: RowTest | null) => {
    const was = tests[at];
    if (was !== undefined && test !== null) names.set(test, nameOf(was));
    onChange({
      filters: tests.flatMap((one, index) => (index !== at ? [one] : test === null ? [] : [test])),
    });
  };
  return (
    <div className="grid gap-2.5">
      {tests.length > 1 && (
        <Select<Fits>
          label="Which rows to show"
          hideLabel
          value={fits}
          options={[
            { value: "all", label: "Rows that fit all of these" },
            { value: "any", label: "Rows that fit any of these" },
          ]}
          onValueChange={(next) => onChange({ fits: next })}
        />
      )}
      {tests.length === 0 && (
        <p className="text-sm text-ink-muted">Every row is shown. Add a filter to see only some.</p>
      )}
      <ul className="grid gap-2">
        {tests.map((test, at) => (
          <TestRow
            key={nameOf(test)}
            test={test}
            onChange={(next) => replace(at, next)}
            onRemove={() => replace(at, null)}
          />
        ))}
      </ul>
      {others > 0 && (
        <p className="text-xs text-ink-muted">
          {others === 1 ? "One more group of filters was" : `${others} more groups of filters were`}{" "}
          set by a program, and stays.
        </p>
      )}
      <div>
        <ColumnChoice
          label="Add a filter"
          columns={[null, ...database.columns]}
          onPick={(property) => onChange({ filters: [...tests, firstTest(property)] })}
        />
      </div>
    </div>
  );
}
