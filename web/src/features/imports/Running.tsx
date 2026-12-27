import { Link } from "@tanstack/react-router";
import { useState } from "react";

import type { Import, PageId } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { Confirm } from "@/features/settings";
import { pageRef, useTree } from "@/features/tree";
import { Button } from "@/ui";

import { counted, many } from "./numbers";
import { Bar, ExportTitle, Prose, StepHeading } from "./parts";
import { useCancel } from "./use-import";
import { Stale } from "./Waiting";

/** What the page is called that everything is put under, until the tree knows better. */
export const ROOT_TITLE = "Imported from Trilium";

/** A link to the page that an import puts everything under, by the title it has now. */
export function RootLink({ page, children }: { page: PageId; children?: string }) {
  const { slug } = useWorkspace();
  const tree = useTree();
  const node = tree.status === "ready" ? tree.tree.byId.get(page) : undefined;
  const title = node?.title ?? ROOT_TITLE;
  return (
    <Link
      to="/w/$slug/p/$pageRef"
      params={{ slug, pageRef: pageRef({ id: page, title }) }}
      className="rounded-xs font-medium text-accent-text underline underline-offset-[3px]"
    >
      {children ?? <bdi>“{title}”</bdi>}
    </Link>
  );
}

export interface RunningProps {
  shown: Import;
  status: Extract<Import["status"], { is: "running" }>;
  stale: boolean;
}

/** The import as it runs on the server: how far it is, where the pages arrive, and how to stop it. */
export function Running({ shown, status, stale }: RunningProps) {
  const [asking, setAsking] = useState(false);
  const stop = useCancel("The import was not stopped.", "We don't know if the import was stopped.");
  const { done, total, root_page_id: root } = status;
  const far = `${counted(done)} of ${many(total, "note", "notes")}`;
  return (
    <div className="flex flex-col gap-4">
      <StepHeading>
        Importing <ExportTitle file={shown.file} />
      </StepHeading>
      <Bar label="Import" value={done} max={total} text={far} />
      <p className="max-w-[36rem] text-base tabular-nums">{far}</p>
      <Prose>
        The pages arrive under <RootLink page={root} /> as they are made.
      </Prose>
      <Prose muted>
        The import runs on the server and does not need this page. You can close the window or go on
        working, and come back here for the result.
      </Prose>
      {stale && <Stale what="how far it is" />}
      <div>
        <Button onClick={() => setAsking(true)}>Stop import…</Button>
      </div>
      {asking && (
        <Confirm
          tone="danger"
          title="Stop the import?"
          description={`It stops after the notes it is working on now. The pages that are made by then stay where they are: nothing is taken back. The rest of the export is not imported, and to bring it over later you upload the export again.`}
          confirmLabel="Stop import"
          change={stop}
          input={shown}
          onClose={() => setAsking(false)}
        />
      )}
    </div>
  );
}
