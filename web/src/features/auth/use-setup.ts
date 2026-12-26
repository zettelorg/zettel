import { useQueryClient } from "@tanstack/react-query";
import { useRouter } from "@tanstack/react-router";
import type { SubmitEvent } from "react";

import { parseText } from "@/api/boundary";
import type { Problem } from "@/api/form-problem";
import { keys } from "@/api/keys";
import { request } from "@/api/request";
import type { ApiErrorCode, ClaimInstance, SetupToken } from "@/api/types";
import { completeSignIn } from "@/app/session";

import { accountProblem, readAccount, type AccountInput } from "./AccountFields";
import { fieldText } from "./form";
import { linkToken } from "./fragment-token";
import { useFormRequest } from "./use-form-request";

/** The token of the link that the server prints while nobody has set it up. */
export const setupLink = linkToken("/setup", (raw) => parseText("SetupToken", raw));

type Input = AccountInput | "workspace_name";

const inputs = {
  display_name: "display_name",
  email: "email",
  password: "password",
  workspace_name: "workspace_name",
} as const;

const own = { conflict: "Somebody else has just set this server up." };

function problemIn(claim: ClaimInstance): Problem<Input> | null {
  const account = accountProblem(claim);
  if (account !== null) return account;
  if (claim.workspace_name !== "") return null;
  return { at: "workspace_name", message: "Give the workspace a name." };
}

/** Makes the first account and its workspace, and then opens that workspace. */
export function useSetup(token: SetupToken | null) {
  const router = useRouter();
  const client = useQueryClient();
  const form = useFormRequest({
    inputs,
    own,
    send: (body: ClaimInstance) => request("POST /api/setup", { body }),
    done: async (me) => {
      await completeSignIn(me);
      await router.navigate({ to: "/" });
      setupLink.forget();
    },
    failed: (code: ApiErrorCode | null) => {
      // Set up by somebody else meanwhile. The page asks, and then says so in place of the form.
      if (code === "conflict") void client.invalidateQueries({ queryKey: keys.session });
    },
  });

  const submit = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (token === null) return;
    const data = new FormData(event.currentTarget);
    const workspace = fieldText(data, "workspace_name").trim();
    const claim = { token, ...readAccount(data), workspace_name: workspace };
    const problem = problemIn(claim);
    if (problem === null) form.send(claim);
    else form.refuse(problem);
  };

  return { ...form, submit };
}
