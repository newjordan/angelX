//! A knocking kept as a plan: the pieces laid after its chamber, each by
//! its place from the chamber's middle and its way, and how it went
//! (knocked down, the time it took, the floor of the run). A stilled
//! knocking is written out as one; plans read back are offered at the
//! bench as challenges: the whole layout broken open at once on the
//! party's deepest layer, every mouth knocking, to still faster than its
//! maker did.
//!
//! A plan travels as a small JSON file (`<name>.knock`) or as a share code,
//! a line of letters and digits a friend can paste into `codes.txt`. Both
//! are read the same: versioned, size-capped and checked before any use.
use super::knocking::{Knocking, Laid, Piece, POOL};
use crate::ink::hash;
use serde::{Deserialize, Serialize};

pub const PLAN_V: u8 = 1;
pub const CHALLENGES_MOST: usize = 8;
pub const PIECES_MOST: usize = 24;
pub const REACH_MOST: i16 = 190;
pub const NAME_MOST: usize = 32;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    pub v: u8,
    pub name: String,
    pub by: String,
    pub depth: u16,
    pub floor: u8,
    pub pieces: Vec<(Piece, i16, i16, u8)>,
    pub kills: u16,
    pub ticks: u32,
}

const ADJ: [&str; 12] = ["AMBER", "ECHO", "GLOAM", "HOLLOW", "SALT", "IRON", "EMBER", "MOSS", "BLACK", "BONE", "COPPER", "LANTERN"];
const NOUN: [&str; 10] = ["HALLS", "GALLERIES", "WARRENS", "VAULTS", "DEEPS", "WORKINGS", "KNOCKS", "STOPES", "ADITS", "CROSSCUTS"];

pub fn name_for(pieces: &[(Piece, i16, i16, u8)], depth: u16) -> String {
    let mut h = 0x6b6e_6f63u32 ^ u32::from(depth);
    for (p, x, y, d) in pieces {
        h = hash(i32::from(*x) * 31 + i32::from(*y), (*p as i32) * 4 + i32::from(*d), h);
    }
    format!("THE {} {}", ADJ[(h % 12) as usize], NOUN[((h >> 8) % 10) as usize])
}

impl Plan {
    pub fn of(k: &Knocking, by: &str, depth: u16, tick: u32) -> Plan {
        let centre = k.laid.first().map(|l| (l.x, l.y)).unwrap_or((0, 0));
        let pieces: Vec<(Piece, i16, i16, u8)> =
            k.laid.iter().skip(1).take(PIECES_MOST).map(|l| (l.piece, l.x - centre.0, l.y - centre.1, l.dir & 3)).collect();
        Plan {
            v: PLAN_V,
            name: name_for(&pieces, depth),
            by: clip(by),
            depth,
            floor: k.floor(),
            pieces,
            kills: k.kills,
            ticks: tick.saturating_sub(k.began),
        }
    }

    pub fn valid(&self) -> bool {
        self.v == PLAN_V
            && self.name.len() <= NAME_MOST
            && self.by.len() <= NAME_MOST
            && self.floor >= 1
            && self.pieces.len() <= PIECES_MOST
            && self.pieces.iter().all(|(p, x, y, d)| *p != Piece::Chamber && POOL.contains(p) && x.abs() <= REACH_MOST && y.abs() <= REACH_MOST && *d < 4)
    }

    pub fn laid_round(&self, centre: (i32, i32)) -> Vec<Laid> {
        self.pieces
            .iter()
            .map(|(p, x, y, d)| Laid { piece: *p, x: (centre.0 + i32::from(*x)) as i16, y: (centre.1 + i32::from(*y)) as i16, dir: *d })
            .collect()
    }

    pub fn code(&self) -> String {
        let mut b: Vec<u8> = vec![self.v];
        b.extend(self.depth.to_be_bytes());
        b.push(self.floor);
        b.extend(self.kills.to_be_bytes());
        b.extend(self.ticks.to_be_bytes());
        b.push(self.pieces.len() as u8);
        for (p, x, y, d) in &self.pieces {
            b.push(*p as u8);
            b.extend(x.to_be_bytes());
            b.extend(y.to_be_bytes());
            b.push(*d);
        }
        let check = b.iter().fold(0x5au8, |a, x| a.rotate_left(3) ^ x);
        b.push(check);
        format!("K{}", base32(&b))
    }

    pub fn from_code(code: &str) -> Option<Plan> {
        let body = code.trim().strip_prefix('K')?;
        let b = unbase32(body)?;
        let (data, check) = b.split_last().map(|(c, d)| (d, *c))?;
        if data.iter().fold(0x5au8, |a, x| a.rotate_left(3) ^ x) != check {
            return None;
        }
        let mut r = data.iter().copied();
        let mut take = |n: usize| -> Option<Vec<u8>> { (0..n).map(|_| r.next()).collect() };
        let v = take(1)?[0];
        let depth = u16::from_be_bytes(take(2)?.try_into().ok()?);
        let floor = take(1)?[0];
        let kills = u16::from_be_bytes(take(2)?.try_into().ok()?);
        let ticks = u32::from_be_bytes(take(4)?.try_into().ok()?);
        let n = usize::from(take(1)?[0]);
        if n > PIECES_MOST {
            return None;
        }
        let mut pieces = Vec::with_capacity(n);
        for _ in 0..n {
            let p = *POOL.get(usize::from(take(1)?[0]).checked_sub(1)?)?;
            let x = i16::from_be_bytes(take(2)?.try_into().ok()?);
            let y = i16::from_be_bytes(take(2)?.try_into().ok()?);
            let d = take(1)?[0];
            pieces.push((p, x, y, d));
        }
        if take(1).is_some() {
            return None;
        }
        let plan = Plan { v, name: name_for(&pieces, depth), by: "A FRIEND'S CODE".into(), depth, floor, pieces, kills, ticks };
        plan.valid().then_some(plan)
    }
}

fn clip(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_graphic() || *c == ' ').take(NAME_MOST).collect::<String>().to_uppercase()
}

const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

fn base32(b: &[u8]) -> String {
    let mut out = String::new();
    let (mut acc, mut bits) = (0u32, 0u32);
    for &x in b {
        acc = (acc << 8) | u32::from(x);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(ALPHABET[((acc >> bits) & 31) as usize] as char);
        }
    }
    if bits > 0 {
        out.push(ALPHABET[((acc << (5 - bits)) & 31) as usize] as char);
    }
    out
}

fn unbase32(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in s.chars() {
        let c = c.to_ascii_uppercase();
        let c = match c {
            'O' => '0',
            'I' | 'L' => '1',
            c => c,
        };
        let v = ALPHABET.iter().position(|a| *a as char == c)? as u32;
        acc = (acc << 5) | v;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push(((acc >> bits) & 0xff) as u8);
        }
        acc &= (1 << bits) - 1;
    }
    (out.len() < 1024).then_some(out)
}

#[cfg(not(target_arch = "wasm32"))]
pub mod disk {
    use super::{Plan, CHALLENGES_MOST};
    use crate::rules::Run;
    use std::path::{Path, PathBuf};

    pub const LOOK_EVERY: u64 = 300;
    pub const FILE_MOST: u64 = 64 * 1024;

    pub fn folder() -> Option<PathBuf> {
        if let Some(d) = std::env::var_os("ANGEL_KNOCKINGS") {
            return Some(PathBuf::from(d));
        }
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".angelX").join("knockings"))
    }

    pub fn tend(run: &mut Run) {
        if let Some(dir) = folder() {
            tend_in(run, &dir);
        }
        if let Some(dir) = caves_folder() {
            tend_caves_in(run, &dir);
        }
    }

    pub fn caves_folder() -> Option<PathBuf> {
        if let Some(d) = std::env::var_os("ANGEL_CAVES") {
            return Some(PathBuf::from(d));
        }
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".angelX").join("caves"))
    }

    pub fn tend_caves_in(run: &mut Run, dir: &Path) {
        use crate::rules::caves::cavefile::{CaveFile, CAVE_FILE_MOST, OFFERS_MOST};
        let out = std::mem::take(&mut run.caves.cave_exports);
        for file in out {
            let _ = std::fs::create_dir_all(dir);
            let mut path = dir.join(format!("{}.cave", slug(&file.name)));
            let mut n = 2;
            while path.exists() {
                path = dir.join(format!("{}-{n}.cave", slug(&file.name)));
                n += 1;
            }
            if std::fs::write(&path, serde_json::to_vec(&file).unwrap_or_default()).is_err() {
                eprintln!("caves: could not write {}", path.display());
            }
        }
        let read_file = |path: &Path| -> Option<CaveFile> {
            if !std::fs::metadata(path).is_ok_and(|m| m.len() <= CAVE_FILE_MOST) {
                return None;
            }
            std::fs::read(path).ok().and_then(|b| serde_json::from_slice::<CaveFile>(&b).ok()).filter(CaveFile::valid)
        };
        if let Some(key) = run.caves.cave_wanted.take() {
            let path = dir.join(format!("{key}.cave"));
            match read_file(&path).map(|f| run.take_in_cave(f)) {
                Some(Ok(_)) => {}
                Some(Err(why)) => run.notices.push(why),
                None => run.notices.push("THAT CAVE FILE IS NOT SOUND".into()),
            }
        }
        if run.tick % LOOK_EVERY == 2 || (run.tick > 0 && run.caves.cave_offers.is_empty() && run.tick % 30 == 2) {
            let mut cards = Vec::new();
            if let Ok(entries) = std::fs::read_dir(dir) {
                let mut paths: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().is_some_and(|x| x == "cave")).collect();
                paths.sort();
                for p in paths.into_iter().take(32) {
                    let key = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                    if let Some(f) = read_file(&p) {
                        cards.push(f.card(&key));
                    }
                }
            }
            cards.truncate(OFFERS_MOST);
            if cards != run.caves.cave_offers {
                run.caves.cave_offers = cards;
            }
        }
    }

    pub fn tend_in(run: &mut Run, dir: &Path) {
        let made = std::mem::take(&mut run.caves.exports);
        for plan in made {
            if write(dir, &plan).is_err() {
                eprintln!("knocking: could not write {} into {}", plan.name, dir.display());
            }
        }
        if run.tick % LOOK_EVERY == 1 || (run.tick > 0 && run.caves.challenges.is_empty() && run.tick % 30 == 1) {
            let found = read(dir);
            if found != run.caves.challenges {
                run.caves.challenges = found;
            }
        }
    }

    fn slug(name: &str) -> String {
        name.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect()
    }

    pub fn write(dir: &Path, plan: &Plan) -> std::io::Result<PathBuf> {
        std::fs::create_dir_all(dir)?;
        let mut path = dir.join(format!("{}.knock", slug(&plan.name)));
        let mut n = 2;
        while path.exists() {
            path = dir.join(format!("{}-{n}.knock", slug(&plan.name)));
            n += 1;
        }
        std::fs::write(&path, serde_json::to_vec_pretty(plan).unwrap_or_default())?;
        use std::io::Write;
        let mut codes = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("codes-made.txt"))?;
        writeln!(codes, "{} {} by {}", plan.code(), plan.name, plan.by)?;
        Ok(path)
    }

    pub fn read(dir: &Path) -> Vec<Plan> {
        let mut out: Vec<Plan> = Vec::new();
        if let Ok(entries) = std::fs::read_dir(dir) {
            let mut paths: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().is_some_and(|x| x == "knock")).collect();
            paths.sort();
            for p in paths {
                if std::fs::metadata(&p).is_ok_and(|m| m.len() <= FILE_MOST) {
                    if let Some(plan) = std::fs::read(&p).ok().and_then(|b| serde_json::from_slice::<Plan>(&b).ok()).filter(Plan::valid) {
                        out.push(plan);
                    }
                }
            }
        }
        if let Ok(text) = std::fs::read_to_string(dir.join("codes.txt")) {
            for line in text.lines().take(64) {
                if let Some(plan) = line.split_whitespace().next().and_then(Plan::from_code) {
                    out.push(plan);
                }
            }
        }
        out.sort_by(|a, b| a.name.cmp(&b.name).then(a.by.cmp(&b.by)));
        out.dedup_by(|a, b| a.pieces == b.pieces && a.depth == b.depth);
        out.truncate(CHALLENGES_MOST);
        out
    }
}
