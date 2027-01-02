import type { Import, ImportId } from "@/api/types";
import { useMe, useWorkspace } from "@/app/session";
import { LoadFailure, SettingsPage } from "@/features/settings";
import { Button, Callout, Skeleton } from "@/ui";

import { Prose, Stage, StepHeading } from "./parts";
import { Report } from "./Report";
import { Cancelled, Done, Failed } from "./Result";
import { Running } from "./Running";
import { Start } from "./Start";
import { Theirs } from "./Theirs";
import { Uploading } from "./Uploading";
import { useChoice, useImport, useShow, useUpload } from "./use-import";
import { Waiting } from "./Waiting";

const TITLE = "Import";

function Loading() {
  return (
    <div role="status" aria-label="Loading the import" aria-busy="true">
      <Skeleton shape="block" className="h-6 w-56" />
      <Skeleton className="mt-5 w-4/5 max-w-[36rem]" />
      <Skeleton className="mt-4 w-3/5 max-w-[36rem]" />
    </div>
  );
}

/** In place of an import that the address names and the server does not have for the reader. */
function Missing() {
  const show = useShow();
  return (
    <div className="flex flex-col gap-4">
      <StepHeading>This import is not here</StepHeading>
      <Prose>It was removed, or it is somebody else's and only an admin can see it.</Prose>
      <div>
        <Button onClick={() => show(null)}>Back to the start</Button>
      </div>
    </div>
  );
}

/** One import, as far as it is: each state has a step of its own. */
function Step({ shown, stale }: { shown: Import; stale: boolean }) {
  const me = useMe().user_id;
  const { status } = shown;
  // Somebody else's, which an admin may look at: a view of its own, with nothing of its notes.
  if (shown.by?.user_id !== me) return <Theirs shown={shown} stale={stale} />;
  switch (status.is) {
    case "uploading":
      return <Waiting shown={shown} what="arriving" stale={stale} />;
    case "analysing":
      return <Waiting shown={shown} what="reading" stale={stale} />;
    case "ready":
      return <Report shown={shown} status={status} stale={stale} />;
    case "running":
      return <Running shown={shown} status={status} stale={stale} />;
    case "done":
      return <Done shown={shown} status={status} />;
    case "failed":
      return <Failed shown={shown} status={status} />;
    case "cancelled":
      return <Cancelled shown={shown} left={status.left} />;
  }
}

function One({ id, listed }: { id: ImportId; listed: Import | undefined }) {
  const known = useImport(id, listed);
  switch (known.is) {
    case "loading":
      return <Loading />;
    case "missing":
      return <Missing />;
    case "unknown":
      return (
        <LoadFailure
          what="this import"
          error={known.error}
          onRetry={known.retry}
          retrying={known.retrying}
        />
      );
    case "known":
      // Another state is another step: it is drawn anew, and its heading takes the focus.
      return <Step key={known.shown.status.is} shown={known.shown} stale={known.stale} />;
  }
}

function Steps() {
  const upload = useUpload();
  const choice = useChoice();
  // What this tab is sending comes first: the server knows nothing of it that could be shown.
  if (upload.is === "sending") return <Uploading upload={upload} />;
  switch (choice.is) {
    case "loading":
      return <Loading />;
    case "unknown":
      return (
        <LoadFailure
          what="your imports"
          error={choice.error}
          onRetry={choice.retry}
          retrying={choice.retrying}
        />
      );
    case "start":
      return <Start earlier={choice.earlier} ended={upload.is === "ended" ? upload : null} />;
    case "import":
      return <One key={choice.id} id={choice.id} listed={choice.listed} />;
  }
}

/** `/w/$slug/settings/import`: brings the notes of an export into the workspace. */
export function ImportPage() {
  const { role, name } = useWorkspace();
  if (role === "guest") {
    return (
      <SettingsPage title={TITLE}>
        <Callout className="max-w-[36rem]">
          Guests of {name} cannot import notes. A member of the workspace can, into a place that
          they may add pages to.
        </Callout>
      </SettingsPage>
    );
  }
  return (
    <SettingsPage
      title={TITLE}
      description={`Bring notes from Obsidian, Notion, Trilium or a folder of Markdown, or pages from another workspace of Zettel, into ${name}. You see what will come along, and what will not, before anything is imported.`}
    >
      <Stage>
        <Steps />
      </Stage>
    </SettingsPage>
  );
}
