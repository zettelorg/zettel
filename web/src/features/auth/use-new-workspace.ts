import { useRouter } from "@tanstack/react-router";
import { useEffect, useRef, useState, type SubmitEvent } from "react";

import { parseText } from "@/api/boundary";
import { request } from "@/api/request";
import type { NewWorkspace } from "@/api/types";
import { addWorkspace } from "@/app/session";

import { suggestSlug } from "./slug";
import { useFormRequest } from "./use-form-request";

const inputs = { name: "name", slug: "slug" } as const;

const own = { slug_taken: "This address is taken. Choose another one." };

/** As somebody types an address: what cannot be part of one becomes a hyphen at once. */
const asAddress = (typed: string) => typed.toLowerCase().replace(/[^a-z0-9-]/g, "-");

/**
 * Makes a workspace and opens it, while its dialog is still there; `done` is called once it is
 * open. The address follows the name until somebody types one of their own.
 */
export function useNewWorkspace(done: () => void) {
  const router = useRouter();
  const [name, setName] = useState("");
  const [typedSlug, setTypedSlug] = useState<string | null>(null);
  const shown = useRef(false);
  useEffect(() => {
    shown.current = true;
    return () => {
      shown.current = false;
    };
  }, []);
  const slug = typedSlug ?? (name.trim() === "" ? "" : suggestSlug(name));

  const form = useFormRequest({
    inputs,
    about: { slug_taken: "slug" },
    own,
    send: (body: NewWorkspace) => request("POST /api/workspaces", { body }),
    done: async (workspace) => {
      // It exists, whatever became of the dialog meanwhile.
      addWorkspace(workspace);
      // Somebody who gave up while the server was answering stays where they are.
      if (!shown.current) return;
      await router.navigate({ to: "/w/$slug", params: { slug: workspace.slug } });
      done();
    },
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
    setName,
    slug,
    setSlug: (typed: string) => setTypedSlug(asAddress(typed)),
  };
}
