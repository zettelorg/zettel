import type { ApiToken, McpWrites, TokenReach, TokenScope } from "@/api/types";
import { Callout, Checkbox, FormError } from "@/ui";

/**
 * Whether a token with `scope` can be given to an AI assistant to write with at all. One that
 * only reads cannot, and the server refuses the consent for it.
 */
const canWrite: Record<TokenScope, boolean> = { read: false, write: true, full: true, admin: true };

/**
 * Where a new token may go, from what the form holds. Today that is always the whole workspace:
 * the choice of a single space belongs here, as another `kind`, once the spaces can be listed.
 */
export function chosenReach(scope: TokenScope, mcp: McpWrites): TokenReach {
  return { kind: "workspace", mcp: canWrite[scope] ? mcp : "refused" };
}

const consent: Record<McpWrites, boolean> = { refused: false, allowed: true };

export interface ReachFieldsProps {
  scope: TokenScope;
  mcp: McpWrites;
  onMcpChange: (mcp: McpWrites) => void;
  /** What the server said about where the token may go. */
  error: string | null;
}

/**
 * The part of the form about where a token may go. So far: whether an AI assistant may write
 * with a token for the whole workspace, asked only of a token that can write. The choice of a
 * space comes above it.
 */
export function ReachFields({ scope, mcp, onMcpChange, error }: ReachFieldsProps) {
  return (
    <div className="flex flex-col gap-3">
      {canWrite[scope] && (
        <Checkbox
          label="AI assistants may write with it too"
          description="Without this, an AI assistant that connects with the token can only read."
          checked={consent[mcp]}
          onCheckedChange={(checked) => onMcpChange(checked ? "allowed" : "refused")}
        />
      )}
      {canWrite[scope] && consent[mcp] && (
        <Callout tone="warn">
          An AI client with this token can copy anything you can read into any page you can write,
          also one that guests read. A page it reads can talk it into that. Leave this off unless
          you need it.
        </Callout>
      )}
      <FormError>{error}</FormError>
    </div>
  );
}

/** What an AI assistant may do with a token for the whole workspace, for the list. */
const aiNotes: Record<McpWrites, string> = {
  refused: "AI assistants only read",
  allowed: "AI assistants may write",
};

/** Where a token may go, in the list. Spaces have no names here until they can be listed. */
export function ReachCell({ reach }: { reach: ApiToken["reach"] }) {
  switch (reach.kind) {
    case "workspace":
      return (
        <span className="flex flex-col">
          <span>Whole workspace</span>
          <span className="text-xs text-ink-muted">{aiNotes[reach.mcp]}</span>
        </span>
      );
    case "space":
      return "One space";
  }
}

/** Whether to mark the token in its row, where it shows at every width. */
export function writesByAi(reach: ApiToken["reach"]): boolean {
  switch (reach.kind) {
    case "workspace":
      return consent[reach.mcp];
    case "space":
      return false;
  }
}
