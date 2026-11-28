# Draws Kitty6's README charts (docs/charts/*.svg, light and dark) from the
# run probes victory writes (%LOCALAPPDATA%\victory\probes\<run>.csv, one row a
# second; scripts\kitty6.ps1 names them). Only our own measurements go in: no
# title data.
#
#   python tools/charts/charts.py docs/charts [run]      run: the probe shown second by second
#
# CHARTS_PNG=<dir> also writes PNGs, to look at.
import csv
import os
import statistics as st
import sys

import matplotlib

matplotlib.use("svg")
import matplotlib.pyplot as plt

plt.rcParams["svg.fonttype"] = "none"
plt.rcParams["font.family"] = ["Segoe UI", "Arial", "DejaVu Sans"]

PROBES = os.path.join(os.environ["LOCALAPPDATA"], "victory", "probes")
OUT = sys.argv[1] if len(sys.argv) > 1 else "docs/charts"
RUN = sys.argv[2] if len(sys.argv) > 2 else "fox-t1"
# "In the world": the F3 panel's rule, 2,500 draws or more a frame.
WORLD_DRAWS = 2500
# The draws-and-fps chart: the old tree's README reference run against runs on foxhound.
OLD = ["D2-pr237"]
FOX = ["fox-k6a", "fox-cap", "fox-t1"]

THEMES = {
    "light": dict(surface="#fcfcfb", ink="#0b0b0b", ink2="#52514e", muted="#898781", grid="#e1e0d9",
                  axis="#c3c2b7", s1="#2a78d6", s2="#eb6834", s3="#1f9e74", other="#a3a29b"),
    "dark": dict(surface="#1a1a19", ink="#f0efec", ink2="#c3c2b7", muted="#898781", grid="#2c2c2a",
                 axis="#383835", s1="#3987e5", s2="#d95926", s3="#2bb386", other="#6b6a65"),
}
SETUP = "RTX 4070 12 GB, 32 GB RAM, diagnostics build, Series S profile, no DLSS"


def num(x, k):
    try:
        return float(x[k])
    except (KeyError, TypeError, ValueError):
        return 0.0


def rows(name):
    path = os.path.join(PROBES, name + ".csv")
    if not os.path.exists(path):
        return []
    with open(path, newline="") as f:
        return [x for x in csv.DictReader(f) if num(x, "fps") > 0]


def preview(fig, stem):
    d = os.environ.get("CHARTS_PNG")
    if d:
        fig.savefig(os.path.join(d, stem + ".png"), facecolor=fig.get_facecolor(), dpi=110)


def save(fig, t, stem):
    fig.savefig(f"{OUT}/{stem}.svg", facecolor=t["surface"])
    preview(fig, stem)
    plt.close(fig)


def style(ax, fig, t, ylabel=None):
    fig.patch.set_facecolor(t["surface"])
    ax.set_facecolor(t["surface"])
    for s in ("top", "right", "left"):
        ax.spines[s].set_visible(False)
    ax.spines["bottom"].set_color(t["axis"])
    ax.tick_params(colors=t["muted"], length=0, labelsize=9)
    ax.grid(axis="y", color=t["grid"], linewidth=0.8)
    ax.set_axisbelow(True)
    if ylabel:
        ax.set_ylabel(ylabel, color=t["ink2"], fontsize=9)


def title(fig, t, head, sub):
    fig.text(0.012, 0.975, head, color=t["ink"], fontsize=13, weight="bold", va="top")
    fig.text(0.012, 0.915, sub, color=t["ink2"], fontsize=9, va="top")


def ref(ax, t, y, label, left=False, dy=0.4):
    ax.axhline(y, color=t["muted"], linewidth=1, linestyle=(0, (4, 3)), zorder=1)
    lo, hi = ax.get_xlim()
    ax.text(lo if left else hi, y + dy, label, color=t["muted"], fontsize=8, ha="left" if left else "right",
            va="bottom")


def minutes(r):
    return [num(x, "t_s") / 60 for x in r]


def one_run(t, name, r):
    """fps and draws over the run, two panels on one time axis (no second y scale)."""
    tm = minutes(r)
    fig, (a1, a2) = plt.subplots(2, 1, figsize=(9, 5.2), sharex=True, gridspec_kw=dict(height_ratios=[3, 1.4]))
    fig.subplots_adjust(left=0.07, right=0.985, top=0.8, bottom=0.1, hspace=0.18)
    style(a1, fig, t, "fps")
    style(a2, fig, t, "draws a frame")
    a1.plot(tm, [num(x, "fps") for x in r], color=t["s1"], linewidth=1.6)
    a2.plot(tm, [num(x, "draws") for x in r], color=t["other"], linewidth=1.4)
    a1.set_xlim(0, tm[-1])
    a1.set_ylim(0, 40)
    a2.set_ylim(0, None)
    a2.set_xlabel("minutes since launch", color=t["muted"], fontsize=9)
    ref(a1, t, 30, "title cap 30")
    w = [x for x in r if num(x, "draws") >= WORLD_DRAWS]
    if w:
        m = st.median(num(x, "fps") for x in w)
        p = st.median(num(x, "ms_p95") for x in w)
        sub = (f"In the world ({WORLD_DRAWS:,}+ draws): median {m:.1f} fps, slowest 5% of frames {p:.0f} ms. "
               f"{SETUP}.")
    else:
        sub = SETUP + "."
    title(fig, t, "Kitty6 on foxhound: one run, second by second", sub)
    save(fig, t, f"run-{name}")


def memory(t, name, r):
    tm = minutes(r)
    series = [("RAM the layer holds (private)", "private_mb", t["s1"]),
              ("RAM in use (working set)", "ws_mb", t["s3"]),
              ("card memory in use", "vram_used_mb", t["s2"])]
    fig, ax = plt.subplots(figsize=(9, 3.8))
    fig.subplots_adjust(left=0.07, right=0.89, top=0.7, bottom=0.14)
    style(ax, fig, t, "GB")
    ends = []
    for label, key, col in series:
        ys = [num(x, key) / 1024 for x in r]
        ax.plot(tm, ys, color=col, linewidth=2, label=label)
        ends.append((ys[-1], label.split(" (")[0].replace(" in use", ""), col))
    ax.set_xlim(0, tm[-1])
    ax.set_ylim(0, 34)
    ax.set_xlabel("minutes since launch", color=t["muted"], fontsize=9)
    ref(ax, t, 32, "PC RAM 32", left=True)
    ref(ax, t, 12, "card 12", left=True)
    # End labels, nudged apart.
    placed = []
    for v, label, col in sorted(ends):
        y = v
        while any(abs(y - p) < 1.4 for p in placed):
            y += 0.4
        placed.append(y)
        ax.text(tm[-1] * 1.01, y, f"{v:.1f}", color=t["ink2"], fontsize=8, va="center")
    leg = ax.legend(loc="lower left", bbox_to_anchor=(0, 1.0), ncol=3, frameon=False, fontsize=8)
    for tx in leg.get_texts():
        tx.set_color(t["ink2"])
    avail = [num(x, "avail_ram_mb") / 1024 for x in r if num(x, "draws") >= WORLD_DRAWS and num(x, "avail_ram_mb") > 0]
    low = (f" Free RAM in the world: {st.median(avail):.1f} GB typical, {min(avail) * 1024:.0f} MB at the lowest."
           if avail else "")
    title(fig, t, "Memory in the same run", "RAM, not the card, is what this PC runs short of." + low)
    save(fig, t, f"memory-{name}")


def binned(names, step=500):
    """Median fps per 500-draw band over the given runs' seconds."""
    bands = {}
    for n in names:
        for x in rows(n):
            d = num(x, "draws")
            if d >= 1000:
                bands.setdefault(int(d // step) * step + step // 2, []).append(num(x, "fps"))
    pts = sorted((b, st.median(v), len(v)) for b, v in bands.items() if len(v) >= 10)
    return pts


def draws_chart(t, name):
    fig, ax = plt.subplots(figsize=(9, 4.2))
    fig.subplots_adjust(left=0.07, right=0.985, top=0.74, bottom=0.13)
    style(ax, fig, t, "fps (median of the seconds in each band)")
    for label, names, col in (("Kitty6 on foxhound", [n for n in FOX if rows(n)], t["s1"]),
                              ("old Kitty6 (VIctory-7900XTX base)", OLD, t["other"])):
        pts = binned(names)
        if not pts:
            continue
        xs = [p[0] for p in pts]
        ys = [p[1] for p in pts]
        # A line only between neighbouring bands: no line across bands without data.
        run = [0]
        for i in range(1, len(xs) + 1):
            if i == len(xs) or xs[i] - xs[i - 1] > 500:
                seg = range(run[0], i)
                ax.plot([xs[j] for j in seg], [ys[j] for j in seg], color=col, linewidth=2, zorder=2,
                        label=label if run[0] == 0 else None)
                run = [i]
        ax.scatter(xs, ys, s=36, color=col, edgecolors=t["surface"], linewidths=2, zorder=3)
    ax.set_ylim(0, 33)
    ax.set_xlim(900, None)
    ax.set_xlabel("draws a frame (bands of 500)", color=t["muted"], fontsize=9)
    ax.xaxis.set_major_formatter(matplotlib.ticker.FuncFormatter(lambda v, _: f"{v:,.0f}"))
    ref(ax, t, 30, "title cap 30")
    leg = ax.legend(loc="lower left", bbox_to_anchor=(0, 1.0), ncol=2, frameon=False, fontsize=8)
    for tx in leg.get_texts():
        tx.set_color(t["ink2"])
    title(fig, t, "Frame rate against scene load",
          "Busier scenes draw more: each point is the median fps of every logged second in that band.")
    save(fig, t, f"draws-{name}")


def main():
    os.makedirs(OUT, exist_ok=True)
    r = rows(RUN)
    if not r:
        sys.exit(f"no probe {RUN}.csv in {PROBES}")
    for name, t in THEMES.items():
        one_run(t, name, r)
        memory(t, name, r)
        draws_chart(t, name)
    print("charts in", OUT, "from", RUN)


if __name__ == "__main__":
    main()
