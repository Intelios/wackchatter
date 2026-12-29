"""The shape of the mark, on a grid of 256: a smooth bubble with a straight tail, and the face in it."""
import math

LIME, INK = "#c2ee4a", "#111310"

# The mark itself, and one with a larger face that says the same in 16 or 32 pixels.
WHOLE = dict(
    outline=dict(l=30, t=30, r=226, b=204, tip=(68, 228), rt=9.5, right=36, left=5, r1=14, r2=10),
    eye=dict(y=103, out=54, r=21),
    w=dict(top=137, half=28, thick=16.5),
)
SMALL = dict(
    outline=dict(l=24, t=26, r=232, b=210, tip=(66, 231), rt=11, right=36, left=5, r1=10, r2=8),
    eye=dict(y=98, out=58, r=24),
    w=dict(top=140, half=30, thick=20),
)


def _point(P, u):
    v = 1 - u
    return tuple(v**3 * P[0][i] + 3 * v * v * u * P[1][i] + 3 * v * u * u * P[2][i] + u**3 * P[3][i] for i in (0, 1))


def _outwards(P, u):
    v = 1 - u
    d = [3 * v * v * (P[1][i] - P[0][i]) + 6 * v * u * (P[2][i] - P[1][i]) + 3 * u * u * (P[3][i] - P[2][i]) for i in (0, 1)]
    long = math.hypot(*d)
    return d[1] / long, -d[0] / long


def _split(P, u):
    mid = lambda p, q: tuple(p[i] + (q[i] - p[i]) * u for i in (0, 1))
    a, b, c, d = P
    ab, bc, cd = mid(a, b), mid(b, c), mid(c, d)
    x, y = mid(ab, bc), mid(bc, cd)
    e = mid(x, y)
    return (a, ab, x, e), (e, y, cd, d)


def outline(l, t, r, b, tip, rt, right, left, r1, r2, k=0.735):
    """The bubble as one closed path. `right` and `left` are how steep the sides of the tail are, `r1` and `r2`
    how round the joints are where they leave the body."""
    cx, cy = (l + r) / 2, (t + b) / 2
    hx, hy = (r - l) / 2 * k, (b - t) / 2 * k
    quarter = [(cx, b), (cx - hx, b), (l, cy + hy), (l, cy)]
    a, c = math.radians(right), math.radians(left)
    n1, n2 = (math.sin(a), math.cos(a)), (-math.cos(c), -math.sin(c))

    def joint(n, radius, low, high):
        """Where a circle touches both the body and a side of the tail."""
        side = tuple(tip[i] + rt * n[i] for i in (0, 1))

        def miss(u):
            p, out = _point(quarter, u), _outwards(quarter, u)
            middle = tuple(p[i] + out[i] * radius for i in (0, 1))
            return sum((middle[i] - side[i]) * n[i] for i in (0, 1)) - radius, middle

        first = miss(low)[0] > 0
        for _ in range(80):
            half = (low + high) / 2
            if (miss(half)[0] > 0) == first:
                low = half
            else:
                high = half
        middle = miss(low)[1]
        assert abs(miss(low)[0]) < 1e-6, "the tail doesn't meet the body there"
        return low, tuple(middle[i] - n[i] * radius for i in (0, 1))

    ua, pa = joint(n1, r1, 0.0, 0.45)
    ub, pb = joint(n2, r2, 0.98, 0.25)
    begin, end = _split(quarter, ua)[0], _split(quarter, ub)[1]
    ta, tb = (tuple(tip[i] + rt * n[i] for i in (0, 1)) for n in (n1, n2))
    f = lambda p: f"{p[0]:.2f} {p[1]:.2f}"
    return (
        f"M{cx} {t} C{cx + hx:.2f} {t} {r} {cy - hy:.2f} {r} {cy} C{r} {cy + hy:.2f} {cx + hx:.2f} {b} {cx} {b} "
        f"C{f(begin[1])} {f(begin[2])} {f(begin[3])} A{r1} {r1} 0 0 0 {f(pa)} L{f(ta)} A{rt} {rt} 0 0 1 {f(tb)} "
        f"L{f(pb)} A{r2} {r2} 0 0 0 {f(end[0])} C{f(end[1])} {f(end[2])} {f(end[3])} "
        f"C{l} {cy - hy:.2f} {cx - hx:.2f} {t} {cx} {t} Z"
    )


def _disc(x, y, r):
    return f"M{x - r} {y} A{r} {r} 0 1 0 {x + r} {y} A{r} {r} 0 1 0 {x - r} {y} Z"


def _w(top, half, thick, middle=128):
    """The mouth: a W with round ends, as an outline and not as a stroke. Its outer strokes stand at 65 degrees and
    the inner ones at 60."""
    h = thick / 2
    deep = half / 2 * math.tan(math.radians(65))
    peak = top + deep - half / 2 * math.tan(math.radians(60))
    P = [(middle - half, top), (middle - half / 2, top + deep), (middle, peak),
         (middle + half / 2, top + deep), (middle + half, top)]
    sides = []
    for p, q in zip(P, P[1:]):
        long = math.dist(p, q)
        n = ((q[1] - p[1]) / long * h, -(q[0] - p[0]) / long * h)      # to the right of the way it goes, on screen up
        sides.append((p, q, n))
    move = lambda p, n, s: (p[0] + s * n[0], p[1] + s * n[1])

    def cross(one, other, s):
        """Where the inner sides of two strokes meet."""
        (p, q, n), (p2, q2, n2) = one, other
        a, b, c, d = move(p, n, s), move(q, n, s), move(p2, n2, s), move(q2, n2, s)
        d1, d2 = (b[0] - a[0], b[1] - a[1]), (d[0] - c[0], d[1] - c[1])
        k = ((c[0] - a[0]) * d2[1] - (c[1] - a[1]) * d2[0]) / (d1[0] * d2[1] - d1[1] * d2[0])
        return a[0] + d1[0] * k, a[1] + d1[1] * k

    f = lambda p: f"{p[0]:.2f} {p[1]:.2f}"
    s0, s1, s2, s3 = sides
    # Along the top from the left end, round the right end, and back along the bottom.
    return (
        f"M{f(move(s0[0], s0[2], 1))} L{f(cross(s0, s1, 1))} L{f(move(s1[1], s1[2], 1))} A{h} {h} 0 0 1 {f(move(s2[0], s2[2], 1))} "
        f"L{f(cross(s2, s3, 1))} L{f(move(s3[1], s3[2], 1))} A{h} {h} 0 0 1 {f(move(s3[1], s3[2], -1))} "
        f"L{f(move(s3[0], s3[2], -1))} A{h} {h} 0 0 1 {f(move(s2[1], s2[2], -1))} L{f(cross(s1, s2, -1))} "
        f"L{f(move(s1[0], s1[2], -1))} A{h} {h} 0 0 1 {f(move(s0[1], s0[2], -1))} L{f(move(s0[0], s0[2], -1))} "
        f"A{h} {h} 0 0 1 {f(move(s0[0], s0[2], 1))} Z"
    )


def mark(shape=WHOLE):
    """All of it as one path with real holes, for `fill-rule="evenodd"`."""
    eye, parts = shape["eye"], [outline(**shape["outline"])]
    for x in (128 - eye["out"], 128 + eye["out"]):
        parts.append(_disc(x, eye["y"], eye["r"]))
    parts.append(_w(**shape["w"]))
    return " ".join(parts)
