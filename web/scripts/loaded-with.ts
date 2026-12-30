/** A file of a build, as the bundler tells of it. */
export interface BuiltFile {
  /** The modules whose code is in it. */
  modules: readonly string[];
  /** The files that it imports as it is read, by their names. Not those it fetches later. */
  imports: readonly string[];
  /** The module that it was made to start, if it was made for one. */
  starts: string | null;
}

/**
 * The modules that a browser has once it has fetched what starts `entry`: those in that file, and
 * in every file that it imports as it is read, and so on. What a screen fetches later, when
 * something is asked of it, is not among them.
 *
 * `files` has every file of the build by its name, and `entry` is the end of the name of a module.
 * Throws when no file starts it: a module that was renamed would otherwise be looked at by nobody.
 */
export function loadedWith(files: ReadonlyMap<string, BuiltFile>, entry: string): string[] {
  const first = [...files].find(([, file]) => file.starts?.endsWith(entry) === true);
  if (first === undefined) throw new Error(`no file of the build starts ${entry}`);
  const seen = new Set([first[0]]);
  const modules: string[] = [];
  // A `Set` also visits what is added while it is walked.
  for (const name of seen) {
    const file = files.get(name);
    // What the build did not make is no code of the app.
    if (file === undefined) continue;
    modules.push(...file.modules);
    for (const imported of file.imports) seen.add(imported);
  }
  return modules;
}
