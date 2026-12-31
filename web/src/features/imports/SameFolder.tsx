import type { EarlierFolder, EarlierFolderChoice } from "@/api/types";
import { When } from "@/features/settings";

import { Either } from "./Either";
import { many } from "./numbers";

interface SameFolderProps {
  earlier: EarlierFolder;
  choice: EarlierFolderChoice;
  onChoice: (choice: EarlierFolderChoice) => void;
}

/**
 * Whether this is the folder of an earlier import. Notes in a folder have no ids, so the server can
 * only guess, and a wrong guess would put private notes below pages that others can open.
 */
export function SameFolder({ earlier, choice, onChoice }: SameFolderProps) {
  const { existing, new_files: files } = earlier.go_on;
  const there = `${many(existing, "note has its page", "notes have their pages")} already, and those stay as they are.`;
  const own =
    files === 0 ? "" : ` ${many(files, "new file", "new files")} go on a page of their own.`;
  return (
    <Either
      title="A folder that you know?"
      choice={choice}
      onChoice={onChoice}
      options={[
        {
          value: "go_on",
          label: "Go on with that import",
          means: `${there} New notes go where they are in the folder, also below pages that are there: whoever can open those can open them.${own}`,
        },
        {
          value: "as_new",
          label: "Import it as a new folder",
          means: "Every note gets a new page, and nothing is put below the pages that are there.",
        },
      ]}
    >
      {earlier.proposal === "go_on" ? "This looks like" : "This may be"} the folder that was
      imported on <When at={earlier.at} form="moment" />
      {earlier.proposal === "go_on" ? "." : ", but most of its notes say something else."}
    </Either>
  );
}
