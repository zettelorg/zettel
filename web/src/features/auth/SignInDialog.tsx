import { useLocation } from "@tanstack/react-router";

import { leaveFor } from "@/lib/leave";
import { Button, Dialog } from "@/ui";

/** Opens above the current page when the session has ended. Closing it leaves the page as it is. */
export function SignInDialog({ onClose }: { onClose: () => void }) {
  const here = useLocation({ select: ({ href }) => href });
  return (
    <Dialog
      open
      onOpenChange={onClose}
      size="sm"
      title="Sign in again"
      description="Your session has ended."
      footer={
        <Button
          variant="primary"
          onClick={() => leaveFor(`/login?next=${encodeURIComponent(here)}`)}
        >
          Sign in
        </Button>
      }
    />
  );
}
