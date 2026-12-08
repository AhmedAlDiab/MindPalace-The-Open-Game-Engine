#!/usr/bin/env python3
"""Reproducibly draw Star Sweeper's RGBA atlas using only Python's stdlib.

Run from any directory:
    python asset_source/generate_atlas.py
Outputs assets/textures/star_sweeper.png and star_sweeper.frames.json.
The sprites and generator are original to this example (MIT OR Apache-2.0).
"""
import json
import struct
import zlib
from pathlib import Path

W, H, SS = 384, 240, 4
PANEL_Y = 144
OUT = Path(__file__).resolve().parents[1] / "assets" / "textures"
pixels = bytearray(W * H * 4)


def blend(x, y, color):
    if not (0 <= x < W and 0 <= y < H):
        return
    i = (y * W + x) * 4
    a = color[3]
    inv = 255 - a
    old_a = pixels[i + 3]
    out_a = a + old_a * inv // 255
    if not out_a:
        return
    for c in range(3):
        pixels[i + c] = (color[c] * a + pixels[i + c] * old_a * inv // 255) // out_a
    pixels[i + 3] = out_a


def inside_poly(x, y, points):
    inside = False
    j = len(points) - 1
    for i, (xi, yi) in enumerate(points):
        xj, yj = points[j]
        if (yi > y) != (yj > y) and x < (xj - xi) * (y - yi) / (yj - yi) + xi:
            inside = not inside
        j = i
    return inside


def shape(bounds, predicate, color):
    x0, y0, x1, y1 = bounds
    for y in range(y0, y1):
        for x in range(x0, x1):
            covered = 0
            for sy in range(SS):
                for sx in range(SS):
                    if predicate(x + (sx + 0.5) / SS, y + (sy + 0.5) / SS):
                        covered += 1
            if covered:
                blend(x, y, (*color[:3], color[3] * covered // (SS * SS)))


def poly(points, color):
    xs, ys = zip(*points)
    shape((int(min(xs)), int(min(ys)), int(max(xs)) + 1, int(max(ys)) + 1),
          lambda x, y: inside_poly(x, y, points), color)


def circle(cx, cy, radius, color):
    shape((int(cx - radius), int(cy - radius), int(cx + radius) + 1, int(cy + radius) + 1),
          lambda x, y: (x - cx) ** 2 + (y - cy) ** 2 <= radius ** 2, color)


def rect(x0, y0, x1, y1, color):
    shape((x0, y0, x1, y1), lambda x, y: x0 <= x < x1 and y0 <= y < y1, color)


# ship: readable upward silhouette, cyan hull and warm engine accents.
poly([(64, 5), (92, 55), (120, 110), (81, 97), (64, 118), (47, 97), (8, 110), (36, 55)], (27, 129, 166, 255))
poly([(64, 8), (79, 65), (69, 104), (64, 116), (59, 104), (49, 65)], (174, 244, 255, 255))
poly([(45, 64), (64, 27), (83, 64), (72, 77), (56, 77)], (222, 252, 255, 255))
poly([(53, 54), (64, 37), (75, 54), (70, 66), (58, 66)], (255, 91, 75, 255))
poly([(15, 101), (45, 91), (40, 111)], (255, 101, 70, 255))
poly([(113, 101), (83, 91), (88, 111)], (255, 101, 70, 255))
rect(55, 112, 61, 127, (255, 202, 86, 230))
rect(67, 112, 73, 127, (255, 202, 86, 230))

# asteroid: asymmetric solid rock with crater shading.
rock = [(147, 42), (158, 16), (190, 5), (221, 15), (245, 38), (250, 72),
        (237, 106), (208, 124), (174, 119), (145, 96), (134, 68)]
poly(rock, (125, 116, 137, 255))
poly([(158, 24), (190, 12), (218, 22), (233, 42), (220, 47), (188, 30), (159, 48), (145, 69), (143, 46)], (188, 174, 190, 255))
circle(179, 58, 18, (79, 75, 101, 255))
circle(174, 53, 10, (105, 98, 122, 255))
circle(218, 83, 14, (81, 76, 100, 255))
circle(215, 79, 7, (108, 100, 122, 255))
circle(175, 102, 8, (82, 77, 99, 255))

# bullet: compact bright bolt at 256,0 (32x64).
poly([(272, 1), (284, 22), (281, 55), (272, 63), (263, 55), (260, 22)], (51, 189, 255, 170))
poly([(272, 2), (278, 23), (276, 51), (272, 58), (268, 51), (266, 23)], (222, 253, 255, 255))
rect(269, 13, 275, 43, (255, 255, 255, 255))

# panel: opaque nine-slice-friendly rounded rectangle at 0,144 (96x96).
# A 16 px gap from the ship frame keeps linear filtering and any future
# mipmapping from sampling the neighbouring sprite. Sampling a rounded SDF
# gives clean antialiased corners without dependencies.
def rounded(x, y):
    dx = max(abs(x - 47.5) - 36.0, 0.0)
    dy = max(abs(y - (PANEL_Y + 47.5)) - 36.0, 0.0)
    return dx * dx + dy * dy <= 12.0 ** 2
shape((0, PANEL_Y, 96, PANEL_Y + 96), rounded, (12, 27, 49, 255))
def border(x, y):
    if not rounded(x, y):
        return False
    dx = max(abs(x - 47.5) - 36.0, 0.0)
    dy = max(abs(y - (PANEL_Y + 47.5)) - 36.0, 0.0)
    return dx * dx + dy * dy >= 8.5 ** 2
shape((0, PANEL_Y, 96, PANEL_Y + 96), border, (75, 210, 226, 255))


def chunk(kind, data):
    return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data) & 0xffffffff)


def write_png():
    scanlines = b"".join(b"\x00" + pixels[y * W * 4:(y + 1) * W * 4] for y in range(H))
    data = b"\x89PNG\r\n\x1a\n"
    data += chunk(b"IHDR", struct.pack(">IIBBBBB", W, H, 8, 6, 0, 0, 0))
    data += chunk(b"IDAT", zlib.compress(scanlines, 9))
    data += chunk(b"IEND", b"")
    (OUT / "star_sweeper.png").write_bytes(data)


OUT.mkdir(parents=True, exist_ok=True)
write_png()
frames = {
    "asteroid": {"x": 128, "y": 0, "w": 128, "h": 128},
    "bullet": {"x": 256, "y": 0, "w": 32, "h": 64},
    "panel": {"x": 0, "y": PANEL_Y, "w": 96, "h": 96},
    "ship": {"x": 0, "y": 0, "w": 128, "h": 128},
}
(OUT / "star_sweeper.frames.json").write_text(json.dumps(frames, indent=2) + "\n", encoding="utf-8")
print(f"wrote {OUT / 'star_sweeper.png'} and frame map")
