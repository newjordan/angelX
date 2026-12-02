//! Home fixtures use the same seat-local interaction boards as the tavern.
use super::*;

#[test]
fn every_home_arm_prompt_names_the_arm_and_explains_the_free_hold_or_swap() {
    let mut r = Run::at_home(41, 1, Some("Friend"), Default::default(), Default::default());
    r.walk_alehouse();
    for (slot, card) in a::home_arms().iter().enumerate() {
        r.players.get_mut(&1).unwrap().arm = None;
        let lines = prompt(&r, 1, Spot::Arm(slot));
        assert!(lines.iter().any(|(l, _)| l == &card.name.to_uppercase()));
        assert!(lines.iter().any(|(l, _)| l.contains("FREE")));
        assert!(lines.iter().any(|(l, _)| l.contains("HOLD E TO EQUIP")));
        r.players.get_mut(&1).unwrap().arm = Some(card.id.clone());
        let lines = prompt(&r, 1, Spot::Arm(slot));
        assert!(lines.iter().any(|(l, _)| l.contains("EQUIPPED") && l.contains("SWAP")));
    }
    assert!(crate::client::sheet(&r, 1).contains("FREE WEAPONS WALL"));
}

#[test]
#[ignore]
fn measure_tavern_figures_hot_path() {
    let mut r = Run::at_home(41, 1, None, Default::default(), Default::default());
    r.walk_alehouse();
    let mut cv = Img::new(576, 320);
    figures(&mut cv, &r);
    let start = std::time::Instant::now();
    for _ in 0..240 {
        figures(&mut cv, &r);
        std::hint::black_box(&cv);
    }
    eprintln!("tavern figures cached: {:?} / 240 frames", start.elapsed());
    let start = std::time::Instant::now();
    for _ in 0..240 {
        for p in PATRONS.iter().enumerate().filter(|(i, _)| a::patron_visible(0, *i)).map(|(_, p)| p) {
            let colours = crate::rules::knights::knight(p.kit).unwrap().colours;
            let body = match crate::rules::champions::Champion::of_kit(p.kit) {
                Some(c) => super::super::champions::standing(c),
                None => knights::of_kit(Some(p.kit), colours),
            };
            std::hint::black_box(body);
        }
    }
    eprintln!("removed builtin body construction: {:?} / 240 frames", start.elapsed());
}

#[test]
fn the_code_drawn_knights_are_at_the_pub_and_draw_as_their_seats_plain_knight() {
    use crate::rules::knights::plain_seat;
    let picks: Vec<(usize, u32)> = PATRONS
        .iter()
        .enumerate()
        .filter_map(|(i, p)| plain_seat(p.kit).map(|seat| (i, seat)))
        .collect();
    assert_eq!(picks.iter().map(|(_, s)| *s).collect::<Vec<_>>(), [1, 2, 3, 4]);
    for (i, seat) in picks {
        assert_eq!(a::patron_room(i), crate::rules::RoomKind::Alehouse, "{} sits in the pub", PATRONS[i].kit);
        let mut plain = Run::at_home(41, 1, Some("Friend"), Default::default(), Default::default());
        for id in 2..=4 {
            plain.join_seat(id, &format!("Seat {id}"));
        }
        let wanted = knights::figure_at(&plain.players[&seat], seat, false, Default::default(), false, 0);
        let mut run = Run::at_home(41, 1, Some("Friend"), Default::default(), Default::default());
        run.join_seat(6, "Seat 6");
        run.walk_alehouse();
        run.pick_patron(6, i);
        let hero = &run.players[&6];
        assert_eq!(hero.suit.as_deref(), Some(PATRONS[i].kit));
        let mut drawn = hero.clone();
        (drawn.x, drawn.y, drawn.aim_x, drawn.aim_y) = {
            let p = &plain.players[&seat];
            (p.x, p.y, p.aim_x, p.aim_y)
        };
        (drawn.arm, drawn.weapon, drawn.knight) = {
            let p = &plain.players[&seat];
            (p.arm.clone(), p.weapon, p.knight.clone())
        };
        let got = knights::figure_at(&drawn, 6, false, Default::default(), false, 0);
        assert_eq!((got.w, got.h), (wanted.w, wanted.h), "{}", PATRONS[i].kit);
        for y in 0..got.h {
            for x in 0..got.w {
                assert_eq!(got.get(x, y), wanted.get(x, y), "{} at {x},{y}", PATRONS[i].kit);
            }
        }
        assert!(patron_bodies()[i].w > 0);
    }
}

#[test]
fn picking_a_code_drawn_knight_sets_a_whole_wish_look_aside_so_the_design_shows() {
    use crate::rules::looks::Sprite;
    let i = PATRONS.iter().position(|p| p.kit == "great-helm").unwrap();
    let mut plain = Run::at_home(41, 1, Some("Friend"), Default::default(), Default::default());
    for id in 2..=4 {
        plain.join_seat(id, &format!("Seat {id}"));
    }
    let wanted = knights::figure_at(&plain.players[&1], 1, false, Default::default(), false, 0);
    let mut run = Run::at_home(41, 1, Some("Friend"), Default::default(), Default::default());
    run.join_seat(6, "Seat 6");
    run.walk_alehouse();
    let mut wish = run.book.get("iron-helm").unwrap().clone();
    wish.id = "a-dragon-of-a-knight".into();
    wish.kind = crate::rules::cards::Kind::Hold;
    wish.looks = Default::default();
    wish.looks.worn = Some(Sprite { frames: vec![vec!["7".into()]], ..Default::default() });
    run.book.insert(wish);
    run.players.get_mut(&6).unwrap().deck.push("a-dragon-of-a-knight".into());
    run.home.wardrobe.mirror_looks.insert(
        "Seat 6".into(),
        crate::rules::cosmetic_wish::Look {
            words: "a frog knight".into(),
            worn: Sprite { frames: vec![vec!["7".into()]], ..Default::default() },
            body: false,
        },
    );
    run.restore_gear(6);
    assert_eq!(run.players[&6].worn(&run.book).len(), 2, "both looks worn before the pick");
    run.pick_patron(6, i);
    let hero = &run.players[&6];
    assert_eq!(hero.suit.as_deref(), Some("great-helm"));
    assert!(hero.worn(&run.book).is_empty(), "the whole looks are set aside");
    assert!(hero.deck.iter().any(|c| c == "a-dragon-of-a-knight"), "the wish itself is kept");
    let mut drawn = hero.clone();
    (drawn.x, drawn.y, drawn.aim_x, drawn.aim_y) = {
        let p = &plain.players[&1];
        (p.x, p.y, p.aim_x, p.aim_y)
    };
    (drawn.arm, drawn.weapon, drawn.knight) = {
        let p = &plain.players[&1];
        (p.arm.clone(), p.weapon, p.knight.clone())
    };
    let got = knights::figure_at(&drawn, 6, false, Default::default(), false, 0);
    assert_eq!((got.w, got.h), (wanted.w, wanted.h));
    for y in 0..got.h {
        for x in 0..got.w {
            assert_eq!(got.get(x, y), wanted.get(x, y), "the design at {x},{y}");
        }
    }
    let other = PATRONS.iter().position(|p| p.kit == "galahad").unwrap();
    run.pick_patron(6, other);
    assert_eq!(run.players[&6].worn(&run.book).len(), 2);
}

#[test]
fn a_suit_knocked_about_stays_a_knight_not_the_callings_figure() {
    use crate::rules::alehouse::PATRONS;
    let mut run = Run::at_home(41, 1, Some("Friend"), Default::default(), Default::default());
    run.walk_alehouse();
    let class = PATRONS.iter().position(|p| crate::rules::classes::CLASSES.iter().any(|c| c.kit == p.kit)).expect("a class at the pub");
    run.pick_patron(1, class);
    let plume = PATRONS.iter().position(|p| p.kit == "plumed-bucket").unwrap();
    run.pick_patron(1, plume);
    let mut hero = run.players[&1].clone();
    hero.gear = 1;
    let suited = knights::figure_at(&hero, 1, false, Default::default(), false, 0);
    hero.suit = None;
    let calling = knights::figure_at(&hero, 1, false, Default::default(), false, 0);
    let differs = (0..suited.h.max(calling.h)).any(|y| (0..suited.w.max(calling.w)).any(|x| suited.get(x, y) != calling.get(x, y)));
    assert!(differs, "a damaged suit is not drawn as the calling's figure");
}
