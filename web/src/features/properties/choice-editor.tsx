import { Check, Plus } from "lucide-react";
import { useId, useState, type KeyboardEvent } from "react";

import { errorMessage } from "@/api/errors";
import { holdsSeveral } from "@/api/values";
import { TagChip } from "@/features/tags";
import { Avatar, cx, FormError, Icon, PopoverAt, showToast } from "@/ui";

import { nextIn, offerId, offersOf, type Offer } from "./choices";
import type { Editing } from "./editing";
import { useGone } from "./use-gone";
import { chosenIn, useSource, valueOf, type Choosable } from "./sources";

/** One thing to choose, as it looks in a cell. */
export function ChoiceLook({ item }: { item: Choosable }) {
  switch (item.is) {
    case "option":
    case "tag":
      return <TagChip tag={item.thing} />;
    case "person":
      return (
        <span className="flex min-w-0 items-center gap-2">
          <Avatar name={item.name} size="xs" decorative />
          <bdi className="truncate">{item.name}</bdi>
        </span>
      );
    case "page":
      return (
        <span className="flex min-w-0 items-center gap-2">
          {item.thing.icon !== null && <span aria-hidden="true">{item.thing.icon}</span>}
          <bdi className="truncate">{item.name}</bdi>
        </span>
      );
  }
}

interface OfferRowProps {
  offer: Offer<Choosable>;
  id: string;
  isActive: boolean;
  onPoint: () => void;
  onPick: () => void;
}

function OfferRow({ offer, id, isActive, onPoint, onPick }: OfferRowProps) {
  return (
    <button
      type="button"
      id={id}
      role="option"
      // The keys are those of the field, which keeps the focus.
      tabIndex={-1}
      aria-selected={offer.is === "item" && offer.chosen}
      onPointerMove={onPoint}
      onMouseDown={(event) => event.preventDefault()}
      onClick={onPick}
      className={cx(
        "flex min-h-control w-full cursor-default items-center gap-2 rounded-sm px-2 py-1 text-start outline-none select-none",
        isActive && "bg-hover",
      )}
    >
      {offer.is === "item" ? (
        <>
          <span className="flex min-w-0 flex-1">
            <ChoiceLook item={offer.item} />
          </span>
          {offer.chosen && <Icon icon={Check} size="sm" className="text-accent-text" />}
        </>
      ) : (
        <>
          <Icon icon={Plus} size="sm" className="text-ink-muted" />
          <span className="min-w-0 truncate">
            Make <bdi className="font-medium">“{offer.name}”</bdi>
          </span>
        </>
      )}
    </button>
  );
}

const placeholders = {
  person: "Find a person",
  relation: "Find a page",
} as const;

const askFor = (kind: string, mayMake: boolean): string => {
  if (kind === "person" || kind === "relation") return placeholders[kind];
  const what = kind === "tags" ? "a tag" : "an option";
  return mayMake ? `Find or make ${what}` : `Find ${what}`;
};

/** Gives a field the keyboard when it is drawn, with the caret behind what is in it. */
function focusFirst(field: HTMLInputElement | null): void {
  if (field === null || document.activeElement === field) return;
  field.focus({ preventScroll: true });
}

interface ChoiceEditorProps extends Omit<Editing, "onTyped" | "onWrong"> {
  anchor: Element | null;
}

/**
 * The list for whatever is chosen: options, tags, people, pages. Typing narrows it down, the arrows go through it, and Enter
 * takes what is marked, or makes it. A choice of several stays open, and each press puts something in or takes it out:
 * what was chosen is stored at once, so that no way out of the list loses it.
 */
export function ChoiceEditor({
  property,
  value,
  start,
  label,
  seen,
  anchor,
  mayMake = true,
  onSave,
  onGone,
  onEnd,
}: ChoiceEditorProps) {
  const listId = useId();
  const [typed, setTyped] = useState(start ?? "");
  const [marked, setMarked] = useState<string | null>(null);
  const [chosen, setChosen] = useState(() => chosenIn(value));
  const [making, setMaking] = useState<{ error: unknown } | "pending" | null>(null);
  const isHere = useGone(onGone);
  const { items, make: maker } = useSource(property, typed, seen);
  const make = mayMake ? maker : null;
  const isSeveral = holdsSeveral[property.kind];
  const ids = chosen.map(({ id }) => id);
  const others = chosen.filter(({ id }) => !items.some((item) => item.id === id));
  const offers = offersOf(typed, [...others, ...items], ids, make !== null);
  const at = Math.max(
    0,
    offers.findIndex((offer) => offerId(offer) === marked),
  );

  const choose = (item: Choosable) => {
    const isIn = ids.includes(item.id);
    const rest = isSeveral ? chosen.filter(({ id }) => id !== item.id) : [];
    const next = isIn ? rest : [...rest, item];
    setChosen(next);
    onSave(valueOf(property.kind, next, value));
    setTyped("");
    // An option that was long in the making is chosen all the same, and closes nothing that was opened since.
    if (!isSeveral && isHere.current) onEnd("stay");
  };
  const pick = (offer: Offer<Choosable> | undefined) => {
    if (offer === undefined || making === "pending") return;
    if (offer.is === "item") {
      choose(offer.item);
      return;
    }
    setMaking("pending");
    make?.(offer.name).then(
      (item) => {
        setMaking(null);
        choose(item);
      },
      (error: unknown) => {
        setMaking({ error });
        if (isHere.current) return;
        showToast({
          title: `“${offer.name}” was not put into ${label}`,
          description: errorMessage(error),
          tone: "danger",
          timeout: 0,
        });
      },
    );
  };
  const mark = (by: 1 | -1) => {
    const offer = offers[marked === null && by === 1 ? 0 : nextIn(at, by, offers.length)];
    setMarked(offer === undefined ? null : offerId(offer));
  };
  const keys: Partial<Record<string, (event: KeyboardEvent) => void>> = {
    ArrowDown: () => mark(1),
    ArrowUp: () => mark(-1),
    // Without a word and without a mark there is nothing that somebody has meant.
    Enter: () => (typed === "" && marked === null ? onEnd("down") : pick(offers[at])),
    Tab: ({ shiftKey }) => onEnd(shiftKey ? "before" : "next"),
  };
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.nativeEvent.isComposing) return;
    const last = chosen.at(-1);
    if (event.key === "Backspace" && typed === "" && !event.repeat && last !== undefined) {
      if (making !== "pending") choose(last);
      return;
    }
    const act = keys[event.key];
    if (act === undefined) return;
    event.preventDefault();
    act(event);
  };
  return (
    <PopoverAt anchor={anchor} aria-label={label} onClose={() => onEnd("stay")} className="w-64">
      <input
        // At once, and not when the list has been placed: what is typed meanwhile belongs in here.
        ref={focusFirst}
        type="text"
        role="combobox"
        aria-label={label}
        aria-expanded={offers.length > 0}
        aria-controls={listId}
        aria-autocomplete="list"
        aria-activedescendant={offers.length > 0 ? `${listId}-${at}` : undefined}
        autoComplete="off"
        spellCheck={false}
        dir="auto"
        placeholder={askFor(property.kind, make !== null)}
        value={typed}
        onChange={(event) => {
          setTyped(event.target.value);
          setMarked(null);
          setMaking(null);
        }}
        onKeyDown={onKeyDown}
        className="h-control w-full border-b border-line bg-transparent px-2 text-sm outline-none pointer-coarse:text-body"
      />
      <div
        id={listId}
        role="listbox"
        aria-label={property.name}
        aria-multiselectable={isSeveral}
        className="mt-1 max-h-64 overflow-y-auto"
      >
        {offers.map((offer, index) => (
          <OfferRow
            key={offerId(offer)}
            id={`${listId}-${index}`}
            offer={offer}
            isActive={index === at && (marked !== null || typed !== "")}
            onPoint={() => setMarked(offerId(offer))}
            onPick={() => pick(offer)}
          />
        ))}
      </div>
      {offers.length === 0 && (
        <p className="px-2 py-1.5 text-xs text-ink-muted">
          {typed === "" && make !== null ? "Type a name to make the first one." : "Nothing found."}
        </p>
      )}
      {typeof making === "object" && making !== null && (
        <FormError className="m-1">{errorMessage(making.error)}</FormError>
      )}
    </PopoverAt>
  );
}
