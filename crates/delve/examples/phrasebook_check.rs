//! Check a whole phrasebook file as the game would install it: prints why
//! each entry was turned away, one per line, and the learned wishes it
//! holds; exits 1 when any entry is turned away (the night host installs a
//! book only whole).
//!
//!   phrasebook_check FILE
fn main() {
    let path = std::env::args().nth(1).expect("phrasebook_check FILE");
    let text = std::fs::read_to_string(&path).expect("read the phrasebook");
    let (book, errors) = angel_delve::rules::phrasebook::read_checked(&text);
    for e in &errors {
        println!("error {e}");
    }
    for w in book.iter().filter(|w| w.learned) {
        println!("learned {} | {} | {}", w.id, w.name, w.says.iter().map(|s| s.join(" ")).collect::<Vec<_>>().join(" ; "));
    }
    if !errors.is_empty() {
        std::process::exit(1);
    }
}
