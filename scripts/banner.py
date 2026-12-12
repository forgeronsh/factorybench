#!/usr/bin/env python3
"""Draw the README banner: the project's name in pixel type on an ordered-dither field.

Standard library only, so it runs on any machine and in CI. The field is seeded by the name,
so each project gets its own pattern and the same name always gives the same banner.

    python3 scripts/banner.py "my-project"            # writes assets/banner.svg and assets/banner.png
    python3 scripts/banner.py "my-project" --out docs/assets
"""
import argparse
import hashlib
import math
import os
import struct
import zlib

# Forgeron tokens: bg, line-strong, a lighter grain, and the type.
BG, DIM, LIT, INK = (10, 10, 10), (46, 46, 46), (94, 94, 94), (242, 242, 240)
PITCH, DOT = 6, 5            # grid pitch and square size, in px
COLS, ROWS = 250, 83         # 1500 x 498 px, GitHub's 3:1 social-preview shape

# 5x7 pixel font: each glyph is 7 rows of 5 bits.
FONT = {
    "a": "01110 10001 10001 11111 10001 10001 10001", "b": "11110 10001 10001 11110 10001 10001 11110",
    "c": "01111 10000 10000 10000 10000 10000 01111", "d": "11110 10001 10001 10001 10001 10001 11110",
    "e": "11111 10000 10000 11110 10000 10000 11111", "f": "11111 10000 10000 11110 10000 10000 10000",
    "g": "01111 10000 10000 10011 10001 10001 01111", "h": "10001 10001 10001 11111 10001 10001 10001",
    "i": "11111 00100 00100 00100 00100 00100 11111", "j": "00111 00010 00010 00010 00010 10010 01100",
    "k": "10001 10010 10100 11000 10100 10010 10001", "l": "10000 10000 10000 10000 10000 10000 11111",
    "m": "10001 11011 10101 10101 10001 10001 10001", "n": "10001 11001 10101 10011 10001 10001 10001",
    "o": "01110 10001 10001 10001 10001 10001 01110", "p": "11110 10001 10001 11110 10000 10000 10000",
    "q": "01110 10001 10001 10001 10101 10010 01101", "r": "11110 10001 10001 11110 10100 10010 10001",
    "s": "01111 10000 10000 01110 00001 00001 11110", "t": "11111 00100 00100 00100 00100 00100 00100",
    "u": "10001 10001 10001 10001 10001 10001 01110", "v": "10001 10001 10001 10001 10001 01010 00100",
    "w": "10001 10001 10001 10101 10101 10101 01010", "x": "10001 10001 01010 00100 01010 10001 10001",
    "y": "10001 10001 01010 00100 00100 00100 00100", "z": "11111 00001 00010 00100 01000 10000 11111",
    "0": "01110 10011 10101 10101 10101 11001 01110", "1": "00100 01100 00100 00100 00100 00100 01110",
    "2": "01110 10001 00001 00010 00100 01000 11111", "3": "11110 00001 00001 01110 00001 00001 11110",
    "4": "00010 00110 01010 10010 11111 00010 00010", "5": "11111 10000 11110 00001 00001 10001 01110",
    "6": "01110 10000 10000 11110 10001 10001 01110", "7": "11111 00001 00010 00100 01000 01000 01000",
    "8": "01110 10001 10001 01110 10001 10001 01110", "9": "01110 10001 10001 01111 00001 00001 01110",
    "-": "00000 00000 00000 01110 00000 00000 00000", "_": "00000 00000 00000 00000 00000 00000 11111",
    ".": "00000 00000 00000 00000 00000 01100 01100", " ": "00000 00000 00000 00000 00000 00000 00000",
}

BAYER = [[0, 32, 8, 40, 2, 34, 10, 42], [48, 16, 56, 24, 50, 18, 58, 26],
         [12, 44, 4, 36, 14, 46, 6, 38], [60, 28, 52, 20, 62, 30, 54, 22],
         [3, 35, 11, 43, 1, 33, 9, 41], [51, 19, 59, 27, 49, 17, 57, 25],
         [15, 47, 7, 39, 13, 45, 5, 37], [63, 31, 55, 23, 61, 29, 53, 21]]


def lattice(seed):
    def at(ix, iy):
        h = hashlib.blake2b(f"{seed}:{ix}:{iy}".encode(), digest_size=4).digest()
        return int.from_bytes(h, "big") / 0xFFFFFFFF
    return at


def value_noise(at, x, y):
    ix, iy = math.floor(x), math.floor(y)
    fx, fy = x - ix, y - iy
    sx, sy = fx * fx * (3 - 2 * fx), fy * fy * (3 - 2 * fy)
    top = at(ix, iy) + (at(ix + 1, iy) - at(ix, iy)) * sx
    bottom = at(ix, iy + 1) + (at(ix + 1, iy + 1) - at(ix, iy + 1)) * sx
    return top + (bottom - top) * sy


def field(name):
    """Brightness in [0, 1] per cell: denser at the edges, grainy, with dark voids."""
    grain, voids = lattice(name + "/grain"), lattice(name + "/voids")
    out = []
    for r in range(ROWS):
        row = []
        for c in range(COLS):
            u, v = c / COLS, r / ROWS
            edge = max((1 - u / 0.35), (u - 0.72) / 0.28, (v - 0.55) / 0.45 * 0.8, 0)
            fbm = sum(value_noise(grain, c / s, r / s) / (2 ** i) for i, s in enumerate((28, 12, 5)))
            hole = value_noise(voids, c / 22, r / 22)
            val = 0.10 + 0.42 * min(edge, 1) + 0.30 * (fbm / 1.75) - 0.35 * max(hole - 0.62, 0) / 0.38
            row.append(max(0.0, min(1.0, val)))
        out.append(row)
    return out


def cells(name):
    """Colour of each grid cell, or None for background."""
    text = "".join(ch for ch in name.lower() if ch in FONT) or "project"
    scale = max(1, min(4, int(COLS * 0.62) // (len(text) * 6 - 1)))
    tw, th = (len(text) * 6 - 1) * scale, 7 * scale
    x0, y0 = (COLS - tw) // 2, (ROWS - th) // 2
    ink = set()
    for i, ch in enumerate(text):
        for gy, bits in enumerate(FONT[ch].split()):
            for gx, bit in enumerate(bits):
                if bit == "1":
                    for dy in range(scale):
                        for dx in range(scale):
                            ink.add((x0 + (i * 6 + gx) * scale + dx, y0 + gy * scale + dy))
    pad = 3 * scale
    f = field(name)
    grid = []
    for r in range(ROWS):
        row = []
        for c in range(COLS):
            if (c, r) in ink:
                row.append(INK)
                continue
            # Quiet zone around the name, fading back into the grain.
            dx = max(x0 - pad - c, c - (x0 + tw + pad), 0) / (pad * 2)
            dy = max(y0 - pad - r, r - (y0 + th + pad), 0) / (pad * 2)
            calm = min(1.0, math.hypot(dx, dy))
            val = f[r][c] * (0.15 + 0.85 * calm)
            t = (BAYER[r % 8][c % 8] + 0.5) / 64
            row.append(LIT if val > 0.62 + t * 0.38 else DIM if val > t else None)
        grid.append(row)
    return grid


def write_svg(grid, path, title):
    w, h = COLS * PITCH, ROWS * PITCH
    paths = {}
    for r, row in enumerate(grid):
        for c, col in enumerate(row):
            if col:
                paths.setdefault(col, []).append(f"M{c * PITCH} {r * PITCH}h{DOT}v{DOT}h-{DOT}z")
    hexa = lambda rgb: "#%02x%02x%02x" % rgb
    body = "".join(f'<path fill="{hexa(k)}" d="{"".join(v)}"/>' for k, v in paths.items())
    with open(path, "w", encoding="utf-8") as fh:
        fh.write(f'<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}" '
                 f'role="img" aria-label="{title}"><title>{title}</title>'
                 f'<rect width="{w}" height="{h}" fill="{hexa(BG)}"/>{body}</svg>\n')


def write_png(grid, path):
    w, h = COLS * PITCH, ROWS * PITCH
    raw = bytearray()
    for r in range(h):
        raw.append(0)
        gr, inside_y = divmod(r, PITCH)
        for x in range(w):
            gc, inside_x = divmod(x, PITCH)
            col = grid[gr][gc] if inside_x < DOT and inside_y < DOT else None
            raw.extend(col or BG)
    chunk = lambda tag, data: (struct.pack(">I", len(data)) + tag + data
                               + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF))
    with open(path, "wb") as fh:
        fh.write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0))
                 + chunk(b"IDAT", zlib.compress(bytes(raw), 9)) + chunk(b"IEND", b""))


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("name", help="the project's name, as shown on the banner")
    ap.add_argument("--out", default="assets", help="output folder (default: assets)")
    args = ap.parse_args()
    os.makedirs(args.out, exist_ok=True)
    grid = cells(args.name)
    write_svg(grid, os.path.join(args.out, "banner.svg"), args.name)
    write_png(grid, os.path.join(args.out, "banner.png"))
    print(f"{args.out}/banner.svg, {args.out}/banner.png")


if __name__ == "__main__":
    main()
