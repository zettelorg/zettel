import { useQueryClient } from "@tanstack/react-query";
import type { SubmitEvent } from "react";

import { parseText } from "@/api/boundary";
import { keys } from "@/api/keys";
import { request } from "@/api/request";
import type { ResetPassword, ResetToken } from "@/api/types";
import { newPasswordProblem } from "@/lib/new-password";

import { fieldText } from "./form";
import { linkToken } from "./fragment-token";
import { useFormRequest } from "./use-form-request";

/** The token of a reset link, which an admin of the server makes for somebody. */
export const resetLink = linkToken("/reset", (raw) => parseText("ResetToken", raw));

const inputs = { password: "password" } as const;

/** Sets a new password with a reset link. It signs nobody in. */
export function useReset(token: ResetToken | null) {
  const client = useQueryClient();
  const form = useFormRequest({
    inputs,
    send: (body: ResetPassword) => request("POST /api/auth/password-reset", { body }),
    done: async () => {
      // The reset ended every session of the account, perhaps the one in this browser.
      await client.invalidateQueries({ queryKey: keys.session, refetchType: "none" });
      // The token is used up and stays known: the page that says so is drawn for this link.
    },
  });

  const submit = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (token === null) return;
    const password = fieldText(new FormData(event.currentTarget), "password");
    const problem = newPasswordProblem(password);
    if (problem === null) form.send({ token, password });
    else form.refuse({ at: "password", message: problem });
  };

  return { ...form, submit };
}
