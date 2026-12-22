//! WebSocket framing (RFC 6455), both ends, with no IO: bytes go into a
//! `Parser` and messages come out; `frame` writes one frame. Only binary
//! messages are spoken; a text frame is a violation. The server's reader
//! and the bots' client both read through this.

use crate::hash::{base64, is_base64_of, sha1};

pub const CONTINUATION: u8 = 0x0;
pub const TEXT: u8 = 0x1;
pub const BINARY: u8 = 0x2;
pub const CLOSE: u8 = 0x8;
pub const PING: u8 = 0x9;
pub const PONG: u8 = 0xA;

pub mod code {
    pub const NORMAL: u16 = 1000;
    pub const GOING_AWAY: u16 = 1001;
    pub const PROTOCOL: u16 = 1002;
    pub const UNSUPPORTED: u16 = 1003;
    pub const POLICY: u16 = 1008;
    pub const TOO_BIG: u16 = 1009;
    pub const REPLACED: u16 = 4000;
}

pub const MAX_CONTROL: usize = 125;

const GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";

pub fn accept_key(key: &str) -> String {
    base64(&sha1(format!("{key}{GUID}").as_bytes()))
}

pub fn valid_key(key: &str) -> bool {
    is_base64_of(key, 16)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Server,
    Client,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Message {
    Binary(Vec<u8>),
    Text(String),
    Ping(Vec<u8>),
    Pong(Vec<u8>),
    Close(Option<u16>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Violation {
    Mask,
    Reserved,
    Text,
    TooBig,
    Control,
    Continuation,
    Close,
}

impl Violation {
    pub fn code(self) -> u16 {
        match self {
            Violation::Text => code::UNSUPPORTED,
            Violation::TooBig => code::TOO_BIG,
            _ => code::PROTOCOL,
        }
    }
}

enum Partial {
    Binary(Vec<u8>),
    Text(Vec<u8>),
}

impl Partial {
    fn len(&self) -> usize {
        match self {
            Partial::Binary(v) | Partial::Text(v) => v.len(),
        }
    }
}

pub struct Parser {
    role: Role,
    max: usize,
    allow_text: bool,
    buf: Vec<u8>,
    at: usize,
    partial: Option<Partial>,
}

impl Parser {
    pub fn new(role: Role, max: usize) -> Parser {
        Parser { role, max, allow_text: false, buf: Vec::new(), at: 0, partial: None }
    }

    pub fn new_with_text(role: Role, max: usize) -> Parser {
        Parser { role, max, allow_text: true, buf: Vec::new(), at: 0, partial: None }
    }

    pub fn feed(&mut self, bytes: &[u8]) {
        if self.at > 0 && self.at == self.buf.len() {
            self.buf.clear();
            self.at = 0;
        } else if self.at > 4096 {
            self.buf.drain(..self.at);
            self.at = 0;
        }
        self.buf.extend_from_slice(bytes);
    }

    pub fn buffered(&self) -> usize {
        self.buf.len() - self.at
    }

    pub fn message(&mut self) -> Result<Option<Message>, Violation> {
        loop {
            let rest = &self.buf[self.at..];
            if rest.len() < 2 {
                return Ok(None);
            }
            let (b0, b1) = (rest[0], rest[1]);
            let fin = b0 & 0x80 != 0;
            let opcode = b0 & 0x0f;
            if b0 & 0x70 != 0 {
                return Err(Violation::Reserved);
            }
            let masked = b1 & 0x80 != 0;
            if masked != (self.role == Role::Server) {
                return Err(Violation::Mask);
            }
            let control = opcode & 0x8 != 0;
            // Only control frames can interrupt a fragmented message.
            match opcode {
                CONTINUATION if self.partial.is_none() => return Err(Violation::Continuation),
                BINARY | TEXT if self.partial.is_some() => return Err(Violation::Continuation),
                TEXT if !self.allow_text => return Err(Violation::Text),
                CONTINUATION | BINARY | TEXT | CLOSE | PING | PONG => {}
                _ => return Err(Violation::Reserved),
            }
            let (len, mut header) = match b1 & 0x7f {
                126 => {
                    if rest.len() < 4 {
                        return Ok(None);
                    }
                    (u64::from(u16::from_be_bytes([rest[2], rest[3]])), 4)
                }
                127 => {
                    if rest.len() < 10 {
                        return Ok(None);
                    }
                    let mut n = [0u8; 8];
                    n.copy_from_slice(&rest[2..10]);
                    let n = u64::from_be_bytes(n);
                    if n >> 63 != 0 {
                        return Err(Violation::Reserved);
                    }
                    (n, 10)
                }
                n => (u64::from(n), 2),
            };
            if control && (!fin || len > MAX_CONTROL as u64) {
                return Err(Violation::Control);
            }
            let so_far = self.partial.as_ref().map_or(0, Partial::len) as u64;
            if !control && so_far + len > self.max as u64 {
                return Err(Violation::TooBig);
            }
            let mask = if masked {
                if rest.len() < header + 4 {
                    return Ok(None);
                }
                let m = [rest[header], rest[header + 1], rest[header + 2], rest[header + 3]];
                header += 4;
                Some(m)
            } else {
                None
            };
            let len = len as usize;
            if rest.len() < header + len {
                return Ok(None);
            }
            let mut payload = rest[header..header + len].to_vec();
            if let Some(m) = mask {
                for (i, b) in payload.iter_mut().enumerate() {
                    *b ^= m[i & 3];
                }
            }
            self.at += header + len;
            match opcode {
                BINARY => {
                    if fin {
                        return Ok(Some(Message::Binary(payload)));
                    }
                    self.partial = Some(Partial::Binary(payload));
                }
                TEXT => {
                    if fin {
                        let text = String::from_utf8(payload).map_err(|_| Violation::Text)?;
                        return Ok(Some(Message::Text(text)));
                    }
                    self.partial = Some(Partial::Text(payload));
                }
                CONTINUATION => {
                    let Some(mut partial) = self.partial.take() else {
                        return Err(Violation::Continuation);
                    };
                    match &mut partial {
                        Partial::Binary(message) | Partial::Text(message) => {
                            message.extend_from_slice(&payload);
                        }
                    }
                    if fin {
                        return match partial {
                            Partial::Binary(message) => Ok(Some(Message::Binary(message))),
                            Partial::Text(message) => {
                                let text = String::from_utf8(message).map_err(|_| Violation::Text)?;
                                Ok(Some(Message::Text(text)))
                            }
                        };
                    }
                    self.partial = Some(partial);
                }
                PING => return Ok(Some(Message::Ping(payload))),
                PONG => return Ok(Some(Message::Pong(payload))),
                _ => {
                    return match payload.len() {
                        0 => Ok(Some(Message::Close(None))),
                        1 => Err(Violation::Close),
                        _ => {
                            let code = u16::from_be_bytes([payload[0], payload[1]]);
                            if sendable(code) { Ok(Some(Message::Close(Some(code)))) } else { Err(Violation::Close) }
                        }
                    };
                }
            }
        }
    }
}

fn sendable(code: u16) -> bool {
    matches!(code, 1000..=1003 | 1007..=1014 | 3000..=4999)
}

pub fn frame(out: &mut Vec<u8>, opcode: u8, payload: &[u8], mask: Option<[u8; 4]>) {
    out.push(0x80 | opcode);
    let bit = if mask.is_some() { 0x80 } else { 0 };
    match payload.len() {
        n if n < 126 => out.push(bit | n as u8),
        n if n <= usize::from(u16::MAX) => {
            out.push(bit | 126);
            out.extend_from_slice(&(n as u16).to_be_bytes());
        }
        n => {
            out.push(bit | 127);
            out.extend_from_slice(&(n as u64).to_be_bytes());
        }
    }
    match mask {
        Some(m) => {
            out.extend_from_slice(&m);
            out.extend(payload.iter().enumerate().map(|(i, b)| b ^ m[i & 3]));
        }
        None => out.extend_from_slice(payload),
    }
}

pub fn close_payload(code: u16) -> [u8; 2] {
    code.to_be_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    const MASK: Option<[u8; 4]> = Some([0x37, 0xfa, 0x21, 0x3d]);

    fn client_frame(opcode: u8, fin: bool, payload: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        frame(&mut out, opcode, payload, MASK);
        if !fin {
            out[0] &= 0x7f;
        }
        out
    }

    fn server() -> Parser {
        Parser::new(Role::Server, 1024)
    }

    #[test]
    fn the_rfc_handshake_example_accepts() {
        assert_eq!(accept_key("dGhlIHNhbXBsZSBub25jZQ=="), "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=");
        assert!(valid_key("dGhlIHNhbXBsZSBub25jZQ=="));
        assert!(!valid_key("short"));
    }

    #[test]
    fn a_masked_binary_message_reads_back_byte_by_byte() {
        let mut p = server();
        let bytes = client_frame(BINARY, true, b"hello knights");
        for (i, b) in bytes.iter().enumerate() {
            assert_eq!(p.message(), Ok(None), "after {i} bytes");
            p.feed(&[*b]);
        }
        assert_eq!(p.message(), Ok(Some(Message::Binary(b"hello knights".to_vec()))));
        assert_eq!(p.message(), Ok(None));
    }

    #[test]
    fn the_three_length_forms_read() {
        for len in [0usize, 125, 126, 1000, 65_535, 65_536, 70_000] {
            let mut p = Parser::new(Role::Server, 100_000);
            let payload: Vec<u8> = (0..len).map(|i| i as u8).collect();
            p.feed(&client_frame(BINARY, true, &payload));
            assert_eq!(p.message(), Ok(Some(Message::Binary(payload))), "{len}");
        }
    }

    #[test]
    fn fragments_join_with_control_frames_between() {
        let mut p = server();
        p.feed(&client_frame(BINARY, false, b"one "));
        p.feed(&client_frame(PING, true, b"p"));
        p.feed(&client_frame(CONTINUATION, false, b"two "));
        p.feed(&client_frame(CONTINUATION, true, b"three"));
        assert_eq!(p.message(), Ok(Some(Message::Ping(b"p".to_vec()))));
        assert_eq!(p.message(), Ok(Some(Message::Binary(b"one two three".to_vec()))));
    }

    #[test]
    fn ping_pong_and_close_read() {
        let mut p = server();
        p.feed(&client_frame(PING, true, b"are you there"));
        p.feed(&client_frame(PONG, true, b""));
        p.feed(&client_frame(CLOSE, true, &close_payload(code::GOING_AWAY)));
        p.feed(&client_frame(CLOSE, true, b""));
        assert_eq!(p.message(), Ok(Some(Message::Ping(b"are you there".to_vec()))));
        assert_eq!(p.message(), Ok(Some(Message::Pong(vec![]))));
        assert_eq!(p.message(), Ok(Some(Message::Close(Some(code::GOING_AWAY)))));
        assert_eq!(p.message(), Ok(Some(Message::Close(None))));
    }

    #[test]
    fn an_unmasked_client_frame_is_refused() {
        let mut p = server();
        let mut out = Vec::new();
        frame(&mut out, BINARY, b"x", None);
        p.feed(&out);
        assert_eq!(p.message(), Err(Violation::Mask));
        let mut c = Parser::new(Role::Client, 1024);
        c.feed(&client_frame(BINARY, true, b"x"));
        assert_eq!(c.message(), Err(Violation::Mask));
    }

    #[test]
    fn an_orphan_continuation_is_rejected_before_its_payload_arrives() {
        let mut p = server();
        p.feed(&client_frame(CONTINUATION, true, b"x")[..2]);
        assert_eq!(p.message(), Err(Violation::Continuation));
    }

    #[test]
    fn a_new_message_cannot_interrupt_fragments_even_after_a_ping() {
        for opcode in [BINARY, TEXT] {
            let mut p = Parser::new_with_text(Role::Server, 4);
            p.feed(&client_frame(TEXT, false, b"abc"));
            p.feed(&client_frame(PING, true, b"?"));
            assert_eq!(p.message(), Ok(Some(Message::Ping(b"?".to_vec()))));
            p.feed(&client_frame(opcode, true, b"de")[..2]);
            assert_eq!(p.message(), Err(Violation::Continuation));
        }
    }

    #[test]
    fn an_oversize_message_is_refused_before_its_payload_arrives() {
        let mut p = server();
        let big = client_frame(BINARY, true, &[0u8; 1025]);
        p.feed(&big[..8]);
        assert_eq!(p.message(), Err(Violation::TooBig));

        let mut p = server();
        p.feed(&client_frame(BINARY, false, &[0u8; 600]));
        p.feed(&client_frame(CONTINUATION, true, &[0u8; 600]));
        assert_eq!(p.message(), Err(Violation::TooBig));

        let mut p = server();
        p.feed(&[0x82, 0x80 | 127, 0, 0, 0, 1, 0, 0, 0, 0, 1, 2, 3, 4]);
        assert_eq!(p.message(), Err(Violation::TooBig));
        let mut p = server();
        p.feed(&[0x82, 0x80 | 127, 0x80, 0, 0, 0, 0, 0, 0, 0, 1, 2, 3, 4]);
        assert_eq!(p.message(), Err(Violation::Reserved));
    }

    #[test]
    fn text_reserved_bits_and_bad_control_frames_are_refused() {
        let cases: Vec<(Vec<u8>, Violation)> = vec![
            (client_frame(TEXT, true, b"hi"), Violation::Text),
            (
                {
                    let mut f = client_frame(BINARY, true, b"x");
                    f[0] |= 0x40;
                    f
                },
                Violation::Reserved,
            ),
            (client_frame(0x3, true, b""), Violation::Reserved),
            (client_frame(PING, false, b""), Violation::Control),
            (client_frame(PING, true, &[0u8; 126]), Violation::Control),
            (client_frame(CONTINUATION, true, b"x"), Violation::Continuation),
            (client_frame(CLOSE, true, &[3]), Violation::Close),
            (client_frame(CLOSE, true, &close_payload(1005)), Violation::Close),
        ];
        for (bytes, violation) in cases {
            let mut p = server();
            p.feed(&bytes);
            assert_eq!(p.message(), Err(violation), "{bytes:?}");
        }
        let mut p = server();
        p.feed(&client_frame(BINARY, false, b"a"));
        p.feed(&client_frame(BINARY, true, b"b"));
        assert_eq!(p.message(), Err(Violation::Continuation));
    }

    #[test]
    fn server_frames_read_on_the_client() {
        let mut c = Parser::new(Role::Client, 1 << 20);
        let mut out = Vec::new();
        frame(&mut out, BINARY, &[7u8; 300], None);
        frame(&mut out, PING, b"", None);
        c.feed(&out);
        assert_eq!(c.message(), Ok(Some(Message::Binary(vec![7u8; 300]))));
        assert_eq!(c.message(), Ok(Some(Message::Ping(vec![]))));
    }

    #[test]
    fn text_parser_reassembles_fragmented_text_with_control_frames() {
        let mut c = Parser::new_with_text(Role::Client, 1024);
        let mut out = Vec::new();
        frame(&mut out, TEXT, b"{\"type\":", None);
        out[0] &= 0x7f;
        let ping_start = out.len();
        frame(&mut out, PING, b"k", None);
        let cont1 = out.len();
        frame(&mut out, CONTINUATION, b"\"ok\"", None);
        out[cont1] &= 0x7f;
        frame(&mut out, CONTINUATION, b"}", None);
        assert!(ping_start > 0);
        c.feed(&out);
        assert_eq!(c.message(), Ok(Some(Message::Ping(b"k".to_vec()))));
        assert_eq!(c.message(), Ok(Some(Message::Text("{\"type\":\"ok\"}".to_string()))));
        assert_eq!(c.message(), Ok(None));
    }
}
