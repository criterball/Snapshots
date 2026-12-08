"""Draws the launcher icon (192 px PNG, no libraries): a rounded tile, a sun and two hills."""
import struct, sys, zlib, math

S = 192
def px(x, y):
    # rounded square mask
    r = 42
    cx = min(max(x, r), S - 1 - r); cy = min(max(y, r), S - 1 - r)
    if (x - cx) ** 2 + (y - cy) ** 2 > r * r:
        return (0, 0, 0, 0)
    t = y / S
    sky = (int(40 + 60 * t), int(70 + 80 * t), int(150 + 70 * t))
    col = sky
    if (x - 128) ** 2 + (y - 64) ** 2 < 22 ** 2:
        col = (255, 214, 110)
    h1 = 128 + 26 * math.sin((x + 10) / 30.0)
    h2 = 145 + 16 * math.sin((x + 80) / 22.0)
    if y > h1:
        col = (60, 150, 110)
    if y > h2:
        col = (40, 110, 85)
    return col + (255,)

rows = b"".join(b"\x00" + b"".join(bytes(px(x, y)) for x in range(S)) for y in range(S))
def chunk(t, d):
    return struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d) & 0xFFFFFFFF)
png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", S, S, 8, 6, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(rows, 9)) + chunk(b"IEND", b"")
open(sys.argv[1], "wb").write(png)
