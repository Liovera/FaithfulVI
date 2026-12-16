//! Discord Rich Presence over Discord's local IPC pipe (\\.\pipe\discord-ipc-N): no SDK needed.
//! Frames are: op (u32 LE), length (u32 LE), JSON. Handshake is op 0, SET_ACTIVITY is op 1.
//! The activity lasts as long as the pipe stays open.
use crate::Shared;
use serde_json::{json, Value};
use std::fs::File;
use std::io::{Read, Write};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

// Rockstar's own Grand Theft Auto VI app (discord.com/games/1445160676522856458): Discord shows its name and cover art
const CLIENT_ID: &str = "1445160676522856458";

fn send(pipe: &mut File, op: u32, body: &Value) -> std::io::Result<()> {
    let b = serde_json::to_vec(body)?;
    let mut f = Vec::with_capacity(8 + b.len());
    f.extend(op.to_le_bytes());
    f.extend((b.len() as u32).to_le_bytes());
    f.extend(b);
    pipe.write_all(&f)
}

fn recv(pipe: &mut File) -> std::io::Result<Value> {
    let mut hdr = [0u8; 8];
    pipe.read_exact(&mut hdr)?;
    let mut b = vec![0u8; u32::from_le_bytes(hdr[4..].try_into().unwrap()) as usize];
    pipe.read_exact(&mut b)?;
    Ok(serde_json::from_slice(&b)?)
}

fn show(pid: u32, started: i64) -> Result<File, String> {
    // Discord listens on the first free of discord-ipc-0..9
    let mut pipe = (0..10)
        .find_map(|i| std::fs::OpenOptions::new().read(true).write(true).open(format!(r"\\.\pipe\discord-ipc-{i}")).ok())
        .ok_or("Discord is not running")?;
    let e = |e: std::io::Error| e.to_string();
    send(&mut pipe, 0, &json!({ "v": 1, "client_id": CLIENT_ID })).map_err(e)?;
    let ready = recv(&mut pipe).map_err(e)?;
    if ready["evt"] != "READY" { return Err(format!("handshake failed: {ready}")); }
    send(&mut pipe, 1, &json!({
        "cmd": "SET_ACTIVITY",
        "nonce": format!("{:x}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos()),
        "args": { "pid": pid, "activity": {
            // No "on PC" header: Discord only sets that platform line for its own integrations (Xbox, PlayStation)
            "timestamps": { "start": started }  // game start, so the timer survives toggling
        }}
    })).map_err(e)?;
    let reply = recv(&mut pipe).map_err(e)?;
    if reply["evt"] == "ERROR" { return Err(format!("SET_ACTIVITY failed: {}", reply["data"]["message"])); }
    Ok(pipe)
}

/// False once Discord has closed its end of the pipe
fn alive(pipe: &File) -> bool {
    use std::os::windows::io::AsRawHandle;
    let n = std::ptr::null_mut();
    unsafe { windows_sys::Win32::System::Pipes::PeekNamedPipe(pipe.as_raw_handle() as _, n, 0, n as _, n as _, n as _) != 0 }
}

/// Keeps the activity in step with the game and the Discord setting; retries every 15 s while Discord is closed
pub fn spawn(shared: Arc<Mutex<Shared>>) {
    std::thread::spawn(move || {
        let mut pipe: Option<File> = None;
        let mut next_try = Instant::now();
        loop {
            let (game, on) = { let s = shared.lock().unwrap(); (s.game, s.discord) };
            match (game, on, pipe.is_some()) {
                (Some((pid, started)), true, false) if Instant::now() >= next_try => match show(pid, started) {
                    Ok(p) => pipe = Some(p),
                    Err(_) => next_try = Instant::now() + Duration::from_secs(15),
                },
                (None, _, true) | (_, false, true) => { pipe = None; next_try = Instant::now(); }  // closing the pipe clears it
                // Discord quit or restarted: drop the dead pipe so the activity comes back on its next start
                (Some(_), true, true) if !alive(pipe.as_ref().unwrap()) => { pipe = None; next_try = Instant::now(); }
                _ => {}
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    });
}
