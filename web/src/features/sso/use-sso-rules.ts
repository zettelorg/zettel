import { useQuery, useQueryClient } from "@tanstack/react-query";

import { keys } from "@/api/keys";
import { itemsOf } from "@/api/list";
import { request } from "@/api/request";
import type { SsoRuleEdit, SsoRulePreview } from "@/api/types";
import { refusals, settle, useChange } from "@/features/settings";

/** The rules that were set in the browser. Those of the settings are in the overview. */
export function useSsoRules() {
  return useQuery({
    queryKey: keys.adminSsoRules,
    queryFn: ({ signal }) => itemsOf(request("GET /api/admin/sso/rules", {}, signal)),
    // The page says in its own place that they could not be loaded.
    meta: { handles: "all" },
  });
}

/** Why nobody is shown what a change would do: it cannot be made. */
export const cannotBe = refusals(
  [
    "conflict",
    "There is a rule for this group and this place already, here or in the settings of the server, or there are 200 rules, which is the most. Or it would change more than 500 things at once: a rule in the settings of the server can, person by person.",
  ],
  ["slug_taken", "There is a workspace with this address. Leave this empty to use it."],
  ["not_found", "This rule is gone. Somebody else has removed it."],
);

/** Why a change was not made that somebody was shown. */
export const isNoMore = refusals(
  [
    "conflict",
    "It would do something else by now than what was shown, so nothing was changed. Look at it again.",
  ],
  ["slug_taken", "Somebody has made a workspace with this address meanwhile."],
  ["not_found", "This rule is gone. Somebody else has removed it."],
);

/** What was shown, and for which change. It says nothing about any other. */
export interface Shown {
  edit: SsoRuleEdit;
  preview: SsoRulePreview;
  /** Since when it is on the screen. */
  since: number;
}

/** Asks what a change of the rules would do. It changes nothing. */
export function usePreview() {
  return useChange({
    send: (edit: SsoRuleEdit) => request("POST /api/admin/sso/rules/preview", { body: edit }),
    notDone: () => "Nobody could find out what the rule would do.",
    unknown: () => "The server did not say what this would do. Nothing was changed.",
    known: () => cannotBe,
  });
}

/** Makes the change that was shown. */
export function useChangeRules(done: () => void) {
  const client = useQueryClient();
  return useChange({
    send: ({ edit, preview }: Shown) =>
      request("POST /api/admin/sso/rules", { body: { edit, seen: preview.seen } }),
    notDone: () => "The rules were not changed.",
    unknown: () => "We don’t know if the rules were changed.",
    known: () => isNoMore,
    done,
    // A rule can make a workspace, or let in whoever sets it: the session lists it then.
    settled: (_answer, error) => settle(client, error, keys.adminSsoRules, keys.session),
  });
}
