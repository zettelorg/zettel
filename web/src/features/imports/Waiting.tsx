import type { Import } from "@/api/types";
import { Callout, Spinner } from "@/ui";

import { ExportTitle, Prose, StepHeading } from "./parts";
import { Discard } from "./Discard";

/** Said next to anything that is asked for again and again, when the last question failed. */
export function Stale({ what }: { what: string }) {
  return (
    <Callout tone="warn" className="max-w-[36rem]">
      The server could not be asked {what} just now. This page asks again every few seconds, and
      shows what it knew last.
    </Callout>
  );
}

export interface WaitingProps {
  shown: Import;
  /** Whether the server reads the file now, or still gets it from another window. */
  what: "reading" | "arriving";
  stale: boolean;
}

/** While the server works by itself before the report: nothing to do but wait, or give up. */
export function Waiting({ shown, what, stale }: WaitingProps) {
  return (
    <div className="flex flex-col gap-4">
      <StepHeading>
        {what === "reading" ? "Reading the export" : "The export is arriving"}
      </StepHeading>
      <p className="flex max-w-[36rem] items-start gap-2.5 text-base text-pretty">
        <Spinner label={null} className="mt-0.5 shrink-0 text-accent-text" />
        <span>
          {what === "reading" ? (
            <>
              Zettel is going through <ExportTitle file={shown.file} /> to see what is in it. For a
              large export this takes a few minutes.
            </>
          ) : (
            <>
              <ExportTitle file={shown.file} first /> is being uploaded from another tab or another
              device. How far it is shows there.
            </>
          )}
        </span>
      </p>
      <Prose muted>
        You can leave this page or close the window. The report waits here for you, and nothing is
        imported until you start it.
      </Prose>
      {stale && <Stale what="how far it is" />}
      <div>
        <Discard shown={shown} whose="mine" label="Discard this upload…" />
      </div>
    </div>
  );
}
