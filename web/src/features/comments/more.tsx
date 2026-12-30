import { Button } from "@/ui";

import { LoadFailure } from "./entry";

interface MoreProps {
  /** The list that is read part by part. */
  asked: {
    hasNextPage: boolean;
    isFetchingNextPage: boolean;
    isFetchNextPageError: boolean;
    fetchNextPage: () => Promise<unknown>;
  };
  /** What the button says. */
  children: string;
}

/** Under a list that has more: the button for its next part, or that this part could not be loaded. */
export function More({ asked, children }: MoreProps) {
  const next = () => void asked.fetchNextPage();
  if (asked.isFetchNextPageError) {
    return <LoadFailure onAgain={next} isAsking={asked.isFetchingNextPage} />;
  }
  if (!asked.hasNextPage) return null;
  return (
    <Button variant="ghost" size="sm" loading={asked.isFetchingNextPage} onClick={next}>
      {children}
    </Button>
  );
}
