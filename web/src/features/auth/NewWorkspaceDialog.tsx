import { useId } from "react";

import { messageAt } from "@/api/form-problem";
import { makesSpaces, whoMakesSpaces } from "@/api/spaces";
import type { WorkspaceSummary } from "@/api/types";
import { newSpace } from "@/lib/new-space";
import { Button, Callout, Dialog, DialogClose, FormError, TextField } from "@/ui";

import { useNewWorkspace } from "./use-new-workspace";

/**
 * Before somebody makes a second workspace: most who want to keep topics apart need a space. Which of the two is right goes
 * by the people.
 */
function OrSpace({
  present: { name, role },
  onLeave,
}: {
  present: WorkspaceSummary;
  onLeave: () => void;
}) {
  return (
    <Callout
      action={
        makesSpaces[role] && (
          <Button
            size="sm"
            onClick={() => {
              onLeave();
              newSpace.ask();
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
  /** The workspace that the person is in now. */
  present: WorkspaceSummary | undefined;
  onClose: () => void;
}

/**
 * For whoever may make workspaces: `new_workspaces` of the person says so. Mount it to open it. It
 * closes itself once the new workspace is open, and by `onClose` when somebody gives up.
 */
export function NewWorkspaceDialog({ present, onClose }: NewWorkspaceDialogProps) {
  const form = useId();
  const { attach, submit, problem, pending, waiting, name, setName, slug, setSlug, giveUp } =
    useNewWorkspace(onClose);
  return (
    <Dialog
      open
      onOpenChange={onClose}
      size="sm"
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
        {present !== undefined && (
          <OrSpace
            present={present}
            onLeave={() => {
              giveUp();
              onClose();
            }}
          />
        )}
        <TextField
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
