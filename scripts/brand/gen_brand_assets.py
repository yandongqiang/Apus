#!/usr/bin/env python3
"""Regenerate the 雨燕 Apus brand derivatives from the high-res sources.

Sources (yan, 2026-12-22): apps/apus/assets/brand/
  app-icon-rounded.jpeg      1024x1024 rounded tile on a dark backdrop
  brand-mark.png             stand-alone mark, transparent
  logo-horizontal-hires.png  horizontal lockup, transparent, white text
  logo-vertical.png          vertical lockup, transparent, white text

Outputs (written into --out, default ./brand-out):
  icon-512.png        full tile, real alpha corners (embedded, > 32 px)
  icon-small-64.png   simplified small-size variant (embedded, <= 32 px)
  logo-plate-160.png  horizontal lockup on a navy plate (embedded)
  logo-horizontal.png 240 px high plate for README
  wizard-{100,150,200}.png        Inno WizardImageFile (164x314 @1x)
  wizard-small-{100,150,200}.png  Inno WizardSmallImageFile (58x58 @1x)
  apus.ico            16-32 from the small variant, 48-256 full tile,
                      every entry PNG-compressed (Vista+)
All embedded/committed PNGs are quantised to 256 colours with
libimagequant (alpha kept in tRNS).  Requires Pillow >= 10 with
libimagequant.  base64 for src/app_icon.rs:  base64 -w100 <file>.
"""
import argparse, io, os, struct
from PIL import Image, ImageDraw, ImageFilter

NAVY_TOP, NAVY_BOT = (28, 58, 120), (10, 24, 58)
TILE_BOX, TILE_RADIUS = (101, 101, 923, 923), 187  # measured on the 1024 jpeg


def q(im):
    return im.convert("RGBA").quantize(256, method=Image.Quantize.LIBIMAGEQUANT,
                                       dither=Image.Dither.FLOYDSTEINBERG)


def grad(w, h, top=NAVY_TOP, bot=NAVY_BOT):
    g = Image.new("RGBA", (w, h)); d = ImageDraw.Draw(g)
    for y in range(h):
        t = y / max(1, h - 1)
        d.line([(0, y), (w, y)], fill=tuple(int(top[i] + (bot[i] - top[i]) * t) for i in range(3)) + (255,))
    return g


def crop_alpha(im, thr=12):
    return im.crop(im.getchannel("A").point(lambda a: 255 if a > thr else 0).getbbox())


def rr_mask(size, r, ss=4):
    m = Image.new("L", (size * ss, size * ss), 0)
    ImageDraw.Draw(m).rounded_rectangle([0, 0, size * ss - 1, size * ss - 1], radius=r * ss, fill=255)
    return m.resize((size, size), Image.LANCZOS)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--src", default="apps/apus/assets/brand")
    ap.add_argument("--out", default="brand-out")
    a = ap.parse_args(); os.makedirs(a.out, exist_ok=True)
    o = lambda n: os.path.join(a.out, n)
    tile = Image.open(os.path.join(a.src, "app-icon-rounded.jpeg")).convert("RGB").crop(TILE_BOX).convert("RGBA")
    tile.putalpha(rr_mask(tile.width, TILE_RADIUS))
    full = tile.resize((512, 512), Image.LANCZOS)
    mark = crop_alpha(Image.open(os.path.join(a.src, "brand-mark.png")).convert("RGBA"))
    # simplified: plain navy tile, mark enlarged to 95 %
    N = 512
    base = Image.new("RGBA", (N, N), (0, 0, 0, 0)); m = Image.new("L", (N, N), 0)
    ImageDraw.Draw(m).rounded_rectangle([0, 0, N - 1, N - 1], radius=int(0.18 * N), fill=255)
    base.paste(grad(N, N), (0, 0), m)
    sc = 0.95 * N / max(mark.size); mk = mark.resize((int(mark.width * sc), int(mark.height * sc)), Image.LANCZOS)
    base.alpha_composite(mk, ((N - mk.width) // 2, (N - mk.height) // 2))
    small = base.resize((64, 64), Image.LANCZOS)
    # FASTOCTREE: 37 KB vs libimagequant 108 KB at 512, no visible loss
    full.quantize(256, method=Image.Quantize.FASTOCTREE,
                  dither=Image.Dither.FLOYDSTEINBERG).save(o("icon-512.png"), optimize=True)
    q(small).save(o("icon-small-64.png"), optimize=True)
    h = crop_alpha(Image.open(os.path.join(a.src, "logo-horizontal-hires.png")).convert("RGBA"))

    def plate(H):
        inner = H * 0.68; s = h.resize((round(h.width * inner / h.height), round(inner)), Image.LANCZOS)
        W = s.width + 2 * round(H * 0.132); p = grad(W, H)
        p.alpha_composite(s, ((W - s.width) // 2, (H - s.height) // 2)); return p
    q(plate(160)).save(o("logo-plate-160.png"), optimize=True)
    q(plate(240)).save(o("logo-horizontal.png"), optimize=True)
    v = crop_alpha(Image.open(os.path.join(a.src, "logo-vertical.png")).convert("RGBA"))
    for scale, tag in ((1, "100"), (1.5, "150"), (2, "200")):
        W, H = round(164 * scale), round(314 * scale)
        g = grad(W, H, (30, 62, 128), (8, 20, 50))
        s2 = W * 0.86 / v.width; vv = v.resize((round(v.width * s2), round(v.height * s2)), Image.LANCZOS)
        g.alpha_composite(vv, ((W - vv.width) // 2, (H - vv.height) // 2 - round(H * 0.06)))
        q(g).save(o(f"wizard-{tag}.png"), optimize=True)
        S = round(58 * scale); sm = Image.new("RGBA", (S, S), (0, 0, 0, 0))
        s3 = S * 0.96 / max(mark.size); mm = mark.resize((round(mark.width * s3), round(mark.height * s3)), Image.LANCZOS)
        sm.alpha_composite(mm, ((S - mm.width) // 2, (S - mm.height) // 2))
        q(sm).save(o(f"wizard-small-{tag}.png"), optimize=True)
    # ico (same premultiplied box filter as src/app_icon.rs)
    fq = Image.open(o("icon-512.png")).convert("RGBA"); sq = Image.open(o("icon-small-64.png")).convert("RGBA")
    ents = []
    for s in (16, 24, 32, 48, 64, 128, 256):
        im = (sq if s <= 32 else fq).convert("RGBa").resize((s, s), Image.BOX).convert("RGBA")
        b = io.BytesIO(); im.quantize(256, method=Image.Quantize.FASTOCTREE,
            dither=Image.Dither.FLOYDSTEINBERG).save(b, "PNG", optimize=True)
        ents.append((s, b.getvalue()))
    off = 6 + 16 * len(ents); hdr = struct.pack("<HHH", 0, 1, len(ents)); body = b""
    for s, d in ents:
        dim = 0 if s >= 256 else s
        hdr += struct.pack("<BBBBHHII", dim, dim, 0, 0, 1, 32, len(d), off); off += len(d); body += d
    open(o("apus.ico"), "wb").write(hdr + body)


if __name__ == "__main__":
    main()
