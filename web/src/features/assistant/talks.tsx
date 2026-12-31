import { Ellipsis } from "lucide-react";
import { useState } from "react";

import { assistantLimits } from "@/api/assistant-limits";
import type { AiConversation } from "@/api/types";
import {
  AlertDialog,
  Button,
  Dialog,
  DialogClose,
  EmptyState,
  IconButton,
  Menu,
  MenuItem,
  Skeleton,
  TextField,
} from "@/ui";
import { fromNow } from "@/lib/from-now";
import { timestamp } from "@/api/boundary";

import { useDelete, useRename } from "./ask";
import { useTalks } from "./queries";
import { refusalWords } from "./words";

function Rename({ talk, onClose }: { talk: AiConversation; onClose: () => void }) {
  const rename = useRename();
  const [title, setTitle] = useState<string>(talk.title);
  const isEmpty = title.trim() === "";
  const error = rename.error === null ? null : refusalWords(rename.error);
  return (
    <Dialog
      open
      size="sm"
      title="Rename the conversation"
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
    >
      <form
        className="grid gap-4"
        onSubmit={(event) => {
          event.preventDefault();
          if (!isEmpty)
            rename.mutate({ talk: talk.id, title: title.trim() }, { onSuccess: onClose });
        }}
      >
        <TextField
          label="Name"
          value={title}
          maxLength={assistantLimits.assistant_title_chars}
          error={isEmpty ? "Write a name." : error}
          onValueChange={setTitle}
        />
        <div className="flex justify-end gap-2">
          <DialogClose>
            <Button>Cancel</Button>
          </DialogClose>
          <Button type="submit" variant="primary" loading={rename.isPending}>
            Rename
          </Button>
        </div>
      </form>
    </Dialog>
  );
}

interface RowProps {
  talk: AiConversation;
  isOpen: boolean;
  onOpen: () => void;
  onDeleted: () => void;
}

type Doing = "nothing" | "rename" | "delete";

function Row({ talk, isOpen, onOpen, onDeleted }: RowProps) {
  const [doing, setDoing] = useState<Doing>("nothing");
  const remove = useDelete();
  const done = () => setDoing("nothing");
  return (
    <li className="group flex items-center gap-1 rounded-sm hover:bg-hover">
      <button
        type="button"
        aria-current={isOpen}
        onClick={onOpen}
        className="as-talk grid min-h-control min-w-0 flex-1 rounded-sm px-2 py-1 text-left"
      >
        <span className="truncate text-sm">{talk.title}</span>
        <span className="text-xs text-ink-muted">
          {fromNow(talk.used_at, timestamp(new Date()))}
        </span>
      </button>
      <Menu
        align="end"
        trigger={<IconButton size="sm" icon={Ellipsis} label={`Actions for “${talk.title}”`} />}
      >
        <MenuItem onClick={() => setDoing("rename")}>Rename…</MenuItem>
        <MenuItem tone="danger" onClick={() => setDoing("delete")}>
          Delete…
        </MenuItem>
      </Menu>
      {doing === "rename" && <Rename talk={talk} onClose={done} />}
      {doing === "delete" && (
        <AlertDialog
          open
          onOpenChange={(open) => {
            if (!open) done();
          }}
          tone="danger"
          title={`Delete “${talk.title}”?`}
          description="All that you asked in it and all answers are gone then, and nobody can bring them back."
          confirmLabel="Delete"
          onConfirm={async () => {
            await remove.mutateAsync(talk.id);
            onDeleted();
          }}
          failureMessage={refusalWords}
        />
      )}
    </li>
  );
}

export interface TalksProps {
  /** The conversation that is open. */
  open: AiConversation["id"] | null;
  onOpen: (talk: AiConversation["id"]) => void;
  /** This one is gone. */
  onDeleted: (talk: AiConversation["id"]) => void;
}

/** What the reader has asked before. Nobody else sees any of it. */
export function Talks({ open, onOpen, onDeleted }: TalksProps) {
  const talks = useTalks();
  if (talks.data === undefined) {
    return talks.error === null ? (
      <div role="status" aria-label="Loading the conversations" className="as-says">
        <Skeleton className="w-40" />
        <Skeleton className="w-40" />
      </div>
    ) : (
      <div className="as-says">
        <p role="alert">{refusalWords(talks.error)}</p>
        <Button size="sm" loading={talks.isFetching} onClick={() => void talks.refetch()}>
          Try again
        </Button>
      </div>
    );
  }
  if (talks.data.talks.length === 0) {
    return (
      <EmptyState
        title="No conversations yet"
        description="What you ask is kept here, for you alone."
      />
    );
  }
  return (
    <ul aria-label="Conversations" className="grid gap-px p-2">
      {talks.data.talks.map((talk) => (
        <Row
          key={talk.id}
          talk={talk}
          isOpen={talk.id === open}
          onOpen={() => onOpen(talk.id)}
          onDeleted={() => onDeleted(talk.id)}
        />
      ))}
    </ul>
  );
}
