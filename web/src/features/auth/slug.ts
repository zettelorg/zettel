/** The longest address a workspace can have. */
const longest = 48;

/**
 * The address a workspace gets from its name unless somebody chooses another: its ASCII letters
 * and digits in lower case, joined by hyphens. Of "Ana's workspace" the `'s` is left out. The server
 * does the same for the first workspace
 * (`WorkspaceSlug::from_name`), so the setup page can say the address before it exists.
 */
export function suggestSlug(name: string): string {
  // Split first: lower-casing some other letters, such as "İ", would leave an ASCII one behind.
  const words = name
    .replace(/['’]s(?![a-zA-Z0-9])/g, "")
    .split(/[^a-zA-Z0-9]+/)
    .filter((word) => word !== "");
  const slug = words.join("-").toLowerCase().slice(0, longest).replace(/-+$/, "");
  return slug === "" ? "workspace" : slug;
}
