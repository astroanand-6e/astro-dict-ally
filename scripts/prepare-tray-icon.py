"""
Build a macOS menu bar (tray) icon from the Astro mark.

    python scripts/prepare-tray-icon.py src/assets/astro-mark.png src-tauri/icons/tray

macOS template images are pure black + alpha. The system inverts them
automatically for light/dark menu bars, so any colour in the source is thrown
away on purpose — only the shape survives.

Why a silhouette and not the mark itself: the menu bar gives ~22 logical points
of height. The full mark has a red cap, blue hoodie, gold chain and white suit;
at 22px those collapse into mud. A solid shape stays legible.

Two crops are produced because they behave very differently at that size:

  full  - whole character. Reads as "a little figure". The helmet/cap outline
          is only a few pixels, so the character is not really identifiable.
  head  - helmet + backward cap only. Fills the available height with the one
          silhouette that is actually distinctive, which is what makes a good
          menu bar mark.

Requires PIL + numpy (the `wispr` conda env has both).
"""

import argparse
import os
import sys

import numpy as np
from PIL import Image


def load_alpha_silhouette(source_path: str) -> Image.Image:
    """Returns a black RGBA image whose alpha is the source art's opaque region."""
    source = Image.open(source_path).convert("RGBA")
    alpha = np.array(source.split()[-1])

    # The source mark is already cut out, so its alpha is the silhouette. Threshold
    # rather than reuse it directly: feathered cutout edges turn into grey fringing
    # once the image is scaled down to 22px.
    mask = (alpha > 128).astype(np.uint8) * 255

    silhouette = Image.new("RGBA", source.size, (0, 0, 0, 0))
    silhouette.putalpha(Image.fromarray(mask, mode="L"))
    # Force every pixel black; template images ignore colour but a stray non-black
    # pixel shows up if the icon is ever used untemplated.
    black = Image.new("RGBA", source.size, (0, 0, 0, 255))
    black.putalpha(Image.fromarray(mask, mode="L"))
    return black


def trim_to_content(image: Image.Image) -> Image.Image:
    bbox = image.getbbox()
    if bbox is None:
        raise SystemExit("Source art has no opaque pixels — nothing to silhouette.")
    return image.crop(bbox)


def crop_head(image: Image.Image) -> Image.Image:
    """Takes the top portion of the trimmed character: helmet plus cap.

    Measured against this specific mark — the helmet and cap occupy roughly the
    top 42% of the figure's height. Widen slightly beyond the helmet so the cap
    brim isn't clipped.
    """
    width, height = image.size
    head_height = int(height * 0.42)
    return image.crop((0, 0, width, head_height))


def render_square(image: Image.Image, size: int, padding_ratio: float) -> Image.Image:
    """Fits `image` into a transparent square canvas, preserving aspect ratio."""
    padding = int(size * padding_ratio)
    target = size - (padding * 2)

    scale = min(target / image.width, target / image.height)
    scaled_width = max(1, int(round(image.width * scale)))
    scaled_height = max(1, int(round(image.height * scale)))

    resized = image.resize((scaled_width, scaled_height), Image.LANCZOS)

    canvas = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    canvas.paste(
        resized,
        ((size - scaled_width) // 2, (size - scaled_height) // 2),
        resized,
    )
    return canvas


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("source", help="cut-out source art (e.g. src/assets/astro-mark.png)")
    parser.add_argument("output_dir", help="directory to write tray icons into")
    parser.add_argument(
        "--padding",
        type=float,
        default=0.08,
        help="fraction of the canvas left empty on each side (default 0.08)",
    )
    args = parser.parse_args()

    os.makedirs(args.output_dir, exist_ok=True)

    silhouette = trim_to_content(load_alpha_silhouette(args.source))

    variants = {
        "full": silhouette,
        "head": trim_to_content(crop_head(silhouette)),
    }

    # macOS asks for @1x and @2x. Tauri picks the file; both are written so the
    # icon stays sharp on Retina.
    for variant_name, variant_image in variants.items():
        for scale_suffix, pixel_size in (("", 22), ("@2x", 44)):
            output_path = os.path.join(
                args.output_dir, f"tray-{variant_name}{scale_suffix}.png"
            )
            render_square(variant_image, pixel_size, args.padding).save(output_path)
            print(f"wrote {output_path}")

        # A large preview, purely so the shape can be eyeballed before committing.
        preview_path = os.path.join(args.output_dir, f"preview-{variant_name}.png")
        render_square(variant_image, 256, args.padding).save(preview_path)
        print(f"wrote {preview_path}")


if __name__ == "__main__":
    sys.exit(main())
