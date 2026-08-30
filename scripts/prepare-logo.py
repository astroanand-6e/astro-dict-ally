"""
Turn a piece of source logo art into a clean, transparent, square 1024px PNG
ready for `bun tauri icon`.

Usage (from repo root):

    python scripts/prepare-logo.py <source-art.png> /tmp/astro-1024.png
    bun tauri icon /tmp/astro-1024.png          # regenerates src-tauri/icons/*
    python scripts/prepare-logo.py --derive /tmp/astro-1024.png

Requires PIL + scipy. The `wispr` conda env has both; the base conda env's
numpy is broken.

---------------------------------------------------------------------------
Why this is a flood fill with a *per-step* tolerance, and not something simpler
---------------------------------------------------------------------------

Approaches that were tried against real source art and failed:

  * Global "black -> transparent" color key. The artwork's helmet visor and
    every outline are the same black as the background, so this punches holes
    straight through the character.

  * Flood-filling "dark" pixels inward from the border. The outer keyline is
    contiguous with a black background, so the fill runs along the outline
    strokes and still eats the visor.

  * Largest connected component of "bright" pixels. The black keylines cut the
    character into ~800 disconnected bright regions, so "largest" came back as
    just the two thighs.

  * Any fixed threshold at all. One source had a flat black background; the
    next had a gray *gradient* spanning RGB 65..168. No single cutoff
    separates "background" from "dark part of the character" across both.

What works: treat the background as a region of *locally similar* color that
touches the border. Expand from the border one ring at a time, accepting a
pixel only if it is within `tol` of the already-accepted neighbour that reached
it. A smooth gradient propagates fine because each individual step is tiny,
while a hard edge (the white sticker border, or the black keyline against a
gray background) exceeds `tol` and stops the fill.

Everything not reached by that fill is the subject. Holes inside it -- the
helmet visor, interior linework -- are then filled back in, because they were
never reachable from the border.
"""

import argparse
import sys

import numpy as np
from PIL import Image, ImageFilter
from scipy import ndimage


def background_mask(rgb: np.ndarray, tol: int, max_iters: int = 4000) -> np.ndarray:
    """Border-connected region of locally-similar color (the background).

    Vectorised multi-source BFS: each iteration accepts one ring of pixels, so
    this is an exact per-step tolerance fill, not an approximation.
    """
    img = rgb.astype(np.int16)
    h, w = img.shape[:2]

    bg = np.zeros((h, w), dtype=bool)
    bg[0, :] = bg[-1, :] = True
    bg[:, 0] = bg[:, -1] = True

    for _ in range(max_iters):
        grew = np.zeros_like(bg)
        # For each of the 4 neighbour directions, accept unclaimed pixels whose
        # colour is within `tol` of an adjacent already-accepted pixel.
        for axis, shift in ((0, 1), (0, -1), (1, 1), (1, -1)):
            src = np.roll(bg, shift, axis=axis)
            # np.roll wraps around; kill the wrapped edge so opposite sides
            # of the image never seed each other.
            if axis == 0:
                if shift == 1:
                    src[0, :] = False
                else:
                    src[-1, :] = False
            else:
                if shift == 1:
                    src[:, 0] = False
                else:
                    src[:, -1] = False

            ref = np.roll(img, shift, axis=axis)
            close = np.abs(img - ref).max(axis=2) <= tol
            grew |= src & close & ~bg

        if not grew.any():
            break
        bg |= grew

    return bg


def cutout(src: str, dst: str, tol: int, feather: float, margin: float) -> None:
    img = Image.open(src).convert("RGBA")
    rgb = np.array(img)[:, :, :3]

    bg = background_mask(rgb, tol)
    subject = ~bg

    # Drop specks: keep only the largest piece of the subject.
    lbl, n = ndimage.label(subject)
    if n == 0:
        sys.exit("no subject found - try a smaller --tol")
    sizes = ndimage.sum(subject, lbl, range(1, n + 1))
    subject = lbl == (int(np.argmax(sizes)) + 1)

    # Visor / interior linework: enclosed by the body, so never border-reachable.
    solid = ndimage.binary_fill_holes(subject)

    hard = (solid * 255).astype(np.uint8)
    soft = np.array(Image.fromarray(hard, "L").filter(ImageFilter.GaussianBlur(feather)))
    inner = ndimage.binary_erosion(solid, iterations=2)
    alpha = np.where(inner, 255, soft).astype(np.uint8)

    out = np.array(img)
    out[:, :, 3] = alpha
    im = Image.fromarray(out, "RGBA")

    # Square with a consistent margin so every generated icon size matches.
    im = im.crop(im.getbbox())
    side = int(max(im.size) * margin)
    canvas = Image.new("RGBA", (side, side), (0, 0, 0, 0))
    canvas.paste(im, ((side - im.width) // 2, (side - im.height) // 2), im)
    canvas.resize((1024, 1024), Image.LANCZOS).save(dst)

    print(f"subject covers {100.0 * solid.sum() / solid.size:.1f}% of source frame")
    print(f"transparent {100.0 * (alpha == 0).sum() / alpha.size:.1f}%  -> {dst} (1024x1024)")


def derive(master: str) -> None:
    """Write the non-Tauri-managed assets from the 1024px master."""
    im = Image.open(master)
    im.resize((256, 256), Image.LANCZOS).save("src/assets/astro-mark.png")
    im.resize((512, 512), Image.LANCZOS).save("src-tauri/icons/logo.png")
    print("wrote src/assets/astro-mark.png (256px) and src-tauri/icons/logo.png (512px)")


def main() -> None:
    p = argparse.ArgumentParser(description=__doc__.split("---")[0].strip())
    p.add_argument("src", help="source art, or the 1024px master when --derive is set")
    p.add_argument("dst", nargs="?", help="output 1024px PNG")
    p.add_argument("--derive", action="store_true",
                   help="skip the cutout; just write the in-app assets from an existing master")
    p.add_argument("--tol", type=int, default=8,
                   help="per-step colour tolerance for the background fill (default 8). "
                        "Raise if background survives, lower if the fill leaks into the art.")
    p.add_argument("--feather", type=float, default=1.0, help="edge softening radius")
    p.add_argument("--margin", type=float, default=1.10, help="square padding factor")
    a = p.parse_args()

    if a.derive:
        derive(a.src)
    elif not a.dst:
        p.error("dst is required unless --derive is given")
    else:
        cutout(a.src, a.dst, a.tol, a.feather, a.margin)


if __name__ == "__main__":
    main()
