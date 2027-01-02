import { useState } from "react";

import type { Import, ImportLeft, ImportOutcome, ImportProblem, ImportReport } from "@/api/types";
import { When } from "@/features/settings";
import { Button, Callout } from "@/ui";

import { Items, Reasons } from "./Items";
import { counted, many } from "./numbers";
import { ExportTitle, Figures, Folded, Part, Prose, StepHeading, type Figure } from "./parts";
import { Record as Kept } from "./Record";
import { outcomeGap } from "./report-math";
import { RootLink } from "./Running";
import { sourceWords } from "./source-words";
import { useShow } from "./use-import";
import { Warnings } from "./Warnings";
import { problemWords } from "./problem-words";

/** Leads back to the first step, to bring over another export. */
function Another({ label }: { label: string }) {
  const show = useShow();
  return (
    <div>
      <Button onClick={() => show(null)}>{label}</Button>
    </div>
  );
}

/** What became of the notes, each in exactly one line, and the whole they add up to. */
function outcomeFigures(outcome: ImportOutcome, report: ImportReport): Figure[] {
  const { notes, Notes } = sourceWords[report.source];
  const lines: (Figure & { n: number })[] = [
    { what: "Pages that were made", count: counted(outcome.imported), n: outcome.imported },
    {
      what: `${Notes} that were here already`,
      note: "An earlier import had brought them over. Their pages were left as they are.",
      count: counted(outcome.existing),
      n: outcome.existing,
    },
    {
      what: "Pages without their text",
      note: `The content of these ${notes} could not be read, or no page can hold it. Their pages are there, with the original as a file if there is one.`,
      count: counted(outcome.failed),
      n: outcome.failed,
    },
    { what: `${Notes} that were left out`, count: counted(outcome.skipped), n: outcome.skipped },
  ];
  // A line about nothing says nothing, but for the pages that were made.
  const shown = lines.filter(({ n }, at) => at === 0 || n > 0);
  return [
    ...shown.map(({ what, note, count }) => ({ what, note, count })),
    { what: `${Notes} in the export`, count: counted(report.notes_in_export) },
  ];
}

export interface DoneProps {
  shown: Import;
  status: Extract<Import["status"], { is: "done" }>;
}

/** The result: what was made, what was not, and where to find it. */
export function Done({ shown, status }: DoneProps) {
  const { outcome, report, root_page_id: root } = status;
  const gap = outcomeGap(outcome, report);
  const words = sourceWords[report.source];
  return (
    <div className="flex flex-col gap-8">
      <div className="flex flex-col gap-3">
        <StepHeading>Your {words.notes} are here</StepHeading>
        <p className="max-w-[36rem] text-body leading-body text-pretty">
          <span className="font-semibold tabular-nums">{counted(outcome.imported)}</span>{" "}
          {outcome.imported === 1 ? "page was" : "pages were"} made from{" "}
          <ExportTitle file={shown.file} />, <When at={status.at} form="relative" />. They are under{" "}
          <RootLink page={root} />.
        </p>
        <Prose muted>
          The export itself is not kept on the server. Keep your file, and the {words.notes} where
          they come from, until you have looked through the pages.
        </Prose>
      </div>
      <Part title={`What became of the ${words.notes}`}>
        <Figures figures={outcomeFigures(outcome, report)} />
        {gap !== null && (
          <Callout tone="warn" title="These numbers do not add up" className="max-w-[36rem]">
            <p className="mt-0.5 text-pretty text-ink-muted">{gap}</p>
          </Callout>
        )}
      </Part>
      {outcome.failed > 0 && (
        <Part title="Pages without their text">
          <Items of={shown.id} which={{ state: "failed" }} label="Pages without their text" />
        </Part>
      )}
      {outcome.skipped > 0 && (
        <Part title={`${words.Notes} that were left out, and why`}>
          <Reasons counts={report.skipped_by} />
          <Folded
            show={`Show the ${many(outcome.skipped, words.note, words.notes)} one by one`}
            hide={`Hide the ${words.notes}`}
          >
            <Items
              of={shown.id}
              which={{ state: "skipped" }}
              label={`${words.Notes} that were left out`}
            />
          </Folded>
        </Part>
      )}
      <Warnings of={shown.id} warnings={outcome.warnings} title="What differs from the original" />
      {/* Of any other export something is kept only if the report has something to name. */}
      {report.source === "trilium" ? (
        <Kept shown={shown} mib={report.record_mib} />
      ) : (
        <KeptOfLeft shown={shown} mib={report.record_mib} />
      )}
      <Another label="Import another export" />
    </div>
  );
}

/** As long as there is something, and then that it is gone, for whoever has just deleted it. */
function KeptOfLeft({ shown, mib }: { shown: Import; mib: number }) {
  const [wasThere] = useState(mib > 0);
  return wasThere && <Kept shown={shown} mib={mib} />;
}

/** What an import that did not get through has left behind, and that another one goes on from there. */
function Left({ shown, left }: { shown: Import; left: ImportLeft }) {
  if (left.is === "nothing") {
    return <Prose muted>Nothing was imported, and nothing in the workspace was changed.</Prose>;
  }
  return (
    <>
      <Prose>
        {left.made === 0
          ? "None of its notes had become a page yet."
          : `${many(left.made, "page", "pages")} had been made until then.`}{" "}
        What there is stays under <RootLink page={left.root_page_id} />.
      </Prose>
      <Prose muted>
        If you import the same export again, the notes that have a page already are left as they
        are, and only the others are added.
      </Prose>
      <KeptOfLeft shown={shown} mib={left.record_mib} />
    </>
  );
}

export interface CancelledProps {
  shown: Import;
  left: ImportLeft;
}

/** An import that was given up: before it started, or part-way. */
export function Cancelled({ shown, left }: CancelledProps) {
  const isUnstarted = left.is === "nothing";
  return (
    <div className="flex flex-col gap-4">
      <StepHeading>
        {isUnstarted ? "This upload was discarded" : "This import was stopped"}
      </StepHeading>
      <Prose>
        {isUnstarted ? (
          <>
            The upload of <ExportTitle file={shown.file} /> was removed from the server.
          </>
        ) : (
          <>
            The import of <ExportTitle file={shown.file} /> was stopped before it was through. The
            rest of the export was not imported.
          </>
        )}
      </Prose>
      <Left shown={shown} left={left} />
      <Another label={isUnstarted ? "Start over" : "Import an export"} />
    </div>
  );
}

const againLabels: Record<(typeof problemWords)[ImportProblem]["again"], string> = {
  same_file: "Upload the file again",
  new_export: "Choose another file",
  ask_admin: "Choose another file",
};

export interface FailedProps {
  shown: Import;
  status: Extract<Import["status"], { is: "failed" }>;
}

/** An import that failed as a whole: what was wrong, what that means, and what to do next. */
export function Failed({ shown, status: { problem, left } }: FailedProps) {
  const { title, text, again } = problemWords[problem];
  return (
    <div className="flex flex-col gap-4">
      <StepHeading>{title}</StepHeading>
      <Prose>
        {left.is === "pages" ? (
          <>
            The import of <ExportTitle file={shown.file} /> did not get through.
          </>
        ) : (
          <>
            <ExportTitle file={shown.file} first /> was not imported.
          </>
        )}{" "}
        {text}
      </Prose>
      <Left shown={shown} left={left} />
      <Another label={againLabels[again]} />
    </div>
  );
}
