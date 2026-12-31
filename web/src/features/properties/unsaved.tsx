import { useRef } from "react";

import type { PropertyValue } from "@/api/types";
import { Button, FormError } from "@/ui";

import { valueText } from "./format";
import type { Change, Unsaved } from "./writes";

const quoted = (value: PropertyValue | null) =>
  value === null ? "nothing" : <bdi className="font-medium">“{valueText(value)}”</bdi>;

function Sentence({ unsaved: { change, why }, cell }: { unsaved: Unsaved; cell: string }) {
  switch (why.is) {
    case "taken":
      return (
        <>
          While you were writing in {cell}, somebody else put {quoted(why.theirs)} there. Yours is{" "}
          {quoted(change.next)}.
        </>
      );
    case "refused":
      return (
        <>
          {quoted(change.next)} was not saved in {cell}. {why.why}
        </>
      );
    case "lost":
      return (
        <>
          We don’t know if {quoted(change.next)} was saved in {cell}: the server did not answer.
        </>
      );
    case "left":
      return (
        <>
          {quoted(change.next)} was typed in {cell} and not saved before the page was closed.
        </>
      );
    case "wrong":
      return (
        <>
          {quoted(change.next)} was not saved in {cell}. {why.why}
        </>
      );
  }
}

const sendAgain: Record<Unsaved["why"]["is"], string | null> = {
  taken: "Use mine",
  refused: "Try again",
  lost: "Save again",
  left: "Save it",
  wrong: null,
};
const letGo: Record<Unsaved["why"]["is"], string> = {
  taken: "Keep theirs",
  refused: "Discard",
  lost: "Leave it",
  left: "Discard",
  wrong: "Discard",
};

export interface UnsavedValuesProps {
  unsaved: readonly Unsaved[];
  /** The cell in words: "Status of Order seeds". */
  nameOf: (change: Change) => string;
  onAgain: (unsaved: Unsaved) => void;
  onDrop: (unsaved: Unsaved) => void;
}

/**
 * The values that somebody has typed and the server does not have, each with what happened and the two ways on. They
 * stay until one of the two is taken. The focus goes to the next one, or to where the list is.
 */
export function UnsavedValues({ unsaved, nameOf, onAgain, onDrop }: UnsavedValuesProps) {
  const list = useRef<HTMLUListElement>(null);
  if (unsaved.length === 0) return null;
  const then = (act: () => void) => () => {
    act();
    list.current?.focus();
  };
  return (
    <ul
      ref={list}
      tabIndex={-1}
      aria-label="Values that are not saved"
      className="my-2 grid gap-2 outline-none"
    >
      {unsaved.map((one) => (
        <li
          key={`${one.change.page}:${one.change.column}`}
          className="flex flex-wrap items-center gap-2"
        >
          <FormError className="min-w-0 flex-1 basis-64">
            <Sentence unsaved={one} cell={nameOf(one.change)} />
          </FormError>
          {sendAgain[one.why.is] !== null && (
            <Button size="sm" onClick={then(() => onAgain(one))}>
              {sendAgain[one.why.is]}
            </Button>
          )}
          <Button size="sm" onClick={then(() => onDrop(one))}>
            {letGo[one.why.is]}
          </Button>
        </li>
      ))}
    </ul>
  );
}
