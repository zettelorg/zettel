import { Ellipsis } from "lucide-react";
import { type ReactNode, useEffect, useRef, useState } from "react";

import { nameOf, UNREADABLE_COMMENT } from "@/api/comment-words";
import type { Comment, CommentAuthor, Inline, ThreadId } from "@/api/types";
import type { Opening } from "@/editor";
import type { BlockSources } from "@/features/blocks";
import { throughOf } from "@/features/history";
import { Confirm, When } from "@/features/settings";
import { isFocusFree } from "@/lib/focus-free";
import { Avatar, IconButton, Menu, MenuItem } from "@/ui";

import { focusStill } from "@/lib/focus";
import { type Act, placeName, useDesk } from "./desk";
import type { Reader } from "./reader";
import { Said } from "./said";
import { useWatched } from "./watched";
import { Writing } from "./write";

interface ByProps {
  by: CommentAuthor;
  children?: ReactNode;
}

/** Who wrote a comment: the name by itself, whichever way it is written, and the program if one wrote it. */
function By({ by, children }: ByProps) {
  return (
    <p className="cm-by">
      <bdi className="cm-name">{nameOf(by)}</bdi>
      {throughOf(by)}
      {children}
    </p>
  );
}

export interface CommentRowProps {
  thread: ThreadId;
  comment: Comment;
  reader: Reader;
  /** The page is in the trash: nothing can be done to the comment. */
  frozen: boolean;
  /** Buttons of the thread, before the menu of its first comment. */
  lead?: ReactNode;
  /** Items of the thread, in that menu. */
  more?: ReactNode;
}

/** What somebody may do with a comment: change their own, delete their own or, with full access, anybody's. */
function mayOf({ by }: Comment, reader: Reader, frozen: boolean) {
  const mine = by.kind === "person" && by.person.user_id === reader.me.id;
  return {
    mine,
    change: !frozen && reader.writes && mine,
    remove: !frozen && ((reader.writes && mine) || reader.rules),
  };
}

interface ActsProps extends Pick<CommentRowProps, "thread" | "comment" | "more"> {
  may: ReturnType<typeof mayOf>;
  onEdit: () => void;
}

/** The menu of a comment, and the question before it is deleted. */
function Acts({ thread, comment, more, may, onEdit }: ActsProps) {
  const desk = useDesk();
  const [asking, setAsking] = useState(false);
  const remove: Act = { act: "delete-comment", thread, comment: comment.id };
  if (!may.change && !may.remove && more == null) return null;
  return (
    <>
      <Menu
        align="end"
        trigger={
          <IconButton
            size="sm"
            icon={Ellipsis}
            label={`Actions for the comment by ${nameOf(comment.by)}`}
          />
        }
      >
        {may.change && <MenuItem onClick={onEdit}>Edit</MenuItem>}
        {may.remove && (
          <MenuItem tone="danger" onClick={() => setAsking(true)}>
            Delete…
          </MenuItem>
        )}
        {more}
      </Menu>
      {asking && (
        <Confirm
          change={desk.acts}
          input={remove}
          onClose={() => setAsking(false)}
          title="Delete this comment?"
          description="It is gone for everybody and cannot be brought back. The last comment of a thread takes the thread with it."
          confirmLabel="Delete"
          tone="danger"
        />
      )}
    </>
  );
}

/**
 * The focus was in the field that has gone. It goes on to the button of the comment's menu, from
 * which the field was opened, unless the person is somewhere else by then.
 */
function useFocusBack(editing: boolean) {
  const acts = useRef<HTMLDivElement>(null);
  const was = useRef(editing);
  useEffect(() => {
    if (was.current && !editing && isFocusFree()) {
      focusStill(acts.current?.querySelector<HTMLElement>("[aria-haspopup='menu']"));
    }
    was.current = editing;
  }, [editing]);
  return acts;
}

/** One comment: who wrote it and when, what it says, and what its reader may do with it. */
export function CommentRow({ thread, comment, reader, frozen, lead, more }: CommentRowProps) {
  const desk = useDesk();
  const [editing, setEditing] = useState<Opening | null>(null);
  const acts = useFocusBack(editing !== null);
  const place = { at: "comment", thread, comment: comment.id } as const;
  useWatched(editing === null ? null : placeName(desk.where, place));
  const sending = desk.sending(place);
  const may = mayOf(comment, reader, frozen);
  const failure = desk.failure(comment.id);
  const isPale = sending !== null || desk.isBusy(comment.id);
  const text = comment.said.kind === "text" ? comment.said.text : null;
  const stop = () => setEditing(null);
  return (
    <div className="cm-comment" data-pale={isPale ? "" : undefined}>
      <Avatar name={nameOf(comment.by)} size="sm" tone={may.mine ? "ink" : "neutral"} decorative />
      <div className="cm-body">
        <By by={comment.by}>
          {" · "}
          <When at={comment.created_at} form="relative" />
          {comment.edited_at !== null && " · edited"}
          {sending !== null && <span role="status"> · Sending…</span>}
        </By>
        {editing !== null && sending === null ? (
          <Writing
            place={place}
            label="Change your comment"
            action="Save"
            initial={text ?? undefined}
            reader={reader}
            opening={editing}
            onSend={(written) => {
              setEditing("returned");
              desk.send(place, written, stop);
            }}
            onClose={stop}
          />
        ) : (
          <Shown text={sending ?? text} sources={reader.sources} />
        )}
        {failure !== null && (
          <p role="alert" className="cm-failure">
            {failure}
          </p>
        )}
      </div>
      <div ref={acts} className="cm-acts">
        {lead}
        <Acts
          thread={thread}
          comment={comment}
          more={more}
          may={may}
          onEdit={() => setEditing("asked")}
        />
      </div>
    </div>
  );
}

interface ShownProps {
  /** `null` for a comment that this version of the app cannot read. */
  text: readonly Inline[] | null;
  sources: BlockSources;
}

/** What a comment says, as far as it can be read. */
function Shown({ text, sources }: ShownProps) {
  if (text === null) {
    return <p className="cm-unreadable">{UNREADABLE_COMMENT}</p>;
  }
  return <Said text={text} sources={sources} />;
}
