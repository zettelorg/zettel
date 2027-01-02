import type { Import, ImportFile, ImportReport } from "@/api/types";
import { Callout } from "@/ui";

import { Items, Reasons } from "./Items";
import { counted, many } from "./numbers";
import { ExportTitle, Figures, Folded, Part, StepHeading, type Figure } from "./parts";
import { reportGaps } from "./report-math";
import { Choices } from "./ReportChoices";
import { Stale } from "./Waiting";
import { Warnings } from "./Warnings";
import { sourceWords } from "./source-words";
import { typeName } from "./note-words";

/** What comes along beside the notes, and what does not, as lines with their numbers. */
function alsoFigures(report: ImportReport, existing: number): Figure[] {
  const { notes, Notes } = sourceWords[report.source];
  const figures: Figure[] = [];
  if (existing > 0) {
    figures.push({
      what: `${Notes} that are here already`,
      note: "An earlier import has brought them over. Their pages stay as they are.",
      count: counted(existing),
    });
  }
  figures.push({ what: "Files and pictures that come along", count: counted(report.files) });
  const { unlinked_attachments: unlinked, copied_attachments: copies } = report;
  if (unlinked + copies > 0) {
    figures.push({
      what: "Files that no page shows",
      ...(copies > 0 && {
        note: `${counted(copies)} of them ${copies === 1 ? "is a copy" : "are copies"} of something that the same note does show. Trilium keeps some pictures twice. Copies are left out.`,
      }),
      count: counted(unlinked + copies),
    });
  }
  if (report.clones > 0) {
    figures.push({
      what: "Further places of notes that are in several places",
      note: "In Trilium a note can be in more than one place. Here it becomes one page, in the first of them.",
      count: counted(report.clones),
    });
  }
  if (report.unresolved_links > 0) {
    figures.push({
      what: `Links to ${notes} that are not imported`,
      note: "Their text stays, without the link.",
      count: counted(report.unresolved_links),
    });
  }
  if (report.kept_attributes > 0) {
    figures.push({
      what: "Labels with a value, relations and the like",
      note: "They are kept with the import, and are not shown in Zettel yet.",
      count: counted(report.kept_attributes),
    });
  }
  return figures;
}

const cell = "py-2 text-end tabular-nums";

/** The notes by their type in the export: how many of each become pages, and how many do not. */
function Types({ report }: { report: ImportReport }) {
  const words = sourceWords[report.source];
  return (
    <div className="max-w-[36rem] overflow-x-auto">
      <table className="w-full border-y border-line text-base">
        <caption className="sr-only">{words.Notes} of the export by their type</caption>
        <thead>
          <tr className="border-b border-line text-sm text-ink-muted">
            <th scope="col" className="py-2 text-start font-medium">
              Type
            </th>
            <th scope="col" className="py-2 ps-4 text-end font-medium">
              Become pages
            </th>
            <th scope="col" className="py-2 ps-4 text-end font-medium">
              Left out
            </th>
          </tr>
        </thead>
        <tbody className="divide-y divide-line">
          {report.by_type.map(({ note_type, importable, skipped }) => (
            <tr key={note_type}>
              <th scope="row" className="py-2 text-start font-normal">
                <bdi>{typeName(note_type)}</bdi>
              </th>
              <td className={cell}>{counted(importable)}</td>
              <td className={cell}>{counted(skipped)}</td>
            </tr>
          ))}
        </tbody>
        <tfoot>
          <tr className="border-t border-line-strong font-medium">
            <th scope="row" className="py-2 text-start font-medium">
              All {words.notes}
            </th>
            <td className={cell}>{counted(report.importable)}</td>
            <td className={cell}>{counted(report.skipped)}</td>
          </tr>
        </tfoot>
      </table>
    </div>
  );
}

/** The whole of it in one sentence, with numbers that add up. */
export function Summary({ file, report }: { file: ImportFile; report: ImportReport }) {
  const strong = "font-semibold tabular-nums";
  const words = sourceWords[report.source];
  return (
    <p className="max-w-[36rem] text-body leading-body text-balance">
      <ExportTitle file={file} first /> holds{" "}
      <span className={strong}>{many(report.notes_in_export, words.note, words.notes)}</span>.{" "}
      <span className={strong}>{counted(report.importable)}</span>{" "}
      {report.importable === 1 ? "becomes a page" : "become pages"}
      {report.skipped === 0 ? (
        ", and none is left out."
      ) : (
        <>
          , and <span className={strong}>{counted(report.skipped)}</span>{" "}
          {report.skipped === 1 ? "is" : "are"} left out.
        </>
      )}
    </p>
  );
}

export interface ReportProps {
  shown: Import;
  status: Extract<Import["status"], { is: "ready" }>;
  stale: boolean;
}

/**
 * The step before anything is imported: what the export holds, what comes along, what does not
 * and why, what will differ, and the choices that are the person's to make.
 */
export function Report({ shown, status, stale }: ReportProps) {
  const { report } = status;
  const gaps = reportGaps(report);
  const words = sourceWords[report.source];
  return (
    <div className="flex flex-col gap-8">
      <div className="flex flex-col gap-3">
        <StepHeading>What will be imported</StepHeading>
        <Summary file={shown.file} report={report} />
        {gaps.length > 0 && (
          <Callout tone="warn" title="These numbers do not add up" className="max-w-[36rem]">
            {gaps.map((gap) => (
              <p key={gap} className="mt-0.5 text-pretty text-ink-muted">
                {gap}
              </p>
            ))}
          </Callout>
        )}
        {stale && <Stale what="whether this is still so" />}
      </div>
      <Part title={`By type of ${words.note}`}>
        <Types report={report} />
        <Figures
          figures={alsoFigures(report, status.earlier === undefined ? status.existing : 0)}
        />
      </Part>
      {report.skipped > 0 && (
        <Part title={`${words.Notes} that are left out, and why`}>
          <Reasons counts={report.skipped_by} />
          {/* Below the reasons, and closed: a long export has thousands of them, and what is to be
              decided comes after. */}
          <Folded
            show={`Show the ${many(report.skipped, words.note, words.notes)} one by one`}
            hide={`Hide the ${words.notes}`}
          >
            <Items
              of={shown.id}
              which={{ state: "skipped" }}
              label={`${words.Notes} that are left out`}
            />
          </Folded>
        </Part>
      )}
      <Warnings
        of={shown.id}
        warnings={report.warnings}
        title="What will differ from the original"
      />
      <Choices shown={shown} status={status} stale={stale} />
    </div>
  );
}
