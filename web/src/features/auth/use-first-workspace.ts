import type { SubmitEvent } from "react";

import { parseText } from "@/api/boundary";
import { errorCode } from "@/api/errors";
import { request } from "@/api/request";
import type { WorkspaceSummary } from "@/api/types";
import { useFormDraft } from "@/lib/form-draft";
import { randomUuid } from "@/lib/random-uuid";

import { refusedWorkspace, useWorkspaceMade } from "./make-workspace";
import { suggestSlug } from "./slug";
import { useFormRequest } from "./use-form-request";

/** The longest name a workspace can have. */
const longest = 100;

/** "Ana's workspace", to begin with. */
export function nameFor(person: string): string {
  const name = `${person}'s workspace`;
  return name.length <= longest ? name : "My workspace";
}

const inputs = { name: "name" } as const;

const own = { ...refusedWorkspace, slug_taken: "This name did not work. Choose another one." };

function makeAt(name: string, address: string): Promise<WorkspaceSummary> {
  const slug = parseText("WorkspaceSlug", address);
  if (slug === null) throw new Error(`"${address}" is no workspace address`);
  return request("POST /api/workspaces", { body: { name, slug } });
}

/**
 * Makes a workspace with the address that its name suggests. Two people can be called Ana, and
 * whoever comes second has asked for a workspace and not for an address: theirs gets a few more
 * characters. Those are random, so that they do not say how many others there are.
 */
async function makeNamed(name: string): Promise<WorkspaceSummary> {
  const address = suggestSlug(name);
  try {
    return await makeAt(name, address);
  } catch (error) {
    if (errorCode(error) !== "slug_taken") throw error;
    const room = address.slice(0, 41).replace(/-+$/, "");
    return makeAt(name, `${room}-${randomUuid().slice(0, 6)}`);
  }
}

/** The form for somebody who is in no workspace: a name, which is there already, and one press. */
export function useFirstWorkspace(person: string) {
  const made = useWorkspaceMade();
  const draft = useFormDraft("first-workspace", (kept) => ({
    name: kept.text("name", nameFor(person)),
  }));
  const { name } = draft.fields;
  const form = useFormRequest({
    inputs,
    own,
    send: (chosen: string) => {
      const sent = makeNamed(chosen);
      draft.storedBy(sent);
      return sent;
    },
    done: made.open,
    failed: made.failed,
  });
  const submit = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (name.trim() === "") form.refuse({ at: "name", message: "Give the workspace a name." });
    else form.send(name.trim());
  };
  return { ...form, submit, name, setName: (typed: string) => draft.change({ name: typed }) };
}
