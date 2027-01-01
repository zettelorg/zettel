import { useMutation, useQueryClient, type UseMutationResult } from "@tanstack/react-query";
import { Link, useRouter } from "@tanstack/react-router";
import { useEffect, useRef, type KeyboardEvent, type RefObject } from "react";

import { pageRef } from "@/api/page-ref";
import { PAGE_TITLE_MAX } from "@/api/single-line";
import type { UserId, WorkspaceSummary } from "@/api/types";
import { useMe } from "@/app/session";
import { useOnePress } from "@/lib/one-press";
import { PageHeading } from "@/lib/page-heading";
import { modKey } from "@/lib/platform";
import { textLink } from "@/lib/text-link";
import { closeDesktopWindow } from "@/lib/windows";
import { Button, FormError, Kbd, TextArea, TextField } from "@/ui";

import { focusShown } from "@/lib/focus";
import { isEmpty, type Draft } from "./draft";
import { useChosenWorkspace, usePlace } from "./place";
import { saveNote, whyNot, type Saved } from "./save";
import { useDraft } from "./use-draft";
import { useKeys } from "./use-keys";
import { Where } from "./Where";

/** What became of the note that was saved last, if any was: the one state of the screen. */
export type Capture =
  | { is: "writing" }
  | { is: "saving" }
  | { is: "saved"; note: Saved }
  | { is: "refused"; why: string };

function captureOf(save: UseMutationResult<Saved, Error, Draft>, begun: boolean): Capture {
  switch (save.status) {
    case "idle":
      // A page that an earlier visit made waits for its text: the screen says so as it did then.
      return begun ? { is: "refused", why: whyNot(null, true) } : { is: "writing" };
    case "pending":
      return { is: "saving" };
    case "success":
      return { is: "saved", note: save.data };
    case "error":
      return { is: "refused", why: whyNot(save.error, begun) };
  }
}

/** Said only once the server has answered: the page is there, and here is the way to it. */
function Outcome({ capture }: { capture: Capture }) {
  switch (capture.is) {
    case "writing":
    case "saving":
      return null;
    case "refused":
      return <FormError>{capture.why}</FormError>;
    case "saved": {
      const { workspace, page, title } = capture.note;
      return (
        <p role="status" className="text-sm text-ink">
          {title === "" ? "Saved." : `Saved “${title}”.`}{" "}
          <Link
            to="/w/$slug/p/$pageRef"
            params={{ slug: workspace.slug, pageRef: pageRef({ id: page, title }) }}
            className={textLink}
          >
            Open it
          </Link>
        </p>
      );
    }
  }
}

/**
 * Leaves the screen. In the desktop app that is its window, which the app closes; in a browser
 * the tab is the person's and stays, and shows the app.
 */
function useLeave(): () => void {
  const router = useRouter();
  return () => {
    if (!closeDesktopWindow()) void router.navigate({ to: "/" });
  };
}

interface NoteProps {
  me: UserId;
  workspaces: readonly [WorkspaceSummary, ...WorkspaceSummary[]];
  main: RefObject<HTMLElement | null>;
  text: RefObject<HTMLTextAreaElement | null>;
}

function Note({ me, workspaces, main, text }: NoteProps) {
  const client = useQueryClient();
  const away = useLeave();
  const { draft, change, clear } = useDraft(workspaces);
  const [chosen, choose] = useChosenWorkspace(workspaces);
  // A page that was begun is where it is: its text goes there, whatever is chosen meanwhile.
  const { begun } = draft;
  const workspace = workspaces.find(({ id }) => id === begun?.workspace) ?? chosen;
  const place = usePlace(workspace, me);
  // A page that was begun needs no place: the server says whether it still takes the text.
  const blocked = begun === null && place.is === "none";
  const save = useMutation({
    mutationFn: async (note: Draft) => {
      const keep = (page: Draft["begun"]) => {
        change({ begun: page });
      };
      const saved = await saveNote({ client, me, workspace, draft: note, keep });
      // Here, and not where the screen hears of it: the screen may be gone by now.
      clear();
      choose(workspace.id);
      return saved;
    },
    // The form says every failure itself. A session that has ended is still the sign-in dialog's.
    meta: { handles: "form" },
  });
  const capture = captureOf(save, begun !== null);
  const saving = capture.is === "saving";
  const once = useOnePress(saving);

  const send = () => {
    if (isEmpty(draft) || blocked) return;
    once(() => {
      save.mutate(draft, {
        onSuccess: () => {
          // The desktop app may keep the window for the next note: it starts as a new one.
          if (closeDesktopWindow()) save.reset();
          focusShown(text.current);
        },
      });
    });
  };
  /** Nothing is lost by it: the draft is kept. Not while a note is on its way, which would be. */
  const leave = () => {
    if (!saving) away();
  };
  useKeys(main, { send, leave });
  useEffect(() => {
    focusShown(text.current);
  }, [text]);

  const toText = (event: KeyboardEvent) => {
    const plain = !(event.ctrlKey || event.metaKey || event.nativeEvent.isComposing);
    if (event.key !== "Enter" || !plain) return;
    // Enter in a field of one line would send the form.
    event.preventDefault();
    focusShown(text.current);
  };

  return (
    <form
      onSubmit={(event) => {
        event.preventDefault();
        send();
      }}
      noValidate
      className="grid gap-3"
    >
      <TextField
        label="Title"
        hideLabel
        placeholder="Title"
        name="title"
        autoComplete="off"
        maxLength={PAGE_TITLE_MAX}
        value={begun?.title ?? draft.title}
        onValueChange={(title) => {
          change({ title });
        }}
        onKeyDown={toText}
        readOnly={saving}
        disabled={begun !== null}
      />
      <TextArea
        ref={text}
        label="Note"
        hideLabel
        placeholder="Write a note. Without a title, its first line is the title."
        name="note"
        rows={9}
        value={draft.text}
        onValueChange={(note) => {
          change({ text: note });
        }}
        readOnly={saving}
      />
      <Outcome capture={capture} />
      <Where
        workspaces={workspaces}
        workspace={workspace}
        choose={choose}
        fixed={saving || begun !== null}
        place={place}
      />
      <div className="flex flex-wrap items-center justify-between gap-x-3 gap-y-2">
        <p className="text-xs text-ink-muted">
          <Kbd>{modKey()} Enter</Kbd> saves, <Kbd>Esc</Kbd> closes.
        </p>
        <div className="flex items-center gap-2">
          <Button variant="ghost" onClick={leave}>
            Close
          </Button>
          <Button type="submit" variant="primary" loading={saving} disabled={blocked}>
            Save
          </Button>
        </div>
      </div>
    </form>
  );
}

/** For somebody who is in no workspace: words, the way into the app, and the key that leaves. */
function Nowhere({ main }: Pick<NoteProps, "main">) {
  useKeys(main, { send: () => undefined, leave: useLeave() });
  return (
    <p className="text-sm text-pretty text-ink-muted">
      You are in no workspace yet, so a note has no place.{" "}
      <Link to="/" className={textLink}>
        Open Zettel
      </Link>{" "}
      to make or join one.
    </p>
  );
}

/**
 * `/capture`: a note that becomes a page in the private space of the person, written with a title
 * and plain text, and nothing of the editor. The desktop app shows it in a small window of its own.
 */
export function CaptureScreen() {
  const [first, ...others] = useMe().workspaces;
  const me = useMe().user_id;
  const main = useRef<HTMLElement>(null);
  const text = useRef<HTMLTextAreaElement>(null);
  return (
    <main
      ref={main}
      className="mx-auto grid min-h-full w-full max-w-[34rem] content-start gap-3 px-4 pt-[calc(1rem+var(--safe-top))] pb-[calc(1rem+var(--safe-bottom))]"
    >
      <PageHeading title="Quick capture" arrival={text} />
      {first === undefined ? (
        <Nowhere main={main} />
      ) : (
        <Note me={me} workspaces={[first, ...others]} main={main} text={text} />
      )}
    </main>
  );
}
