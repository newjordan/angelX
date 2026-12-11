use super::*;
use ratatui::style::Color;
use ratatui::widgets::Widget;

fn draw_box(buf: &mut Buffer, area: Rect) {
    Block::default().borders(Borders::ALL).render(area, buf);
}

#[test]
fn hud_styles_are_foreground_only() {
    assert_eq!(panel_style().fg, Some(HUD_TEXT));
    assert_eq!(dim_panel_style().fg, Some(HUD_DIM));
    assert_eq!(chrome_style().fg, Some(HUD_TEXT));
    assert_eq!(HUD_VERIFIED, Color::Rgb(99, 241, 169));
    assert_eq!(crate::ui::term::art::DMD_PALETTE[7], [99, 241, 169]);
}

#[test]
fn merge_turns_shared_corners_into_junctions() {
    let top = Rect::new(0, 0, 10, 3);
    let bottom = Rect::new(0, 2, 10, 3);
    let mut buf = Buffer::empty(Rect::new(0, 0, 10, 5));
    draw_box(&mut buf, top);
    draw_box(&mut buf, bottom);
    merge_panel_borders(&mut buf, &[top, bottom]);
    assert_eq!(buf.cell((0, 2)).unwrap().symbol(), "├");
    assert_eq!(buf.cell((9, 2)).unwrap().symbol(), "┤");
    assert_eq!(buf.cell((0, 0)).unwrap().symbol(), "┌");
    assert_eq!(buf.cell((9, 4)).unwrap().symbol(), "┘");
}

#[test]
fn merge_handles_side_by_side_and_cross_joins() {
    let left = Rect::new(0, 0, 7, 3);
    let right = Rect::new(6, 0, 6, 3);
    let below = Rect::new(0, 2, 12, 3);
    let mut buf = Buffer::empty(Rect::new(0, 0, 12, 5));
    draw_box(&mut buf, left);
    draw_box(&mut buf, right);
    draw_box(&mut buf, below);
    merge_panel_borders(&mut buf, &[left, right, below]);
    assert_eq!(buf.cell((6, 0)).unwrap().symbol(), "┬");
    assert_eq!(buf.cell((6, 2)).unwrap().symbol(), "┴");
}

fn merge_reference(buf: &mut Buffer, rects: &[Rect]) {
    let mut arms: std::collections::HashMap<(u16, u16), u8> = std::collections::HashMap::new();
    for r in rects {
        if r.width < 2 || r.height < 2 {
            continue;
        }
        let (x0, y0) = (r.x, r.y);
        let (x1, y1) = (r.x + r.width - 1, r.y + r.height - 1);
        for x in x0..=x1 {
            let h = match x {
                x if x == x0 => ARM_R,
                x if x == x1 => ARM_L,
                _ => ARM_L | ARM_R,
            };
            let corner_v = if x == x0 || x == x1 { ARM_D } else { 0 };
            *arms.entry((x, y0)).or_insert(0) |= h | corner_v;
            let corner_v = if x == x0 || x == x1 { ARM_U } else { 0 };
            *arms.entry((x, y1)).or_insert(0) |= h | corner_v;
        }
        for y in y0 + 1..y1 {
            *arms.entry((x0, y)).or_insert(0) |= ARM_U | ARM_D;
            *arms.entry((x1, y)).or_insert(0) |= ARM_U | ARM_D;
        }
    }
    for ((x, y), mask) in arms {
        let Some(glyph) = junction_glyph(mask) else {
            continue;
        };
        let Some(cell) = buf.cell_mut((x, y)) else {
            continue;
        };
        if is_box_char(cell.symbol()) && cell.symbol() != glyph {
            cell.set_symbol(glyph);
        }
    }
}

#[test]
fn merge_matches_reference_implementation() {
    let cases: &[&[Rect]] = &[
        &[
            Rect::new(0, 0, 7, 3),
            Rect::new(6, 0, 6, 3),
            Rect::new(0, 2, 12, 3),
        ],
        &[Rect::new(2, 1, 5, 4), Rect::new(7, 1, 5, 4)],
        &[Rect::new(0, 0, 12, 6), Rect::new(2, 1, 6, 4)],
        &[
            Rect::new(0, 0, 1, 3),
            Rect::new(0, 3, 8, 1),
            Rect::new(4, 2, 10, 5),
        ],
        &[Rect::new(3, 3, 1, 1)],
    ];
    for rects in cases {
        let area = Rect::new(0, 0, 12, 6);
        let mut expected = Buffer::empty(area);
        let mut actual = Buffer::empty(area);
        for r in *rects {
            draw_box(&mut expected, r.intersection(area));
            draw_box(&mut actual, r.intersection(area));
        }
        merge_reference(&mut expected, rects);
        merge_panel_borders(&mut actual, rects);
        assert_eq!(expected, actual, "rects: {rects:?}");
    }
}

#[test]
fn merge_leaves_titles_and_content_alone() {
    let a = Rect::new(0, 0, 8, 3);
    let b = Rect::new(0, 2, 8, 3);
    let mut buf = Buffer::empty(Rect::new(0, 0, 8, 5));
    draw_box(&mut buf, a);
    draw_box(&mut buf, b);
    buf.cell_mut((3, 2)).unwrap().set_symbol("T");
    merge_panel_borders(&mut buf, &[a, b]);
    assert_eq!(buf.cell((3, 2)).unwrap().symbol(), "T");
}

#[test]
fn visual_theme_parses_aliases_and_cycles_cleanly() {
    for alias in ["frost", "obsidian", "default", "ice", "slate", "glass", "lake"] {
        assert_eq!(VisualTheme::parse(alias), Some(VisualTheme::Frost), "{alias}");
    }
    for alias in [
        "deep-dark",
        "deepdark",
        "deep_dark",
        "deep",
        "dark",
        "black",
        "void",
        "oled",
        "pitch",
        "PITCH-BLACK",
    ] {
        assert_eq!(
            VisualTheme::parse(alias),
            Some(VisualTheme::DeepDark),
            "{alias}"
        );
    }
    for alias in ["neon", "frost-glass", "frostglass", "glow", "electric", "violet"] {
        assert_eq!(VisualTheme::parse(alias), Some(VisualTheme::Neon), "{alias}");
    }
    for alias in ["matrix", "green", "phosphor", "emerald", "zion"] {
        assert_eq!(VisualTheme::parse(alias), Some(VisualTheme::Matrix), "{alias}");
    }
    assert_eq!(VisualTheme::parse("neon-pink"), None);
    assert_eq!(VisualTheme::Frost.next(), VisualTheme::DeepDark);
    assert_eq!(VisualTheme::DeepDark.next(), VisualTheme::Neon);
    assert_eq!(VisualTheme::Neon.next(), VisualTheme::Matrix);
    assert_eq!(VisualTheme::Matrix.next(), VisualTheme::Frost);
    assert_eq!(VisualTheme::Frost.prev(), VisualTheme::Matrix);
    assert_eq!(VisualTheme::Frost.card_panel_rgb(), None);
    assert_eq!(VisualTheme::DeepDark.card_panel_rgb(), Some([10, 17, 23]));
    assert_eq!(VisualTheme::Neon.card_panel_rgb(), Some([24, 20, 40]));
    assert_eq!(VisualTheme::Matrix.card_panel_rgb(), Some([6, 18, 12]));
}

#[test]
fn visual_theme_switches_modal_surfaces_live() {
    let _guard = crate::tests::env_lock();
    let prev = visual_theme();
    let _ = set_visual_theme(VisualTheme::Frost, false);
    assert_eq!(visual_theme(), VisualTheme::Frost);
    assert_eq!(modal_bg(), HUD_MODAL_BG);
    assert_eq!(pick_bg(), HUD_PICK_BG);

    let _ = set_visual_theme(VisualTheme::DeepDark, false);
    assert_eq!(visual_theme(), VisualTheme::DeepDark);
    assert_eq!(modal_bg(), Color::Rgb(2, 3, 5));
    assert_eq!(pick_bg(), Color::Rgb(10, 28, 42));

    let _ = set_visual_theme(VisualTheme::Neon, false);
    assert_eq!(visual_theme(), VisualTheme::Neon);
    assert_eq!(modal_bg(), Color::Rgb(22, 18, 38));

    let _ = set_visual_theme(VisualTheme::Matrix, false);
    assert_eq!(visual_theme(), VisualTheme::Matrix);
    assert_eq!(modal_bg(), Color::Rgb(5, 16, 10));

    let _ = set_visual_theme(prev, false);
}
