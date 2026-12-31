import type { SubmitEvent } from "react";

import { parseText } from "@/api/boundary";
import { request } from "@/api/request";
import type { NewWorkspace } from "@/api/types";
import { useFormDraft } from "@/lib/form-draft";

import { refusedWorkspace, useWorkspaceMade } from "./make-workspace";
import { suggestSlug } from "./slug";
import { useFormRequest } from "./use-form-request";

const inputs = { name: "name", slug: "slug" } as const;

const own = { ...refusedWorkspace, slug_taken: "This address is taken. Choose another one." };

/** As somebody types an address: what cannot be part of one becomes a hyphen at once. */
const asAddress = (typed: string) => typed.toLowerCase().replace(/[^a-z0-9-]/g, "-");

/**
 * Makes a workspace and opens it, while its dialog is still there; `done` is called once it is
 * open. The address follows the name until somebody types one of their own.
 */
export function useNewWorkspace(done: () => void) {
  const made = useWorkspaceMade();
  const draft = useFormDraft("new-workspace", (kept) => ({
    name: kept.text("name", ""),
    /** Whether the address follows the name, or is one that somebody typed. */
    address: kept.choice("address", ["follows", "typed"], "follows"),
    slug: kept.text("slug", ""),
  }));
  const { fields, change } = draft;
  const { name } = fields;
  const suggested = name.trim() === "" ? "" : suggestSlug(name);
  const slug = fields.address === "typed" ? fields.slug : suggested;

  const form = useFormRequest({
    inputs,
    about: { slug_taken: "slug" },
    own,
    send: (body: NewWorkspace) => {
      const sent = request("POST /api/workspaces", { body });
      draft.storedBy(sent);
      return sent;
    },
    done: async (workspace) => {
      // Somebody who gave up while the server was answering stays where they are.
      if (await made.open(workspace)) done();
    },
    failed: made.failed,
  });

  const submit = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    const address = parseText("WorkspaceSlug", slug);
    if (name.trim() === "") {
      form.refuse({ at: "name", message: "Give the workspace a name." });
    } else if (address === null) {
      const message =
        slug === ""
          ? "Give the workspace an address."
          : "Start and end the address with a letter or a digit.";
      form.refuse({ at: "slug", message });
    } else {
      form.send({ name: name.trim(), slug: address });
    }
  };

  return {
    ...form,
    submit,
    name,
    setName: (typed: string) => change({ name: typed }),
    slug,
    setSlug: (typed: string) => change({ address: "typed", slug: asAddress(typed) }),
    /** The person gives up: nothing of what they typed is kept. */
    giveUp: draft.forget,
  };
}
