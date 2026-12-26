/**
 * Class strings shared by more than one primitive. They are whole literals, because Tailwind
 * finds its classes by reading the source.
 */

/**
 * The layer of everything that floats over the page: dialogs, drawers, popovers, menus, selects
 * and tooltips, with their backdrops. They share it on purpose, so the one opened last is on top.
 */
export const overlayLayer = "z-(--layer-overlay)";

/** A floating surface: menus, selects, popovers. */
export const popupSurface =
  "rounded-md border border-line bg-surface text-sm text-ink shadow-md outline-none";

/** How a floating surface arrives and leaves: a short fade and a small scale from its anchor. */
export const popupMotion =
  "origin-(--transform-origin) transition-[opacity,scale] duration-(--dur-fast) data-starting-style:scale-[0.97] data-starting-style:opacity-0 data-ending-style:scale-[0.97] data-ending-style:opacity-0";

/** One row of a menu or a select list. */
export const menuRow =
  "flex min-h-control cursor-default items-center gap-2 rounded-sm px-2 py-1 outline-none select-none data-highlighted:bg-hover data-disabled:text-ink-faint data-disabled:opacity-60";

export const menuLabel = "px-2 pt-2 pb-1 text-xs font-semibold text-ink-faint";

export const menuSeparator = "mx-1 my-1 h-px bg-line";

/** The edge and fill of a text control, with its hover, focus, invalid and disabled states. */
export const controlField =
  "w-full rounded-sm border border-line-control bg-canvas text-sm text-ink transition-colors hover:border-ink-faint focus-visible:border-accent-text focus-visible:outline-2 focus-visible:-outline-offset-1 focus-visible:outline-accent-text data-invalid:border-danger data-invalid:focus-visible:outline-danger data-disabled:cursor-not-allowed data-disabled:bg-sunken data-disabled:opacity-60 pointer-coarse:text-body";

export const fieldLabel = "text-sm font-medium text-ink";

export const fieldHint = "text-xs text-ink-muted";

export const scrim =
  "fixed inset-0 z-(--layer-overlay) bg-scrim transition-opacity duration-(--dur-base) data-starting-style:opacity-0 data-ending-style:opacity-0";

/** Where a floating surface sits against its anchor. */
export type PopupSide = "top" | "bottom" | "left" | "right";
export type PopupAlign = "start" | "center" | "end";
