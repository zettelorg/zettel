import { useRef, useState } from "react";

import type { PageId, Tag, TagId } from "@/api/types";
import { Failures, useNamesToAdd } from "@/features/changes";
import { useNewPress } from "@/lib/one-press";
import { VisuallyHidden } from "@/ui";

import { focusStill } from "@/lib/focus";
import { TagChip } from "./TagChip";
import { TagPicker } from "./TagPicker";
import { usePageTags } from "./use-page-tags";

export interface PageTagsProps {
  page: PageId;
  /** Whether the reader may put tags on the page and take them off. */
  editable: boolean;
  /** What the row is called, where two of them are on the screen. */
  label?: string;
}

/** One quiet line where the tags would be, with the way to ask again. */
function NotLoaded({ onRetry }: { onRetry: () => void }) {
  return (
    <p className="mt-3 text-xs text-ink-faint">
      The tags of this page could not be loaded.{" "}
      <button
        type="button"
        onClick={onRetry}
        className="rounded-xs underline underline-offset-2 hover:text-ink-muted"
      >
        Try again
      </button>
    </p>
  );
}

/**
 * The tags of a page, under its title. Each leads to the pages that have it. Whoever may change
 * the page adds one by typing its name and Enter, one after another without leaving the field.
 * Backspace in the empty field marks the last tag, and pressed again takes it off. Taking one
 * off moves the mark or the focus to its neighbour, so each of these needs a press of its own: a
 * key that is held, on the field or on the button of a tag, takes one tag at most. A reader of a
 * page without tags sees nothing here.
 */
export function PageTags({ page, editable, label = "Tags" }: PageTagsProps) {
  const field = useRef<HTMLInputElement>(null);
  const names = useNamesToAdd(`tag-on:${page}`);
  const tags = usePageTags(page, editable, names.ended);
  const list = useRef<HTMLUListElement>(null);
  const press = useNewPress();
  /** The tag that the next Backspace takes off. */
  const [marked, setMarked] = useState<TagId | null>(null);
  const { shown } = tags;
  if (tags.failed !== null) return <NotLoaded onRetry={tags.failed.retry} />;
  if (!editable && shown.length === 0) return null;
  const last = shown.at(-1)?.tag;
  /** The last tag, while it is the one that is marked. */
  const toRemove = last?.id === marked ? last : undefined;

  /** Takes a tag off by its button, which goes with it: the focus moves to the one beside it. */
  const removeAt = (tag: Tag, at: number) =>
    press.act(() => {
      const chips = list.current?.children;
      const beside = chips?.[at + 1] ?? chips?.[at - 1];
      // Not into the field while another tag is there: on a phone that brings up the keyboard.
      focusStill(beside?.querySelector("button") ?? field.current);
      tags.forget();
      tags.remove(tag);
    });
  const backspace = () =>
    press.act(() => {
      if (toRemove === undefined) {
        setMarked(last?.id ?? null);
        // What was said before is old by now, and is not said again when the mark goes.
        tags.hush();
        return;
      }
      setMarked(null);
      tags.forget();
      tags.remove(toRemove);
    });
  return (
    <section aria-label={label} className="mt-3" onKeyDownCapture={press.key}>
      <div className="flex flex-wrap items-center gap-1.5">
        <ul ref={list} className="contents">
          {shown.map(({ tag, provisional }, at) => (
            <li key={tag.id} className="flex max-w-[min(100%,16rem)] min-w-0">
              <TagChip
                tag={tag}
                to={provisional ? undefined : tag.id}
                marked={tag.id === toRemove?.id}
                onRemove={editable ? () => removeAt(tag, at) : undefined}
              />
            </li>
          ))}
        </ul>
        {editable && (
          <TagPicker
            ref={field}
            label="Add a tag"
            placeholder={shown.length === 0 ? "Add a tag" : "Add another"}
            tags={tags.all}
            taken={shown.map(({ tag }) => tag.id)}
            may={tags.may}
            typed={names.typed}
            onTyped={names.type}
            onPick={(offer) => {
              tags.forget();
              // One that is there already is chosen, and not typed.
              if (offer.kind === "new") names.sent(offer.name);
              tags.add(offer);
            }}
            onBackspace={backspace}
            onElse={() => setMarked(null)}
            className="min-w-28 flex-1"
          />
        )}
      </div>
      {tags.failures.length > 0 && (
        <div className="mt-2 [&>p]:mb-1.5">
          <Failures of={tags.failures} />
        </div>
      )}
      <VisuallyHidden>
        <span role="status">
          {toRemove === undefined
            ? tags.said
            : `Press Backspace again to remove the tag ${toRemove.name}.`}
        </span>
      </VisuallyHidden>
    </section>
  );
}
