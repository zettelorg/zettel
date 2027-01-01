import { useCallback, useEffect, useState } from "react";

import { errorCode } from "@/api/errors";
import { ownSpace } from "@/api/spaces";
import type {
  EarlierFolder,
  Import,
  ImportId,
  PageId,
  ParentRef,
  StartImport,
  Timestamp,
  UnlinkedChoice,
} from "@/api/types";
import { useMe } from "@/app/session";
import { When } from "@/features/settings";
import {
  asksToPublish,
  belowPage,
  PagePicker,
  PublicConfirm,
  usePlace,
  usePlaceState,
  useSpaces,
} from "@/features/tree";
import { useOnePress } from "@/lib/one-press";
import { Button, Callout, Dialog, FormError } from "@/ui";

import { counted, many } from "./numbers";
import { Part, Prose } from "./parts";
import { tagsToSend } from "./report-math";
import { readChoices, writeChoices, type Choices as ChosenSoFar } from "./choices";
import { Discard } from "./Discard";
import { Either } from "./Either";
import { Tags } from "./ReportLabels";
import { SameFolder } from "./SameFolder";
import { useStart } from "./use-import";
import { sourceWords } from "./source-words";

/** Every page can be chosen. */
const NONE: readonly PageId[] = [];

interface PlaceProps {
  parent: ParentRef | null;
  /** The place that was chosen is gone, and `parent` is what is used instead. */
  lost: boolean;
  onParent: (parent: ParentRef) => void;
  /** What the new page is called. */
  root: string;
}

/** Where the imported pages go, in a sentence, with the way to choose another place. */
function Place({ parent, lost, onParent, root }: PlaceProps) {
  const [choosing, setChoosing] = useState(false);
  return (
    <Part title="Where the pages go">
      {lost && (
        <Callout tone="warn" className="max-w-[36rem]">
          The place that you had chosen is not there any more.
        </Callout>
      )}
      {parent === null ? (
        <Prose>Choose the space or the page that the imported pages go into.</Prose>
      ) : (
        <Chosen parent={parent} root={root} />
      )}
      <div>
        <Button onClick={() => setChoosing(true)}>
          {parent === null ? "Choose a place…" : "Choose another place…"}
        </Button>
      </div>
      {choosing && (
        <Dialog
          open
          onOpenChange={(open) => {
            if (!open) setChoosing(false);
          }}
          size="sm"
          title="Where should the imported pages go?"
          description={`Choose a space or a page. A new page “${root}” is made there, with everything under it.`}
        >
          <PagePicker
            exclude={NONE}
            onPick={(place) => {
              onParent(place);
              setChoosing(false);
            }}
          />
        </Dialog>
      )}
    </Part>
  );
}

function Chosen({ parent, root }: { parent: ParentRef; root: string }) {
  const place = usePlace(parent);
  return (
    <Prose>
      Everything goes under a new page “{root}” in <bdi>{place.name}</bdi>.{" "}
      <span className="text-ink-muted">
        {place.onlyMine
          ? "Only you can open it there, until you move or share it."
          : "Whoever can open that place sees the pages as they arrive."}
      </span>
    </Prose>
  );
}

const unlinkedOptions = [
  {
    value: "append",
    label: "Put them at the end of their page",
    means: "Each file is added below the text of the note it belongs to. Nothing is lost.",
  },
  {
    value: "leave",
    label: "Leave them out",
    means: "They are not imported. They stay in your export.",
  },
] as const satisfies readonly { value: UnlinkedChoice; label: string; means: string }[];

/** The place that is chosen until the person chooses: their own private space. */
function useOwnSpace(): ParentRef | null {
  const spaces = useSpaces();
  const me = useMe().user_id;
  const own = spaces === undefined ? undefined : ownSpace(spaces, me);
  return own === undefined ? null : { in: "space", space_id: own.id };
}

/** Until when an upload waits, for whoever leaves it for later. */
function Kept({ until }: { until: Timestamp }) {
  return (
    <Prose muted>
      Nothing has been imported yet. This upload is kept until <When at={until} form="moment" />,
      and is removed then if it has not been started.
    </Prose>
  );
}

/** What there is room for, when that is not enough: then the import cannot be started. */
function NoRoom({ needed, free }: { needed: number; free: number }) {
  return (
    <Callout tone="warn" title="The workspace has no room for these files">
      <p className="mt-0.5 text-pretty text-ink-muted">
        They need {counted(needed)} MiB, and {counted(free)} MiB are free. An admin of the workspace
        can make room.
      </p>
    </Callout>
  );
}

/**
 * What somebody has chosen for this import, kept in the browser: leaving the screen, or loading
 * it anew, does not put back what they had declined.
 */
function useKept(of: ImportId, until: Timestamp) {
  const [first] = useState(() => readChoices(of));
  const [choices, setChoices] = useState(first);
  useEffect(() => {
    // Only what somebody chose: looking at a report keeps nothing.
    if (choices !== first) writeChoices(of, choices, until);
  }, [of, until, choices, first]);
  return [choices, setChoices] as const;
}

type Ready = Extract<Import["status"], { is: "ready" }>;

/** An import of a folder that can be an earlier one finds and takes what the answer to that says. */
function whatItTakes(status: Ready, choices: ChosenSoFar) {
  const { earlier, report } = status;
  const folder = choices.folder ?? earlier?.proposal ?? "as_new";
  const { existing, room } = earlier?.[folder] ?? status;
  const brings = choices.unlinked === "append";
  return {
    folder,
    fresh: report.importable - existing,
    files: brings ? (earlier?.[folder].new_files ?? 0) : 0,
    needed: room.files_mib + (brings ? room.unlinked_files_mib : 0),
    free: room.free_mib,
  };
}

/** What is sent. Of a folder that nobody has seen before there is nothing to answer. */
function whatToStart(
  parent: ParentRef,
  chosen: { tags: string[]; choices: ChosenSoFar; earlier: EarlierFolder | undefined },
): StartImport {
  const { tags, choices, earlier } = chosen;
  const body = { parent, tags, unlinked_attachments: choices.unlinked };
  if (earlier === undefined) return body;
  return { ...body, earlier_folder: choices.folder ?? earlier.proposal };
}

export interface ChoicesProps {
  shown: Import;
  status: Ready;
  /** The report may be out of date: nothing is started on the strength of it. */
  stale: boolean;
}

/** What is the person's to decide, and the button that starts the import, or discards it. */
export function Choices({ shown, status, stale }: ChoicesProps) {
  const { report, earlier } = status;
  // The labels are shown to whoever uploaded the export, and nobody else gets this far.
  const candidates = report.labels.is === "shown" ? report.labels.tags : [];
  const words = sourceWords[report.source];
  const own = useOwnSpace();
  const [choices, setChoices] = useKept(shown.id, status.dropped_at);
  const tick = useCallback(
    (name: string, on: boolean) =>
      setChoices((now) => {
        const others = now.unticked.filter((one) => one !== name);
        return { ...now, unticked: on ? others : [...others, name] };
      }),
    [setChoices],
  );
  // A place that was chosen and is there no more is not where the pages go: the reader's own
  // space is, as before anybody chose, and the screen says so.
  const lost = usePlaceState(choices.parent) === "gone";
  const parent = lost ? own : (choices.parent ?? own);
  const tags = tagsToSend(candidates, choices.unticked);
  const { folder, fresh, files, needed, free } = whatItTakes(status, choices);
  return (
    <>
      {earlier !== undefined && (
        <SameFolder
          earlier={earlier}
          choice={folder}
          onChoice={(folder) => setChoices((now) => ({ ...now, folder }))}
        />
      )}
      {candidates.length > 0 && (
        <Tags
          words={words.tags}
          candidates={candidates}
          unticked={choices.unticked}
          onTick={tick}
          onAll={(on) =>
            setChoices((now) => ({
              ...now,
              unticked: on ? [] : candidates.map(({ name }) => name),
            }))
          }
        />
      )}
      {report.unlinked_attachments > 0 && (
        <Either
          title="Files that no note shows"
          options={unlinkedOptions}
          choice={choices.unlinked}
          onChoice={(unlinked) => setChoices((now) => ({ ...now, unlinked }))}
        >
          {many(report.unlinked_attachments, "file is", "files are")} attached to a note without
          being shown or linked in its text.
        </Either>
      )}
      <Place
        parent={parent}
        lost={lost}
        root={words.root}
        onParent={(place) => setChoices((now) => ({ ...now, parent: place }))}
      />
      <div className="flex max-w-[36rem] flex-col gap-3 border-t border-line pt-6">
        {needed > free && <NoRoom needed={needed} free={free} />}
        <Kept until={status.dropped_at} />
        <Begin
          shown={shown}
          fresh={fresh}
          files={files}
          body={parent === null ? null : whatToStart(parent, { tags, choices, earlier })}
          held={stale || needed > free}
          onPlaceGone={() => setChoices((now) => ({ ...now, parent: null }))}
        />
      </div>
    </>
  );
}

interface BeginProps {
  shown: Import;
  /** How many pages the import would make. */
  fresh: number;
  /** How many files it would bring along for notes that have their page. */
  files: number;
  /** What is sent to start it, or `null` while no place is chosen. */
  body: StartImport | null;
  /** It cannot be started as things are: the report is out of date, or there is no room. */
  held: boolean;
  /** The server does not have the place. The import is still there, or this would not be. */
  onPlaceGone: () => void;
}

/** The button that starts the import, once, and the way to give the upload up instead. */
function Begin({ shown, fresh, files, body, held, onPlaceGone }: BeginProps) {
  const start = useStart(shown);
  // What was to be started when the server asked whether anybody may read it by a public link.
  const [asking, setAsking] = useState<StartImport | null>(null);
  const refused = (sent: StartImport) => (error: unknown) => {
    if (asksToPublish(error)) setAsking(sent);
    if (errorCode(error) === "not_found") onPlaceGone();
  };
  // Once, however fast the button is pressed twice: the second request would be refused, and
  // say that the import was not started while it runs.
  const press = useOnePress(start.isPending);
  const pages =
    fresh === 0 && files > 0 ? many(files, "file", "files") : many(fresh, "page", "pages");
  const tags = body?.tags.length ?? 0;
  // A question is put to the person in its own dialog, and is no failure of the import.
  const failed = start.error !== null && !asksToPublish(start.error);
  return (
    <>
      <FormError>{failed && start.explain(start.variables, start.error)}</FormError>
      <div className="flex flex-wrap items-center gap-2">
        <Button
          variant="primary"
          size="lg"
          loading={start.isPending}
          disabled={body === null || held || fresh + files === 0}
          onClick={() => {
            if (body === null) return;
            press(() => start.mutate({ body, public: "ask" }, { onError: refused(body) }));
          }}
        >
          {tags === 0 ? `Import ${pages}` : `Import ${pages} with ${many(tags, "tag", "tags")}`}
        </Button>
        <Discard shown={shown} whose="mine" size="lg" disabled={start.isPending} />
      </div>
      {asking !== null && (
        <PublicConfirm
          action="import"
          named="the imported pages"
          place={belowPage(asking.parent.in === "page" ? asking.parent.page_id : null)}
          onConfirm={() => start.confirmed({ body: asking, public: "accept" })}
          onClose={() => setAsking(null)}
        />
      )}
    </>
  );
}
