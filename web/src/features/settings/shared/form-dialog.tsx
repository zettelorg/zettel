import { useId, type ReactNode, type SyntheticEvent } from "react";

import { Button, Dialog, FormError } from "@/ui";

export type FormDialogTone = "default" | "danger";

export interface FormDialogProps {
  title: string;
  description?: ReactNode;
  /** The verb of what the form does: "Create group". */
  submitLabel: string;
  /** `danger` for a form that destroys something. */
  tone?: FormDialogTone;
  /** The request is on its way. */
  pending: boolean;
  /** `false` while the form cannot be sent as it is. */
  ready?: boolean;
  /** A failure that is about no single field of the form. */
  error?: string | null;
  onSubmit: () => void;
  onClose: () => void;
  /** The fields. */
  children: ReactNode;
}

/**
 * A short form in a dialog: its fields, a failure beside them, Cancel and the action. Its owner
 * shows it for as long as it is needed and closes it after the request succeeded.
 */
export function FormDialog({
  title,
  description,
  submitLabel,
  tone = "default",
  pending,
  ready = true,
  error,
  onSubmit,
  onClose,
  children,
}: FormDialogProps) {
  const formId = useId();
  const submit = (event: SyntheticEvent) => {
    event.preventDefault();
    // Enter in a field asks too, also while the button is busy.
    if (ready && !pending) onSubmit();
  };
  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
      size="sm"
      title={title}
      description={description}
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button
            type="submit"
            form={formId}
            variant={tone === "danger" ? "danger" : "primary"}
            loading={pending}
            disabled={!ready}
          >
            {submitLabel}
          </Button>
        </>
      }
    >
      <form id={formId} noValidate onSubmit={submit} className="flex flex-col gap-4">
        {children}
        <FormError>{error}</FormError>
      </form>
    </Dialog>
  );
}
