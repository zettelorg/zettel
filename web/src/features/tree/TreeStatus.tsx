import { Button, Skeleton } from "@/ui";

const widths = ["w-24", "w-36", "w-28", "w-40", "w-20", "w-32"];

export interface TreeStatusProps {
  /** Reading the pages failed, and is tried again by itself. */
  failed: boolean;
  onRetry: () => void;
}

/** What stands in the sidebar until there are pages to show: their outline, or what went wrong. */
export function TreeStatus({ failed, onRetry }: TreeStatusProps) {
  if (failed) {
    return (
      <div role="status" className="px-2 py-3 text-sm text-ink-muted">
        <p className="text-pretty">The pages could not be loaded. Zettel keeps trying.</p>
        <Button size="sm" className="mt-2" onClick={onRetry}>
          Try now
        </Button>
      </div>
    );
  }
  return (
    <div role="status" aria-busy="true" aria-label="Loading pages" className="flex flex-col pt-2">
      {widths.map((width, at) => (
        <div key={at} className="flex h-row items-center gap-2 px-2">
          <Skeleton shape="block" className="size-4 rounded-xs" />
          <Skeleton className={width} />
        </div>
      ))}
    </div>
  );
}
