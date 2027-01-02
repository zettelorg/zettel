import { useQuery } from "@tanstack/react-query";

import { hostOf, whose } from "@/api/destination";
import { meaningQuery } from "@/api/meaning";
import type { MeaningInfo, WorkspaceSummary } from "@/api/types";

import { Section } from "../shared/frame";
import { LoadFailure } from "../shared/list";

type GoesOut = Extract<MeaningInfo, { read_by: `another_computer${string}` }>;

/** A guest is told that it goes out, and not where to. */
function Where({ meaning }: { meaning: GoesOut }) {
  if (meaning.read_by === "another_computer_untold") return <>another computer, which reads it</>;
  const { destination, model } = meaning;
  return (
    <>
      <strong className="font-semibold wrap-anywhere">{hostOf(destination)}</strong>, to the model{" "}
      {model}
    </>
  );
}

function Words({ meaning }: { meaning: GoesOut }) {
  return (
    <div className="grid max-w-[64ch] gap-2 text-sm text-pretty">
      <p>
        The text of every page in a space that is open to the assistant goes to{" "}
        <Where meaning={meaning} />. So does what people say about these pages, and whatever anybody
        searches for. {meaning.read_by === "another_computer" && whose(meaning.destination)}
      </p>
      <p>
        An admin of this server has chosen that. In a space that is closed to the assistant, search
        finds words only, and nothing of it is sent: the page Spaces says which those are.
      </p>
    </div>
  );
}

/**
 * Where the text of the pages goes so that search finds what says the same in other words. An admin of the
 * server decides that alone, so everybody can read it here, guests included. Nothing is said where there is none.
 */
export function MeaningSection({ workspace }: { workspace: WorkspaceSummary }) {
  const query = useQuery(meaningQuery(workspace.id));
  const meaning = query.data;
  if (query.error !== null && !query.isFetching) {
    // Nobody is told of it in another way, so it does not look as if nothing went anywhere. Nor does an older answer.
    return (
      <Section title="Search by meaning">
        <LoadFailure
          what="where the text of the pages goes"
          error={query.error}
          onRetry={() => void query.refetch()}
          retrying={query.isRefetching}
        />
      </Section>
    );
  }
  if (meaning === undefined || meaning.read_by === "nobody") return null;
  return (
    <Section
      title="Search by meaning"
      description="A model reads the pages, so that search also finds those that say the same in other words."
    >
      {meaning.read_by === "this_server" ? (
        <p className="max-w-[64ch] text-sm text-pretty">
          It runs on this server, and nothing leaves it for that.
        </p>
      ) : (
        <Words meaning={meaning} />
      )}
    </Section>
  );
}
