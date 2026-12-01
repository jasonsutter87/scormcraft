use super::color::{hex, mix};
use super::store::*;
use super::*;

fn file(tokens: serde_json::Value) -> String {
    serde_json::json!({ "format": "scormskin", "version": 1, "name": "Mine", "layout": "floating", "tokens": tokens }).to_string()
}

#[test]
fn default_is_classic_with_the_ribbon() {
    let s = Skins::default();
    assert_eq!(s.active.id, DEFAULT_ID);
    assert_eq!(s.active.name, "Classic");
    assert_eq!(s.active.layout, Layout::Ribbon);
    assert_eq!(builtins()[0].id, "classic");
    assert!(!s.active.dark);
    // Nothing stored, or something unreadable: Classic.
    assert_eq!(decode_active(None).id, "classic");
    assert_eq!(decode_active(Some("not json")).id, "classic");
    assert_eq!(decode_active(Some(r#"{"id":"x","file":"{}"}"#)).id, "classic");
}

#[test]
fn five_builtins_with_the_promised_layouts() {
    let b = builtins();
    let ids: Vec<_> = b.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids, ["classic", "workshop", "night-gum", "studio", "high-contrast"]);
    assert_eq!(b[0].layout, Layout::Ribbon);
    assert_eq!(b[1].layout, Layout::Floating);
    assert!(b[2].dark && !b[0].dark && !b[1].dark && !b[3].dark && !b[4].dark);
    assert_eq!(b[0].radius, 3);
    assert_eq!(b[1].radius, 10);
}

#[test]
fn builtins_read_well_in_every_skin() {
    for s in builtins() {
        let c = |a: &str, b: &str| contrast(parse_color(s.color(a)).unwrap(), parse_color(s.color(b)).unwrap());
        let min = if s.id == "high-contrast" { 7.0 } else { 4.5 };
        for (fg, bg) in [("ink", "bg"), ("ink", "surface"), ("muted", "bg"), ("muted", "surface"), ("faint", "bg"), ("faint", "surface"), ("accent-ink", "accent"), ("good", "surface"), ("bad", "surface"), ("warn", "surface"), ("bad", "bg"), ("warn", "bg")] {
            assert!(c(fg, bg) >= min, "{}: {fg} on {bg} is {:.2}", s.id, c(fg, bg));
        }
        assert!(s.contrast_notes().is_empty(), "{}: {:?}", s.id, s.contrast_notes());
        // The derived text accent reads on everything it sits on.
        let css = s.css();
        let get = |k: &str| {
            let at = css.find(&format!("--{k}:")).unwrap() + k.len() + 3;
            parse_color(&css[at..css[at..].find(';').unwrap() + at]).unwrap()
        };
        for bg in ["bg", "surface", "accent-soft", "accent-soft-strong"] {
            assert!(contrast(get("accent-text"), get(bg)) >= 4.5, "{}: accent text on {bg}", s.id);
        }
        for (on, c) in [("on-good", "good"), ("on-bad", "bad"), ("on-accent", "accent")] {
            assert!(contrast(get(on), get(c)) >= 4.5, "{}: {on}", s.id);
        }
        // Tints under error and warning text.
        assert!(contrast(get("bad"), get("bad-soft")) >= 4.5, "{}: error on its tint", s.id);
        assert!(contrast(get("warn"), get("warn-soft")) >= 4.5, "{}: warning on its tint", s.id);
    }
}

#[test]
fn tokens_become_css_variables() {
    let css = classic().css();
    for var in ["bg", "surface", "ink", "muted", "faint", "line", "line-soft", "hover", "press", "accent", "accent-hover", "accent-soft", "accent-soft-strong", "accent-ring", "accent-wash", "accent-text", "on-accent", "good", "bad", "warn", "r-sm", "r", "r-lg", "r-xl", "shadow-sm", "shadow", "shadow-lg", "font", "scrim"] {
        assert!(css.contains(&format!("--{var}:")), "missing --{var}");
    }
    assert!(css.starts_with(":root{") && css.ends_with("color-scheme:light;}"));
    assert!(css.contains("--accent:#1a68d3;") && css.contains("--r:3px;"));
    let night = builtins().remove(2).css();
    assert!(night.contains("--bg:#0b2a24;") && night.ends_with("color-scheme:dark;}"));
    assert!(builtins().remove(4).css().contains("--focus-w:3px"));
    assert!(css.contains("--focus-w:2px"));
}

#[test]
fn the_stylesheet_starts_with_classic() {
    let studio = include_str!("../studio.css");
    assert!(studio.contains(&classic().css()), "studio.css's default :root must be Classic's (regenerate it from skin::classic().css())");
}

#[test]
fn the_preload_script_is_in_the_page() {
    let page = include_str!("../../index.html");
    assert!(page.contains(PRELOAD_JS), "index.html must carry store::PRELOAD_JS");
}

#[test]
fn a_good_file_round_trips() {
    for s in builtins() {
        let p = parse(&s.to_file()).unwrap();
        assert!(p.notes.is_empty(), "{:?}", p.notes);
        assert_eq!(p.skin.colors, s.colors);
        assert_eq!((p.skin.radius, &p.skin.font, p.skin.layout, p.skin.dark), (s.radius, &s.font, s.layout, s.dark));
        assert_eq!(p.skin.name, s.name);
    }
}

#[test]
fn colours_must_be_plain() {
    for good in ["#abc", "#AABBCC", "rgb(1, 2, 3)", "rgba(10,20,30,.5)", "rgba(10,20,30,0.5)", " #123456 "] {
        assert!(parse_color(good).is_some(), "{good}");
    }
    for bad in ["red", "url(http://x/y.png)", "#12", "#12345", "#gggggg", "rgb(1,2)", "rgb(1,2,300)", "rgb(1,2,3,4)", "rgba(1,2,3,2)", "rgb(1,2,calc(3))", "var(--bad)", "expression(alert(1))", "#fff; background: url(x)", "rgb(-1,2,3)", ""] {
        assert!(parse_color(bad).is_none(), "{bad}");
    }
}

#[test]
fn hostile_values_fall_back_per_token() {
    let p = parse(&file(serde_json::json!({
        "bg": "url(https://evil.example/x.png)",
        "ink": "expression(alert(1))",
        "accent": "#ff0066",
        "surface": "red; } body { display:none",
        "muted": 5,
        "radius": "999px",
        "font": "Arial; } @import url(//evil.example/a.css); a {",
    })))
    .unwrap();
    let base = classic();
    assert_eq!(p.skin.color("bg"), base.color("bg"));
    assert_eq!(p.skin.color("ink"), base.color("ink"));
    assert_eq!(p.skin.color("surface"), base.color("surface"));
    assert_eq!(p.skin.color("muted"), base.color("muted"));
    assert_eq!(p.skin.color("accent"), "#ff0066");
    assert_eq!(p.skin.radius, base.radius);
    assert_eq!(p.skin.font, base.font);
    assert_eq!(p.notes.len(), 6, "{:?}", p.notes);
    let css = p.skin.css();
    for bad in ["url(", "evil", "@import", "expression", "display:none", "calc("] {
        assert!(!css.contains(bad), "{bad} reached the stylesheet");
    }
}

#[test]
fn lengths_are_pixels_and_capped() {
    assert_eq!(parse_px("4px"), Some(4));
    assert_eq!(parse_px(" 12 px"), Some(12));
    assert_eq!(parse_px("8"), Some(8));
    for bad in ["4em", "-3px", "1e3px", "4.5px", "calc(4px)", "", "px", "1000px", "4px;"] {
        assert_eq!(parse_px(bad), None, "{bad}");
    }
    let big = parse(&file(serde_json::json!({ "radius": "25px" }))).unwrap();
    assert_eq!(big.skin.radius, classic().radius);
    let ok = parse(&file(serde_json::json!({ "radius": "24px" }))).unwrap();
    assert_eq!(ok.skin.radius, 24);
}

#[test]
fn fonts_are_a_plain_list() {
    assert_eq!(clean_font("Inter, sans-serif").unwrap(), "Inter, sans-serif");
    assert_eq!(clean_font("'Segoe UI', \"Helvetica Neue\", system-ui").unwrap(), "\"Segoe UI\", \"Helvetica Neue\", system-ui");
    assert_eq!(clean_font(SYSTEM_FONT).unwrap(), SYSTEM_FONT);
    for f in FONTS {
        assert_eq!(clean_font(f.1).unwrap(), f.1);
    }
    for bad in ["", "url(https://x/f.woff)", "Arial; color: red", "Arial } a {", "a\\62", "Arial, /* x */ serif", "@import", "x:y", "inherit", "a,b,c,d,e,f,g,h,i", &"a".repeat(300), "Ari<script>", "Arial,,serif"] {
        assert!(clean_font(bad).is_none(), "{bad}");
    }
}

#[test]
fn bad_files_are_refused() {
    assert!(parse("").is_err());
    assert!(parse("[1,2]").is_err());
    assert!(parse("{\"format\":\"other\"}").is_err());
    assert!(parse("{\"format\":\"scormskin\",\"version\":99}").is_err());
    assert!(parse("{\"format\":\"scormskin\"}").is_err());
    // Oversized: refused unread.
    let huge = serde_json::json!({ "format": "scormskin", "version": 1, "name": "x", "pad": "a".repeat(MAX_FILE) }).to_string();
    assert!(parse(&huge).unwrap_err().contains("too big"));
}

#[test]
fn names_and_layouts_are_cleaned() {
    let p = parse(&serde_json::json!({ "format": "scormskin", "version": 1, "name": format!("<b>{}</b>\n", "n".repeat(100)), "blurb": "x".repeat(500), "layout": "diagonal", "dark": true, "tokens": {} }).to_string()).unwrap();
    assert_eq!(p.skin.name.chars().count(), 40);
    assert!(!p.skin.name.contains('<'));
    assert_eq!(p.skin.blurb.chars().count(), 160);
    assert_eq!(p.skin.layout, Layout::Ribbon);
    // "dark" is worked out from the background, not believed.
    assert!(!p.skin.dark);
    assert!(p.notes.iter().any(|n| n.contains("layout")));
    let nameless = parse(&serde_json::json!({ "format": "scormskin", "version": 1, "name": "  ", "tokens": {} }).to_string()).unwrap();
    assert_eq!(nameless.skin.name, "Imported skin");
}

#[test]
fn unknown_keys_are_ignored() {
    let p = parse(&serde_json::json!({ "format": "scormskin", "version": 1, "name": "N", "layout": "ribbon", "script": "alert(1)", "tokens": { "accent": "#112233", "background-image": "url(x)", "behavior": "x" } }).to_string()).unwrap();
    assert_eq!(p.skin.color("accent"), "#112233");
    let out = p.skin.to_file();
    assert!(!out.contains("script") && !out.contains("background-image") && !out.contains("url("));
}

#[test]
fn user_ids_are_safe_and_unique() {
    assert_eq!(user_id("My Skin!"), "user-my-skin");
    assert_eq!(user_id("???"), "user-skin");
    assert!(user_id(&"a".repeat(100)).len() <= 37);
    let mut list = Vec::new();
    let mut a = classic();
    a.name = "Classic".into();
    a.id = "classic".into();
    add_unique(&mut list, a);
    assert_ne!(list[0].id, "classic", "a built-in's id is never reused");
    let mut b = classic();
    b.name = "Other".into();
    b.id = list[0].id.clone();
    add_unique(&mut list, b);
    assert_eq!(list.len(), 2);
    assert_ne!(list[0].id, list[1].id);
}

#[test]
fn the_choice_is_kept() {
    // The active skin: a built-in, an edited one, your own.
    for s in builtins() {
        let back = decode_active(Some(&encode_active(&s)));
        assert_eq!(back, s);
    }
    let mut custom = classic();
    custom.id = "custom".into();
    custom.name = "Classic (edited)".into();
    custom.set_color("accent", "#c0392b");
    custom.layout = Layout::Floating;
    let back = decode_active(Some(&encode_active(&custom)));
    assert_eq!(back.id, "custom");
    assert_eq!(back.color("accent"), "#c0392b");
    assert_eq!(back.layout, Layout::Floating);
    // A stored id that isn't an id is dropped.
    let weird = serde_json::json!({ "id": "../../x\"", "file": classic().to_file() }).to_string();
    assert_eq!(decode_active(Some(&weird)).id, "user-classic");
    // Your own skins, with one unreadable.
    let mut mine = Vec::new();
    for n in ["One", "Two"] {
        let mut s = classic();
        s.name = n.into();
        s.id = user_id(n);
        add_unique(&mut mine, s);
    }
    let raw = encode_mine(&mine);
    assert_eq!(decode_mine(Some(&raw)), mine);
    assert_eq!(decode_mine(Some("[\"junk\",\"{}\"]")), Vec::new());
    assert_eq!(decode_mine(Some("nope")), Vec::new());
    assert_eq!(decode_mine(None), Vec::new());
}

#[test]
fn a_stored_stylesheet_is_what_the_preload_accepts() {
    // PRELOAD_JS only paints a single :root{...} of plain characters.
    let ok = regex_like(&classic().css());
    assert!(ok);
    for s in builtins() {
        assert!(regex_like(&s.css()), "{}", s.id);
        assert!(s.css().len() < 6000);
    }
    let cache: serde_json::Value = serde_json::from_str(&encode_css(&classic())).unwrap();
    assert_eq!(cache["layout"], "ribbon");
    assert!(cache["css"].as_str().unwrap().starts_with(":root{"));
}

/// `^:root\{[-a-zA-Z0-9:;#.,()%"' ]*\}$`, by hand.
fn regex_like(css: &str) -> bool {
    let Some(body) = css.strip_prefix(":root{").and_then(|b| b.strip_suffix('}')) else { return false };
    body.chars().all(|c| c.is_ascii_alphanumeric() || "-:;#.,()%\"' ".contains(c)) && !css.contains("url(")
}

#[test]
fn mixing_and_editing() {
    assert_eq!(hex(mix([0, 0, 0], [255, 255, 255], 0.5)), "#808080");
    let mut s = classic();
    s.set_color("bg", "#000");
    assert_eq!(s.color("bg"), "#000000");
    assert!(s.dark);
    s.set_color("bg", "url(x)");
    assert_eq!(s.color("bg"), "#000000");
    s.set_color("nope", "#fff");
    assert_eq!(s.colors.len(), COLORS.len());
    // A skin with unreadable text says so.
    let mut bad = classic();
    bad.set_color("ink", "#dddddd");
    assert!(!bad.contrast_notes().is_empty());
}

/// `cargo test -p scormcraft-studio print_classic_css -- --ignored --nocapture`
/// prints the block `studio.css` starts with.
#[test]
#[ignore]
fn print_classic_css() {
    println!("{}", classic().css());
}

#[test]
fn only_the_ribbon_skins_get_the_office_layout() {
    let ribbon: Vec<String> = builtins().iter().filter(|s| s.layout == Layout::Ribbon).map(|s| s.id.clone()).collect();
    assert_eq!(ribbon, ["classic", "high-contrast"]);
    for s in builtins().iter().filter(|s| s.layout == Layout::Floating) {
        assert_eq!(s.layout.as_str(), "floating", "{}", s.id);
    }
}

/// The Office-style rules must not leak into the floating skins' editor:
/// each selector in that block starts from `.office` or a class only that
/// layout uses.
#[test]
fn the_office_stylesheet_is_scoped_to_the_office_layout() {
    let css = include_str!("../studio.css");
    let start = css.find("/* Classic ribbon layout").expect("the Office block");
    let own = [".office", ".editor.office", ".titlebar", ".qat", ".doctab", ".dock", ".backstage-recent"];
    let mut checked = 0;
    for line in css[start..].lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with("/*") || t.starts_with("*") || t.starts_with('@') || t == "}" || !t.contains('{') {
            continue;
        }
        let selectors = &t[..t.find('{').unwrap()];
        for sel in selectors.split(',') {
            let sel = sel.trim();
            assert!(own.iter().any(|p| sel.starts_with(p)) , "unscoped selector in the Office block: {sel}");
            checked += 1;
        }
    }
    assert!(checked > 100, "only {checked} selectors checked");
}
