//! WCAG AA contrast audit (node N14) over the token pairs style.css
//! actually combines. Values are the hex tokens from DESIGN.md /
//! style.css; if either changes, this audit notices.
//!
//! Known, reported exception: `fg-faint` on the dark surfaces sits at
//! ~3.1:1 — DESIGN.md mandates it for secondary hints, which passes only
//! the large-text AA bar. The assertion pins it above 3.0 so any further
//! regression still fails loudly.

fn luminance(hex: &str) -> f64 {
    let channel = |i: usize| -> f64 {
        let value = u8::from_str_radix(&hex[i..i + 2], 16).unwrap_or(0);
        let c = f64::from(value) / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(1) + 0.7152 * channel(3) + 0.0722 * channel(5)
}

fn ratio(a: &str, b: &str) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

const CARD: &str = "#16191d";
const WINDOW: &str = "#101215";
const SUNKEN: &str = "#0d0f12";
const RAISED: &str = "#272c33";
const BAR: &str = "#13161a";

#[test]
fn primary_text_pairs_meet_aa() {
    // (name, fg, bg) — all normal-size text, AA needs 4.5:1.
    let pairs = [
        ("fg on card", "#e7eaee", CARD),
        ("fg on window", "#e7eaee", WINDOW),
        ("fg on sunken (inputs)", "#e7eaee", SUNKEN),
        ("fg on raised (segments)", "#e7eaee", RAISED),
        ("fg on chip", "#e7eaee", "#1c2126"),
        ("fg-dim labels on card", "#b6bdc5", CARD),
        ("fg-dim on pill", "#b6bdc5", "#191d22"),
        ("fg-muted titles on card", "#79828c", CARD),
        ("accent-text readouts on card", "#5ad3e0", CARD),
        ("primary button text on accent", "#071417", "#2fd4e4"),
        ("stop button text on danger", "#071417", "#e2564a"),
        ("warn icon on card", "#f2b544", CARD),
    ];
    for (name, fg, bg) in pairs {
        let r = ratio(fg, bg);
        assert!(r >= 4.5, "{name}: {r:.2} < 4.5");
    }
}

#[test]
fn focus_ring_and_state_colours_meet_non_text_aa() {
    // Non-text UI indicators need 3:1 against adjacent colours.
    for (name, fg, bg) in [
        ("focus ring on card", "#2fd4e4", CARD),
        ("focus ring on bar", "#2fd4e4", BAR),
        ("danger border on card", "#e2564a", CARD),
        ("accent switch on card", "#2fd4e4", CARD),
    ] {
        let r = ratio(fg, bg);
        assert!(r >= 3.0, "{name}: {r:.2} < 3.0");
    }
}

#[test]
fn reported_fg_faint_exception_stays_within_large_text_aa() {
    // DESIGN.md assigns fg-faint to secondary hints; 4.5 would need a
    // design change (reported in PROGRESS.md). Pin the floor at 3.0.
    let r = ratio("#5f686f", CARD);
    assert!((3.0..4.5).contains(&r), "fg-faint on card moved: {r:.2}");
}
