import { useState } from "react";

import type { Import, ImportLeft, ImportStatus } from "@/api/types";
import { Confirm } from "@/features/settings";
import { Button } from "@/ui";

import { Discard } from "./Discard";
import { counted, many } from "./numbers";
import { Bar, Figures, Prose, StepHeading, type Figure } from "./parts";
import { useCancel, useShow } from "./use-import";
import { Stale } from "./Waiting";
import { problemWords } from "./problem-words";

/**
 * Somebody else's import, as an admin of the workspace sees it: that it is there, whose it is,
 * how far it is and how much. Never a title, a label or the name of the file, which are about
 * what that person writes. An admin can stop it or discard it, and nothing else.
 */

/** What it is, in a line. `name` is whose, as it reads in a sentence. */
function headingOf(status: ImportStatus, name: string): string {
  switch (status.is) {
    case "uploading":
      return `${name} is uploading an export`;
    case "analysing":
      return `Zettel is reading an export of ${name}`;
    case "ready":
      return `An export of ${name} waits to be imported`;
    case "running":
      return `An import of ${name} is running`;
    case "done":
      return `An import of ${name} is done`;
    case "failed":
      return `An import of ${name} failed`;
    case "cancelled":
      return status.left.is === "nothing"
        ? `An upload of ${name} was discarded`
        : `An import of ${name} was stopped`;
  }
}

/** How much it made before it ended, as a sentence. */
function leftWords(left: ImportLeft): string {
  if (left.is === "nothing") return "Nothing was imported.";
  return left.made === 0
    ? "None of its notes had become a page."
    : `${many(left.made, "page", "pages")} had been made until then, and stay.`;
}

/** How much there is, in numbers that say nothing of what the notes are about. */
function figuresOf(status: ImportStatus): Figure[] {
  switch (status.is) {
    case "ready": {
      const { report } = status;
      return [
        { what: "Notes in the export", count: counted(report.notes_in_export) },
        { what: "Notes that become pages", count: counted(report.importable) },
        { what: "Notes that are left out", count: counted(report.skipped) },
        { what: "Files and pictures", count: counted(report.files) },
      ];
    }
    case "done": {
      const { outcome } = status;
      return [
        { what: "Pages that were made", count: counted(outcome.imported) },
        { what: "Notes that were here already", count: counted(outcome.existing) },
        { what: "Pages without their text", count: counted(outcome.failed) },
        { what: "Notes that were left out", count: counted(outcome.skipped) },
      ];
    }
    case "uploading":
    case "analysing":
    case "running":
    case "failed":
    case "cancelled":
      return [];
  }
}

/** What is said under the heading, for the states that have something to say. */
function saidOf(status: ImportStatus): string | null {
  switch (status.is) {
    case "failed":
      return `${problemWords[status.problem].title}. ${leftWords(status.left)}`;
    case "cancelled":
      return leftWords(status.left);
    case "uploading":
    case "analysing":
    case "ready":
    case "running":
    case "done":
      return null;
  }
}

/** Stops an import that runs, after a question. */
function Stop({ shown }: { shown: Import }) {
  const [asking, setAsking] = useState(false);
  const stop = useCancel("The import was not stopped.", "We don't know if the import was stopped.");
  return (
    <>
      <Button onClick={() => setAsking(true)}>Stop import…</Button>
      {asking && (
        <Confirm
          tone="danger"
          title="Stop this import?"
          description="It stops after the notes it is working on now. The pages that are made by then stay where they are: nothing is taken back. The rest of the export is not imported."
          confirmLabel="Stop import"
          change={stop}
          input={shown}
          onClose={() => setAsking(false)}
        />
      )}
    </>
  );
}

/** What an admin can do with it, in the state it is in. */
function Actions({ shown }: { shown: Import }) {
  switch (shown.status.is) {
    case "uploading":
    case "analysing":
    case "ready":
      return <Discard shown={shown} whose="theirs" variant="outline" />;
    case "running":
      return <Stop shown={shown} />;
    case "done":
    case "failed":
    case "cancelled":
      return null;
  }
}

export interface TheirsProps {
  shown: Import;
  stale: boolean;
}

export function Theirs({ shown, stale }: TheirsProps) {
  const show = useShow();
  const { status } = shown;
  const name = shown.by?.display_name ?? "somebody whose account was deleted";
  const figures = figuresOf(status);
  const said = saidOf(status);
  return (
    <div className="flex flex-col gap-4">
      <StepHeading>
        <bdi>{headingOf(status, name)}</bdi>
      </StepHeading>
      <Prose muted>
        It is not yours. As an admin you see that it is there and how much it is, and you can stop
        or discard it. Which notes, labels and file it is about is for whoever uploaded it.
      </Prose>
      {said !== null && <Prose>{said}</Prose>}
      {status.is === "running" && (
        <>
          <Bar
            label="Import"
            value={status.done}
            max={status.total}
            text={`${counted(status.done)} of ${many(status.total, "note", "notes")}`}
          />
          <p className="max-w-[36rem] text-base tabular-nums">
            {counted(status.done)} of {many(status.total, "note", "notes")}
          </p>
        </>
      )}
      {figures.length > 0 && <Figures figures={figures} />}
      {stale && <Stale what="how far it is" />}
      <div className="flex flex-wrap items-center gap-2">
        <Actions shown={shown} />
        <Button variant="ghost" onClick={() => show(null)}>
          Back to the start
        </Button>
      </div>
    </div>
  );
}
