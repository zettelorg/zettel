import "./contents.css";

export const NO_HEADINGS = "The headings of this page will be listed here.";

interface Listed {
  level: number;
  text: string;
}

export interface HeadingListProps<Heading extends Listed> {
  headings: readonly Heading[];
  /** `undefined` where nothing can be led to, as in a part of an older version. */
  onLead: ((heading: Heading) => void) | undefined;
}

/** The headings of a page from top to bottom, each as far in as it is deep below the largest that there is. */
export function HeadingList<Heading extends Listed>({
  headings,
  onLead,
}: HeadingListProps<Heading>) {
  if (headings.length === 0) return <p className="contents-none">{NO_HEADINGS}</p>;
  const largest = Math.min(...headings.map(({ level }) => level));
  return (
    <nav aria-label="Headings of this page" className="contents">
      <ul>
        {headings.map((heading, at) => (
          <li key={at} data-deep={heading.level - largest} dir="auto">
            {onLead === undefined ? (
              heading.text
            ) : (
              <button type="button" onClick={() => onLead(heading)}>
                {heading.text}
              </button>
            )}
          </li>
        ))}
      </ul>
    </nav>
  );
}
