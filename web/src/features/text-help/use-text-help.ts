import { useQueryClient } from "@tanstack/react-query";
import { useEffect, useMemo } from "react";

import type { PageId } from "@/api/types";
import { useMe, useWorkspace } from "@/app/session";
import type { TextHelp } from "@/editor";

import { Helper } from "./helper";

/** Help with the text of a page, for whoever can have it: no guest, and nobody on a server without AI. */
export function useTextHelp(page: PageId): TextHelp | null {
  const { id, role } = useWorkspace();
  const { ai } = useMe();
  const client = useQueryClient();
  const canHave = role !== "guest" && ai !== "off";
  const help = useMemo(
    () => (canHave ? new Helper(client, id, page) : null),
    [canHave, client, id, page],
  );
  useEffect(() => () => help?.end(), [help]);
  return help;
}
