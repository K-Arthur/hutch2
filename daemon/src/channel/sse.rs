use std::io::{self, Write};
use std::net::TcpStream;

use crate::json::Json;

pub(crate) fn write_headers(stream: &mut TcpStream) -> io::Result<()> {
    write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\nConnection: close\r\nX-Accel-Buffering: no\r\n\r\n"
    )?;
    stream.flush()
}

pub(crate) fn record(stream: &mut TcpStream, store_seq: u64, value: &Json) -> io::Result<()> {
    let event = format!("id: {store_seq}\nevent: record\ndata: {value}\n\n");
    stream.write_all(event.as_bytes())?;
    stream.flush()
}

pub(crate) fn state(stream: &mut TcpStream, value: &Json) -> io::Result<()> {
    event(stream, "state", value)
}

pub(crate) fn event(stream: &mut TcpStream, name: &str, value: &Json) -> io::Result<()> {
    let event = format!("event: {name}\ndata: {value}\n\n");
    stream.write_all(event.as_bytes())?;
    stream.flush()
}

pub(crate) fn keep_alive(stream: &mut TcpStream) -> io::Result<()> {
    write!(stream, ": ping\n\n")?;
    stream.flush()
}
