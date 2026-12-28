import type { LinkState, Loss, ProviderGift, ProviderName } from "@/api/types";

type Linked = Extract<LinkState, { state: "linked" }>;

const listed = new Intl.ListFormat("en", { style: "long", type: "conjunction" });

const words = {
  workspace: ({ workspace }) => `the workspace ${workspace}`,
  last_owner: ({ workspace }) => `the workspace ${workspace}`,
  groups: ({ workspace, loss }) =>
    loss.what === "groups" && loss.names.length > 0
      ? `your place in ${listed.format(loss.names)} in the workspace ${workspace}`
      : `what is shared with a group of yours in the workspace ${workspace}`,
} as const satisfies Record<Loss["what"], (gift: ProviderGift) => string>;

/** What somebody loses who disconnects, for the question before. `""` if that is nothing. */
export function losses({ gifts, is_server_admin }: Linked, provider: ProviderName): string {
  const admin = is_server_admin ? ["the role of a server admin"] : [];
  const lost = [...gifts.map((gift) => words[gift.loss.what](gift)), ...admin];
  if (lost.length === 0) return "";
  const all = listed.format(lost);
  const leaves = gifts.some(({ loss }) => loss.what !== "groups");
  const rest = leaves
    ? " With a workspace go your API tokens for it and what was shared with you there, and your private pages stay behind."
    : "";
  return ` You also lose what groups at ${provider} gave you: ${all}.${rest} This happens at once.`;
}

/** Why somebody cannot disconnect who is the only owner of a workspace that they would leave. */
export function ownerFirst(gifts: readonly ProviderGift[], provider: ProviderName): string {
  const theirs = gifts.filter(({ loss }) => loss.what === "last_owner");
  const names = listed.format(theirs.map(({ workspace }) => workspace));
  return `You are the only owner of ${names}, and would leave it, because a group at ${provider} let you in. Make somebody else an owner there first.`;
}
