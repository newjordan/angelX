use super::*;
use crate::club::types::{ChatMsg, Media};
use std::io::{Read, Write};
use std::net::TcpListener;

fn serve_rejecting(
    status: &'static str,
    json: &'static str,
) -> (
    String,
    std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    std::thread::JoinHandle<()>,
) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let bodies = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let captured = std::sync::Arc::clone(&bodies);
    let handle = std::thread::spawn(move || {
        for _ in 0..2 {
            let Ok((mut sock, _)) = listener.accept() else {
                return;
            };
            let mut req = Vec::new();
            let mut buf = [0u8; 16384];
            loop {
                let n = sock.read(&mut buf).unwrap_or(0);
                if n == 0 {
                    break;
                }
                req.extend_from_slice(&buf[..n]);
                if let Some(pos) = req.windows(4).position(|w| w == b"\r\n\r\n") {
                    let headers = String::from_utf8_lossy(&req[..pos]).to_ascii_lowercase();
                    let len: usize = headers
                        .lines()
                        .find_map(|l| l.strip_prefix("content-length:"))
                        .and_then(|v| v.trim().parse().ok())
                        .unwrap_or(0);
                    if req.len() >= pos + 4 + len {
                        break;
                    }
                }
            }
            captured
                .lock()
                .unwrap()
                .push(String::from_utf8_lossy(&req).into_owned());
            let resp = format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{json}",
                json.len()
            );
            let _ = sock.write_all(resp.as_bytes());
            let _ = sock.flush();
        }
    });
    (format!("http://{addr}"), bodies, handle)
}

fn tiny_png() -> Vec<u8> {
    vec![
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90,
        0x77, 0x53, 0xDE, 0x00, 0x00, 0x00, 0x0C, 0x49, 0x44, 0x41, 0x54, 0x08, 0xD7, 0x63, 0xF8,
        0xCF, 0xC0, 0x00, 0x00, 0x03, 0x01, 0x01, 0x00, 0x18, 0xDD, 0x8D, 0xB0, 0x00, 0x00, 0x00,
        0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ]
}

#[test]
fn glm_image_attachment_400_learns_text_only_and_retries_without_image_parts() {
    let media = Media::image_from_bytes(&tiny_png(), "clipboard image").unwrap();
    let msg = ChatMsg::user_with_media("what is this?", vec![media]);
    let (url, bodies, _h) = serve_rejecting(
        "400 Bad Request",
        r#"{"error":{"code":"1214","message":"messages.1.content.1.image_url is not supported in this endpoint"}}"#,
    );
    let club = HttpClub::new("glm", &url, "glm-5.3", None);
    let _ = club.chat(&[msg], &[]);
    let requests = bodies.lock().unwrap();
    assert!(
        requests.len() >= 2,
        "expected one immediate text-only retry after the image 400, got {} requests",
        requests.len()
    );
    assert!(
        requests[0].contains("image_url"),
        "first request carries the poison image part"
    );
    assert!(
        !requests[1].contains("image_url"),
        "retry must drop the image part for the text-only route"
    );
    assert!(requests[1].contains("what is this?"));
}

#[test]
fn strict_chat_completions_tool_image_400_recovers_via_user_turn_without_poisoning_images() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let bodies = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let captured = std::sync::Arc::clone(&bodies);
    let _h = std::thread::spawn(move || {
        for attempt in 0..2 {
            let Ok((mut sock, _)) = listener.accept() else {
                return;
            };
            let mut req = Vec::new();
            let mut buf = [0u8; 16384];
            loop {
                let n = sock.read(&mut buf).unwrap_or(0);
                if n == 0 {
                    break;
                }
                req.extend_from_slice(&buf[..n]);
                if let Some(pos) = req.windows(4).position(|w| w == b"\r\n\r\n") {
                    let headers = String::from_utf8_lossy(&req[..pos]).to_ascii_lowercase();
                    let len: usize = headers
                        .lines()
                        .find_map(|l| l.strip_prefix("content-length:"))
                        .and_then(|v| v.trim().parse().ok())
                        .unwrap_or(0);
                    if req.len() >= pos + 4 + len {
                        break;
                    }
                }
            }
            captured
                .lock()
                .unwrap()
                .push(String::from_utf8_lossy(&req).into_owned());
            let (status, json) = if attempt == 0 {
                (
                    "400 Bad Request",
                    r#"{"error":{"message":"Invalid messages: role 'tool' content must be a string; image_url not allowed in tool messages"}}"#,
                )
            } else {
                (
                    "200 OK",
                    r#"{"choices":[{"message":{"role":"assistant","content":"I see the red pixel."},"finish_reason":"stop"}]}"#,
                )
            };
            let resp = format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{json}",
                json.len()
            );
            let _ = sock.write_all(resp.as_bytes());
            let _ = sock.flush();
        }
    });

    let media = Media::image_from_bytes(&tiny_png(), "frame.png").unwrap();
    let mut tool_msg = ChatMsg::tool("call_1", "[vision_look · 1 image(s) attached natively]");
    tool_msg.attachments = vec![media].into();
    let msgs = vec![
        ChatMsg::user("look at frame.png"),
        ChatMsg::assistant_calls(vec![crate::club::types::ToolCall {
            id: "call_1".into(),
            name: "vision_look".into(),
            args: serde_json::json!({"path": "frame.png", "question": "describe"}),
        }]),
        tool_msg,
    ];
    let club = HttpClub::new("grok-4.7", &format!("http://{addr}"), "grok-4.7", None);
    let reply = club.chat(&msgs, &[]).expect("retry via user turn must succeed");
    assert!(matches!(reply, ClubReply::Text(ref t) if t.contains("red pixel")));
    assert!(
        club.images_ok(),
        "tool-role image recovery must not mark the whole club as text-only"
    );

    let requests = bodies.lock().unwrap();
    assert_eq!(requests.len(), 2);
    let parse_body = |raw: &str| -> serde_json::Value {
        let (_, body) = raw.split_once("\r\n\r\n").unwrap();
        serde_json::from_str(body).unwrap()
    };
    let req0 = parse_body(&requests[0]);
    let req1 = parse_body(&requests[1]);
    let req0_tool = req0["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["role"] == "tool")
        .unwrap();
    assert!(req0_tool["content"].is_array(), "{req0}");
    let req1_msgs = req1["messages"].as_array().unwrap();
    let tool_idx = req1_msgs
        .iter()
        .position(|m| m["role"] == "tool")
        .unwrap();
    assert!(req1_msgs[tool_idx]["content"].is_string(), "{req1}");
    assert_eq!(req1_msgs[tool_idx + 1]["role"], "user", "{req1}");
    assert_eq!(
        req1_msgs[tool_idx + 1]["content"][1]["type"],
        "image_url",
        "{req1}"
    );
}
