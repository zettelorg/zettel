import type { ApiToken, McpWrites, SpaceId, TokenReach, TokenScope } from "@/api/types";
import { Callout, Checkbox, FormError, Select, type SelectOption } from "@/ui";

import { adds, fitsInSpace, scopeOrder, scopes } from "./scopes";
import type { SpaceChoice } from "./use-spaces";

/** Where a new token is to go: nowhere yet, one space, or the whole workspace. */
export type Where =
  | { kind: "unset" }
  | { kind: "space"; space_id: SpaceId }
  | { kind: "workspace" };

const WORKSPACE = "workspace";
type Option = SpaceId | typeof WORKSPACE;

/** "a, b and c" */
function listed(parts: readonly string[]): string {
  const last = parts.at(-1) ?? "";
  return parts.length < 2 ? last : `${parts.slice(0, -1).join(", ")} and ${last}`;
}

/** Whether a token with `scope` can change anything at all, and so be asked about AI assistants. */
const canWrite = (scope: TokenScope) => scope !== "read";

/**
 * What a token with `scope` lets whoever holds it do beyond copying what it reads, each scope
 * including the ones before it. It is what an AI assistant can be talked into, once it may write.
 */
function alsoOf(scope: TokenScope): string | null {
  const parts = scopeOrder.slice(0, scopeOrder.indexOf(scope) + 1).flatMap((one) => adds[one]);
  return parts.length === 0 ? null : listed(parts);
}

/**
 * Where the token goes with this scope, whatever was chosen before the scope: one that shares or
 * administers is for the whole workspace only.
 */
export function placeOf(scope: TokenScope, where: Where): Where {
  return fitsInSpace[scope] ? where : { kind: "workspace" };
}

/**
 * What the form sends, or `null` while no place is chosen. The server refuses the consent for a
 * token that only reads, so it is never sent with one.
 */
export function chosenReach(scope: TokenScope, where: Where, mcp: McpWrites): TokenReach | null {
  const place = placeOf(scope, where);
  switch (place.kind) {
    case "unset":
      return null;
    case "space":
      return { kind: "space", space_id: place.space_id };
    case "workspace":
      return { kind: "workspace", mcp: canWrite(scope) ? mcp : "refused" };
  }
}

const consent: Record<McpWrites, boolean> = { refused: false, allowed: true };

/** The word-for-word warning of `docs/mcp.md`, and how to do with less for each scope. */
const instead: Record<TokenScope, string> = {
  read: "",
  write: "Choose one space unless you need this.",
  full: `Choose “${scopes.write.label}” and one space unless you need this.`,
  admin: `Choose “${scopes.write.label}” and one space unless you need this.`,
};

function Warning({ scope }: { scope: TokenScope }) {
  const also = alsoOf(scope);
  return (
    <Callout tone="warn">
      An AI client with this token can copy anything you can read into any page you can write, also
      one that guests read.{also !== null && ` It can also ${also}.`} A page it reads can talk it
      into that. {instead[scope]}
    </Callout>
  );
}

const optionOf = (where: Where): Option | null => {
  switch (where.kind) {
    case "unset":
      return null;
    case "space":
      return where.space_id;
    case "workspace":
      return WORKSPACE;
  }
};

/** What is said under the choice: who reads the space, or what the whole workspace means. */
function about(place: Where, scope: TokenScope, spaces: readonly SpaceChoice[]): string {
  if (!fitsInSpace[scope]) {
    return "A token that shares, deletes for good or administers is for the whole workspace: sharing changes who reads the pages of a space.";
  }
  switch (place.kind) {
    case "unset":
      return "In one space a program sees and writes that space only, without its restricted pages. That is enough for most.";
    case "space": {
      const chosen = spaces.find(({ space }) => space.id === place.space_id);
      const readers = chosen?.readers ?? null;
      const whom = readers === null ? "" : ` What it writes there is ${readers}.`;
      return `It sees and writes this space only, without its restricted pages.${whom}`;
    }
    case "workspace":
      return "It reads whatever you can read. Whoever reads a page it writes may then read what it copied from elsewhere.";
  }
}

export interface ReachFieldsProps {
  scope: TokenScope;
  where: Where;
  onWhereChange: (where: Where) => void;
  /** The person's spaces, each with who reads it. */
  spaces: readonly SpaceChoice[];
  mcp: McpWrites;
  onMcpChange: (mcp: McpWrites) => void;
  /** What the server said about where the token may go. */
  error: string | null;
}

/**
 * The part of the form about where a token may go, and through what: one of the person's spaces
 * or the whole workspace, and for the whole workspace whether Zettel's built-in connection for AI
 * assistants may write with it. That is asked only of a token that can write.
 *
 * The box is not a lock, and the form says so: the API and the command line never ask about it.
 */
export function ReachFields({
  scope,
  where,
  onWhereChange,
  spaces,
  mcp,
  onMcpChange,
  error,
}: ReachFieldsProps) {
  const place = placeOf(scope, where);
  const inSpaces = fitsInSpace[scope] ? spaces : [];
  const options: SelectOption<Option>[] = [
    ...inSpaces.map(({ space, name, readers }) => ({
      value: space.id,
      label: readers === null ? name : `${name} · ${readers}`,
    })),
    { value: WORKSPACE, label: "The whole workspace" },
  ];
  const asked = place.kind === "workspace" && canWrite(scope);
  return (
    <div className="flex flex-col gap-3">
      <Select<Option>
        label="Where may it go?"
        placeholder="Choose a space, or the whole workspace"
        value={optionOf(place)}
        onValueChange={(option) =>
          onWhereChange(
            option === WORKSPACE ? { kind: "workspace" } : { kind: "space", space_id: option },
          )
        }
        options={options}
        disabled={!fitsInSpace[scope]}
        description={about(place, scope, spaces)}
      />
      {asked && (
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
          {consent[mcp] && <Warning scope={scope} />}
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

export interface ReachCellProps {
  reach: ApiToken["reach"];
  /** The spaces the person can open, or `undefined` until they are known. */
  spaces: readonly SpaceChoice[] | undefined;
}

/** How the space of a token is called: by its name, as long as the person can open it. */
function spaceName(space_id: SpaceId, spaces: readonly SpaceChoice[] | undefined): string {
  if (spaces === undefined) return "One space";
  return spaces.find(({ space }) => space.id === space_id)?.name ?? "A space you cannot open";
}

/** Where a token may go, in the list. */
export function ReachCell({ reach, spaces }: ReachCellProps) {
  switch (reach.kind) {
    case "workspace":
      return (
        <span className="flex flex-col">
          <span>Whole workspace</span>
          <span className="text-xs text-ink-muted">{aiNotes[reach.mcp]}</span>
        </span>
      );
    case "space":
      return (
        <span className="flex flex-col">
          <span>{spaceName(reach.space_id, spaces)}</span>
          <span className="text-xs text-ink-muted">This space only</span>
        </span>
      );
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
