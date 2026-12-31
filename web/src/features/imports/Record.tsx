import { useState } from "react";

import type { Import } from "@/api/types";
import { Confirm } from "@/features/settings";
import { Button } from "@/ui";

import { many } from "./numbers";
import { Part, Prose } from "./parts";
import { useDropRecord } from "./use-import";

export interface RecordProps {
  shown: Import;
  /** What it takes up, or `null` for an import that says nothing of it. */
  mib: number | null;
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
            An export of Trilium says more about a note than a page can show yet, such as labels
            with a value and relations. Zettel keeps that, so that it can become properties of the
            pages later.
            {mib !== null && ` It takes up ${many(mib, "MiB", "MiB")} of the workspace.`}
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
          description="The pages stay as they are. Labels with a value and relations cannot become properties later any more, unless you upload the export again."
          confirmLabel="Delete"
          change={drop}
          input={shown}
          onClose={() => setAsking(false)}
        />
      )}
    </Part>
  );
}
