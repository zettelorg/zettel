import { Check } from "lucide-react";

import { messageAt } from "@/api/form-problem";
import { limits } from "@/api/limits";
import type { BlockColor, Tag } from "@/api/types";
import { Confirm, FormDialog, problemIn } from "@/features/settings";
import { useFormDraft } from "@/lib/form-draft";
import { cx, Icon, tagColors, tagFills, tagInks, TextField } from "@/ui";

import { nameOf, tooLong } from "./names";
import { pagesWith, useDelete, useRename } from "./use-tag";

interface RenameProps {
  tag: Tag;
  onClose: () => void;
}

/** The name of a tag, to type over. What was typed stays when the server refuses it. */
export function RenameTag({ tag, onClose }: RenameProps) {
  const rename = useRename(tag);
  const draft = useFormDraft(`tag:${tag.id}`, (kept) => ({ name: kept.text("name", tag.name) }));
  const typed = draft.fields.name;
  const name = nameOf(typed);
  const isLong = name !== null && tooLong(name);
  const problem = problemIn(
    rename.error,
    { inputs: { name: "name" }, about: { conflict: "name" }, unknown: rename.lost },
    rename.refusals,
  );
  const tooLongWords = `The name of a tag has at most ${limits.tag_name_chars} characters.`;
  return (
    <FormDialog
      title="Rename tag"
      description="The new name shows on every page that has this tag."
      submitLabel="Rename"
      pending={rename.isPending}
      ready={name !== null && !isLong && name !== tag.name}
      error={messageAt(problem, "form")}
      onSubmit={() => {
        if (name !== null) draft.storedBy(rename.mutateAsync(name, { onSuccess: onClose }));
      }}
      onClose={onClose}
      draft={draft}
    >
      <TextField
        label="Name"
        value={typed}
        onValueChange={(next) => draft.change({ name: next })}
        autoComplete="off"
        dir="auto"
        error={isLong ? tooLongWords : messageAt(problem, "name")}
      />
    </FormDialog>
  );
}

const colorNames: Record<BlockColor, string> = {
  grey: "Grey",
  blue: "Blue",
  green: "Green",
  amber: "Amber",
  rose: "Rose",
  violet: "Violet",
};

interface ColorsProps {
  color: BlockColor;
  onChoose: (color: BlockColor) => void;
}

/**
 * The six colours of a tag, one of them chosen. They are radio buttons: the arrow keys go from
 * one to the next, and each says its colour by name, since a fill alone says nothing to some.
 */
export function TagColors({ color, onChoose }: ColorsProps) {
  return (
    <fieldset>
      <legend className="mb-2 text-xs font-semibold text-ink-faint">Colour</legend>
      <div className="flex flex-wrap gap-1.5">
        {tagColors.map((one) => (
          <label
            key={one}
            title={colorNames[one]}
            className={cx(
              "relative grid size-7 cursor-pointer place-items-center rounded-full has-focus-visible:outline-2 has-focus-visible:outline-offset-2 has-focus-visible:outline-accent-text pointer-coarse:size-9",
              tagFills[one],
              tagInks[one],
            )}
          >
            <input
              type="radio"
              name="tag-colour"
              className="absolute inset-0 cursor-pointer appearance-none rounded-full outline-none"
              aria-label={colorNames[one]}
              checked={one === color}
              onChange={() => onChoose(one)}
            />
            {one === color && <Icon icon={Check} size="sm" strokeWidth={3} />}
          </label>
        ))}
      </div>
    </fieldset>
  );
}

interface DeleteProps {
  tag: Tag;
  /** How many pages with the tag are loaded, and whether the server has more. */
  loaded: number;
  hasMore: boolean;
  onClose: () => void;
}

/** The question before a tag is deleted, with the number of pages that lose it. */
export function DeleteTag({ tag, loaded, hasMore, onClose }: DeleteProps) {
  const remove = useDelete(tag);
  const on =
    loaded === 0 && !hasMore
      ? "It is on no page that you can open."
      : `It is on ${pagesWith(loaded, hasMore)} that you can open.`;
  return (
    <Confirm
      tone="danger"
      title={`Delete the tag “${tag.name}”?`}
      description={`${on} It is taken off every page, also off pages that you cannot see. The pages themselves stay as they are. This cannot be undone.`}
      confirmLabel="Delete tag"
      change={remove}
      input={tag}
      onClose={onClose}
    />
  );
}
