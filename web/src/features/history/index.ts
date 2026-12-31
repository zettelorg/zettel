/**
 * The history of a page: who last edited it, its older versions, what changed in each, and
 * restoring one. The dialog is fetched when it is opened; what is here is all that a page needs
 * before that.
 */
export { PageHistory, preparePageHistory } from "./lazy";
export { editorName, lastEditedBy, programName, throughOf } from "./words";
