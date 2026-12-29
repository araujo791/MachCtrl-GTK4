use crate::{
    cleaner::CleanResult,
    fancontrol::{CurvePoint, FanMode},
    memory::MemorySlotsInfo,
};
use serde::{Deserialize, Serialize};
use std::{
    io::{Read, Write},
    os::unix::net::UnixStream,
    time::Duration,
};

pub const SOCKET: &str = "/run/machctrl/control";
#[derive(Serialize, Deserialize)]
pub enum Request {
    Memory,
    Fan(String, FanMode, Vec<CurvePoint>),
    Profile(String),
    Congestion(String),
    Dirty(i32),
    Background(i32),
    Swap(i32),
    Pressure(i32),
    Thp(String),
    Scheduler(String, String),
    Service(String, bool),
    Clean(String),
}
#[derive(Serialize, Deserialize)]
pub enum Reply {
    Done,
    Memory(MemorySlotsInfo),
    Clean(CleanResult),
}
pub type Response = Result<Reply, String>;

pub fn send<T: Serialize>(stream: &mut UnixStream, value: &T) -> std::io::Result<()> {
    let data = serde_json::to_vec(value)?;
    stream.set_write_timeout(Some(Duration::from_secs(3)))?;
    stream.write_all(&(data.len() as u32).to_be_bytes())?;
    stream.write_all(&data)
}
pub fn receive<T: serde::de::DeserializeOwned>(
    stream: &mut UnixStream,
    limit: usize,
    seconds: u64,
) -> std::io::Result<T> {
    stream.set_read_timeout(Some(Duration::from_secs(seconds)))?;
    let mut header = [0; 4];
    stream.read_exact(&mut header)?;
    let len = u32::from_be_bytes(header) as usize;
    if len > limit {
        return Err(std::io::ErrorKind::InvalidData.into());
    }
    let mut data = vec![0; len];
    stream.read_exact(&mut data)?;
    Ok(serde_json::from_slice(&data)?)
}
pub fn call(request: Request) -> Response {
    let mut stream = UnixStream::connect(SOCKET).map_err(|e| {
        format!("Serviço machctrld indisponível. Verifique a instalação e o grupo wheel ({e}).")
    })?;
    send(&mut stream, &request).map_err(|e| e.to_string())?;
    receive(
        &mut stream,
        2 * 1024 * 1024,
        if matches!(request, Request::Memory) {
            2
        } else {
            120
        },
    )
    .map_err(|e| e.to_string())?
}
pub fn apply(request: Request) -> Result<(), String> {
    call(request).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_messages() {
        let (mut a, mut b) = UnixStream::pair().unwrap();
        send(&mut a, &Request::Swap(15)).unwrap();
        assert!(matches!(receive(&mut b, 1024, 1), Ok(Request::Swap(15))));
        a.write_all(&u32::MAX.to_be_bytes()).unwrap();
        assert!(receive::<Request>(&mut b, 1024, 1).is_err());
    }
}
