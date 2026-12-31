import { useId } from "react";

import { messageAt } from "@/api/form-problem";
import { Button, Dialog, DialogClose, FormError, TextField } from "@/ui";

import { useNewWorkspace } from "./use-new-workspace";

/**
 * For whoever may make workspaces: `new_workspaces` of the person says so. Mount it to open it. It
 * closes itself once the new workspace is open, and by `onClose` when somebody gives up.
 */
export function NewWorkspaceDialog({ onClose }: { onClose: () => void }) {
  const form = useId();
  const { attach, submit, problem, pending, waiting, name, setName, slug, setSlug, giveUp } =
    useNewWorkspace(onClose);
  return (
    <Dialog
      open
      onOpenChange={onClose}
      size="sm"
      title="New workspace"
      description="A workspace has its own pages and its own members. You become its owner."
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
