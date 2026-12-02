//! Banked claims: the pithead gives what the strata raise, no more, worked
//! by a crew like any seam.
use super::*;
use crate::works_tests::{build, finish, rich, run};

fn pithead() -> Kingdom {
    let c = catalog();
    let mut k = rich();
    assert!(k.discover(
        c,
        "strata-1".into(),
        Claim {
            resource: "stone".into(),
            name: "Pithead".into(),
            source: "the strata".into(),
            secured: false,
            rate: 1,
            yields: Stock::new(),
            surface: true,
        }
    ));
    assert!(k.secure("strata-1"));
    let q = build(&mut k, "claim-quarry", (150, 97));
    finish(&mut k);
    k.apply(c, Command::Link { building: q, claim: "strata-1".into() }).unwrap();
    k.apply(c, Command::Connect(q)).unwrap();
    k
}

fn made(k: &Kingdom, good: &str) -> u32 {
    k.produced.get(good).copied().unwrap_or(0)
}

#[test]
fn an_empty_bank_gives_nothing_and_a_filled_one_gives_what_it_holds() {
    let c = catalog();
    let mut k = pithead();
    k.banks.insert("strata-1".into(), Stock::new());
    run(&mut k, 300);
    assert_eq!(made(&k, "stone"), 0, "nothing banked, nothing made");
    assert_eq!(k.bank_claim(c, "strata-1", "iron-ore", 30), 30);
    assert_eq!(k.bank_claim(c, "strata-1", "coal", 5), 5);
    assert_eq!(k.claims["strata-1"].resource, "iron-ore", "the claim gives what it holds most of");
    assert!(k.claims["strata-1"].valid(c));
    run(&mut k, 1200);
    assert_eq!(made(&k, "iron-ore"), 30, "every unit, and not one more");
    assert_eq!(made(&k, "coal"), 5);
    assert!(k.bank("strata-1").is_none_or(|b| b.is_empty()), "{:?}", k.bank("strata-1"));
    assert!(k.valid(c));
}

#[test]
fn a_bank_takes_no_more_than_it_holds_and_nothing_for_a_stranger() {
    let c = catalog();
    let mut k = pithead();
    assert_eq!(k.bank_claim(c, "strata-1", "iron-ore", bank::BANK_MOST + 9), bank::BANK_MOST);
    assert_eq!(k.bank_claim(c, "strata-1", "iron-ore", 1), 0);
    assert_eq!(k.bank_claim(c, "nowhere", "iron-ore", 1), 0);
    assert_eq!(k.bank_claim(c, "strata-1", "not-a-thing", 1), 0);
    assert!(k.valid(c));
    let back: Kingdom = serde_json::from_str(&serde_json::to_string(&k).unwrap()).unwrap();
    assert_eq!(back, k);
    assert!(!serde_json::to_string(&rich()).unwrap().contains("banks"));
}

#[test]
fn an_unstaffed_pithead_holds_the_bank() {
    let c = catalog();
    let mut k = pithead();
    let q = k.buildings.iter().find(|(_, b)| b.plan == "claim-quarry").map(|(&i, _)| i).unwrap();
    k.apply(c, Command::Pause(q)).unwrap();
    k.bank_claim(c, "strata-1", "iron-ore", 20);
    run(&mut k, 600);
    assert_eq!(made(&k, "iron-ore"), 0);
    assert_eq!(k.bank("strata-1").and_then(|b| b.get("iron-ore")).copied(), Some(20));
}
