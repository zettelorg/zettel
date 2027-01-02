import { later } from "@/lib/later";
import { Lost } from "@/ui";

import type { RecoveryProps } from "./Recovery";

const useRecovery = later(() => import("./Recovery"));

/**
 * What stands under a page whose text is damaged: the last version that can be read, and the way
 * back to it. It is a chunk of its own, which nobody loads who never meets such a page.
 */
export function Recovery(props: RecoveryProps) {
  const code = useRecovery();
  if (code.is === "here") return <code.parts.Recovery {...props} />;
  return code.is === "lost" ? (
    <Lost code={code}>The way to recover this page could not be loaded.</Lost>
  ) : null;
}
