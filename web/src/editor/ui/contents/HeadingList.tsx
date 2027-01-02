import type { Heading } from "./headings";

export const NO_HEADINGS = "The headings of this page will be listed here.";

interface HeadingListProps {
  headings: readonly Heading[];
  onLead: (heading: Heading) => void;
}

/**
 * The headings of a page from top to bottom, each as far in as it is deep below the largest that there is. Where the page is
 * only read, `features/blocks/contents.tsx` draws the same: one file for both would be one more for everybody.
 */
export function HeadingList({ headings, onLead }: HeadingListProps) {
  if (headings.length === 0) return <p className="blk-contents-none">{NO_HEADINGS}</p>;
  const largest = Math.min(...headings.map(({ level }) => level));
  return (
    <nav aria-label="Headings of this page" className="blk-contents">
      <ul>
        {headings.map((heading, at) => (
          <li key={at} data-deep={heading.level - largest} dir="auto">
            <button type="button" onClick={() => onLead(heading)}>
              {heading.text}
            </button>
          </li>
        ))}
      </ul>
    </nav>
  );
}
