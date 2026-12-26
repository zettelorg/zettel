import type { ApiToken, McpWrites, TokenReach, TokenScope } from "@/api/types";
import { Callout, Checkbox, FormError } from "@/ui";

import { adds, scopes } from "./scopes";

const order = ["read", "write", "full", "admin"] as const satisfies TokenScope[];

/** "a, b and c" */
function listed(parts: readonly string[]): string {
  const last = parts.at(-1) ?? "";
  return parts.length < 2 ? last : `${parts.slice(0, -1).join(", ")} and ${last}`;
}

/**
 * Everything a token with `scope` lets whoever holds it do beyond reading, each scope including
 * the ones before it, or `null` when it only reads. It is what an AI assistant can be talked
 * into, once it may write.
 */
function harmOf(scope: TokenScope): string | null {
  const parts = order.slice(0, order.indexOf(scope) + 1).flatMap((one) => adds[one]);
  return parts.length === 0 ? null : listed(parts);
}

/**
 * Where a new token may go, from what the form holds. Today that is always the whole workspace:
 * the choice of a single space belongs here, as another `kind`, once the spaces can be listed.
 * The server refuses the consent for a token that only reads, so it is never sent with one.
 */
export function chosenReach(scope: TokenScope, mcp: McpWrites): TokenReach {
  return { kind: "workspace", mcp: harmOf(scope) === null ? "refused" : mcp };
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
 * The part of the form about where a token may go, and through what. So far: whether Zettel's
 * built-in connection for AI assistants may write with a token for the whole workspace, asked
 * only of a token that can write. The choice of a space comes above it.
 *
 * The box is not a lock, and the form says so: the API and the command line never ask about it.
 */
export function ReachFields({ scope, mcp, onMcpChange, error }: ReachFieldsProps) {
  const risk = harmOf(scope);
  return (
    <div className="flex flex-col gap-3">
      {risk !== null && (
        <>
          <Checkbox
            label="AI assistants may write through Zettel's built-in connection"
            description="Without this, the built-in connection for AI assistants only reads with this token."
            checked={consent[mcp]}
            onCheckedChange={(checked) => onMcpChange(checked ? "allowed" : "refused")}
          />
          <Callout>
            This box is about the built-in connection only. Over the API and the ztl command line
            the token always does everything chosen above, and an assistant that can run commands
            can use those. For an assistant that should only read, choose “{scopes.read.label}”.
          </Callout>
          {consent[mcp] && (
            <Callout tone="warn">
              An AI assistant with this token can {risk}. A page it reads can talk it into that.
              Leave this off unless you need it.
            </Callout>
          )}
        </>
      )}
      <FormError>{error}</FormError>
    </div>
  );
}

/** What the built-in connection for AI assistants does with a token for the whole workspace. */
const aiNotes: Record<McpWrites, string> = {
  refused: "Built-in AI connection: reads only",
  allowed: "Built-in AI connection: may write",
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
