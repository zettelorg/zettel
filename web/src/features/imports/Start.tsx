import { useNavigate } from "@tanstack/react-router";
import { FileArchive } from "lucide-react";
import { useRef, useState } from "react";

import { useWorkspace } from "@/app/session";
import { refusals, said } from "@/features/changes";
import { Button, Callout, cx, FormError, Icon } from "@/ui";

import { EarlierImports } from "./EarlierImports";
import { checkFiles } from "./file-check";
import { useFileDrop } from "./use-file-drop";
import { bytes } from "./numbers";
import { Part, Prose, StepHeading } from "./parts";
import { importUpload, type UploadEnd, type UploadState } from "./upload-store";
import { useBusyElsewhere, type Earlier } from "./use-import";

const NOTHING_IMPORTED = "Nothing was imported.";

/** What the server said when it would not take the file, in the words of this screen. */
const refused = refusals(
  [
    "import_running",
    "You have another export here that is not finished yet. It is shown here once the server has said which.",
  ],
  [
    "payload_too_large",
    "The file is larger than this server takes for one import. Export a part of your notes at a time.",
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

function HowTo() {
  return (
    <Part title="First, make a ZIP file">
      <h4 className="text-base font-medium">From Obsidian, or any folder of Markdown</h4>
      <Prose>
        Zip the folder of your notes: the whole vault, with its pictures and other files. On most
        systems you right-click the folder and choose <b className="font-medium">Compress</b> or a
        similar word. Links between the notes lead to their pages here.
      </Prose>
      <h4 className="text-base font-medium">From Notion</h4>
      <Prose>
        In the settings of Notion, choose{" "}
        <b className="font-medium">Export all workspace content</b>, or{" "}
        <b className="font-medium">Export</b> in the menu of a page, with its subpages. Choose the
        format HTML if you can: it says what kind each column of a database is. From Markdown &amp;
        CSV, the kinds are guessed.
      </Prose>
      <h4 className="text-base font-medium">From Trilium</h4>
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
          instead: keep the note with all its descendants, and choose the format HTML. Markdown from
          Trilium loses more, and Zettel does not read it.
        </li>
        <li>Save the file. It ends in .zip. Leave it as it is: do not unpack it.</li>
      </ol>
      <Prose muted>
        Protected notes are in the export only if a protected session is open in Trilium while you
        export. Otherwise they are left out, and the report says which ones.
      </Prose>
      <h4 className="text-base font-medium">From Zettel, here or on another server</h4>
      <Prose>
        Choose <b className="font-medium">Export</b> in the menu of a page or of a space, or for a
        whole workspace in its settings under <b className="font-medium">General</b>. Markdown and
        HTML are both read. Changes that you make to the files in the ZIP are not.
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
          aria-label="The ZIP file of the export"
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
  earlier: Earlier;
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
        <StepHeading>Start with an export</StepHeading>
        <Prose>
          Hand over one ZIP file: a vault of Obsidian, a folder of Markdown, an export of Notion or
          Trilium, or one of another workspace of Zettel. This server sees by itself what it is,
          tells you what it found, and makes a page of every note it can, with its pictures, its
          files and its place in the tree.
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
      <EarlierImports earlier={earlier} />
    </div>
  );
}
