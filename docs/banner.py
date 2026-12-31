#!/usr/bin/python3
"""Writes docs/logo.svg and docs/banner.svg. The letters are strokes drawn here, so no font is needed. The picture: rsvg-convert -w 2560 docs/banner.svg -o docs/banner.png"""
import os

GHOST = '''<g transform="translate(-44 18) scale(.94)"><path d="M340 322C410 344 470 344 520 318" fill="none" stroke="url(#rainbow)" stroke-width="44" stroke-linecap="round" transform="rotate(14 256 256)"/><g transform="rotate(14 256 256)"><path fill="url(#rainbow)" d="M272 60C352 60 404 120 404 202C404 268 394 324 386 370C381 398 368 414 348 414C322 414 324 382 298 382C272 382 270 418 242 418C214 418 212 386 184 386C158 386 140 414 108 408C86 403 84 386 100 372C130 344 140 280 140 202C140 120 192 60 272 60Z"/><path fill="#fff" d="M274 158A32 46 0 1 1 274 250A32 46 0 1 1 274 158Z"/><circle cx="283" cy="222" r="18" fill="#22182f"/><path fill="#fff" d="M352 162A32 46 0 1 1 352 254A32 46 0 1 1 352 162Z"/><circle cx="361" cy="226" r="18" fill="#22182f"/></g></g>'''
COLOURS = '<defs><linearGradient id="rainbow" gradientUnits="userSpaceOnUse" spreadMethod="reflect" x1="110" y1="90" x2="420" y2="400"><stop offset="0" stop-color="#00b0ff"/><stop offset="0.5" stop-color="#a870ff"/><stop offset="1" stop-color="#ff5e87"/></linearGradient></defs>'
# Three bars of a meter, which stand on the hand
BARS = "".join(f'<path d="M{x} 372V{y}" stroke="#22182f" stroke-width="34" stroke-linecap="round"/><path d="M{x} 372V{y}" stroke="{c}" stroke-width="24" stroke-linecap="round"/>'
               for x, y, c in ((408, 300, "#16c79a"), (446, 206, "#6cff9e"), (484, 262, "#16c79a")))
ROUND = "M0 -39a39 39 0 1 0 78 0a39 39 0 1 0 -78 0"
LETTERS = {  # its strokes and its width
    "p": (ROUND + "M0 -78V30", 78), "h": ("M0 -108V0M0 -40a33 38 0 0 1 66 0V0", 66), "t": ("M25 -104V-28a27 28 0 0 0 27 28M0 -76H52", 52), "o": (ROUND, 78),
    "y": ("M0 -78V-36a33 36 0 0 0 66 0V-78M66 -36V6a27 25 0 0 1 -27 25H24", 66), "u": ("M0 -78V-36a33 36 0 0 0 66 0V-78M66 -36V0", 66), "r": ("M0 0V-78M0 -40a35 38 0 0 1 36 -38", 36),
    "m": ("M0 0V-78M0 -46a27 32 0 0 1 54 0V0M54 -46a27 32 0 0 1 54 0V0", 108), "a": (ROUND + "M78 -78V0", 78), "c": ("M67 -66a39 39 0 1 0 0 54", 67), "b": (ROUND + "M0 -108V0", 78),
    "s": ("M50 -61a26 18 0 0 0 -24 -17c-34 0 -34 35 0 39c36 4 36 39 0 39a28 19 0 0 1 -26 -17", 52), "e": ("M0 -39H78a39 39 0 1 0 -13 29", 78), "i": ("M0 -78V0M0 -108v.1", 0),
    "n": ("M0 0V-78M0 -40a33 38 0 0 1 66 0V0", 66)}


def words(text, x, y, scale, colour, gap):
    out = []
    for c in text:
        if c == " ":
            x += 50 * scale
            continue
        d, w = LETTERS[c]
        out.append(f'<path transform="translate({x:.1f} {y}) scale({scale})" d="{d}"/>')
        x += (w + gap) * scale
    return f'<g fill="none" stroke="{colour}" stroke-width="16" stroke-linecap="round" stroke-linejoin="round">{"".join(out)}</g>'


here = os.path.dirname(os.path.abspath(__file__))
open(os.path.join(here, "logo.svg"), "w").write(f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 34 512 512">{COLOURS}{GHOST}{BARS}</svg>\n')
open(os.path.join(here, "banner.svg"), "w").write(
    f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1280 320"><rect width="1280" height="320" rx="28" fill="#0f0b15"/>'
    f'<g transform="translate(60 -8) scale(.62)">{COLOURS}{GHOST}{BARS}</g>'
    f'{words("phtop", 484, 176, 1, "#f4efff", 34)}{words("your mac by session", 492, 270, .42, "#a99abf", 26)}</svg>\n')
