//! 雨燕 Apus brand icon + logo (brand round 2026-12-21, high-res
//! round 2026-12-22).
//!
//! The artwork is yan's APUS logo kit: an orange swift over a cyan
//! geometric "A" on midnight navy (high-res sources live in
//! `assets/brand/`).  The PNGs are
//! palette-quantised and base64-embedded below as text so the
//! repository stays pushable through the text-only connector — no
//! binary asset needs a manual commit for the app itself.  Two
//! consumers share this file:
//!
//! * `main.rs` renders the window/taskbar icon (`egui::IconData`)
//!   and the start page / About dialog show the horizontal lockup;
//! * `build.rs` `include!`s this file and packs the same pixels into
//!   a multi-size `.ico` for the Windows executable resource (the
//!   installer reuses that generated `.ico`, so it follows along).
//!
//! The only crate dependency is `png` (decode), declared both as a
//! normal dependency and as a Windows build-dependency.  The old
//! procedural swift drawing is kept as a decode-failure fallback;
//! `assets/apus.svg` is its (now superseded) source sketch.

/// One RGBA pixel, straight (non-premultiplied) alpha.
type Rgba = [u8; 4];

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn mix(c0: [f32; 3], c1: [f32; 3], t: f32) -> [f32; 3] {
    [
        lerp(c0[0], c1[0], t),
        lerp(c0[1], c1[1], t),
        lerp(c0[2], c1[2], t),
    ]
}

/// Distance from point `p` to segment `a`–`b` (normalised icon space).
fn dist_segment(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let ab = [b[0] - a[0], b[1] - a[1]];
    let len2 = ab[0] * ab[0] + ab[1] * ab[1];
    let t = if len2 > 0.0 {
        (((p[0] - a[0]) * ab[0] + (p[1] - a[1]) * ab[1]) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let q = [a[0] + ab[0] * t, a[1] + ab[1] * t];
    ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2)).sqrt()
}

/// Sample a quadratic Bézier into `n` polyline points.
fn bezier(p0: [f32; 2], c: [f32; 2], p1: [f32; 2], n: usize) -> Vec<[f32; 2]> {
    (0..=n)
        .map(|i| {
            let t = i as f32 / n as f32;
            let u = 1.0 - t;
            [
                u * u * p0[0] + 2.0 * u * t * c[0] + t * t * p1[0],
                u * u * p0[1] + 2.0 * u * t * c[1] + t * t * p1[1],
            ]
        })
        .collect()
}

/// Coverage (0..=1) of a stroked polyline at `p`: 1 inside the stroke,
/// fading over roughly one pixel at the edge (anti-aliasing).
fn stroke_coverage(p: [f32; 2], line: &[[f32; 2]], width: f32, px: f32) -> f32 {
    let d = line
        .windows(2)
        .map(|w| dist_segment(p, w[0], w[1]))
        .fold(f32::INFINITY, f32::min);
    (0.5 - (d - width / 2.0) / px).clamp(0.0, 1.0)
}

/// Signed distance to the rounded-square background (negative inside).
fn bg_sdf(p: [f32; 2]) -> f32 {
    let r = 0.18;
    let q = [
        (p[0] - 0.5).abs() - (0.5 - r),
        (p[1] - 0.5).abs() - (0.5 - r),
    ];
    let outside = (q[0].max(0.0).powi(2) + q[1].max(0.0).powi(2)).sqrt();
    outside + q[0].max(q[1]).min(0.0) - r
}

/// Procedural fallback icon (the pre-brand swift drawing), used only
/// if the embedded PNG ever fails to decode.
fn render_procedural(size: u32) -> Vec<u8> {
    let s = size.max(1) as f32;
    let px = 1.0 / s;
    // Wing centrelines (normalised, y down): the long upper wing sweeps
    // up to the right, the shorter lower wing trails beneath it.
    let upper = bezier([0.10, 0.66], [0.42, 0.28], [0.92, 0.20], 48);
    let lower = bezier([0.24, 0.85], [0.52, 0.58], [0.86, 0.47], 48);
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let p = [(x as f32 + 0.5) / s, (y as f32 + 0.5) / s];
            // Background: deep teal diagonal gradient, rounded corners.
            let bg_a = (0.5 - bg_sdf(p) / px).clamp(0.0, 1.0);
            let mut rgb = mix([0.055, 0.20, 0.24], [0.10, 0.42, 0.42], (p[0] + p[1]) / 2.0);
            let mut alpha = bg_a;
            // Wings (cream upper, pale mint lower), clipped to the tile.
            for (line, width, colour) in [
                (&lower, 0.058, [0.72, 0.88, 0.83]),
                (&upper, 0.078, [0.96, 0.93, 0.85]),
            ] {
                let cov = stroke_coverage(p, line, width, px) * bg_a;
                rgb = mix(rgb, colour, cov);
                alpha = alpha.max(cov);
            }
            // Body: small amber ellipse, tilted along the flight path.
            let (sin, cos) = (-0.42f32).sin_cos();
            let d = [p[0] - 0.58, p[1] - 0.45];
            let local = [d[0] * cos - d[1] * sin, d[0] * sin + d[1] * cos];
            let e = ((local[0] / 0.17).powi(2) + (local[1] / 0.032).powi(2)).sqrt();
            let cov = ((1.0 - e) / px * 0.032).clamp(0.0, 1.0) * bg_a;
            rgb = mix(rgb, [0.95, 0.68, 0.28], cov);
            alpha = alpha.max(cov);
            let px_out: Rgba = [
                (rgb[0] * 255.0).round() as u8,
                (rgb[1] * 255.0).round() as u8,
                (rgb[2] * 255.0).round() as u8,
                (alpha * 255.0).round() as u8,
            ];
            out.extend_from_slice(&px_out);
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Embedded brand artwork (high-res round, 2026-12-22): regenerated
// from yan's high-resolution sources in `assets/brand/` — the rounded
// app-icon tile (1024 px), the stand-alone mark and the horizontal
// lockup (transparent PNGs).  Lanczos-downscaled offline, then
// palette-quantised (256 colours, libimagequant) *with* a tRNS alpha
// chunk so the rounded tile corners are real transparency, and
// base64-embedded as text so the repository stays pushable through
// the text-only connector.
//
// * `ICON_PNG_B64`       512×512 full tile (used for sizes > 32 px);
// * `ICON_SMALL_PNG_B64`  64×64 simplified variant (sizes ≤ 32 px);
// * `LOGO_PNG_B64`       horizontal lockup composited on a navy plate
//                        (white lettering stays legible on both light
//                        and dark themes), 160 px high for HiDPI.
// ---------------------------------------------------------------------------

const ICON_PNG_B64: &str = concat!(
    "iVBORw0KGgoAAAANSUhEUgAAAgAAAAIACAMAAADDpiTIAAADAFBMVEUSKl9aWVfh4ZoeM1yQqZmjXUZf3N1adJQoUWvY4mseM1tl",
    "16Oi5Jyf0m8fMFpTb6LXqWLkXkVQbaFUnMgylpspRnMmaJ6aXzmd4c6fqnNfpZsWNT4qRnI10KxSb6LZazUxWnM449QAAP9VVVVu",
    "yHgmnOGLOTokaK4oKiRjNkVkWTl6ev/G6cQhPoJbra0A//9kmnzHqoSNO0EfH7SxhTUzRT3///8Af/89g3l/AABZMxt/fwCqqv//",
    "AP/foz8OJVQVNWsJGDwLHUYRLWMAAAAOOIkoRXQNRZYLt+cNV60kOmX2aRY3VosOQ3IUMlsNZbX2iRP4cxEmNVgOptnthikOxOwK",
    "TKIOl9TxdyhGZJkMrOLVhDZNbKKxhVIPiMv0Vxn6ti6QhW8q6PsQeMMr2PbzSBvyly8lK0n2pjArS4b6lg7JhkbzaioRdbVScqn2",
    "uE0qyO/7x07vRif51nD32oonmM8rpc8tl7IZ1vT1WCsZh6spt+jyqEkr8v1vlY5uhIgrJzQnh80SVo4oZqsuuNQqd7Esp7HYeTT8",
    "wzj7phVDXI785JAXlq0YprIwtq0tibAmqeQYIztUhpbzyWvPl06mh2MrGS9MmKxOx5GOlHISZpEvxtQc5flPpskPs9lWlpdNtbNJ",
    "iqf81FaZh1nSdkQ1U3ZRpq8NVXlK6PCKlof8sxsuxakzNDYRa8HPqGw1Y5T55HQAAH9NJzDumEklecVJt8+Pp47WpVRT1I5Q19dK",
    "2ejPVkerqIjsuWdtqakAVVVJVmxMNzFOuZax16/StXR5g3qvto8btbGtmG3XlTnwhkgAf39RRjV0k3m2yJTTxXXteEdv19DLuYrP",
    "1pYWdZhwNjatyqZvtrLO47Ad8v1yppOQd07Px4uL2cq3lFXyPhyxp3U11dRsmK2OSDtI6smse0uHfXEpRnJUValMx8xxRjiU1LWN",
    "9Kp3fHNt6ejwPiMia8J/f3+P5dOv8o84PHhtVTfPZ0hGGytx03omN1tP6bdoKjN0Zklu8bOQyK+uSUV49svgAAABAHRSTlMW//+g",
    "////8PD/Wf///9ch//+g//+h//////8EWf9Z/wz/AQP///8E////Av//AwH///8D//8BAv8C/wIDAf/+/v///gD//v////7/////",
    "/////v////////7///7///////////////////////3/////////////////////////////////////////////////////////",
    "//////////////////////////////8C/////////////////wP//////////////wL/////////////////////////////////",
    "//8uA///////////Av//B/////8s////////eoafGwAAjWxJREFUeNrtvQlgVdW5NpxECFSsxWIda7X2a+1wvzt93/fP/7/32Ttw",
    "kpCcQBKSECBCEkMYQhIzAYmYERSsAYNQQBAcGFoGEYGKoOWKFgUnHK+oVVtbtZP2am9tvfZf7xr2XmvttffZ55x9kpzogszJyfA8",
    "7/OOa620rKSt/+3da/aT1y7/yle+8Y2vojVm+pjpi8YsQmvmokVjpk+fOR2tMdMHaa1kL1eunI7/O1cefspLdN1LFnsJa9Ik9mKS",
    "5xo7aezX0Pr613/zmzTy19v/0beuTh5KaUl51Ks/fPdb+BWC/JhFM2cuomtm1EV5ES/AeXnoNQRk3r4AkExszUP/0Zo0ad4keB7r",
    "Got5cBXB6ZFTqUOAD8nP/BWAfqZf2N3IEAcPVgIVkCnvW4nYgG16CDkwbx4mAV2T4qMB+YN+dCoFCPBPH4Hp/78I/DFg9TMTWnFK",
    "fd70ffv2WXqO4F85uFYv2r+0JsW1xn7t67+BP+8jHw1rAlz97rtE9r86MxGzjxv+lfumA/b74Bl6DSM/VPYPhk+eoadJEgXi4sHX",
    "iDu45pHhSoAP/wfRfSz7cYNOnuIKBBDwoPl5+/YNtePPc5i99VrcEQEVgqsC9gVBEeCf3v2QoO8Ovh0GohxgkNwBiQewLNAFBBlM",
    "iswTPMEkygVQgUQ4sP+aq4cVAf7pGjB+JfoW6jhAt0MjX2sSbzuT4jYceemTJuXmTsrFz3J1PRc9Q6/AC3gTFn0xJAv/aN4cgHjg",
    "o6uHDQHe/QE2fpLdS+gj4AHwSZPy9WGxTOuZbvJLV7wmLvIFuuvHTVMTXsNvaWiR5zEv+CFz3eMBJAMfPjIsCPCD/11h/NjopwPy",
    "euouM9rHo5KG0oYyIy4eaC40wDKw/9SQE+AH4Pq/yix/EQd+amJvCgCTJ7fPM30snUEfNwHcWQAUOHVqSAmAI7+v8rafouCb1gvT",
    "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",
);

/// Simplified small-size variant (64×64): the stand-alone mark
/// enlarged on a plain navy tile, used for 16–32 px where the full
/// tile artwork turns into an illegible blob.
const ICON_SMALL_PNG_B64: &str = concat!(
    "iVBORw0KGgoAAAANSUhEUgAAAEAAAABACAMAAACdt4HsAAADAFBMVEVHcEwAKmULGT0ZNnIKGT0KGD0aN3QAAD0KGTwaNnMZN3QA",
    "AFUAVXMKGDwaOHUZOHQZNG4bOXgMHEQLG0AaN3ILGj4KGTwYNG0NHkUOIEkYM2sVL2QVLmMOIkwZNW8SKlsaNnEUK10ZNnATKVkM",
    "HEMRKFcbOHQbOXcMG0ISJ1UQI04KGDsbOHUPJVQNHkgPIEsbOXYKGDoMHUQVLWEPJFAYMmsWMWcWMGYXMmkXMGcTLF8LNYcXMWkV",
    "LGAKQJUSJVADH1wJR6AKPZEVJV0DIFQIV68IXLIJQ5r7ZhEWL1/9bA4KOY0Gwe0HuOoGo98CHFEIdcMUzPP4gw4FUKoKSqMJvuwI",
    "YLYIs+gUKWMcPH7+UhYHbMEkrdD8lBADHEkKI18DF0n+fRXfhzYOGkkYLGcO0/kUK1kHZbkdRXfWk0j+XRT6kSv/nBIoKEURT6AO",
    "x/AhTnv9dA7pjy8JjtT+ihAYT4cdPW8Tw+0UNWUeYIv9cA0ZQW8deaQTYZkIh9O8gknjey6yRy4PQoMigqoTV6AxlrgaptQVVowQ",
    "bLEbK1W6kF2YhGj/qh4Zm89anKn/uirPg0MXh74TdrM2Q13zcBz2hyIPH0YQR5XMVimZRTRhtrUQN3Bpg4w2NUscjbb602oHnN0j",
    "MlUNf8YKmNf+0E4Za57FjkObm3SKb0pQTlbqhiX1WRhWNEJ4OTkftN1DwNMFruMposEYu+ZdXGBjj5diTkVzXEj9xkLWoUNLPUdY",
    "REelWzo8vpwd3vyb170kxuYKqeCbn5BLWWuKjH/IvodgdIepezX3rUxuc2NLo7qnhVjlaSeNtJ7UfTb7u1HKeTZuRkKUknP3dx78",
    "myw4jp4Yoq1o1pskr6RY2eA63PDjUyEMO3p2mqiFjo+9r32Ef26smVh6g3ynk2rQvWCyp17yqC14opQJMG7qmivV1pQxqb0Zla4g",
    "tcEvzsVruo9KaJsnb5rLr2vRbCfxvF/7gzHM53E1Y37Bz5hbnY8bOmOZ447gxVcsO2egw3yYs2x63BWZEfjoAAABAHRSTlMAAqT3",
    "0EdHAfv8pAMDj8eP2dj3////////////////////////////////////////////////////////////////////////////////",
    "////////////////////////////////////////////////////////////////////////////////////////////////////",
    "////////////////////////////////////////////////////////////////////////////////////////////////////",
    "////////////////////////////////////ZbKG0gAACKFJREFUeNqdl3dUE9kCh4ciJNh2FwMEiKgbhESTvAeRvuk9JAQSQu8Y",
    "eu/SOyq9S5eO2Hvvvfeua++6vb5977w7oWkIHvU7k3Mm9/5+371z56+BIMAMCNLR+1rL4pPR+lpPR1lToqsL6cyy8LKw+NcnYwHi",
    "s3TgprKvO9vLayFy8WeBXOjlNVsXNujO0NDzQiIXfjZIpJeexgxd8CCzvbTmfBFaXrOVx2eBnPOFIC3AUWrMskDO+whzJt1MgLSY",
    "pQHpzJm34GPMHVvOUM3kvDk6kN5i5NyPkeoUOsI/aiaRi/Wgr+bNNZyKuYYLnO63+CppOWoIGqqBeV9BWoYfYe6SzJu3lirZdzPc",
    "Xs1SWpCh8RiG8LzxByzwLNwXF+cMcI3bV+y5wHgShtDEfahnqNMScFQTFkOn1ANxoOvsHOfq7Ooabm842QAtGcMwJSMl1S6UyfQ0",
    "MQYO5RCz0NXd3d1VeaUt7WAaLpkEZDdO+I8lcWm+xYUZ4SZMz1BjsJr93M0eziKR84EDziL3NNGBVHtjO1Ugp3FCmaGlFa7guG5t",
    "KP4xPDTA09izME7sLvIQ7d8vApqNroVMYydVIJtRnGyAzpMZ3wEaaUtv3Wxpi7enZW12d9/o4b5hQ5qHB7jZvMDWycnmQyD797Gz",
    "+44Zv8nVQ3xw/Yb9+8+2/fM8uyTOw7kvK81DJDoods5i2tmrANl+iA3YRcZ6140lFZtazv7xcmDIs7RkvUnmZrHIVQy0diYqeVvI",
    "RBUbG6ZNYdp6303FlVsPHX15f4ttqy2zY6N4s4e4R9THtFGJTxYAhSmz1Nd306nKZ20PBx53/nTYMyBeJO4Si8VdJSamqgJTNZjY",
    "MNOLfYsrnx0dWLlyxS+9D+poWe5JXT09XR4ZTNsPs2oFptYm85lZr65uPXr/0qMV/Ts7O0/SSg929SQliUvgVfkm7wms1WNqSso4",
    "tbXtyKWVp3OrT5zvfbK8tUKclCMuaaUFBATQHEzGgtB3arG2Ngs3iT/V9vDIo9O5EYlronb8py6gw6MiO6Du+wdPBk6mB/CtQQgk",
    "IQf1WONqKqzDKx9+v3JFRERwoltDVe8WWt/z9gc7qsqj/cofH6bNt1YGoflqcSCk9Eh60jO3AkFnxLnEBje36N6TLoM7qqITBAkn",
    "ooLOn+R7OsDJqQS4mm5JTpJJ+D3lDtY0uCW7+e3YWVXulyBYlnAlipdQHjHkqRSYqcOBEJ4j6ZYkVZjHH1mRWx384kQybKiK9gsS",
    "LBMIeLyg4O11fGVUvWA+rqarW1JWesdh9cr+6uA1T8/7wURXXVm2DBb8OpgeEDAShb6dhJliPs4uu+m5Q/u2wf6dEdXnguEjcEuO",
    "jvbr7XRLENSfCd5CwykUI2lVgUKhMKfRAlbv2n5859Py8kRlfw3cfnF825PfwAs9kVd9mDZWBwLz91EoCKA8NNj/FLys5OSGvLzg",
    "c+AE/a70Dw7haAO/Pc7LS/wlYouLYqLyvgBee/X24y96dyQHJQgEQUH19Xl5DVFRudvrzFwC6/779/WdFy5UrzjG4uPeE+DGMMfR",
    "zHcfT0wOCrpcz+PxEoIEvPqoqKjgwTpzmkvIX3/+fX3v/3JzcweOhdTWkL4dr0ETdcW2C0GCyEjwkgSCXxsuL6u/fKWzfxufxQrB",
    "h1+9fn3v3nenTz86+3tgX05SJslcVcAy3/YzL9I7knemec+ei3vO/wr2EJU7RGARifyMV2/f3rix992lS2crM4m1OXJJrYqASmDt",
    "ao70Hm5edbF9OYFAW/0zb5gXdGGI4BKCiy988/bNtWs33v3x7M/K30PSu3N8wuQ5maRxARXAWp4f6Z2/rh3HYrHIVNauy7zhhLzt",
    "uEDSX9mnXm7Y9Pr1tRt7W1quZijM+5J8wiRyjk9ZII46AkSmkllrb99eF0OAy7BtNy8yMmHP6kBSZl9NRfHWrKyOa29eXc3IJIeQ",
    "apJ8JD4SiU/Y3S0uVCoZBiKTqevy14I2VTkC94d5Z3a7EFOzJZLa2rLamo7XWfF8TAiJbE4szZFzOHIfDufukUAceUSAp65dy2Lh",
    "qVQ8DNXlYqS3YM/yQH4RiNVKysqy49PxIaAN6zGKbp8wNjtMKpV380lkZQMI8KCOH8Vld6R3/UUXYgGHU3SoUp6SiiOGEIF9JEy1",
    "zPaRh0k5bCknrBQ7UoIwGAweMwreZdew95ldgYqiMA677O5hQiMRQwbd8Xk0XyKVc6QcmVxWpiApxyHMBHiX9mHv5pjAVjZbJuX4",
    "FCzCTHRHIFtmy+kcNlvK5nJSsCMC0jgY/5jb3vl4/wKOjCvlSMOoJAxJBQyR70OnS+XsWC5dPjIPoccgofHN3quImCaZjMuGV0Bh",
    "0JPAYIukXG7RoR8oFHaBJRyYEKD9V3mv8sfR6Yxj98ACYVTi5D6ahE2XU7hNh44xGJQi5QITAv+1oE+WURjctnvAn4IiodWBLaIz",
    "KLGxsUKh7I4+LCAqaUT7x4C+fgHXkRvLlVEoHKoRUR1o/Va2kBIrpNCFwlh0I5EINY7i35zvjzWTOXLpQoZMKCswQDeqxyiWwWhy",
    "dBRyHemtKHQjZKSkMXBdvj9RHzwZxVEopDOkBKyRehoNWmUMiiOAwmgC/0cF/jH5RkYoMzpDCNyOFHqBQeMUAiOrxiauEBY4Muim",
    "qEboGysY7LoYfyN9Lh0eFzoy2GR9q6kwWpT6g5dSAB4X+w2kbWWExVrGxFgaoQh0+BEA9DsGVtgpsLIKbP8phTKCjKANaRrBWUtL",
    "eHJ8WRT2I1haxYzlEI2a0DS4Dfrgpw8ufX34Rjk0FVhLFJyDo1jsNEhD2wqh/4UgrLQ1ILAFhD7qi9BHgA1A06GZWMSXCRDYmaCu",
    "O11D0xKBMPhsEAhLTY3puspP35kolMFnKhAGKNRM3bGPZ2iatgHKYNFnAOLa00Y/viH4HKBpmtqIf38qCIS2pvL4AP8HUK8fx5lb",
    "BjoAAAAASUVORK5CYII=",
);

const LOGO_PNG_B64: &str = concat!(
    "iVBORw0KGgoAAAANSUhEUgAAAeUAAACgCAMAAAAFDIQ7AAADAFBMVEX///8MHEIYNG0YMmoLGz8bOHUKGDoOIEkZNW8LGj0XMWgP",
    "I04RJVIRJlMULF8TKVkRJVAYM2saN3IaOHQaNnEbOXYKGT0LGj8aN3MKGTwMHEEbOXcKGDsZNXAMHUMZNG4NHUQYM2wXMmkOH0gN",
    "HkUNH0cNHkYUK10VLmITKlsQJFAWL2QSKFYOIUoVLWAQJFEPIkwWL2UXMWcRJlUWMGb+/v8PIk0ZNnASJ1YXMGYSKFgaNnIaN3Qc",
    "OngKGTsMG0EMHUQVLWEOIEgPIUsNH0b//v8WLmMXMWkXMGcUKln8/f39/v4UK1z8+vwWLV38+/0aMF4VKFIXLFn+/P4HMoUIQJUI",
    "RZ1CVHonOWAbNmkaM2fu7/IYMmcIVaUJrOXo6e34+PmrssPa3eSCjaUITaIbOm+zucje4OcIO46mrb80RmweL1hxfps5S3I/T3P8",
    "bQr2Vhni5OoINomTnbQIpN8KuuwfNGH6hQ0Js+cZMGMkNFpgbowdOGvy8/UYKlMmPGosQW5NXoO6wM4Kbb/Cx9IIY7sLv+96hqDx",
    "SxgIm9v2cRxjdJPW2eDN0dpqeZTR1d0KkdX6exygqLoj1vX3aBQLYK4wP2P5oysbP3Mjkr1GWoPymS/8cwr4XxiPma4JWrHgeymJ",
    "k6oKeMfvhCCZorZTY4X+mRCQg2nWgzf8rDDIzNa/hUrfkzxIWHtaaIcXRpA1r8UdzPMNg8YtiaoHLn/3jSP8ykT9iwgn4/oOiNIc",
    "xe2phFccV48eeaj+tzB3hH3GeTkdoMwv9P8hcJkaaaklYZShn34qu9lWhpAioKkrLEgiT4bfcSn75HuPjnUcSXv/2F5EN0rgpVIz",
    "y9Nuo6XGl1Ulrdv10HGtlGfDrno4n734uk8zs6J5d2lTuZCcTTjk1oqdaEMLUbRT3uDKUC9ytLKke093X06AyInYyIR8S0BPS1Vx",
    "lYuM38q11qhSxbKVsJLavG3aYin75aFqP0ITPH1XVFq2zn5fY2nD6oc78tal8qCTxbP99rMPMXN9+60/SjW3AAABAHRSTlP/////",
    "////////////////////////////////////////////////////////////////////////////////////////////////////",
    "////////////////////////////////////////////////////////////////////////////////////////////////////",
    "////////////////////////////////////////////////////////////////////////////////////////////////////",
    "////////////////////////////////////fvXoqAAAQl5JREFUeNrtvQlAU+e+6Luuve+2zxAS97nnvXvPfe+eXbt3gZBiqk0a",
    "ee/du5XGXYaMCAQCJCQQTIDUyKAQSBilzJOgSAVBcEBAxdKqxVrr1DpW61BrezrP3Z2HffZwzvv/v7VWCJAoqN13l+ZPhrW+9c2/",
    "7////t+3VpT6//wy94X6b36Z++Kn/Iug/I9+mfvip/yLoPy/+WXui5+yn7Jf5gjlf/DL3Bc/5V8E5f/XL3NfqP/il7kvfsq/CMq/",
    "8svcFz/lXwTl/8cvc1+o/+yXuS9+yr8Iyo/6Ze4L9X/7Ze6Ln/IvgvJ9fpn74qfsp+yXOUL5n/0y9+Unovzof3a5Sktdroz77iPn",
    "8HnffcUZGFb86H3+bv9bU573UwgQdVlLS+GVkZHxK1iwFf8KDlwQYLW6iu+b55e/rfxElAFyzps7clyJnqGJLtuOP1pLXX7Kc4Zy",
    "6R+vXftq7xS5/srXtrlA+efWAur+n0JAbUuHP3n7Dy9OkT9cuw6U/3ne/XNJfgat+Yko/7OrdPN777WtR8nPz1+fT47Wt733ns1V",
    "PMco/wwwUwt+EpnnSnr9xbZ9bW6+NOS2thf3L8hY4Je/scyW8v3z4I0fN4d8X+KZA2378tsO5Xto8r629W0H3tuUOG8udNzPqhHU",
    "PbMR4AuCJgqtFAb4iPjoPZ0vHtqXv74tP3+C8wHQ5n0v7r9n3j0/b7n/Z1fj2VBeQNR4HpK+//6JgeI15qa2fev35ecfaluXz0rb",
    "IaC8/sB7GV6T+OXvgzKaqXn3sTem7yOs719wvzfQ80CV1x3aty5/3b5DLGacpIHyoRcP/2yV+Wc7OqmFM5UFiUA4I+NXGbiNBW+a",
    "NKvQk6OiKqeuR8r5bfn4mb/uEELOb1u/7sCr86ZE/xnJgtu++L9UZkqZBTMPQG/atCmDESB9H0P6nomo8xbuP7AOKYOsZ2x223qc",
    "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",
    "1ocnUKKuOBQAAAAASUVORK5CYII=",
);

/// Minimal base64 decoder (standard alphabet, padding optional).
fn decode_base64(input: &str) -> Option<Vec<u8>> {
    fn val(c: u8) -> Option<u32> {
        match c {
            b'A'..=b'Z' => Some((c - b'A') as u32),
            b'a'..=b'z' => Some((c - b'a' + 26) as u32),
            b'0'..=b'9' => Some((c - b'0' + 52) as u32),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let bytes: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    let mut out = Vec::with_capacity(bytes.len() * 3 / 4);
    for chunk in bytes.chunks(4) {
        if chunk.len() < 2 {
            return None;
        }
        let mut acc: u32 = 0;
        let mut n = 0;
        for &c in chunk {
            if c == b'=' {
                break;
            }
            acc = (acc << 6) | val(c)?;
            n += 1;
        }
        match n {
            2 => out.push((acc >> 4) as u8),
            3 => {
                out.push((acc >> 10) as u8);
                out.push((acc >> 2) as u8);
            }
            4 => {
                out.push((acc >> 16) as u8);
                out.push((acc >> 8) as u8);
                out.push(acc as u8);
            }
            _ => return None,
        }
    }
    Some(out)
}

/// Decode an embedded PNG to `(width, height, straight-alpha RGBA)`.
fn decode_png_b64(b64: &str) -> Option<(u32, u32, Vec<u8>)> {
    let bytes = decode_base64(b64)?;
    let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0u8; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    buf.truncate(info.buffer_size());
    let (w, h) = (info.width, info.height);
    let rgba = match (info.color_type, info.bit_depth) {
        (png::ColorType::Rgba, png::BitDepth::Eight) => buf,
        (png::ColorType::Rgb, png::BitDepth::Eight) => buf
            .chunks_exact(3)
            .flat_map(|c| [c[0], c[1], c[2], 255])
            .collect(),
        (png::ColorType::Indexed, png::BitDepth::Eight) => {
            let palette = reader.info().palette.as_ref()?;
            // Optional tRNS chunk: per-palette-entry alpha (entries
            // past its end are opaque).
            let trns = reader.info().trns.as_deref().unwrap_or(&[]);
            let mut out = Vec::with_capacity((w * h * 4) as usize);
            for &idx in &buf {
                let i = idx as usize * 3;
                let a = trns.get(idx as usize).copied().unwrap_or(255);
                out.extend_from_slice(&[palette[i], palette[i + 1], palette[i + 2], a]);
            }
            out
        }
        _ => return None,
    };
    (rgba.len() == (w * h * 4) as usize).then_some((w, h, rgba))
}

/// The decoded 512×512 brand icon, decoded once.
fn brand_icon() -> Option<&'static (u32, u32, Vec<u8>)> {
    static ICON: std::sync::OnceLock<Option<(u32, u32, Vec<u8>)>> = std::sync::OnceLock::new();
    ICON.get_or_init(|| decode_png_b64(ICON_PNG_B64)).as_ref()
}

/// The decoded 64×64 simplified small-size icon, decoded once.
fn brand_icon_small() -> Option<&'static (u32, u32, Vec<u8>)> {
    static ICON: std::sync::OnceLock<Option<(u32, u32, Vec<u8>)>> = std::sync::OnceLock::new();
    ICON.get_or_init(|| decode_png_b64(ICON_SMALL_PNG_B64))
        .as_ref()
}

/// Largest size served from the simplified small-size artwork.
const SMALL_ICON_MAX: u32 = 32;

/// Horizontal APUS 雨燕 lockup for the start page / About dialog:
/// `(width, height, straight-alpha RGBA)`, decoded once.
pub fn logo_rgba() -> Option<&'static (u32, u32, Vec<u8>)> {
    static LOGO: std::sync::OnceLock<Option<(u32, u32, Vec<u8>)>> = std::sync::OnceLock::new();
    LOGO.get_or_init(|| decode_png_b64(LOGO_PNG_B64)).as_ref()
}

/// Area-average resample of a square straight-alpha RGBA image to
/// `size`×`size` (box filter; bilinear-ish when upscaling).  Colours
/// are averaged alpha-weighted (premultiplied) so the transparent
/// tile corners do not bleed dark fringes into the edge pixels.  The
/// artwork carries its own rounded-corner alpha.
fn resample_icon(src: &[u8], src_size: u32, size: u32) -> Vec<u8> {
    let (ss, ds) = (src_size as f32, size as f32);
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            // Source-space footprint of this destination pixel.
            let (x0, x1) = (x as f32 * ss / ds, (x + 1) as f32 * ss / ds);
            let (y0, y1) = (y as f32 * ss / ds, (y + 1) as f32 * ss / ds);
            let mut acc = [0f32; 4];
            let mut weight = 0f32;
            let (sx0, sx1) = (x0.floor() as i32, x1.ceil() as i32);
            let (sy0, sy1) = (y0.floor() as i32, y1.ceil() as i32);
            for sy in sy0..sy1 {
                for sx in sx0..sx1 {
                    let cx = sx.clamp(0, src_size as i32 - 1) as u32;
                    let cy = sy.clamp(0, src_size as i32 - 1) as u32;
                    let wx = ((sx + 1) as f32).min(x1) - (sx as f32).max(x0);
                    let wy = ((sy + 1) as f32).min(y1) - (sy as f32).max(y0);
                    let w = (wx * wy).max(0.0);
                    let i = ((cy * src_size + cx) * 4) as usize;
                    let a = src[i + 3] as f32 * w;
                    for c in 0..3 {
                        acc[c] += src[i + c] as f32 * a;
                    }
                    acc[3] += a;
                    weight += w;
                }
            }
            let alpha = if weight > 0.0 { acc[3] / weight } else { 0.0 };
            let inv = if acc[3] > 0.0 { 1.0 / acc[3] } else { 0.0 };
            out.extend_from_slice(&[
                (acc[0] * inv).round().clamp(0.0, 255.0) as u8,
                (acc[1] * inv).round().clamp(0.0, 255.0) as u8,
                (acc[2] * inv).round().clamp(0.0, 255.0) as u8,
                alpha.round().clamp(0.0, 255.0) as u8,
            ]);
        }
    }
    out
}

/// Render the app icon at `size`×`size` as straight-alpha RGBA bytes,
/// row-major, top row first.  Sizes ≤ 32 px use the simplified
/// small-size artwork (the full tile is illegible there), larger
/// sizes the full tile; falls back to the procedural swift if
/// decoding ever fails.
pub fn render_rgba(size: u32) -> Vec<u8> {
    let size = size.max(1);
    let art = if size <= SMALL_ICON_MAX {
        brand_icon_small().or_else(brand_icon)
    } else {
        brand_icon()
    };
    match art {
        Some((w, h, rgba)) if w == h => resample_icon(rgba, *w, size),
        _ => render_procedural(size),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_buffer_shape_and_corners() {
        for size in [16u32, 32, 64, 256] {
            let buf = render_rgba(size);
            assert_eq!(buf.len(), (size * size * 4) as usize);
            // Rounded corners are (near-)transparent — a few alpha
            // counts of anti-aliasing at 16 px — centre is opaque.
            assert!(buf[3] < 16, "top-left corner at {size}: {}", buf[3]);
            let centre = ((size / 2) * size + size / 2) as usize * 4;
            assert_eq!(buf[centre + 3], 255, "centre at {size}");
        }
    }

    #[test]
    fn icon_is_deterministic_and_has_brand_pixels() {
        assert_eq!(render_rgba(64), render_rgba(64));
        let buf = render_rgba(256);
        // Brand artwork: orange swift pixels and cyan "A" pixels on a
        // dark navy tile (not the old procedural cream/teal drawing).
        let orange = buf
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|c| c[0] > 200 && c[1] > 60 && c[1] < 190 && c[2] < 90 && c[3] == 255)
            .count();
        let cyan = buf
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|c| c[2] > 170 && c[1] > 110 && c[0] < 110 && c[3] == 255)
            .count();
        assert!(orange > 200, "orange swift pixels: {orange}");
        assert!(cyan > 200, "cyan A pixels: {cyan}");
        // The embedded artwork really decoded (no silent fallback).
        assert!(brand_icon().is_some(), "embedded icon PNG must decode");
    }

    #[test]
    fn embedded_logo_decodes_and_base64_round_trips() {
        let (w, h, rgba) = logo_rgba().expect("embedded logo PNG must decode");
        assert_eq!((*w, *h), (485, 160));
        assert_eq!(rgba.len(), (w * h * 4) as usize);
        // White "APUS" lettering pixels exist.
        let white = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|c| c[0] > 230 && c[1] > 230 && c[2] > 230)
            .count();
        assert!(white > 500, "white lettering pixels: {white}");
        assert_eq!(decode_base64("TWFu").unwrap(), b"Man");
        assert_eq!(decode_base64("TWE=").unwrap(), b"Ma");
        assert_eq!(decode_base64("TQ==").unwrap(), b"M");
        assert!(decode_base64("!!!").is_none());
    }

    #[test]
    fn embedded_icons_have_real_transparency() {
        // tRNS alpha survives decoding: tile corners transparent.
        for (w, _h, rgba) in [brand_icon().unwrap(), brand_icon_small().unwrap()] {
            assert_eq!(rgba[3], 0, "corner alpha of {w}px artwork");
            let centre = ((w / 2) * w + w / 2) as usize * 4;
            assert_eq!(rgba[centre + 3], 255);
        }
        assert_eq!(brand_icon().unwrap().0, 512);
        assert_eq!(brand_icon_small().unwrap().0, 64);
    }

    #[test]
    fn small_sizes_use_simplified_artwork() {
        // 32 px comes from the 64 px simplified master (exact 2× box
        // downscale), 48 px from the full tile.
        let (_, _, small) = brand_icon_small().unwrap();
        assert_eq!(render_rgba(32), resample_icon(small, 64, 32));
        let (_, _, full) = brand_icon().unwrap();
        assert_eq!(render_rgba(48), resample_icon(full, 512, 48));
        // No dark fringe: an opaque-edge pixel keeps tile colour,
        // not black, after premultiplied averaging.
        let buf = render_rgba(16);
        let mid_left = ((8 * 16) * 4) as usize;
        assert!(buf[mid_left + 3] > 0);
    }

    #[test]
    fn procedural_fallback_still_renders() {
        let buf = render_procedural(64);
        assert_eq!(buf.len(), 64 * 64 * 4);
        assert!(buf[3] < 16, "fallback corner: {}", buf[3]);
    }
}
