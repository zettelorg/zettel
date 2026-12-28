import { Button } from "@/ui";

/** Said where a source has scripts. Nobody can change that here. */
export const HAS_SCRIPTS = "This block has scripts. They do not run.";

interface NoteProps {
  children: string;
  action: string;
  onAction: () => void;
}

/** What became of a block, with a way to try again. */
export function Note({ children, action, onAction }: NoteProps) {
  return (
    <div className="blk-shown-note">
      <span role="status">{children}</span>
      <Button size="sm" variant="outline" onClick={onAction}>
        {action}
      </Button>
    </div>
  );
}
