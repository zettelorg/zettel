import { memo, useRef, useState } from "react";

import type { TagCandidate } from "@/api/types";
import { showMore } from "@/lib/more-rows";
import { Button, Checkbox, TextField } from "@/ui";

import { counted, many } from "./numbers";
import { Part, Prose } from "./parts";

/** From this many on, the labels get a field to find one by. */
const FIND_FROM = 12;
/** As many labels as are drawn before somebody asks for all of them. */
const FIRST_LABELS = 30;

interface LabelProps extends TagCandidate {
  ticked: boolean;
  onTick: (name: string, on: boolean) => void;
}

/** One label. Drawn anew only when it is ticked or unticked itself, however many there are. */
const Label = memo(function Label({ name, pages, ticked, onTick }: LabelProps) {
  return (
    <li tabIndex={-1} className="flex items-center justify-between gap-4 py-1.5">
      <Checkbox
        label={<bdi className="wrap-anywhere">{name}</bdi>}
        checked={ticked}
        onCheckedChange={(on) => onTick(name, on)}
        className="min-w-0"
      />
      <span className="shrink-0 text-sm text-ink-muted tabular-nums">
        {many(pages, "page", "pages")}
      </span>
    </li>
  );
});

export interface TagsProps {
  candidates: readonly TagCandidate[];
  unticked: readonly string[];
  onTick: (name: string, on: boolean) => void;
  /** Ticks all of them, or none. */
  onAll: (on: boolean) => void;
}

/**
 * The labels of the export that can become tags, each to tick or not. An export can have a
 * thousand: the ones on most pages are drawn, and the rest when somebody asks for them or looks
 * for one, so that the button that starts the import is not a thousand stops away.
 */
export function Tags({ candidates, unticked, onTick, onAll }: TagsProps) {
  const list = useRef<HTMLUListElement>(null);
  const [wanted, setWanted] = useState("");
  const [all, setAll] = useState(false);
  const part = wanted.trim().toLowerCase();
  const left = new Set(unticked);
  const fitting = candidates.filter(({ name }) => name.toLowerCase().includes(part));
  const listed = all ? fitting : fitting.slice(0, FIRST_LABELS);
  const ticked = candidates.filter(({ name }) => !left.has(name)).length;
  return (
    <Part title="Labels that become tags">
      <Prose>
        {many(candidates.length, "label is", "labels are")} on the notes of this export. The ticked
        ones become tags on their pages.{" "}
        <span className="text-ink-muted">
          {ticked === candidates.length
            ? "All are ticked."
            : `${ticked} of ${candidates.length} are ticked.`}
        </span>
      </Prose>
      <div className="flex max-w-[36rem] flex-wrap items-end gap-2">
        {candidates.length >= FIND_FROM && (
          <TextField
            label="Find a label"
            hideLabel
            placeholder="Find a label"
            value={wanted}
            onValueChange={setWanted}
            autoComplete="off"
            className="min-w-40 flex-1"
          />
        )}
        <Button onClick={() => onAll(true)}>Tick all</Button>
        <Button onClick={() => onAll(false)}>Tick none</Button>
      </div>
      <ul
        ref={list}
        aria-label="Labels of the export"
        className="max-h-72 max-w-[36rem] divide-y divide-line overflow-y-auto border-y border-line"
      >
        {listed.map(({ name, pages }) => (
          <Label key={name} name={name} pages={pages} ticked={!left.has(name)} onTick={onTick} />
        ))}
        {fitting.length === 0 && (
          <li className="py-2 text-sm text-ink-muted">
            No label has “{wanted.trim()}” in its name.
          </li>
        )}
      </ul>
      {fitting.length > listed.length && (
        <div className="flex items-center gap-3 text-sm text-ink-muted">
          <Button
            size="sm"
            onClick={() =>
              void showMore(list.current, () => {
                setAll(true);
                return Promise.resolve({ isError: false });
              })
            }
          >
            Show all {counted(fitting.length)}
          </Button>
          The {FIRST_LABELS} that are on most pages are shown.
        </div>
      )}
      <Prose muted>
        Only labels without a value are listed. The labels that Trilium uses for itself are not
        among them. Labels with a value and relations are kept with the import, and are not shown in
        Zettel yet.
      </Prose>
    </Part>
  );
}
