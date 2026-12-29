//! A small loopback WebSocket client for agent-browser's live view. The
//! stream listens on 127.0.0.1 only and speaks JSON text frames; Hutch owns
//! the connection so no page or window ever talks to the stream directly.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpStream};

use crate::mail::encoding::base64_encode;

const MAX_MESSAGE: usize = 2 * 1024 * 1024;

pub enum Incoming {
    Text(String),
    Ping(Vec<u8>),
    Pong,
    Closed,
}

pub struct Reader {
    input: BufReader<TcpStream>,
    fragments: Vec<u8>,
}

pub struct Writer {
    stream: TcpStream,
}

pub fn connect(port: u16) -> Result<(Reader, Writer), String> {
    let stream = TcpStream::connect(("127.0.0.1", port))
        .map_err(|error| format!("cannot reach the live view on 127.0.0.1:{port}: {error}"))?;
    let _ = stream.set_nodelay(true);
    let mut writer = stream
        .try_clone()
        .map_err(|error| format!("cannot open the live view connection: {error}"))?;
    let mut key = [0u8; 16];
    getrandom::fill(&mut key).map_err(|_| "the system random source is unavailable".to_string())?;
    let request = format!(
        "GET / HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {}\r\nSec-WebSocket-Version: 13\r\n\r\n",
        base64_encode(&key, false)
    );
    writer
        .write_all(request.as_bytes())
        .and_then(|()| writer.flush())
        .map_err(|error| format!("cannot ask the live view to upgrade: {error}"))?;
    let mut input = BufReader::new(stream);
    handshake(&mut input, port)?;
    Ok((
        Reader {
            input,
            fragments: Vec::new(),
        },
        Writer { stream: writer },
    ))
}

fn handshake(input: &mut BufReader<TcpStream>, port: u16) -> Result<(), String> {
    let mut line = String::new();
    input
        .read_line(&mut line)
        .map_err(|error| format!("cannot read the live view's answer: {error}"))?;
    if !line.starts_with("HTTP/1.1 101") {
        return Err(format!(
            "the live view on 127.0.0.1:{port} refused the upgrade: {}",
            line.trim()
        ));
    }
    let mut upgraded = false;
    loop {
        let mut header = String::new();
        input
            .read_line(&mut header)
            .map_err(|error| format!("cannot read the live view's handshake: {error}"))?;
        if header.trim().is_empty() {
            break;
        }
        if let Some((name, value)) = header.split_once(':')
            && name.trim().eq_ignore_ascii_case("upgrade")
            && value.to_ascii_lowercase().contains("websocket")
        {
            upgraded = true;
        }
    }
    if !upgraded {
        return Err("the live view answered without a WebSocket upgrade".to_string());
    }
    Ok(())
}

impl Writer {
    fn send_frame(&mut self, opcode: u8, payload: &[u8]) -> Result<(), String> {
        let mut mask = [0u8; 4];
        getrandom::fill(&mut mask)
            .map_err(|_| "the system random source is unavailable".to_string())?;
        let mut frame = Vec::with_capacity(payload.len() + 14);
        frame.push(0x80 | opcode);
        if payload.len() <= 125 {
            frame.push(0x80 | payload.len() as u8);
        } else if payload.len() <= 65_535 {
            frame.push(0x80 | 126);
            frame.extend_from_slice(&(payload.len() as u16).to_be_bytes());
        } else {
            frame.push(0x80 | 127);
            frame.extend_from_slice(&(payload.len() as u64).to_be_bytes());
        }
        frame.extend_from_slice(&mask);
        for (index, byte) in payload.iter().enumerate() {
            frame.push(byte ^ mask[index % 4]);
        }
        self.stream
            .write_all(&frame)
            .and_then(|()| self.stream.flush())
            .map_err(|error| format!("the live view stopped taking input: {error}"))
    }

    pub fn send_text(&mut self, text: &str) -> Result<(), String> {
        self.send_frame(0x1, text.as_bytes())
    }

    pub fn send_pong(&mut self, payload: &[u8]) -> Result<(), String> {
        self.send_frame(0xA, payload)
    }

    pub fn close(&mut self) {
        let _ = self.send_frame(0x8, &[]);
        let _ = self.stream.shutdown(Shutdown::Both);
    }
}

impl Reader {
    pub fn read(&mut self) -> Result<Incoming, String> {
        loop {
            let (fin, opcode, payload) = self.frame()?;
            match opcode {
                0x0 => {
                    self.extend(&payload)?;
                    if fin {
                        let text = std::mem::take(&mut self.fragments);
                        return String::from_utf8(text)
                            .map(Incoming::Text)
                            .map_err(|_| "the live view sent text that is not UTF-8".to_string());
                    }
                }
                0x1 => {
                    if fin {
                        return String::from_utf8(payload)
                            .map(Incoming::Text)
                            .map_err(|_| "the live view sent text that is not UTF-8".to_string());
                    }
                    self.fragments = payload;
                }
                0x2 => {}
                0x8 => return Ok(Incoming::Closed),
                0x9 => return Ok(Incoming::Ping(payload)),
                0xA => return Ok(Incoming::Pong),
                other => {
                    return Err(format!(
                        "the live view sent unknown WebSocket opcode {other}"
                    ));
                }
            }
        }
    }

    fn extend(&mut self, payload: &[u8]) -> Result<(), String> {
        if self.fragments.len() + payload.len() > MAX_MESSAGE {
            return Err("the live view sent a message that is too large".to_string());
        }
        self.fragments.extend_from_slice(payload);
        Ok(())
    }

    fn frame(&mut self) -> Result<(bool, u8, Vec<u8>), String> {
        let mut head = [0u8; 2];
        self.input
            .read_exact(&mut head)
            .map_err(|error| format!("the live view closed: {error}"))?;
        let fin = head[0] & 0x80 != 0;
        let opcode = head[0] & 0x0f;
        let masked = head[1] & 0x80 != 0;
        let mut length = u64::from(head[1] & 0x7f);
        if length == 126 {
            let mut bytes = [0u8; 2];
            self.input
                .read_exact(&mut bytes)
                .map_err(|error| format!("cannot read a frame length: {error}"))?;
            length = u64::from(u16::from_be_bytes(bytes));
        } else if length == 127 {
            let mut bytes = [0u8; 8];
            self.input
                .read_exact(&mut bytes)
                .map_err(|error| format!("cannot read a frame length: {error}"))?;
            length = u64::from_be_bytes(bytes);
        }
        if length > MAX_MESSAGE as u64 {
            return Err("the live view sent a message that is too large".to_string());
        }
        let mut mask = [0u8; 4];
        if masked {
            self.input
                .read_exact(&mut mask)
                .map_err(|error| format!("cannot read a frame mask: {error}"))?;
        }
        let mut payload = vec![0u8; length as usize];
        self.input
            .read_exact(&mut payload)
            .map_err(|error| format!("cannot read a frame: {error}"))?;
        if masked {
            for (index, byte) in payload.iter_mut().enumerate() {
                *byte ^= mask[index % 4];
            }
        }
        Ok((fin, opcode, payload))
    }
}
