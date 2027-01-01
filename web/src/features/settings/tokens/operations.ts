// This module imports nothing, so that `tooling/token-operations.test.ts` can read it and compare
// it with the API document.

/**
 * How a change by a program can be put back, as far as it can. No more is kept than this says,
 * so the texts promise no more.
 */
export type Undo =
  /** A page was made: putting it in the trash takes it away again. */
  | "trash_it"
  /** A page was copied. The line is about the copy, and the page it was made from must stay. */
  | "trash_copy"
  /** A page went to the trash: it can be restored until somebody deletes it for good. */
  | "restore_it"
  /** A page was moved: the old place is known, the old position among its siblings is not. */
  | "move_back"
  /** A title, an icon or other names were changed: the old ones are known. */
  | "put_back"
  /** Who can open something was changed: by hand, and whoever read it meanwhile has read it. */
  | "by_hand"
  /** Deleted for good. */
  | "from_backup";

/** Where the page stands in `Deed.did`. */
export const PAGE = "{page}";

export interface Deed {
  /**
   * What the program did, as it reads after its token's name: "moved {page}". An operation that
   * is about a page has `{page}` where the page is named, and no other has it.
   */
  did: string;
  /** The same for a change that was not made, after "tried to": "move {page}". */
  to: string;
  /** `null` when nothing is known about undoing it. */
  undo: Undo | null;
}

const deed = (did: string, to: string, undo: Undo | null = null): Deed => ({ did, to, undo });

const moved = deed("moved {page}", "move {page}", "move_back");
const restored = deed("took {page} out of the trash", "take {page} out of the trash");

/**
 * The same by the tool that agrees that other people can read the page where it then is. An attempt
 * at that with a token that may not share is what its owner has most reason to look at.
 */
const letRead = "and let whoever reads that place read it";
const movedToReaders = deed(`moved {page}, ${letRead}`, `move {page}, ${letRead}`, "move_back");
const restoredToReaders = deed(
  `took {page} out of the trash, ${letRead}`,
  `take {page} out of the trash, ${letRead}`,
);

/** What a program does with properties and with what pages have of them. */
const properties: Record<string, Deed> = {
  create_property: deed("made a property", "make a property"),
  change_property: deed("changed a property", "change a property"),
  delete_property: deed("deleted a property", "delete a property"),
  restore_option: deed(
    "brought back an option of a property",
    "bring back an option of a property",
  ),
  restore_property: deed("brought a deleted property back", "bring a deleted property back"),
  create_option: deed("added an option to a property", "add an option to a property"),
  change_option: deed(
    "changed the name, the colour or the place of an option of a property",
    "change the name, the colour or the place of an option of a property",
  ),
  delete_option: deed(
    "deleted an option of a property",
    "delete an option of a property",
    "from_backup",
  ),
  change_page_properties: deed("changed properties of {page}", "change properties of {page}"),
};

/** What a program does with a database: its columns, its views and its rows. */
const databases: Record<string, Deed> = {
  create_database: deed("made {page}, a database", "make a database", "trash_it"),
  change_page_to_database: deed("made {page} a database", "make {page} a database"),
  add_column: deed("added a column to {page}", "add a column to {page}"),
  move_column: deed("moved a column of a database", "move a column of a database"),
  remove_column: deed("took a column out of a database", "take a column out of a database"),
  create_view: deed("made a view of {page}", "make a view of {page}"),
  change_view: deed("changed a view of a database", "change a view of a database"),
  delete_view: deed("deleted a view of a database", "delete a view of a database", "from_backup"),
  create_row: deed("made {page}, a row of a database", "add a row to {page}", "trash_it"),
  move_row: deed(
    "moved {page} among the rows of its database",
    "move {page} among the rows of its database",
  ),
  change_rows: deed("changed rows of {page}", "change rows of {page}"),
};

/** What is done to several pages at once: `pages` is what they are called, with how many there are if that is known. */
const ofSeveral = {
  move_pages: (pages: string) => deed(`moved ${pages}`, `move ${pages}`),
  restore_pages: (pages: string) =>
    deed(`took ${pages} out of the trash`, `take ${pages} out of the trash`),
  tag_pages: (pages: string) => deed(`changed the tags of ${pages}`, `change the tags of ${pages}`),
  trash_pages: (pages: string) => deed(`put ${pages} in the trash`, `put ${pages} in the trash`),
};
/** The same by the name of an operation, which may be any. */
const severalByName = new Map(Object.entries(ofSeveral));

/**
 * Every operation that an API token can use to change something, by its name in the API
 * document, and the two names that AI clients once had for a move that changes who can see the
 * page: the list goes back 90 days, and can still have them.
 */
export const deeds: Record<string, Deed> = {
  create_page: deed("made {page}", "make {page}", "trash_it"),
  // Of a copy that was made, the page is the copy. Of one that was not, it is what was to be copied.
  duplicate_page: deed(
    "made {page}, a copy of another page",
    "make a copy of {page}",
    "trash_copy",
  ),
  change_page: deed(
    "changed the title, the icon or the other names of {page}",
    "change the title, the icon or the other names of {page}",
    "put_back",
  ),
  move_page: moved,
  move_pages: ofSeveral.move_pages("pages"),
  move_page_changing_access: movedToReaders,
  trash_page: deed("put {page} in the trash", "put {page} in the trash", "restore_it"),
  trash_pages: ofSeveral.trash_pages("pages"),
  restore_page: restored,
  restore_pages: ofSeveral.restore_pages("pages"),
  restore_page_changing_access: restoredToReaders,
  delete_page: deed("deleted {page} for good", "delete {page} for good", "from_backup"),
  set_page_access: deed("changed who can open {page}", "change who can open {page}", "by_hand"),
  inherit_page_access: deed(
    "shared {page} with whoever can open what it is in",
    "share {page} with whoever can open what it is in",
    "by_hand",
  ),
  restrict_page: deed("restricted {page}", "restrict {page}", "by_hand"),
  write_page: deed("changed the text of {page}", "change the text of {page}"),
  write_page_blocks: deed("changed the text of {page}", "change the text of {page}"),
  restore_version: deed(
    "put an older version of {page} back",
    "put an older version of {page} back",
  ),
  rename_version: deed(
    "named an older version of {page}, or took its name away",
    "name an older version of {page}, or take its name away",
  ),
  upload_file: deed("put a file on {page}", "put a file on {page}"),
  fetch_file: deed(
    "had the server put a file from the web on {page}",
    "have the server put a file from the web on {page}",
  ),
  copy_files: deed("copied files to {page}", "copy files to {page}"),
  tag_page: deed("put a tag on a page", "put a tag on a page"),
  tag_pages: ofSeveral.tag_pages("pages"),
  untag_page: deed("took a tag off a page", "take a tag off a page"),
  create_tag: deed("made a tag", "make a tag"),
  change_tag: deed("renamed a tag, or changed its colour", "rename a tag, or change its colour"),
  delete_tag: deed("deleted a tag", "delete a tag"),
  ...properties,
  ...databases,
  create_thread: deed("started a comment thread on {page}", "start a comment thread on {page}"),
  add_comment: deed("wrote a comment on a page", "write a comment on a page"),
  answer_thread: deed(
    "answered in a comment thread on a page",
    "answer in a comment thread on a page",
  ),
  change_comment: deed("changed a comment on a page", "change a comment on a page"),
  set_thread_state: deed(
    "resolved a comment thread on a page, or opened it again",
    "resolve a comment thread on a page, or open it again",
  ),
  delete_comment: deed("deleted a comment on a page", "delete a comment on a page", "from_backup"),
  delete_thread: deed(
    "deleted a comment thread on a page",
    "delete a comment thread on a page",
    "from_backup",
  ),
  set_notification_state: deed(
    "marked one of your notifications as read, or as unread",
    "mark one of your notifications as read, or as unread",
  ),
  set_notifications_read: deed(
    "marked your notifications as read",
    "mark your notifications as read",
  ),
  rebuild_search: deed("made the search index anew", "make the search index anew"),
  create_space: deed("made a space", "make a space"),
  change_space: deed(
    "renamed or moved a space, or changed its icon",
    "rename or move a space, or change its icon",
  ),
  delete_space: deed("deleted a space", "delete a space"),
  set_space_access: deed("changed who can open a space", "change who can open a space"),
  create_group: deed("made a group", "make a group"),
  rename_group: deed("renamed a group", "rename a group"),
  delete_group: deed("deleted a group", "delete a group"),
  add_group_member: deed("put someone in a group", "put someone in a group"),
  remove_group_member: deed("took someone out of a group", "take someone out of a group"),
  change_member_role: deed("changed someone's role", "change someone's role"),
  rename_workspace: deed("renamed the workspace", "rename the workspace"),
};

/** The ending of the name an AI client calls an operation by when it agrees to a change of access. */
export const CHANGING_ACCESS = "_changing_access";

/**
 * The same for one page, where there is an operation for several. Of one that the token was not let in for nobody
 * has written down which pages it was about.
 */
const forOne: Record<string, Deed | undefined> = {
  move_pages: deeds["move_page"],
  restore_pages: deeds["restore_page"],
  tag_pages: deed("changed the tags of {page}", "change the tags of {page}"),
  trash_pages: deeds["trash_page"],
};

/** What was called otherwise in an older version of the server: its lines are kept for 90 days. */
const before: Record<string, Deed | undefined> = {
  trash_several_pages: deeds["trash_pages"],
};

/**
 * What an operation did, and to which page: the line about a change of several pages names one if
 * there was no other, and says how many there were otherwise. An operation that this build does not know yet, because the server is newer,
 * is told by its name, which is made of plain words.
 */
export function deedOf({
  operation,
  subject,
  page_count: count,
}: {
  operation: string;
  subject: string | null;
  page_count: number | null;
}): Deed {
  const alone = subject === null ? undefined : forOne[operation];
  if (alone !== undefined) return alone;
  const several = severalByName.get(operation);
  if (count !== null && several !== undefined) return several(`${count} pages`);
  const name = `“${operation.replaceAll("_", " ")}”`;
  return deeds[operation] ?? before[operation] ?? deed(`used ${name}`, `use ${name}`);
}
