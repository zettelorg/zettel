import { ChevronsLeftRight, ChevronsRightLeft, Plus } from "lucide-react";
import { useEffect, useRef, useState } from "react";

import type { GroupKey, PageId, Property } from "@/api/types";
import { readTitle, TextEditor, TITLE, valueText } from "@/features/properties";
import { atLeastLevel } from "@/features/sharing";
import { Button, Icon, IconButton } from "@/ui";

import { focusShown, focusStill } from "@/lib/focus";
import { shownColumns, withFolded } from "../columns";
import { useShown } from "../context";
import { newId } from "../desk-parts";
import { nameOfGroup } from "../group-name";
import { asWords } from "../rows/sheet";
import type { ShownSet } from "../rows/shown";
import { GroupLook } from "../table/row-lines";
import { useKeptFocus } from "../use-kept-focus";
import { Card } from "./card";
import { type ArrowKey, besideCard, withCarried } from "./moving";
import { type Carrying, HOW, useCarrying } from "./use-carrying";

interface ColumnProps {
  column: ShownSet;
  property: Property | undefined;
  values: readonly Property[];
  carrying: Carrying;
  isFolded: boolean;
  focused: string | null;
  onFocused: (card: string) => void;
  onFold: () => void;
  onArrow: (id: PageId, key: ArrowKey) => void;
}

/** "New card" at the end of a column: its name is typed where it will stand. */
function NewCard({ set }: { set: GroupKey }) {
  const { desk, sheet, placeOf } = useShown();
  const [isOpen, setOpen] = useState(false);
  const [id, setId] = useState(newId);
  const cell = () => desk.newCell(id, placeOf(set));
  const button = useRef<HTMLButtonElement>(null);
  return (
    <div className="relative">
      <button
        ref={button}
        type="button"
        onClick={() => setOpen(true)}
        className="flex h-control w-full items-center gap-2 rounded-sm px-2 text-sm text-ink-muted hover:bg-hover hover:text-ink"
      >
        <Icon icon={Plus} />
        New card
      </button>
      {isOpen && (
        <TextEditor
          value={null}
          start={null}
          label="Name of the new card"
          lines="one"
          read={readTitle}
          onTyped={(text) => desk.writes.typing(cell(), text)}
          onSave={(next) => {
            const title = next?.kind === "text" ? next.text : "";
            // It is on its way under a name of its own.
            desk.writes.typing(cell(), null);
            if (title !== "") desk.add(sheet, placeOf(set), title);
          }}
          onWrong={(text, why) => {
            desk.writes.hold({ ...cell(), next: asWords(text) }, { is: "wrong", why });
            setId(newId());
          }}
          onGone={() => {
            desk.writes.leave(cell());
            setId(newId());
          }}
          onEnd={(onward) => {
            setOpen(false);
            if (onward !== "away") focusStill(button.current);
          }}
        />
      )}
    </div>
  );
}

/** Where the card under the pointer would go. */
function DropLine() {
  return <span aria-hidden="true" className="db-drop" />;
}

/** The cards of a column, with the way to those that have not been read. */
function Cards(props: ColumnProps) {
  const { column, values, carrying, focused, onFocused, onArrow } = props;
  const { editable, sheet, rows } = useShown();
  const { key: set, ids, missing, tail } = column;
  const { now } = carrying;
  const all = [...ids, ...tail];
  const to = now?.by === "pointer" && now.to.set === set ? now.to : null;
  /** The card that the one under the pointer would be put above. `undefined`: it would be the last one. */
  const lineAbove = to === null ? null : all.filter((id) => id !== now?.id)[to.at];
  return (
    <>
      <ul className="db-cards">
        {all.map((id) => (
          <li key={id} className="relative">
            {id === lineAbove && <DropLine />}
            <Card
              id={id}
              set={set}
              columns={values}
              mayMove={editable && atLeastLevel(rows.rowOf(id)?.level ?? "view", "edit")}
              isTabStop={focused === `${set}/${id}`}
              carrying={carrying}
              onFocus={() => onFocused(`${set}/${id}`)}
              onArrow={(arrow) => onArrow(id, arrow)}
            />
          </li>
        ))}
        {lineAbove === undefined && (
          <li aria-hidden="true" className="relative">
            <DropLine />
          </li>
        )}
      </ul>
      {missing > 0 && (
        <Button size="sm" variant="ghost" onClick={() => sheet.rows.want(set, ids.length + 50)}>
          Show more ({missing})
        </Button>
      )}
      {editable && (
        <div className="p-2 pt-0">
          <NewCard set={set} />
        </div>
      )}
    </>
  );
}

/** A column of the board: a group, with its rows as cards. */
function Column(props: ColumnProps) {
  const { column, property, carrying, isFolded, onFold } = props;
  const { editable } = useShown();
  const { key: set, group, count } = column;
  const box = useRef<HTMLElement>(null);
  const { attachColumn, now } = carrying;
  useEffect(
    () => (box.current === null || !editable ? undefined : attachColumn(box.current, set)),
    [attachColumn, editable, set],
  );
  if (group === null) return null;
  const isOver = now?.to.set === set && now.from !== set;
  const name = nameOfGroup(group, property);
  return (
    <section
      ref={box}
      aria-label={`${name}, ${count}`}
      data-folded={isFolded || undefined}
      data-over={isOver || undefined}
      className="db-column"
    >
      <header className="flex items-center gap-2 px-2.5 pt-2 pb-1 text-sm">
        <GroupLook property={property} group={group} />
        <span className="text-ink-faint tabular-nums">{count}</span>
        <IconButton
          icon={isFolded ? ChevronsLeftRight : ChevronsRightLeft}
          size="sm"
          label={isFolded ? `Unfold ${name}` : `Fold ${name}`}
          onClick={onFold}
          className="ml-auto text-ink-faint"
        />
      </header>
      {!isFolded && <Cards {...props} />}
    </section>
  );
}

/** A database as a board: a column for each option, person or tick, and a card for each row. */
export function BoardView() {
  const { database, view, rows, setup, editable } = useShown();
  const board = useRef<HTMLDivElement>(null);
  const property = database.columns.find(({ id }) => id === view.group_by);
  const [ownFolds, setOwnFolds] = useState<readonly GroupKey[] | null>(null);
  const folded = ownFolds ?? view.folded;
  const [wanted, setFocused] = useState<string | null>(null);
  const carrying = useCarrying(rows.sets, (id) => valueText(rows.valueOf(id, TITLE)) || "Untitled");
  const { now } = carrying;
  // Under the pointer the card stays where it was taken, and a line says where it would go. With the keys it goes along.
  const columns = now?.by === "keys" ? withCarried(rows.sets, now.id, now.from, now.to) : rows.sets;
  // A folded column is open while the card with the keyboard is in it, also one that is carried there.
  const [visited, setVisited] = useState<GroupKey | null>(null);
  const isHere = (set: GroupKey) => set === visited || (now?.by === "keys" && now.to.set === set);
  const isFolded = (set: GroupKey) => folded.includes(set) && !isHere(set);
  const drawn = columns.flatMap(({ key, ids, tail }) =>
    isFolded(key) ? [] : [{ key, ids: [...ids, ...tail] }],
  );
  const cards = drawn.flatMap(({ key, ids }) => ids.map((id) => `${key}/${id}`));
  const focused = wanted !== null && cards.includes(wanted) ? wanted : (cards[0] ?? null);
  const values = shownColumns(database, view).flatMap(({ property: column }) =>
    column === null || column.id === view.group_by ? [] : [column],
  );
  const fold = (set: GroupKey) => {
    // One that is open for the keyboard alone is folded for everybody already.
    if (visited === set) setVisited(null);
    if (folded.includes(set) && visited === set) return;
    const next = !folded.includes(set);
    if (!editable) setOwnFolds(withFolded(folded, set, next));
    else void setup.look(view, (is) => ({ folded: withFolded(is.folded, set, next) }));
  };
  const go = (set: GroupKey, id: PageId, key: ArrowKey) => {
    const next = besideCard(drawn, set, id, key);
    if (next === null) return;
    const at = columns.findIndex((one) => one.key === next.set);
    focusShown(board.current?.children[at]?.querySelector<HTMLElement>(`[data-card="${next.id}"]`));
  };
  // A card that is put back, or that the server does not let go, is drawn anew where it was.
  const kept = useKeptFocus(
    board,
    ({ dataset }, box) =>
      box.querySelector<HTMLElement>(`[data-card="${dataset["card"] ?? ""}"]`) ??
      box.querySelector<HTMLElement>('[data-card][tabindex="0"]'),
    (from, to) => {
      if (from.closest(".db-column") !== to?.closest(".db-column")) setVisited(null);
    },
  );
  return (
    <>
      <p id="board-how" hidden>
        {HOW}
      </p>
      <div ref={board} className="db-board" {...kept}>
        {columns.map((column) => (
          <Column
            key={column.key}
            column={column}
            property={property}
            values={values}
            carrying={carrying}
            isFolded={isFolded(column.key)}
            focused={focused}
            onFocused={(card) => {
              setFocused(card);
              setVisited(column.key);
            }}
            onFold={() => fold(column.key)}
            onArrow={(id, key) => go(column.key, id, key)}
          />
        ))}
      </div>
    </>
  );
}
