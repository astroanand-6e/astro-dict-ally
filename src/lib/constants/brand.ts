/**
 * Single source of truth for the product name in the UI.
 *
 * Kept as a constant rather than inline JSX text for two reasons: it makes a
 * future rename a one-line change, and `eslint-plugin-i18next` flags bare
 * string literals in JSX — a brand name is deliberately *not* translated, so
 * routing it through a constant expresses that intent instead of suppressing
 * the rule.
 */
export const APP_NAME = "Astro";
