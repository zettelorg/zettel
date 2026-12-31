import { memo, useRef, useState } from "react";

import type { TagCandidate } from "@/api/types";
import { showMore } from "@/lib/more-rows";
import { Button, Checkbox, TextField } from "@/ui";

import { counted, many } from "./numbers";
import { Part, Prose } from "./parts";
import type { sourceWords } from "./source-words";

/** From this many on, the labels get a field to find one by. */
const FIND_FROM = 12;
/** As many labels as are drawn before somebody asks for all of them. */
const FIRST_LABELS = 30;

interface LabelProps extends Pick<TagCandidate, "name" | "pages"> {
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
        {pages === 0 ? "only in a filter" : many(pages, "page", "pages")}
      </span>
    </li>
  );
});

export interface TagsProps {
  /** What they are called where they come from. */
  words: (typeof sourceWords)[keyof typeof sourceWords]["tags"];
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
export function Tags({ words, candidates, unticked, onTick, onAll }: TagsProps) {
  const list = useRef<HTMLUListElement>(null);
  const [wanted, setWanted] = useState("");
  const [all, setAll] = useState(false);
  const part = wanted.trim().toLowerCase();
  const left = new Set(unticked);
  const fitting = candidates.filter(({ name }) => name.toLowerCase().includes(part));
  const listed = all ? fitting : fitting.slice(0, FIRST_LABELS);
  const ticked = candidates.filter(({ name }) => !left.has(name)).length;
  return (
    <Part title={words.title}>
      <Prose>
        {many(candidates.length, words.one, words.many)} {words.what}{" "}
        <span className="text-ink-muted">
          {ticked === candidates.length
            ? "All are ticked."
            : `${ticked} of ${candidates.length} are ticked.`}
        </span>
      </Prose>
      <div className="flex max-w-[36rem] flex-wrap items-end gap-2">
        {candidates.length >= FIND_FROM && (
          <TextField
            label={words.find}
            hideLabel
            placeholder={words.find}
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
        aria-label={words.list}
        className="max-h-72 max-w-[36rem] divide-y divide-line overflow-y-auto border-y border-line"
      >
        {listed.map(({ name, pages }) => (
          <Label key={name} name={name} pages={pages} ticked={!left.has(name)} onTick={onTick} />
        ))}
        {fitting.length === 0 && (
          <li className="py-2 text-sm text-ink-muted">
            {words.none} “{wanted.trim()}” in its name.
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
      <Prose muted>{words.more}</Prose>
    </Part>
  );
}
