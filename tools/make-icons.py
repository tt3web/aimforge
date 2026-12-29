"""Generates the AIMFORGE app icon set into src-tauri/icons.

    python tools/make-icons.py

The mark: a rounded black tile with a violet→cyan gradient reticle ring,
four tick marks and a centre dot — the same language as the in-app icon rail.
Rendered at 1024 px and downsampled with Lanczos for clean small sizes.
"""

from pathlib import Path

from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "src-tauri" / "icons"
SIZE = 1024

BG = (11, 11, 15, 255)
GRAD_A = (124, 92, 255)  # accent
GRAD_B = (34, 211, 238)  # accent-2
INK = (236, 236, 242, 255)


def lerp(a, b, t):
    return tuple(round(a[i] + (b[i] - a[i]) * t) for i in range(3))


def gradient_square(size):
    img = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    px = img.load()
    for y in range(size):
        for x in range(size):
            t = (x + y) / (2 * size - 2)
            r, g, b = lerp(GRAD_A, GRAD_B, t)
            px[x, y] = (r, g, b, 255)
    return img


def build():
    tile = Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 0))
    draw = ImageDraw.Draw(tile)
    radius = int(SIZE * 0.22)
    draw.rounded_rectangle([0, 0, SIZE - 1, SIZE - 1], radius=radius, fill=BG)

    ring = gradient_square(SIZE)
    mask = Image.new("L", (SIZE, SIZE), 0)
    mdraw = ImageDraw.Draw(mask)
    cx = cy = SIZE // 2
    outer = int(SIZE * 0.30)
    inner = int(SIZE * 0.225)
    mdraw.ellipse([cx - outer, cy - outer, cx + outer, cy + outer], fill=255)
    mdraw.ellipse([cx - inner, cy - inner, cx + inner, cy + inner], fill=0)
    # four ticks, in the ring's colour
    tick_w = int(SIZE * 0.045)
    gap = int(SIZE * 0.215)
    reach = int(SIZE * 0.145)
    for sign in (-1, 1):
        mdraw.rounded_rectangle(
            [cx + sign * gap - tick_w // 2, cy - reach, cx + sign * gap + tick_w // 2, cy + reach],
            radius=tick_w // 2,
            fill=255,
        )
        mdraw.rounded_rectangle(
            [cx - reach, cy + sign * gap - tick_w // 2, cx + reach, cy + sign * gap + tick_w // 2],
            radius=tick_w // 2,
            fill=255,
        )
    tile.paste(ring, (0, 0), mask)

    mid = ImageDraw.Draw(tile)
    dot = int(SIZE * 0.055)
    mid.ellipse([cx - dot, cy - dot, cx + dot, cy + dot], fill=INK)
    return tile


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    icon = build()
    for size in (32, 128, 256, 512):
        name = {256: "128x128@2x.png"}.get(size, f"{size}x{size}.png")
        if size == 512:
            name = "icon.png"
        icon.resize((size, size), Image.LANCZOS).save(OUT / name)
    icon.resize((256, 256), Image.LANCZOS).save(
        OUT / "icon.ico",
        sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)],
    )
    written = sorted(p.name for p in OUT.iterdir())
    print(f"icons -> {OUT}: {', '.join(written)}")


if __name__ == "__main__":
    main()
