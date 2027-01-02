import type { NewSpaceDialogProps } from "@/features/spaces";
import type { NewWorkspaceDialogProps } from "@/features/auth";
import { later } from "@/lib/later";
import { NoDialog } from "@/ui";

/**
 * The dialogs that open over any screen of the shell. Each is loaded when somebody asks for it, and one that does not come leaves
 * the screen as it is.
 */

// With the other screens that come before a workspace.
const useAuth = later(() => import("@/features/auth"));
const useSpaces = later(() => import("@/features/spaces"));

export function NewWorkspaceDialog(props: NewWorkspaceDialogProps) {
  const code = useAuth();
  if (code.is === "here") return <code.parts.NewWorkspaceDialog {...props} />;
  return code.is === "lost" ? (
    <NoDialog what="The form for a workspace" onClose={props.onClose} />
  ) : null;
}

export function NewSpaceDialog(props: NewSpaceDialogProps) {
  const code = useSpaces();
  if (code.is === "here") return <code.parts.NewSpaceDialog {...props} />;
  return code.is === "lost" ? (
    <NoDialog what="The form for a space" onClose={props.onClose} />
  ) : null;
}
