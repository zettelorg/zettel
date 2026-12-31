import { Link } from "@tanstack/react-router";
import { useRef } from "react";

import { errorMessage } from "@/api/errors";
import type { ImportStatus } from "@/api/types";
import { useMe, useWorkspace } from "@/app/session";
import { When } from "@/features/settings";
import { showMore } from "@/lib/more-rows";
import { Button, FormError } from "@/ui";

import { Part } from "./parts";
import type { Earlier } from "./use-import";

/** What became of an import, in a few words, for the list of earlier ones. */
function statusWords(status: ImportStatus): string {
  switch (status.is) {
    case "uploading":
      return "Being uploaded";
    case "analysing":
      return "Being read";
    case "ready":
      return "Waiting to be started";
    case "running":
      return "Running";
    case "done":
      return "Imported";
    case "failed":
      return "Failed";
    case "cancelled":
      return status.left.is === "nothing" ? "Discarded" : "Stopped part-way";
  }
}

/** The imports before this one, each leading to its result, and a way to the rest of them. */
export function EarlierImports({ earlier }: { earlier: Earlier }) {
  const { imports, hasMore, asking, failure, more } = earlier;
  const list = useRef<HTMLUListElement>(null);
  const { slug } = useWorkspace();
  const me = useMe().user_id;
  if (imports.length === 0) return null;
  return (
    <Part title="Earlier imports">
      <ul ref={list} className="max-w-[36rem] divide-y divide-line border-y border-line">
        {imports.map((one) => (
          <li key={one.id}>
            <Link
              to="/w/$slug/settings/import"
              params={{ slug }}
              search={{ import: one.id }}
              className="-mx-2 flex flex-wrap items-baseline gap-x-3 gap-y-0.5 rounded-sm px-2 py-2 hover:bg-hover"
            >
              <span className="min-w-0 flex-1 basis-40 truncate">
                {/* The name of the file is its owner's alone: it is the title of a note. */}
                {one.file.is === "shown" && one.by?.user_id === me ? (
                  <bdi className="font-medium">{one.file.name}</bdi>
                ) : (
                  <>
                    An import of <bdi>{one.by?.display_name ?? "an account that was deleted"}</bdi>
                  </>
                )}
              </span>
              <span className="text-sm text-ink-muted">
                {statusWords(one.status)} · <When at={one.created_at} form="relative" />
              </span>
            </Link>
          </li>
        ))}
      </ul>
      {failure !== null && (
        <FormError>The next imports could not be loaded. {errorMessage(failure)}</FormError>
      )}
      {hasMore && (
        <div>
          <Button onClick={() => void showMore(list.current, more)} loading={asking}>
            {failure === null ? "Show more" : "Try again"}
          </Button>
        </div>
      )}
    </Part>
  );
}
