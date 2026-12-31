import { Skeleton } from "@/ui";

/** While the first answer about comments is on its way. */
export function Waiting() {
  return (
    <div role="status" aria-label="Loading the comments" aria-busy="true" className="cm-waiting">
      <Skeleton shape="block" className="cm-skel" />
      <Skeleton shape="block" className="cm-skel" />
    </div>
  );
}
