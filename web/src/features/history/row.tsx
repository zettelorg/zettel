import { Bookmark, Pencil } from "lucide-react";
import { useMemo, useRef, type ReactNode } from "react";

import type { KeptVersion } from "@/api/types";
import { Icon, IconButton, Tooltip, VisuallyHidden } from "@/ui";

import { causeWords, changeWords, contributorNames, lettersMore, timeOf } from "./words";

/** The name that all lines of the list share: of them, one is chosen. */
export const CHOICE = "history-version";

const line =
  "flex cursor-default flex-col gap-0.5 rounded-sm px-2.5 py-2 hover:bg-hover has-checked:bg-selected has-checked:text-selected-ink has-focus-visible:outline-2 has-focus-visible:-outline-offset-2 has-focus-visible:outline-accent-text";

export interface ChoiceProps {
  /** What the server calls the choice: the id of a version, or `now`. */
  value: string;
  isChosen: boolean;
  onChoose: () => void;
  /** Shows what was chosen, where the list and the text are two steps. */
  onOpen: () => void;
  /** What all lines of the list know of the last key: see `useArrowClicks`. */
  clicks: ArrowClicks;
  children: ReactNode;
}

/**
 * Tells a press on a line from the click that a browser makes by itself when an arrow key moves
 * the choice. The key is pressed on one line and the click comes on the next, so all lines of a
 * list share one of these.
 */
export function useArrowClicks() {
  const byArrowRef = useRef(false);
  return useMemo(
    () => ({
      keyed: (key: string) => {
        byArrowRef.current = key.startsWith("Arrow");
      },
      /** Whether the click that has just come is somebody's own. Asked once for each click. */
      isPress: () => {
        const isPress = !byArrowRef.current;
        byArrowRef.current = false;
        return isPress;
      },
    }),
    [],
  );
}

export type ArrowClicks = ReturnType<typeof useArrowClicks>;

/**
 * One line of the list: a choice among all of them, so the arrow keys move from one to the next
 * and choose it. A press or a tap also opens it, which matters where the text is the next step.
 * An arrow key chooses with a click of the browser's own, and that one opens nothing.
 */
export function Choice({ value, isChosen, onChoose, onOpen, clicks, children }: ChoiceProps) {
  return (
    <label className={line}>
      <input
        type="radio"
        name={CHOICE}
        value={value}
        checked={isChosen}
        onChange={onChoose}
        onKeyDown={(event) => {
          clicks.keyed(event.key);
          if (event.key === "Enter") onOpen();
        }}
        onClick={() => {
          if (clicks.isPress()) onOpen();
        }}
        className="sr-only"
      />
      {children}
    </label>
  );
}

/**
 * What is said of a version below who worked on it: what it began with, and why it was kept. One
 * that was kept on purpose has a sign for that, since it is the one to look for after a mistake.
 */
function Notes({ version }: { version: KeptVersion }) {
  const began = changeWords[version.change];
  const kept = causeWords[version.cause];
  return (
    <>
      {began !== null && <span className="text-xs text-ink-muted">{began}</span>}
      {kept !== null && (
        <span className="flex items-center gap-1 text-xs text-ink-muted">
          <Icon icon={Bookmark} size="xs" />
          {kept}
        </span>
      )}
    </>
  );
}

export interface VersionRowProps {
  version: KeptVersion;
  isChosen: boolean;
  onChoose: () => void;
  onOpen: () => void;
  clicks: ArrowClicks;
  /** Turns the line into the field that names it. */
  onName: () => void;
}

/**
 * A version in the list: its name if it has one, when it was kept, who worked on it and through
 * which program, how much longer or shorter the text got, and why it was kept if that was for more
 * than the passing of time. The chosen one can be named from its line.
 */
export function VersionRow({
  version,
  isChosen,
  onChoose,
  onOpen,
  clicks,
  onName,
}: VersionRowProps) {
  const time = timeOf(version.at);
  const people = contributorNames(version.contributors);
  const letters = lettersMore(version.letters_more);
  return (
    <li className="relative">
      <Choice
        value={version.id}
        isChosen={isChosen}
        onChoose={onChoose}
        onOpen={onOpen}
        clicks={clicks}
      >
        <span className="flex items-baseline gap-2 pr-7">
          <span className="min-w-0 font-medium wrap-anywhere">
            {version.name ?? <time dateTime={version.at}>{time}</time>}
          </span>
        </span>
        <span className="flex items-baseline gap-2 text-xs text-ink-muted">
          <span className="min-w-0 flex-1 wrap-anywhere">
            {version.name !== null && <time dateTime={version.at}>{time}</time>}
            {version.name !== null && people !== "" && " · "}
            {people}
          </span>
          {letters !== null && (
            <span className="shrink-0 tabular-nums">
              <span aria-hidden="true">{letters.short}</span>
              <VisuallyHidden>{letters.full}</VisuallyHidden>
            </span>
          )}
        </span>
        <Notes version={version} />
      </Choice>
      {isChosen && (
        // The button is positioned by what holds it: its own box is that of every button.
        <span className="absolute top-1.5 right-1.5 flex">
          <Tooltip content={version.name === null ? "Name this version" : "Rename this version"}>
            <IconButton
              icon={Pencil}
              size="sm"
              label={version.name === null ? "Name this version" : "Rename this version"}
              onClick={onName}
            />
          </Tooltip>
        </span>
      )}
    </li>
  );
}
