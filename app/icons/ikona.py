#!/usr/bin/env python3
"""Nakreslí dočasnú ikonu ZORY: vychádzajúce slnko nad obzorom.

Spustenie z koreňa repozitára: python3 app/icons/ikona.py
Stačí samotný Python, žiadne ďalšie balíky. Výsledok (icon.png, icon.ico) je v repozitári,
takže na zostavenie programu Python netreba.
"""

import math
import struct
import zlib
from pathlib import Path

HERE = Path(__file__).resolve().parent
SAMPLES = 4  # vyhladenie hrán: 4 × 4 vzorky na bod
# Poradie je dôležité: Tauri berie ako ikonu okna prvý obrázok v súbore .ico.
ICO_SIZES = [32, 16, 24, 48, 256]

SKY_TOP = (58, 40, 104)
SKY_LOW = (244, 122, 84)
SUN = (255, 214, 102)
GROUND = (38, 28, 66)
HORIZON = 0.66


def mix(a, b, t):
    return tuple(x + (y - x) * t for x, y in zip(a, b))


def inside_tile(x, y, radius=0.2):
    """Štvorec so zaoblenými rohmi."""
    dx = max(radius - x, x - (1 - radius), 0)
    dy = max(radius - y, y - (1 - radius), 0)
    return math.hypot(dx, dy) <= radius


def color_at(x, y):
    """Farba v bode (0–1, 0–1) alebo None mimo ikony."""
    if not inside_tile(x, y):
        return None
    if y >= HORIZON:
        return GROUND
    dx, dy = x - 0.5, HORIZON - y
    distance = math.hypot(dx, dy)
    if distance <= 0.2:
        return SUN
    if 0.26 <= distance <= 0.38:
        # päť lúčov rovnomerne nad obzorom
        angle = math.degrees(math.atan2(dy, dx))
        nearest = min((18, 54, 90, 126, 162), key=lambda ray: abs(ray - angle))
        if distance * math.sin(math.radians(abs(nearest - angle))) <= 0.028:
            return SUN
    return mix(SKY_TOP, SKY_LOW, y / HORIZON)


def draw(size):
    """Riadky bodov RGBA, zhora nadol."""
    rows = []
    for py in range(size):
        row = bytearray()
        for px in range(size):
            hits = []
            for sy in range(SAMPLES):
                for sx in range(SAMPLES):
                    c = color_at(
                        (px + (sx + 0.5) / SAMPLES) / size,
                        (py + (sy + 0.5) / SAMPLES) / size,
                    )
                    if c:
                        hits.append(c)
            if hits:
                row += bytes(round(sum(c[i] for c in hits) / len(hits)) for i in range(3))
            else:
                row += b"\0\0\0"
            row.append(round(255 * len(hits) / SAMPLES**2))
        rows.append(bytes(row))
    return rows


def png(size, rows):
    def chunk(kind, data):
        body = kind + data
        return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body))

    header = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
    pixels = zlib.compress(b"".join(b"\0" + row for row in rows), 9)
    return (
        b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"IDAT", pixels) + chunk(b"IEND", b"")
    )


def bitmap(size, rows):
    """Obrázok vo vnútri .ico: hlavička, body BGRA zdola nahor a prázdna maska."""
    header = struct.pack("<IiiHHIIiiII", 40, size, size * 2, 1, 32, 0, 0, 0, 0, 0, 0)
    pixels = bytearray()
    for row in reversed(rows):
        for i in range(0, len(row), 4):
            r, g, b, a = row[i : i + 4]
            pixels += bytes((b, g, r, a))
    mask = bytes((size + 31) // 32 * 4 * size)
    return header + bytes(pixels) + mask


def ico(images):
    entries, data = b"", b""
    offset = 6 + 16 * len(images)
    for size, blob in images:
        entries += struct.pack(
            "<BBBBHHII", size % 256, size % 256, 0, 0, 1, 32, len(blob), offset + len(data)
        )
        data += blob
    return struct.pack("<HHH", 0, 1, len(images)) + entries + data


def main():
    drawn = {size: draw(size) for size in ICO_SIZES}
    big = png(256, drawn[256])
    (HERE / "icon.png").write_bytes(big)
    images = [(s, big if s == 256 else bitmap(s, drawn[s])) for s in ICO_SIZES]
    (HERE / "icon.ico").write_bytes(ico(images))


if __name__ == "__main__":
    main()
