import { useState } from "react";

import type { Import } from "@/api/types";
import { Confirm } from "@/features/settings";
import { Button } from "@/ui";

import { many } from "./numbers";
import { Part, Prose } from "./parts";
import { useDropRecord } from "./use-import";

export interface RecordProps {
  shown: Import;
  /** What it takes up. 0: somebody has deleted it. */
  mib: number;
}

/**
 * What the server keeps of an export beside the pages, and the way to delete it. It takes room in
 * the workspace, and nobody would know of it otherwise.
 */
export function Record({ shown, mib }: RecordProps) {
  const [asking, setAsking] = useState(false);
  const drop = useDropRecord();
  const isGone = mib === 0 || drop.isSuccess;
  return (
    <Part title="What is kept of the export">
      {isGone ? (
        <Prose muted>Nothing is kept of this export any more. Your pages are all there is.</Prose>
      ) : (
        <>
          <Prose>
            Zettel keeps the addresses and texts that the report names, for you alone. An export of
            Trilium also says more about a note than a page can show yet, such as labels with a
            value and relations: these are kept so that they can become properties of the pages
            later. All of it takes up {many(mib, "MiB", "MiB")} of the workspace.
          </Prose>
          <div>
            <Button onClick={() => setAsking(true)}>Delete what is kept…</Button>
          </div>
        </>
      )}
      {asking && (
        <Confirm
          tone="danger"
          title="Delete what is kept of this export?"
          description="The pages stay as they are. The report does not name addresses and texts any more, and labels with a value and relations of Trilium cannot become properties later, unless you upload the export again."
          confirmLabel="Delete"
          change={drop}
          input={shown}
          onClose={() => setAsking(false)}
        />
      )}
    </Part>
  );
}
