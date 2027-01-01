import { EmojiPicker, type EmojiData, type EmojiPickerListComponents } from "frimousse";

import { Button } from "@/ui";
import { textInput } from "@/ui/recipes";

import { focusStill } from "@/lib/focus";
import { draws } from "./draws";
import { readTable, supportedOnly } from "./emoji-table";

/**
 * Every emoji this device can draw. The table is a chunk of its own, fetched when the picker is
 * first shown, and never from another server.
 */
async function emojiData(): Promise<EmojiData> {
  const { default: table } = await import("./emoji.tsv?raw");
  return supportedOnly(readTable(table), draws);
}

/** Asks for the table ahead of the picker, as soon as somebody points at its button. */
export function prepareEmoji(): void {
  void import("./emoji.tsv?raw").catch(() => undefined);
}

/** As many as fit a narrow phone with each one large enough for a finger. */
const COLUMNS = 7;

/**
 * The library counts rows and columns from zero, and ARIA from one. A row keeps its number all the same,
 * because the arrow keys find it by that; only the zero, which no row may have, is left out.
 */
const components: EmojiPickerListComponents = {
  CategoryHeader: ({ category, ...props }) => (
    <div {...props} className="bg-surface px-1 pt-3 pb-1.5 text-xs font-semibold text-ink-faint">
      {category.label}
    </div>
  ),
  Row: ({ children, "aria-rowindex": row, ...props }) => (
    <div {...props} aria-rowindex={row === 0 ? undefined : row} className="scroll-my-1.5">
      {children}
    </div>
  ),
  Emoji: ({ emoji, "aria-colindex": column = 0, ...props }) => (
    <button
      {...props}
      role="gridcell"
      aria-colindex={column + 1}
      className="grid size-9 place-items-center rounded-sm text-[1.375rem] leading-none data-[active]:bg-hover pointer-coarse:size-10"
    >
      {emoji.emoji}
    </button>
  ),
};

/** Gives the search field the focus when it is drawn. One function, so it runs once a field. */
const takeFocus = (field: HTMLInputElement | null) => focusStill(field);

const note = "absolute inset-0 grid place-items-center px-4 text-center text-sm text-ink-muted";

export interface IconPickerProps {
  onPick: (emoji: string) => void;
  /** Takes the icon away, or `null` when the page has none. */
  onRemove: (() => void) | null;
}

/**
 * Every emoji, to search by name and to choose one as the icon of a page. The arrow keys move
 * from the search field through the emoji, and Enter takes the one that is marked.
 */
export function IconPicker({ onPick, onRemove }: IconPickerProps) {
  return (
    <EmojiPicker.Root
      columns={COLUMNS}
      resolveEmojiData={emojiData}
      onEmojiSelect={({ emoji }) => onPick(emoji)}
      className="flex h-[22rem] max-h-[70dvh] w-fit flex-col"
    >
      <div className="mb-1 flex items-center gap-2">
        {/* The popup opens before this code is there, the first time: the field takes the focus
            when it arrives, as it has it on every later opening. */}
        <EmojiPicker.Search
          ref={takeFocus}
          aria-label="Search emoji"
          placeholder="Search emoji"
          className={textInput}
        />
        {onRemove !== null && (
          <Button variant="ghost" onClick={onRemove}>
            Remove
          </Button>
        )}
      </div>
      <EmojiPicker.Viewport className="relative min-h-0 flex-1 outline-none">
        <EmojiPicker.Loading className={note}>Loading emoji…</EmojiPicker.Loading>
        <EmojiPicker.Empty className={note}>No emoji is called that.</EmojiPicker.Empty>
        <EmojiPicker.List className="select-none" components={components} />
      </EmojiPicker.Viewport>
    </EmojiPicker.Root>
  );
}
