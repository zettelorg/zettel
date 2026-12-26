import { queryOptions, useQuery } from "@tanstack/react-query";

import { keys } from "@/api/keys";
import { request } from "@/api/request";

/**
 * Single sign-on as the server is set up for it. The server asks the provider while it answers
 * this, so it can take as long as the provider takes, and is asked anew on each visit.
 */
const ssoOverviewQuery = queryOptions({
  queryKey: keys.adminSso,
  queryFn: ({ signal }) => request("GET /api/admin/sso", {}, signal),
  // The page says what failed, and offers to ask again.
  meta: { handles: "all" },
});

export function useSsoOverview() {
  return useQuery(ssoOverviewQuery);
}
