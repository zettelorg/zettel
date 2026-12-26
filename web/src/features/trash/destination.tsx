import { useQuery } from "@tanstack/react-query";
import { useId, useState } from "react";

import { errorMessage } from "@/api/errors";
import type { PageId, ParentRef, Space } from "@/api/types";
import { useWorkspace } from "@/app/session";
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
 * page it goes by moving it afterwards. It takes what the tree's page picker takes, which can
 * stand here once it also offers pages.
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
