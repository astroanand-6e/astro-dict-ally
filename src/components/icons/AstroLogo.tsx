import astroMark from "../../assets/astro-mark.png";
import { APP_NAME } from "../../lib/constants/brand";

/**
 * The full Astro lockup: astronaut mark beside the wordmark.
 *
 * Drop-in replacement for `HandyTextLogo`, which was a fixed 930x328 SVG. Call
 * sites pass only `width` and expect the height to follow, so `width` here is
 * the width of the *whole lockup* and everything inside scales off it — that
 * keeps `<AstroLogo width={120} />` and `<AstroLogo width={200} />` visually
 * consistent without either call site knowing the internal proportions.
 *
 * The wordmark is live text rather than vector outlines, so it inherits the
 * theme's text color and stays legible in both light and dark mode (the mark
 * itself does not — see `AstroMark`).
 */
const AstroLogo = ({
  width = 120,
  className,
}: {
  width?: number;
  height?: number;
  className?: string;
}) => {
  // Proportions of the lockup, expressed as fractions of the total width so a
  // single `width` prop drives the whole thing.
  const markSize = width * 0.34;
  const fontSize = width * 0.28;
  const gap = width * 0.04;

  return (
    <div
      className={`flex items-center ${className ?? ""}`}
      style={{ width, gap }}
    >
      <img
        src={astroMark}
        width={markSize}
        height={markSize}
        alt=""
        aria-hidden="true"
        draggable={false}
        className="shrink-0"
      />
      <span
        className="font-semibold tracking-tight text-text leading-none"
        style={{ fontSize }}
      >
        {APP_NAME}
      </span>
    </div>
  );
};

export default AstroLogo;
