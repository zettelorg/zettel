import { useId, useRef } from "react";

import { messageAt } from "@/api/form-problem";
import { makesSpaces, whoMakesSpaces } from "@/api/spaces";
import type { WorkspaceSummary } from "@/api/types";
import { newSpace } from "@/lib/new-space";
import { nameNewSpace } from "@/lib/new-space-form";
import { Button, Callout, Dialog, DialogClose, FormError, TextField } from "@/ui";

import { useNewWorkspace } from "./use-new-workspace";

/**
 * Before somebody makes a second workspace: most who want to keep topics apart need a space. Which of the two is right goes
 * by the people. The name that was typed goes along.
 */
function OrSpace({
  present: { id, name, role },
  typed,
  onLeave,
}: {
  present: WorkspaceSummary;
  typed: string;
  onLeave: () => void;
}) {
  return (
    <Callout
      className="wrap-anywhere"
      action={
        makesSpaces[role] && (
          <Button
            size="sm"
            onClick={() => {
              onLeave();
              if (typed.trim() !== "") nameNewSpace(id, typed);
              newSpace.ask(id);
            }}
          >
            New space instead…
          </Button>
        )
      }
    >
      Make one for other people. For another topic with the same people, a space in {name} is
      enough.
      {!makesSpaces[role] && ` ${whoMakesSpaces(name)}`}
    </Callout>
  );
}

export interface NewWorkspaceDialogProps {
  /** The workspace that the person is in now. A guest is offered no space of it. */
  present: WorkspaceSummary | undefined;
  onClose: () => void;
}

/**
 * For whoever may make workspaces: `new_workspaces` of the person says so. Mount it to open it. It
 * closes itself once the new workspace is open, and by `onClose` when somebody gives up.
 */
export function NewWorkspaceDialog({ present, onClose }: NewWorkspaceDialogProps) {
  const form = useId();
  const nameField = useRef<HTMLInputElement>(null);
  const { attach, submit, problem, pending, waiting, name, setName, slug, setSlug, giveUp } =
    useNewWorkspace(onClose);
  return (
    <Dialog
      open
      onOpenChange={onClose}
      size="sm"
      // The offer above it is to be read, and no answer to what was asked for.
      initialFocus={nameField}
      title="New workspace"
      description="A workspace is a separate group of people with pages of its own. You become its owner."
      footer={
        <>
          <DialogClose onClick={giveUp}>
            <Button>Cancel</Button>
          </DialogClose>
          <Button
            type="submit"
            form={form}
            variant="primary"
            loading={pending}
            disabled={waiting}
            focusableWhenDisabled
          >
            Create workspace
          </Button>
        </>
      }
    >
      <form ref={attach} id={form} onSubmit={submit} noValidate className="grid gap-4">
        {present !== undefined && present.role !== "guest" && (
          <OrSpace
            present={present}
            typed={name}
            onLeave={() => {
              giveUp();
              onClose();
            }}
          />
        )}
        <TextField
          ref={nameField}
          label="Name"
          name="name"
          autoComplete="off"
          value={name}
          onValueChange={setName}
          error={messageAt(problem, "name")}
        />
        <TextField
          label="Address"
          name="slug"
          autoComplete="off"
          autoCapitalize="none"
          spellCheck={false}
          maxLength={48}
          value={slug}
          onValueChange={setSlug}
          description={`Its pages are under /w/${slug === "" ? "…" : slug}. The address stays when you rename the workspace, so that links keep working.`}
          error={messageAt(problem, "slug")}
        />
        <FormError>{messageAt(problem, "form")}</FormError>
      </form>
    </Dialog>
  );
}
