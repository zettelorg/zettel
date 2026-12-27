import { Plus } from "lucide-react";
import { useRef, type Ref } from "react";

import { cx, Icon, VisuallyHidden } from "@/ui";

import { offerKey, type Offer } from "./offers";
import { TagChip } from "./TagChip";
import { usePicker, type PickerOptions } from "./use-picker";

export interface TagPickerProps extends PickerOptions {
  /** What the field is for, as a screen reader says it: "Add a tag". */
  label: string;
  placeholder: string;
  ref?: Ref<HTMLInputElement>;
  className?: string;
}

function OfferRow({ offer }: { offer: Offer }) {
  if (offer.kind === "tag") return <TagChip tag={offer.tag} />;
  return (
    <>
      <span className="flex shrink-0 items-center gap-1 text-ink-muted">
        <Icon icon={Plus} size="sm" />
        New tag
      </span>
      <TagChip tag={offer} />
    </>
  );
}

/**
 * A field that finds a tag by a part of its name, and makes one under the name that was typed
 * where the person may. It is a combobox: the arrow keys go through the offers, Enter takes one,
 * Escape gives up. The list floats over what is below the field, so nothing moves when it opens.
 */
export function TagPicker({ label, placeholder, ref, className, ...options }: TagPickerProps) {
  const frame = useRef<HTMLDivElement>(null);
  const picker = usePicker(options, frame);
  const { active, offers, note } = picker;
  return (
    <div ref={frame} className={cx("relative min-w-0", className)}>
      <input
        ref={ref}
        type="text"
        role="combobox"
        aria-label={label}
        aria-expanded={picker.isOpen}
        aria-controls={picker.listId}
        aria-autocomplete="list"
        aria-activedescendant={
          picker.isOpen && active !== null ? picker.optionId(active) : undefined
        }
        autoComplete="off"
        autoCapitalize="off"
        spellCheck={false}
        dir="auto"
        placeholder={placeholder}
        value={picker.typed}
        onChange={(event) => picker.type(event.target.value)}
        // Not when the focus arrives by itself, as after a tag was taken off: the list would cover
        // the text below for no reason, and a phone would bring up its keyboard.
        onClick={picker.open}
        onBlur={picker.leave}
        onKeyDown={picker.onKeyDown}
        className="h-6 w-full min-w-0 rounded-xs bg-transparent px-1 text-sm text-ink outline-offset-0 pointer-coarse:h-9 pointer-coarse:text-body"
      />
      <div
        // Kept in the page while it is closed, so that the field always points at its list.
        hidden={!picker.isOpen}
        className={cx(
          "absolute top-full z-10 mt-1 w-64 max-w-[calc(100vw-2*var(--page-gutter))] animate-rise rounded-md border border-line bg-surface p-1 text-sm shadow-md",
          picker.side === "start" ? "start-0" : "end-0",
        )}
      >
        <div
          id={picker.listId}
          role="listbox"
          aria-label="Tags"
          className="max-h-64 overflow-y-auto empty:hidden"
        >
          {offers.map((offer, at) => (
            <button
              key={offerKey(offer)}
              id={picker.optionId(at)}
              type="button"
              role="option"
              // Not a stop of its own: the keys are the field's, which says which offer they are on.
              tabIndex={-1}
              aria-selected={at === active}
              // The field keeps the focus: a press on an offer must not take it away.
              onMouseDown={(event) => event.preventDefault()}
              onPointerMove={() => picker.point(at)}
              onClick={() => picker.pick(offer)}
              className="flex min-h-control w-full cursor-default items-center gap-2 rounded-sm px-1.5 py-1 text-start outline-none aria-selected:bg-hover pointer-coarse:min-h-10"
            >
              <OfferRow offer={offer} />
            </button>
          ))}
        </div>
        {/* For the eye. A screen reader gets it below, where it is said when it appears. */}
        <p
          aria-hidden="true"
          className="px-1.5 py-1 text-xs text-pretty text-ink-muted empty:hidden"
        >
          {note}
        </p>
      </div>
      {/* Always in the page, so that a reason that appears in it is said: why what was typed is
          not among the offers. */}
      <VisuallyHidden>
        <span role="status">{picker.isOpen ? note : null}</span>
      </VisuallyHidden>
    </div>
  );
}
