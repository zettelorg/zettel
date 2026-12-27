import { Link, useNavigate } from "@tanstack/react-router";
import { FileArchive } from "lucide-react";
import { useRef, useState } from "react";

import type { Import, ImportStatus } from "@/api/types";
import { useMe, useWorkspace } from "@/app/session";
import { refusals, said } from "@/features/changes";
import { When } from "@/features/settings";
import { Button, Callout, cx, FormError, Icon } from "@/ui";

import { checkFiles } from "./file-check";
import { useFileDrop } from "./use-file-drop";
import { bytes } from "./numbers";
import { Part, Prose, StepHeading } from "./parts";
import { importUpload, type UploadEnd, type UploadState } from "./upload-store";
import { useBusyElsewhere } from "./use-import";

const NOTHING_IMPORTED = "Nothing was imported.";

/** What the server said when it would not take the file, in the words of this screen. */
const refused = refusals(
  [
    "import_running",
    "You have another export here that is not finished yet. It is shown here once the server has said which.",
  ],
  [
    "payload_too_large",
    "The file is larger than this server takes for one import. In Trilium, export a part of your notes at a time.",
  ],
  [
    "quota_exceeded",
    "The workspace has no room for a file of this size. An admin of the workspace can make room.",
  ],
);

type Ended = Extract<UploadState, { is: "ended" }>;

/** How an upload ended without the server having the file, and what to do now. */
function endWords({ end, sent, size }: Ended): { tone: "neutral" | "warn"; text: string } {
  const far = `${bytes(sent)} of ${bytes(size)} had gone.`;
  const again = "Choose the file again to start over.";
  const words: Record<UploadEnd["why"], { tone: "neutral" | "warn"; text: string }> = {
    stopped: { tone: "neutral", text: `You stopped the upload. ${NOTHING_IMPORTED}` },
    broken: {
      tone: "warn",
      text: `The connection broke off: ${far} ${NOTHING_IMPORTED} An upload cannot be taken up where it stopped. ${again}`,
    },
    refused: {
      tone: "warn",
      text: `The server did not take the file. ${end.why === "refused" ? said(end.error, refused) : ""} ${NOTHING_IMPORTED}`,
    },
  };
  return words[end.why];
}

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

function Earlier({ imports }: { imports: readonly Import[] }) {
  const { slug } = useWorkspace();
  const me = useMe().user_id;
  if (imports.length === 0) return null;
  return (
    <Part title="Earlier imports">
      <ul className="max-w-[36rem] divide-y divide-line border-y border-line">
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
    </Part>
  );
}

function HowTo() {
  return (
    <Part title="First, in Trilium">
      <ol className="flex max-w-[36rem] list-decimal flex-col gap-1.5 ps-5 text-base text-pretty marker:text-ink-faint">
        <li>
          Right-click the note you want to bring over. For all your notes, that is the note at the
          very top of the tree.
        </li>
        <li>
          Choose <b className="font-medium">Export</b>.
        </li>
        <li>
          Under <b className="font-medium">This note &amp; subnotes</b>, choose{" "}
          <b className="font-medium">Text as HTML</b>. Older versions of Trilium open a dialog
          instead: keep the note with all its descendants, and choose the format HTML. Markdown
          loses more, and Zettel does not read it.
        </li>
        <li>Save the file. It ends in .zip. Leave it as it is: do not unpack it.</li>
      </ol>
      <Prose muted>
        Protected notes are in the export only if a protected session is open in Trilium while you
        export. Otherwise they are left out, and the report says which ones.
      </Prose>
    </Part>
  );
}

interface ChooseProps {
  onChosen: (file: File) => void;
  /** Why no file can be chosen now, or `null`. */
  held: string | null;
}

/** Where the file is chosen or dropped. What is wrong with it is said before any of it is sent. */
function Choose({ onChosen, held }: ChooseProps) {
  const input = useRef<HTMLInputElement>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const take = async (files: readonly File[]) => {
    const check = await checkFiles(files);
    setProblem(check.ok ? null : check.why);
    if (check.ok) onChosen(check.file);
  };
  const zone = useRef<HTMLDivElement>(null);
  const over = useFileDrop(zone, (files) => {
    if (held === null) void take(files);
  });
  return (
    <Part title="Then, here">
      <div
        ref={zone}
        className={cx(
          "flex max-w-[36rem] flex-col items-start gap-3 rounded-md border border-dashed px-4 py-5 transition-colors",
          over ? "border-accent-text bg-accent-soft" : "border-line-strong",
        )}
      >
        <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
          <Button
            variant="primary"
            iconStart={<Icon icon={FileArchive} />}
            disabled={held !== null}
            onClick={() => input.current?.click()}
          >
            Choose the ZIP file
          </Button>
          <span className="text-sm text-ink-muted">or drop it here</span>
        </div>
        <input
          ref={input}
          type="file"
          accept=".zip,application/zip"
          hidden
          aria-label="The ZIP file from Trilium"
          onChange={(event) => {
            void take([...(event.target.files ?? [])]);
            // The same file can be chosen again after a failure.
            event.target.value = "";
          }}
        />
        <p className="text-sm text-pretty text-ink-muted">
          {held ??
            "Choosing a file uploads it and imports nothing yet. You first see what would come along, and decide then."}
        </p>
      </div>
      <FormError>{problem}</FormError>
    </Part>
  );
}

export interface StartProps {
  /** The imports that are over, and for an admin those of others. */
  earlier: readonly Import[];
  /** How the last upload of this tab ended, if it did without the server having the file. */
  ended: Ended | null;
}

/** The first step: how to make the export, and where to hand it over. */
export function Start({ earlier, ended }: StartProps) {
  const workspace = useWorkspace();
  const navigate = useNavigate();
  const elsewhere = useBusyElsewhere();
  const end = ended === null ? null : endWords(ended);
  // For the news of how the upload ended, which may find the person on another screen.
  const open = () =>
    void navigate({ to: "/w/$slug/settings/import", params: { slug: workspace.slug } });
  return (
    <div className="flex flex-col gap-8">
      <div className="flex flex-col gap-3">
        <StepHeading>Start with an export from Trilium</StepHeading>
        <Prose>
          Trilium can write all your notes into one file. Zettel reads that file, tells you what it
          found, and makes a page of every note it can, with its pictures, its files and its place
          in the tree.
        </Prose>
        {end !== null && ended !== null && (
          <Callout
            tone={end.tone}
            title={`The upload of “${ended.name}” did not finish`}
            className="max-w-[36rem]"
          >
            <p className="mt-0.5 text-pretty text-ink-muted">{end.text}</p>
          </Callout>
        )}
      </div>
      <HowTo />
      <Choose
        onChosen={(file) => importUpload.start(workspace.id, file, open)}
        held={
          elsewhere
            ? "This tab is uploading an export to another workspace. Wait for it, or stop it there."
            : null
        }
      />
      <Earlier imports={earlier} />
    </div>
  );
}
