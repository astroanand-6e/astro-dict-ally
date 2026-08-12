import astroMark from "../../assets/astro-mark.png";
import { APP_NAME } from "../../lib/constants/brand";

/**
 * The Astro astronaut mark on its own (no wordmark).
 *
 * Drop-in replacement for the old `HandyHand` glyph, so it takes the same
 * `width`/`height`/`className` props the sidebar passes to every section icon
 * (lucide icons and this one alike).
 *
 * Unlike `HandyHand` this is a raster image, not a themed SVG — it does not
 * pick up `--color-logo-primary`/`--color-logo-stroke` and renders identically
 * in light and dark mode. The art carries its own colors, so that's intended.
 */
const AstroMark = ({
  width,
  height,
  className,
}: {
  width?: number | string;
  height?: number | string;
  className?: string;
}) => (
  <img
    src={astroMark}
    width={width || 126}
    height={height || 126}
    className={className}
    alt={APP_NAME}
    draggable={false}
  />
);

export default AstroMark;
