//! Opt-in recording of a night (`ANGEL_NIGHT_RECORD=1`, night hosts only), so
//! a real night can be played back: the Run it started from
//! (`<night>/record/<secs>.start.json`) and, tick by tick, every seat's command
//! as it changes, every join, leave, action and presence change
//! (`<night>/record/<secs>.jsonl`). `delve-dev-host --replay <secs>.jsonl`
//! plays it on this binary's own rules. Wishes made on the night are granted
//! by the stand-in on a replay, not by the wish-maker.
use angel_delve::rules::{command::DelveCmd, Run};
use serde_json::{Value, json};
use std::{fs, io::{BufWriter, Write}, path::Path, time::{Instant, SystemTime, UNIX_EPOCH}};

pub struct Recorder {
    out: BufWriter<fs::File>,
    last: Vec<Option<Vec<u8>>>,
    presence: Vec<[u64; 4]>,
    flushed: Instant,
}

impl Recorder {
    pub fn open(night_dir: &Path, run: &Run) -> std::io::Result<Recorder> {
        let dir = night_dir.join("record");
        fs::create_dir_all(&dir)?;
        let secs = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let start = format!("{secs}.start.json");
        fs::write(dir.join(&start), serde_json::to_vec(run).map_err(std::io::Error::other)?)?;
        let path = dir.join(format!("{secs}.jsonl"));
        let mut out = BufWriter::new(fs::File::create(&path)?);
        writeln!(out, "{}", json!({"v": 1, "start": start, "run_tick": run.tick}))?;
        eprintln!("night record: {}", path.display());
        Ok(Recorder { out, last: Vec::new(), presence: Vec::new(), flushed: Instant::now() })
    }

    /// The tick's commands: a line for each seat whose command changed.
    pub fn step(&mut self, tick: u32, cmds: &[Option<DelveCmd>]) {
        if self.last.len() < cmds.len() {
            self.last.resize(cmds.len(), None);
        }
        for (seat, cmd) in cmds.iter().enumerate() {
            let bytes = cmd.map(|c| {
                let mut b = Vec::new();
                c.encode(&mut b);
                b
            });
            if self.last[seat] != bytes {
                let _ = writeln!(self.out, "{}", json!({"t": tick, "s": seat, "c": bytes.as_deref().map(hex)}));
                self.last[seat] = bytes;
            }
        }
        if self.flushed.elapsed().as_secs() >= 1 {
            self.flush();
        }
    }

    pub fn presence(&mut self, tick: u32, seats: &[angel_serve::Presence]) {
        let now: Vec<[u64; 4]> = seats
            .iter()
            .map(|p| [u64::from(p.seated), u64::from(p.connected), u64::from(p.playing), u64::from(p.applied)])
            .collect();
        // `applied` counts every tick; only the seat's state is a change worth a line.
        let state = |v: &Vec<[u64; 4]>| v.iter().map(|p| [p[0], p[1], p[2]]).collect::<Vec<_>>();
        if state(&now) != state(&self.presence) {
            self.event(tick, json!({"presence": now}));
            self.presence = now;
        }
    }

    pub fn event(&mut self, tick: u32, mut v: Value) {
        v["t"] = json!(tick);
        let _ = writeln!(self.out, "{v}");
    }

    pub fn flush(&mut self) {
        let _ = self.out.flush();
        self.flushed = Instant::now();
    }
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn unhex(s: &str) -> Option<Vec<u8>> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recorded_command_reads_back_as_itself() {
        let mut cmd = DelveCmd::default();
        cmd.held.fire = true;
        cmd.pressed.fire = true;
        let mut bytes = Vec::new();
        cmd.encode(&mut bytes);
        let back = unhex(&hex(&bytes)).and_then(|b| DelveCmd::decode(&b));
        assert_eq!(back, Some(cmd));
        assert_eq!(unhex("zz"), None, "a bent line is no command");
    }
}
