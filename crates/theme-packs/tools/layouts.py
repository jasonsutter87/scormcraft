#!/usr/bin/env python3
"""Writes the layouts of the built-in packs (see src/layout.rs).

    python3 crates/theme-packs/tools/layouts.py

A layout is a template whose top-level container is named `Layout: <category>`
and whose texts are named by role. Each pack's layouts are its own structure,
not a recolouring: Soft Modern centres rounded cards, Trail Guide sets type on
a dark ground with a vertical trail of steps. Trail Guide's theme.json is
written whole; Soft Modern keeps its own theme and sample templates, and gets
its layouts (templates whose id starts `layout-`) replaced. The starter pack
in `docs/themes/starter/` is written whole too.
"""

import json
import uuid
from pathlib import Path

PACKS = Path(__file__).resolve().parent.parent / "packs"
HEADING = "var(--pd-font-heading)"
BODY = "var(--pd-font-body)"

# Fixed ids, so regenerating doesn't churn the files.
_n = 0


def u(prefix=None):
    global _n
    _n += 1
    v = str(uuid.uuid5(uuid.NAMESPACE_URL, f"scormcraft-layouts/{_n}"))
    return f"{prefix}-{v}" if prefix else v


def dim(v):
    return {"fixed": v} if isinstance(v, (int, float)) else v


def T(name, sample, size, weight="400", color="var(--pd-text)", font=BODY, lh=1.4, ls=0, upper=False, align="left",
      w="fill", h="hug", **extra):
    b = {
        "id": u("text"), "type": "text", "name": name,
        "position": {"x": 0, "y": 0}, "size": {"width": 400, "height": max(24, round(size * lh))},
        "content": {"en": f"<p>{sample}</p>"},
        "style": {"fontFamily": font, "fontSize": size, "fontWeight": weight, "color": color, "textAlign": align,
                  "verticalAlign": "top", "lineHeight": lh, "letterSpacing": ls,
                  "textTransform": "uppercase" if upper else "none"},
        "flow": {"width": dim(w), "height": dim(h)},
    }
    b.update(extra)
    return b


def C(layout, children, name=None, gap=0, pad=None, align=None, justify=None, w="fill", h="hug", bg=None, radius=None,
      border=None, shadow=None, columns=None, wrap=False, size=(400, 200), **extra):
    b = {"id": u("container"), "type": "container", "layout": layout,
         "position": {"x": 0, "y": 0}, "size": {"width": size[0], "height": size[1]},
         "gap": gap, "flow": {"width": dim(w), "height": dim(h)}, "children": children}
    if name:
        b["name"] = name
    if pad is not None:
        t, r, bt, lft = pad if isinstance(pad, (list, tuple)) else (pad,) * 4
        b["paddingSides"] = {"top": t, "right": r, "bottom": bt, "left": lft}
    if align:
        b["align"] = align
    if justify:
        b["justify"] = justify
    if bg:
        b["background"] = {"kind": "solid", "color": bg}
    if radius is not None or border:
        bw, bc = border or (0, "#000000")
        b["border"] = {"width": bw, "style": "solid", "color": bc, "radius": radius or 0}
    if shadow:
        b["shadow"] = {"offsetX": 0, "offsetY": shadow[0], "blur": shadow[1], "spread": 0, "color": shadow[2], "inset": False}
    if columns:
        b["columns"] = [{"fr": 1}] * columns if isinstance(columns, int) else columns
    if wrap:
        b["wrap"] = True
    b.update(extra)
    return b


def S(w, h, fill, radius=0, shape="rectangle", **extra):
    """A shape in flow."""
    b = {"id": u("shape"), "type": "shape", "shape": shape, "position": {"x": 0, "y": 0},
         "size": {"width": w if isinstance(w, (int, float)) else 40, "height": h if isinstance(h, (int, float)) else 40},
         "fill": fill, "border": {"width": 0, "style": "solid", "color": "#000000", "radius": radius},
         "flow": {"width": dim(w), "height": dim(h)}, "a11y": {"decorative": True}}
    b.update(extra)
    return b


def free_shape(x, y, w, h, fill, shape="rectangle", radius=0, rotation=0, opacity=1):
    """Decoration placed on the stage, under the layout."""
    b = {"id": u("shape"), "type": "shape", "shape": shape, "position": {"x": x, "y": y}, "size": {"width": w, "height": h},
         "fill": fill, "border": {"width": 0, "style": "solid", "color": "#000000", "radius": radius},
         "a11y": {"decorative": True}}
    if rotation:
        b["rotation"] = rotation
    if opacity != 1:
        b["opacity"] = opacity
    return b


def button(fill, color, radius, font, size=17, weight="700"):
    return {"id": u("button"), "type": "button", "name": "Button", "position": {"x": 0, "y": 0},
            "size": {"width": 220, "height": 54}, "label": {"en": "Continue"}, "action": {"type": "nextSlide"},
            "fill": fill, "border": {"width": 0, "style": "solid", "color": "#000000", "radius": radius},
            "style": {"fontFamily": font, "fontSize": size, "fontWeight": weight, "color": color, "textAlign": "center",
                      "verticalAlign": "center", "lineHeight": 1.2, "letterSpacing": 0.3, "textTransform": "none"},
            "flow": {"width": "hug", "height": {"fixed": 54}, "minWidth": 200}}


def root(category, children, pad, gap=0, align=None, justify=None, layout="column", **kw):
    return C(layout, children, name=f"Layout: {category}", gap=gap, pad=pad, align=align, justify=justify,
             size=(1280, 720), **kw)


def slide(name, bg, blocks, kind="content", **extra):
    s = {"id": u(), "name": name, "type": kind, "background": {"color": bg}, "blocks": blocks}
    s.update(extra)
    return s


def quiz_question():
    return {"id": u(), "type": "multiple-choice", "prompt": {"en": "Which option is correct?"}, "points": 10,
            "allowMultiple": False,
            "choices": [{"id": u(), "text": {"en": "The first option"}, "correct": True},
                        {"id": u(), "text": {"en": "The second option"}, "correct": False}],
            "feedback": {"correct": {"en": "Right."}, "incorrect": {"en": "Not quite."}}}


def template(category, name, description, s):
    return {"id": f"layout-{category}", "name": name, "category": category, "description": description, "slide": s}


# ---------------------------------------------------------------------------
# Trail Guide: night-trail ground, serif headlines, a blaze-orange trail.
# ---------------------------------------------------------------------------

TG = {
    "ground": "var(--pd-ground)", "panel": "var(--pd-panel)", "hi": "var(--pd-panel-hi)", "ink": "var(--pd-ink)",
    "mist": "var(--pd-mist)", "blaze": "var(--pd-blaze)", "moss": "var(--pd-moss)", "line": "var(--pd-line)",
    "deep": "var(--pd-deep)", "contour": "var(--pd-contour)",
}


def tg_eyebrow(color=TG["blaze"]):
    return T("Eyebrow", "Section label", 15, "700", color, BODY, 1.3, 3, upper=True)


def tg_layouts():
    c = TG
    out = []
    # Cover: a poster. Ridge lines on the right, words at the bottom left.
    deco = [
        free_shape(640, 250, 720, 520, c["contour"], "triangle"),
        free_shape(860, 330, 560, 420, c["moss"], "triangle", opacity=0.55),
        free_shape(0, 0, 1280, 10, c["blaze"]),
    ]
    out.append(template("cover", "Cover layout", "Course title on a night ridge, at the bottom left.", slide("Cover", c["ground"], deco + [
        root("cover", [
            C("column", [
                tg_eyebrow(),
                T("Title", "Course title", 76, "700", c["ink"], HEADING, 1.02, -1.5),
                S(96, 6, c["blaze"]),
                T("Lead", "One sentence on what the learner will be able to do.", 22, "400", c["mist"], BODY, 1.5),
                button(c["blaze"], c["deep"], 4, BODY),
            ], w=660, h="hug", gap=22),
        ], pad=(72, 80, 72, 80), justify="end"),
    ])))
    # Divider: a blaze panel with the part, the title beside it.
    out.append(template("divider", "Section layout", "A blaze panel with the part number; the section title beside it.", slide("Section", c["ground"], [
        root("divider", [
            C("column", [tg_eyebrow(c["deep"])], w=380, h="fill", pad=56, justify="end", bg=c["blaze"]),
            C("column", [
                T("Title", "Section title", 64, "700", c["ink"], HEADING, 1.05, -1),
                T("Lead", "What this section covers.", 22, "400", c["mist"], BODY, 1.5),
            ], w="fill", h="fill", pad=(72, 96, 72, 72), gap=20, justify="center"),
        ], pad=0, layout="row", align="stretch"),
    ])))
    # Concept: words on the left, a column of trail notes on the right.
    item = C("row", [
        S(5, "fill", c["blaze"]),
        C("column", [
            T("Item 1 title", "Point title", 20, "700", c["ink"], HEADING, 1.25),
            T("Item 1 body", "A sentence or two about the point.", 16, "400", c["mist"], BODY, 1.5),
        ], gap=6, w="fill", h="hug"),
    ], name="Item 1", gap=16, align="stretch", pad=(14, 18, 14, 14), bg=c["panel"], radius=4)
    out.append(template("concept", "Concept layout", "Heading and explanation; points as trail notes on the right.", slide("Concept", c["ground"], [
        root("concept", [
            tg_eyebrow(),
            T("Title", "Concept title", 46, "700", c["ink"], HEADING, 1.08, -0.5),
            C("row", [
                C("column", [
                    T("Lead", "The idea in a sentence or two.", 21, "400", c["ink"], BODY, 1.55),
                    T("Extra", "More about it.", 18, "400", c["mist"], BODY, 1.6),
                ], gap=14, w="fill", h="hug"),
                C("column", [item], gap=12, w=500, h="hug"),
            ], gap=48, align="start", h="fill"),
        ], pad=(56, 72, 48, 72), gap=16),
    ])))
    # Steps: a vertical trail of blazes.
    step = C("row", [
        C("row", [T("Item 1 number", "01", 18, "700", c["deep"], BODY, 1, 0, align="center", w="fill")],
          w=52, h=52, align="center", justify="center", bg=c["blaze"], radius=26),
        C("column", [
            T("Item 1 title", "Step title", 22, "700", c["ink"], HEADING, 1.2),
            T("Item 1 body", "What to do, in a sentence.", 16, "400", c["mist"], BODY, 1.45),
        ], gap=4, w="fill", h="hug"),
    ], name="Item 1", gap=22, align="center")
    out.append(template("steps", "Steps layout", "Numbered blazes down a trail line.", slide("Steps", c["ground"], [
        free_shape(97, 236, 4, 440, c["line"]),
        root("steps", [
            tg_eyebrow(),
            T("Title", "Steps title", 42, "700", c["ink"], HEADING, 1.1, -0.5),
            T("Lead", "Why these steps matter.", 19, "400", c["mist"], BODY, 1.5),
            C("column", [step], gap=20, pad=(14, 0, 0, 0)),
        ], pad=(52, 96, 40, 72), gap=12),
    ])))
    # Checklist: two columns of ticked rows.
    tick = C("row", [
        C("row", [T("Item 1 check", "✓", 18, "700", c["blaze"], BODY, 1, 0, align="center", w="fill")],
          w=32, h=32, align="center", justify="center", radius=4, border=(2, c["blaze"])),
        C("column", [
            T("Item 1 title", "Thing to check", 18, "700", c["ink"], BODY, 1.25),
            T("Item 1 body", "Why it matters.", 14, "400", c["mist"], BODY, 1.4),
        ], gap=2, w="fill", h="hug"),
    ], name="Item 1", gap=14, align="center", pad=(10, 14, 10, 12), bg=c["panel"], radius=4)
    out.append(template("checklist", "Checklist layout", "Ticked rows in two columns.", slide("Checklist", c["ground"], [
        root("checklist", [
            tg_eyebrow(),
            T("Title", "Checklist title", 40, "700", c["ink"], HEADING, 1.1, -0.5),
            T("Lead", "When to use this list.", 18, "400", c["mist"], BODY, 1.5),
            C("grid", [tick], gap=10, columns=2, pad=(8, 0, 0, 0)),
        ], pad=(44, 72, 36, 72), gap=10),
    ])))
    # Quiz: a header band; the player draws the question under it.
    out.append(template("quiz", "Knowledge check layout", "A band with the check's title; the question is drawn below.", slide("Knowledge check", c["ground"], [
        root("quiz", [
            C("row", [
                S(8, "fill", c["blaze"]),
                C("column", [
                    tg_eyebrow(),
                    T("Title", "Knowledge check", 40, "700", c["ink"], HEADING, 1.1),
                    T("Lead", "Pick the best answer.", 18, "400", c["mist"], BODY, 1.5),
                ], gap=8, w="fill", h="hug"),
            ], gap=24, align="stretch", pad=(28, 32, 28, 28), bg=c["panel"], radius=4),
        ], pad=(56, 72, 56, 72), gap=0, justify="center"),
    ], kind="quiz", question=quiz_question())))
    # Summary: takeaways as numbered cards.
    card = C("column", [
        T("Item 1 number", "01", 34, "700", c["blaze"], HEADING, 1, 0),
        T("Item 1 title", "Takeaway", 19, "700", c["ink"], HEADING, 1.25),
        T("Item 1 body", "What to remember.", 15, "400", c["mist"], BODY, 1.45),
    ], name="Item 1", gap=8, pad=(20, 20, 22, 20), bg=c["panel"], radius=4, w="fill", h="fill",
        border=(0, "#000000"))
    out.append(template("summary", "Summary layout", "The headline and numbered takeaways.", slide("Summary", c["ground"], [
        free_shape(0, 710, 1280, 10, c["blaze"]),
        root("summary", [
            tg_eyebrow(),
            T("Title", "Summary title", 48, "700", c["ink"], HEADING, 1.05, -0.5),
            T("Lead", "The one thing to take away.", 20, "400", c["mist"], BODY, 1.5),
            C("row", [card], gap=14, align="stretch", pad=(10, 0, 0, 0)),
            T("Footer", "A closing line.", 15, "400", c["mist"], BODY, 1.4),
            button(c["blaze"], c["deep"], 4, BODY),
        ], pad=(48, 72, 40, 72), gap=12),
    ])))
    return clean(out)


TG_COLORWAYS = {
    "night": ("Night Trail", {"ground": "#0F1F1A", "panel": "#17302A", "panel-hi": "#21423A", "ink": "#EEF3EE",
                              "mist": "#A9C2B5", "blaze": "#F2A541", "moss": "#3F7A5C", "line": "#2C4A41",
                              "deep": "#0A1612", "contour": "#1A3830"}),
    "canyon": ("Canyon Dusk", {"ground": "#241812", "panel": "#33231A", "panel-hi": "#463024", "ink": "#F6EEE6",
                               "mist": "#D2B9A6", "blaze": "#F47C48", "moss": "#8C5A3C", "line": "#4A3326",
                               "deep": "#170F0B", "contour": "#2E1F17"}),
    "alpine": ("Alpine Dawn", {"ground": "#111B2B", "panel": "#1A2840", "panel-hi": "#243656", "ink": "#EEF3FA",
                               "mist": "#A8B8D0", "blaze": "#7FD1F0", "moss": "#3D6A9E", "line": "#2B3D5C",
                               "deep": "#0A111D", "contour": "#18263C"}),
}


def with_roles(p):
    """A colourway's palette, plus the fixed colours it moves."""
    out = dict(p)
    out.update({"background": p["ground"], "surface": p["panel"], "accent": p["blaze"], "primary": p["moss"],
                "text": p["ink"], "text-light": p["mist"]})
    return out


def trail_guide():
    night = TG_COLORWAYS["night"][1]
    theme = {
        "id": "trail-guide", "name": "Trail Guide",
        "colors": {"primary": night["moss"], "secondary": night["mist"], "accent": night["blaze"],
                   "background": night["ground"], "surface": night["panel"], "text": night["ink"],
                   "textLight": night["mist"], "success": "#6BCB77", "error": "#E5604D", "warning": "#F2C14E",
                   "palette": with_roles(night)},
        "fonts": {"heading": "Georgia", "body": "Trebuchet MS"},
        "textStyles": [
            {"id": u(), "name": "Display", "fontFamily": "Georgia", "fontSize": 76, "fontWeight": "700", "lineHeight": 1.02, "letterSpacing": -1.5, "color": "var(--pd-ink)"},
            {"id": u(), "name": "Heading", "fontFamily": "Georgia", "fontSize": 46, "fontWeight": "700", "lineHeight": 1.08, "letterSpacing": -0.5, "color": "var(--pd-ink)"},
            {"id": u(), "name": "Card title", "fontFamily": "Georgia", "fontSize": 20, "fontWeight": "700", "lineHeight": 1.25, "letterSpacing": 0, "color": "var(--pd-ink)"},
            {"id": u(), "name": "Body", "fontFamily": "Trebuchet MS", "fontSize": 18, "fontWeight": "400", "lineHeight": 1.55, "letterSpacing": 0, "color": "var(--pd-mist)"},
            {"id": u(), "name": "Label", "fontFamily": "Trebuchet MS", "fontSize": 14, "fontWeight": "700", "lineHeight": 1.3, "letterSpacing": 3, "color": "var(--pd-blaze)"},
        ],
        "buttonStyles": [
            {"id": u(), "name": "Primary", "fill": "var(--pd-blaze)", "color": "var(--pd-deep)", "fontFamily": "Trebuchet MS", "fontSize": 17, "fontWeight": "700", "cornerRadius": 4},
            {"id": u(), "name": "Secondary", "fill": "var(--pd-panel)", "color": "var(--pd-ink)", "fontFamily": "Trebuchet MS", "fontSize": 17, "fontWeight": "700", "cornerRadius": 4},
        ],
        "questionChrome": {"optionRadius": 4, "optionBorderColor": "var(--pd-line)",
                           "optionSelectedFill": {"kind": "solid", "color": "var(--pd-panel-hi)"},
                           "headerFill": {"kind": "solid", "color": "var(--pd-blaze)"}, "headerHeight": 6,
                           "submitLabel": "Check my answer"},
        "player": {
            "preset": "classic",
            "regions": {
                "top": {"widgets": [{"type": "logo"}, {"type": "title", "subtitle": True}, {"type": "spacer"},
                                    {"type": "progress", "style": "steps", "label": False}, {"type": "slide-counter"},
                                    {"type": "panel-toggle", "target": "right"}, {"type": "exit"}]},
                "bottom": {"widgets": [{"type": "back"}, {"type": "play-pause"}, {"type": "seekbar"}, {"type": "cc"},
                                       {"type": "volume"}, {"type": "narration-prompt"}, {"type": "next"}]},
                "left": {"widgets": []},
                "right": {"widgets": [{"type": "menu"}, {"type": "glossary"}, {"type": "resources"}, {"type": "transcript"}],
                          "collapsible": True, "open": False, "width": 340},
            },
            "look": {"background": "var(--pd-deep)", "surface": "var(--pd-panel)", "text": "var(--pd-ink)",
                     "muted": "var(--pd-mist)", "line": "var(--pd-line)", "primary": "var(--pd-blaze)",
                     "onPrimary": "var(--pd-deep)", "soft": "var(--pd-panel-hi)", "radius": 4,
                     "font": "'Trebuchet MS', system-ui, sans-serif", "headingFont": "Georgia, serif",
                     "density": "compact", "scheme": "dark"},
            "phone": {"panels": "sheet", "bottomBar": True},
        },
    }
    return {
        "scormcraftThemePack": 1, "id": "trail-guide", "name": "Trail Guide", "version": "1.0.0",
        "description": "Night-trail ground, Georgia headlines and a blaze-orange trail. Every slide type has a layout, "
                       "so applying it lays out the whole course. Fonts are Georgia and Trebuchet MS, on every computer.",
        "theme": theme,
        "colorways": [{"id": k, "name": n, "palette": with_roles(p)} for k, (n, p) in TG_COLORWAYS.items()],
        "fonts": [],
        "templates": tg_layouts(),
    }


# ---------------------------------------------------------------------------
# Soft Modern: light ground, centred, rounded white cards and pills.
# ---------------------------------------------------------------------------

SM = {"ground": "var(--pd-ground)", "ink": "var(--pd-ink)", "body": "var(--pd-body)", "label": "var(--pd-label)",
      "white": "var(--pd-white)", "tint": "var(--pd-tint)", "main": "var(--pd-main)", "deep": "var(--pd-deep)",
      "line": "var(--pd-line)", "surface": "var(--pd-surface)"}
SHADOW = (10, 30, "rgba(28,27,41,0.08)")


def sm_pill(align="center"):
    return C("row", [T("Eyebrow", "Section label", 14, "700", SM["deep"], BODY, 1.3, 0.3, w="hug")],
             w="hug", h="hug", pad=(8, 18, 8, 18), bg=SM["tint"], radius=500)


def sm_layouts():
    c = SM
    out = []
    blobs = [
        free_shape(-140, -160, 460, 460, c["tint"], "circle"),
        free_shape(1010, 470, 380, 380, c["main"], "circle", opacity=0.35),
    ]
    out.append(template("cover", "Cover layout", "Centred title on soft blobs, with a pill and a pill button.", slide("Cover", c["ground"], blobs + [
        root("cover", [
            sm_pill(),
            T("Title", "Course title", 68, "800", c["ink"], HEADING, 1.04, -2, align="center", w=980),
            T("Lead", "One sentence on what the learner will be able to do.", 22, "400", c["body"], BODY, 1.55,
              align="center", w=760),
            button(c["deep"], c["white"], 500, BODY),
        ], pad=(64, 120, 64, 120), gap=24, align="center", justify="center"),
    ])))
    out.append(template("divider", "Section layout", "A white card in the middle of the page.", slide("Section", c["tint"], [
        root("divider", [
            C("column", [
                sm_pill(),
                T("Title", "Section title", 56, "800", c["ink"], HEADING, 1.06, -1.5, align="center"),
                T("Lead", "What this section covers.", 21, "400", c["body"], BODY, 1.55, align="center"),
            ], w=880, h="hug", gap=20, align="center", pad=(56, 64, 56, 64), bg=c["surface"], radius=32, shadow=SHADOW),
        ], pad=64, align="center", justify="center"),
    ])))
    card = C("column", [
        T("Item 1 title", "Point title", 20, "800", c["ink"], HEADING, 1.25, -0.2),
        T("Item 1 body", "A sentence or two about the point.", 16, "400", c["body"], BODY, 1.55),
    ], name="Item 1", gap=6, pad=22, bg=c["surface"], radius=20, shadow=SHADOW, w="fill", h="fill")
    out.append(template("concept", "Concept layout", "The idea on the left, points as cards in a grid.", slide("Concept", c["ground"], [
        root("concept", [
            C("column", [
                sm_pill(),
                T("Title", "Concept title", 46, "800", c["ink"], HEADING, 1.08, -1.2),
                T("Lead", "The idea in a sentence or two.", 20, "400", c["body"], BODY, 1.6),
                T("Extra", "More about it.", 17, "400", c["label"], BODY, 1.6),
            ], gap=16, w=440, h="hug"),
            C("grid", [card], gap=16, columns=2, w="fill", h="hug"),
        ], pad=(64, 64, 64, 64), gap=48, layout="row", align="center"),
    ])))
    step = C("column", [
        C("row", [T("Item 1 number", "1", 20, "800", c["deep"], BODY, 1, 0, align="center", w="fill")],
          w=48, h=48, align="center", justify="center", bg=c["tint"], radius=24),
        T("Item 1 title", "Step title", 20, "800", c["ink"], HEADING, 1.25, -0.2),
        T("Item 1 body", "What to do, in a sentence.", 15, "400", c["body"], BODY, 1.55),
    ], name="Item 1", gap=12, pad=24, bg=c["surface"], radius=24, shadow=SHADOW, w="fill", h="fill")
    out.append(template("steps", "Steps layout", "Numbered cards side by side.", slide("Steps", c["ground"], [
        root("steps", [
            sm_pill(),
            T("Title", "Steps title", 44, "800", c["ink"], HEADING, 1.1, -1.2, align="center"),
            T("Lead", "Why these steps matter.", 19, "400", c["body"], BODY, 1.55, align="center", w=860),
            C("row", [step], gap=18, align="stretch", pad=(12, 0, 0, 0)),
        ], pad=(52, 64, 52, 64), gap=14, align="center"),
    ])))
    row = C("row", [
        C("row", [T("Item 1 check", "✓", 16, "800", c["white"], BODY, 1, 0, align="center", w="fill")],
          w=30, h=30, align="center", justify="center", bg=c["deep"], radius=15),
        C("column", [
            T("Item 1 title", "Thing to check", 17, "800", c["ink"], BODY, 1.25),
            T("Item 1 body", "Why it matters.", 14, "400", c["body"], BODY, 1.4),
        ], gap=2, w="fill", h="hug"),
    ], name="Item 1", gap=14, align="center", pad=(12, 18, 12, 14), bg=c["surface"], radius=500, border=(1, c["line"]))
    out.append(template("checklist", "Checklist layout", "Pill rows with round ticks, in two columns.", slide("Checklist", c["ground"], [
        free_shape(0, 0, 1280, 200, c["tint"]),
        root("checklist", [
            C("row", [
                C("column", [
                    T("Title", "Checklist title", 40, "800", c["ink"], HEADING, 1.1, -1),
                    T("Lead", "When to use this list.", 17, "400", c["body"], BODY, 1.5),
                ], gap=6, w="fill", h="hug"),
                sm_pill(),
            ], gap=24, align="center"),
            C("grid", [row], gap=10, columns=2, pad=(18, 0, 0, 0)),
        ], pad=(40, 64, 36, 64), gap=8),
    ])))
    out.append(template("quiz", "Knowledge check layout", "A centred card title; the question is drawn below.", slide("Knowledge check", c["ground"], [
        root("quiz", [
            C("column", [
                sm_pill(),
                T("Title", "Knowledge check", 38, "800", c["ink"], HEADING, 1.1, -1, align="center"),
                T("Lead", "Pick the best answer.", 18, "400", c["body"], BODY, 1.5, align="center"),
            ], w=900, h="hug", gap=12, align="center", pad=(32, 48, 32, 48), bg=c["surface"], radius=28, shadow=SHADOW),
        ], pad=48, align="center", justify="center"),
    ], kind="quiz", question=quiz_question())))
    take = C("row", [
        C("row", [T("Item 1 number", "1", 18, "800", c["white"], BODY, 1, 0, align="center", w="fill")],
          w=40, h=40, align="center", justify="center", bg=c["deep"], radius=20),
        C("column", [
            T("Item 1 title", "Takeaway", 18, "800", c["ink"], HEADING, 1.25),
            T("Item 1 body", "What to remember.", 15, "400", c["body"], BODY, 1.5),
        ], gap=4, w="fill", h="hug"),
    ], name="Item 1", gap=16, align="start", pad=18, bg=c["surface"], radius=20, shadow=SHADOW, w="fill", h="fill")
    out.append(template("summary", "Summary layout", "A tinted card of numbered takeaways.", slide("Summary", c["ground"], [
        root("summary", [
            sm_pill(),
            T("Title", "Summary title", 48, "800", c["ink"], HEADING, 1.06, -1.4, align="center"),
            T("Lead", "The one thing to take away.", 19, "400", c["body"], BODY, 1.55, align="center", w=880),
            C("grid", [take], gap=14, columns=2, pad=20, bg=c["tint"], radius=28),
            T("Footer", "A closing line.", 15, "600", c["label"], BODY, 1.4, align="center"),
            button(c["deep"], c["white"], 500, BODY),
        ], pad=(44, 96, 40, 96), gap=12, align="center"),
    ])))
    return clean(out)


# ---------------------------------------------------------------------------
# Starter: the pack in docs/themes/starter, to copy and make your own. Plain on
# purpose: system fonts, two colourways, one layout per category.
# ---------------------------------------------------------------------------

ST = {"ground": "var(--pd-ground)", "card": "var(--pd-card)", "ink": "var(--pd-ink)", "muted": "var(--pd-muted)",
      "accent": "var(--pd-accent)", "on-accent": "var(--pd-on-accent)", "line": "var(--pd-line)"}

ST_COLORWAYS = {
    "light": ("Light", {"ground": "#F7F7F5", "card": "#FFFFFF", "ink": "#1D1D1F", "muted": "#55555C",
                        "accent": "#2F5BD3", "on-accent": "#FFFFFF", "line": "#DADADF"}),
    "dark": ("Dark", {"ground": "#16171B", "card": "#22242A", "ink": "#F2F2F4", "muted": "#B4B5BD",
                      "accent": "#8FB0FF", "on-accent": "#101114", "line": "#383A42"}),
}


def st_roles(p):
    """A colourway's palette, plus the fixed colours it moves."""
    out = dict(p)
    out.update({"background": p["ground"], "surface": p["card"], "accent": p["accent"], "primary": p["accent"],
                "text": p["ink"], "text-light": p["muted"]})
    return out


def st_eyebrow(align="left"):
    return T("Eyebrow", "Section label", 14, "700", ST["accent"], BODY, 1.3, 2, upper=True, align=align)


def st_item(title, body, number=None, check=False):
    """`Item 1`: the part a layout repeats for each point, step or takeaway."""
    c = ST
    lead = []
    if number:
        lead = [C("row", [T("Item 1 number", number, 16, "700", c["on-accent"], BODY, 1, 0, align="center", w="fill")],
                  w=40, h=40, align="center", justify="center", bg=c["accent"], radius=20)]
    if check:
        lead = [C("row", [T("Item 1 check", "✓", 16, "700", c["accent"], BODY, 1, 0, align="center", w="fill")],
                  w=28, h=28, align="center", justify="center", radius=6, border=(2, c["accent"]))]
    return C("row", lead + [
        C("column", [
            T("Item 1 title", title, 19, "700", c["ink"], HEADING, 1.25),
            T("Item 1 body", body, 15, "400", c["muted"], BODY, 1.45),
        ], gap=4, w="fill", h="hug"),
    ], name="Item 1", gap=16, align="center", pad=(14, 18, 14, 16), bg=c["card"], radius=8, border=(1, c["line"]))


def st_layouts():
    c = ST
    out = []
    out.append(template("cover", "Cover layout", "Course title and lead, centred.", slide("Cover", c["ground"], [
        root("cover", [
            st_eyebrow("center"),
            T("Title", "Course title", 68, "700", c["ink"], HEADING, 1.05, -1, align="center"),
            T("Lead", "One sentence on what the learner will be able to do.", 22, "400", c["muted"], BODY, 1.5,
              align="center", w=760),
            button(c["accent"], c["on-accent"], 8, BODY),
        ], pad=(72, 96, 72, 96), gap=20, align="center", justify="center"),
    ])))
    out.append(template("divider", "Section layout", "The section title on an accent rule.", slide("Section", c["ground"], [
        root("divider", [
            st_eyebrow(),
            S(80, 6, c["accent"], radius=3),
            T("Title", "Section title", 56, "700", c["ink"], HEADING, 1.08, -0.5),
            T("Lead", "What this section covers.", 21, "400", c["muted"], BODY, 1.5, w=760),
        ], pad=(72, 96, 72, 96), gap=18, justify="center"),
    ])))
    out.append(template("concept", "Concept layout", "Heading and explanation; points as cards on the right.", slide("Concept", c["ground"], [
        root("concept", [
            st_eyebrow(),
            T("Title", "Concept title", 44, "700", c["ink"], HEADING, 1.1, -0.5),
            C("row", [
                C("column", [
                    T("Lead", "The idea in a sentence or two.", 20, "400", c["ink"], BODY, 1.55),
                    T("Extra", "More about it.", 17, "400", c["muted"], BODY, 1.6),
                ], gap=14, w="fill", h="hug"),
                C("column", [st_item("Point title", "A sentence or two about the point.")], gap=12, w=480, h="hug"),
            ], gap=48, align="start", h="fill"),
        ], pad=(56, 72, 48, 72), gap=16),
    ])))
    out.append(template("steps", "Steps layout", "Numbered steps, one under another.", slide("Steps", c["ground"], [
        root("steps", [
            st_eyebrow(),
            T("Title", "Steps title", 42, "700", c["ink"], HEADING, 1.1, -0.5),
            T("Lead", "Why these steps matter.", 18, "400", c["muted"], BODY, 1.5),
            C("column", [st_item("Step title", "What to do, in a sentence.", number="1")], gap=12, pad=(8, 0, 0, 0)),
        ], pad=(52, 72, 40, 72), gap=12),
    ])))
    out.append(template("checklist", "Checklist layout", "Ticked rows in two columns.", slide("Checklist", c["ground"], [
        root("checklist", [
            st_eyebrow(),
            T("Title", "Checklist title", 40, "700", c["ink"], HEADING, 1.1, -0.5),
            T("Lead", "When to use this list.", 18, "400", c["muted"], BODY, 1.5),
            C("grid", [st_item("Thing to check", "Why it matters.", check=True)], gap=10, columns=2, pad=(8, 0, 0, 0)),
        ], pad=(44, 72, 36, 72), gap=10),
    ])))
    out.append(template("quiz", "Knowledge check layout", "A card with the check's title; the question is drawn below.", slide("Knowledge check", c["ground"], [
        root("quiz", [
            C("column", [
                st_eyebrow(),
                T("Title", "Knowledge check", 38, "700", c["ink"], HEADING, 1.1),
                T("Lead", "Pick the best answer.", 18, "400", c["muted"], BODY, 1.5),
            ], gap=8, pad=(28, 32, 28, 32), bg=c["card"], radius=8, border=(1, c["line"])),
        ], pad=(56, 72, 56, 72), justify="center"),
    ], kind="quiz", question=quiz_question())))
    out.append(template("summary", "Summary layout", "The headline and the takeaways.", slide("Summary", c["ground"], [
        root("summary", [
            st_eyebrow(),
            T("Title", "Summary title", 46, "700", c["ink"], HEADING, 1.08, -0.5),
            T("Lead", "The one thing to take away.", 20, "400", c["muted"], BODY, 1.5),
            C("column", [st_item("Takeaway", "What to remember.", number="1")], gap=10, pad=(8, 0, 0, 0)),
            button(c["accent"], c["on-accent"], 8, BODY),
        ], pad=(48, 72, 40, 72), gap=12),
    ])))
    return clean(out)


def starter():
    light = ST_COLORWAYS["light"][1]
    theme = {
        "id": "starter", "name": "Starter",
        "colors": {"primary": light["accent"], "secondary": light["muted"], "accent": light["accent"],
                   "background": light["ground"], "surface": light["card"], "text": light["ink"],
                   "textLight": light["muted"], "success": "#2E8B57", "error": "#C8372D", "warning": "#B7791F",
                   "palette": st_roles(light)},
        "fonts": {"heading": "Georgia", "body": "Arial"},
        "textStyles": [
            {"id": u(), "name": "Display", "fontFamily": "Georgia", "fontSize": 68, "fontWeight": "700", "lineHeight": 1.05, "letterSpacing": -1, "color": "var(--pd-ink)"},
            {"id": u(), "name": "Heading", "fontFamily": "Georgia", "fontSize": 44, "fontWeight": "700", "lineHeight": 1.1, "letterSpacing": -0.5, "color": "var(--pd-ink)"},
            {"id": u(), "name": "Card title", "fontFamily": "Georgia", "fontSize": 19, "fontWeight": "700", "lineHeight": 1.25, "letterSpacing": 0, "color": "var(--pd-ink)"},
            {"id": u(), "name": "Body", "fontFamily": "Arial", "fontSize": 18, "fontWeight": "400", "lineHeight": 1.55, "letterSpacing": 0, "color": "var(--pd-muted)"},
            {"id": u(), "name": "Label", "fontFamily": "Arial", "fontSize": 14, "fontWeight": "700", "lineHeight": 1.3, "letterSpacing": 2, "color": "var(--pd-accent)"},
        ],
        "buttonStyles": [
            {"id": u(), "name": "Primary", "fill": "var(--pd-accent)", "color": "var(--pd-on-accent)", "fontFamily": "Arial", "fontSize": 17, "fontWeight": "700", "cornerRadius": 8},
        ],
    }
    return {
        "$schema": "https://tryscormcraft.com/schemas/theme-pack/1.json",
        "scormcraftThemePack": 1, "id": "starter", "name": "Starter", "version": "1.0.1",
        "description": "A plain pack to copy and make your own: Georgia and Arial, a light and a dark colourway, "
                       "and a layout for every slide type.",
        "theme": theme,
        "colorways": [{"id": k, "name": n, "palette": st_roles(p)} for k, (n, p) in ST_COLORWAYS.items()],
        "fonts": [],
        "templates": st_layouts(),
    }


def clean(v):
    """Drops helper keys left as None."""
    if isinstance(v, dict):
        return {k: clean(x) for k, x in v.items() if x is not None}
    if isinstance(v, list):
        return [clean(x) for x in v]
    return v


def write(path, pack):
    path.write_text(json.dumps(pack, indent=2, ensure_ascii=False) + "\n")


def main():
    global _n
    _n = 0
    (PACKS / "trail-guide").mkdir(exist_ok=True)
    write(PACKS / "trail-guide" / "theme.json", trail_guide())

    _n = 10_000
    sm_path = PACKS / "soft-modern" / "theme.json"
    sm = json.loads(sm_path.read_text())
    sm["templates"] = [t for t in sm["templates"] if not t["id"].startswith("layout-")] + sm_layouts()
    sm["version"] = "1.2.0"
    write(sm_path, sm)

    _n = 20_000
    starter_dir = Path(__file__).resolve().parents[3] / "docs" / "themes" / "starter"
    starter_dir.mkdir(exist_ok=True)
    write(starter_dir / "theme.json", starter())


if __name__ == "__main__":
    main()
