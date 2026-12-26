import { useQuery } from "@tanstack/react-query";
import { useId, useState } from "react";

import { errorMessage } from "@/api/errors";
import type { PageId, ParentRef, Space } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { Confirm, type Refusals } from "@/features/settings";
import { atLeastLevel, spacesQuery } from "@/features/sharing";
import { Button, FormError, Spinner } from "@/ui";

export interface DestinationPickerProps {
  /** Called with the place the person picks. */
  onPick: (parent: ParentRef) => void;
  /** A page that cannot be the place, because it is the one that moves. */
  exclude: PageId | null;
}

/** A page goes only where the reader may add pages. */
const editable = (space: Space) => atLeastLevel(space.level, "edit");

/**
 * Where a page can go. So far that is the top of a space the reader can edit in: under another
 * page it goes by moving it afterwards. It takes what the page picker of the tree takes, which
 * stands here once it offers pages too.
 */
export function DestinationPicker({ onPick }: DestinationPickerProps) {
  const { id } = useWorkspace();
  const name = useId();
  const spaces = useQuery(spacesQuery(id));
  const [picked, setPicked] = useState<Space["id"] | null>(null);
  if (spaces.data === undefined) {
    if (spaces.error === null) {
      return <Spinner label="Loading the places a page can go to" className="mx-auto my-4" />;
    }
    // Not "no place": they are not known.
    return (
      <div className="flex flex-col items-start gap-3">
        <FormError>
          Could not load the places a page can go to. {errorMessage(spaces.error)}
        </FormError>
        <Button onClick={() => void spaces.refetch()} loading={spaces.isRefetching}>
          Try again
        </Button>
      </div>
    );
  }
  const places = spaces.data.filter(editable);
  if (places.length === 0) {
    return (
      <p className="text-sm text-pretty text-ink-muted">
        There is no space you can add pages to. Ask somebody with full access to a space to let you
        edit in it.
      </p>
    );
  }
  return (
    <fieldset className="flex flex-col">
      <legend className="mb-1.5 text-sm font-medium text-ink">Put it at the</legend>
      {places.map((space) => (
        <label
          key={space.id}
          className="flex min-h-control items-center gap-2.5 rounded-sm px-1.5 text-sm text-ink hover:bg-hover"
        >
          <input
            type="radio"
            name={name}
            className="size-4 shrink-0 accent-accent"
            checked={picked === space.id}
            onChange={() => {
              setPicked(space.id);
              onPick({ in: "space", space_id: space.id });
            }}
          />
          <span className="min-w-0 truncate">
            Top of <bdi>{space.name}</bdi>
          </span>
        </label>
      ))}
    </fieldset>
  );
}

/** What a place is called in a sentence, as far as it can be named. */
function usePlaceName(destination: ParentRef): string {
  const { id } = useWorkspace();
  const spaces = useQuery(spacesQuery(id));
  switch (destination.in) {
    case "space":
      return spaces.data?.find((space) => space.id === destination.space_id)?.name ?? "that space";
    case "page":
      return "that page";
  }
}

export interface AccessConsentProps {
  /** The title of the page, as it is. */
  title: string;
  /** Where the page is to go. */
  destination: ParentRef;
  /** Sends the change with the person's consent. The dialog closes when it succeeded. */
  onConfirm: () => Promise<unknown>;
  /** The words for a refusal the screen knows. */
  refusals: Refusals;
  onClose: () => void;
}

/**
 * The question before a page lands where other people can open it than before. A move that
 * changes who can open a page asks the same, so the two share one dialog once the tree has it.
 */
export function AccessConsent({
  title,
  destination,
  onConfirm,
  refusals,
  onClose,
}: AccessConsentProps) {
  const place = usePlaceName(destination);
  const named = title === "" ? "this untitled page" : `“${title}”`;
  return (
    <Confirm
      tone="default"
      title={`Restoring ${named} here changes who can open it`}
      description={`Everyone who can open ${place} will be able to open it, and the pages under it. Whoever could open it only through the place it was in before can no longer open it. People it was shared with by name keep their access.`}
      confirmLabel="Restore and change access"
      notDone="The page is still in the trash."
      onConfirm={onConfirm}
      refusals={refusals}
      onClose={onClose}
    />
  );
}
