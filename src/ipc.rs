use std::sync::mpsc::{Receiver, Sender};
use std::time::Duration;

use serde::{Deserialize, Serialize};

#[cfg(unix)]
const IO_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_WIRE_BYTES: usize = 4 * 1024 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WireRequest {
    pub args: Vec<String>,
    pub stdin_data: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WireResponse {
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
}

impl WireResponse {
    pub fn error(exit_code: i32, stderr: impl Into<String>) -> Self {
        Self {
            exit_code,
            stdout: String::new(),
            stderr: stderr.into(),
        }
    }
}

pub struct GuiRequest {
    pub wire: WireRequest,
    pub respond: Sender<WireResponse>,
}

pub enum ServerStart {
    Started(Receiver<GuiRequest>),
    AlreadyRunning,
}

fn encode<T: Serialize>(value: &T) -> Option<Vec<u8>> {
    let mut bytes = serde_json::to_vec(value).ok()?;
    bytes.push(b'\n');
    Some(bytes)
}

#[cfg(unix)]
mod imp {
    use std::fs;
    use std::hash::{Hash as _, Hasher as _};
    use std::io::{BufRead, BufReader, Write as _};
    use std::os::unix::fs::PermissionsExt as _;
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::PathBuf;
    use std::sync::mpsc::channel;

    use super::*;

    fn socket_path() -> PathBuf {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        dirs::home_dir().hash(&mut hasher);
        std::env::temp_dir().join(format!("jotling-{:016x}.sock", hasher.finish()))
    }

    fn read_line_capped(reader: &mut impl BufRead) -> Option<Vec<u8>> {
        let mut out = Vec::new();
        let mut chunk = [0u8; 8192];
        loop {
            let n = reader.read(&mut chunk).ok()?;
            if n == 0 {
                break;
            }
            out.extend_from_slice(&chunk[..n]);
            if out.len() > MAX_WIRE_BYTES {
                return None;
            }
            if out.contains(&b'\n') {
                break;
            }
        }
        let pos = out.iter().position(|b| *b == b'\n').unwrap_or(out.len());
        out.truncate(pos);
        Some(out)
    }

    pub fn try_send(wire: &WireRequest) -> Option<WireResponse> {
        let mut stream = UnixStream::connect(socket_path()).ok()?;
        stream.set_read_timeout(Some(IO_TIMEOUT)).ok()?;
        stream.set_write_timeout(Some(IO_TIMEOUT)).ok()?;
        stream.write_all(&encode(wire)?).ok()?;
        let mut reader = BufReader::new(stream);
        let raw = read_line_capped(&mut reader)?;
        serde_json::from_slice(&raw).ok()
    }

    pub fn start_server() -> ServerStart {
        let path = socket_path();
        if path.exists() && UnixStream::connect(&path).is_ok() {
            return ServerStart::AlreadyRunning;
        }
        let _ = fs::remove_file(&path);
        let listener = match UnixListener::bind(&path) {
            Ok(l) => l,
            Err(_) => return ServerStart::AlreadyRunning,
        };
        let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
        let (tx, rx) = channel::<GuiRequest>();
        std::thread::Builder::new()
            .name("jotling-ipc".into())
            .spawn(move || {
                for incoming in listener.incoming() {
                    let Ok(stream) = incoming else { continue };
                    let tx = tx.clone();
                    std::thread::spawn(move || handle_client(stream, tx));
                }
            })
            .ok();
        ServerStart::Started(rx)
    }

    fn handle_client(stream: UnixStream, tx: Sender<GuiRequest>) {
        let _ = stream.set_read_timeout(Some(IO_TIMEOUT));
        let _ = stream.set_write_timeout(Some(IO_TIMEOUT));
        let mut writer = match stream.try_clone() {
            Ok(w) => w,
            Err(_) => return,
        };
        let mut reader = BufReader::new(stream);
        let response = match read_line_capped(&mut reader)
            .and_then(|raw| serde_json::from_slice::<WireRequest>(&raw).ok())
        {
            Some(wire) => {
                let (respond_tx, respond_rx) = channel();
                if tx
                    .send(GuiRequest {
                        wire,
                        respond: respond_tx,
                    })
                    .is_ok()
                {
                    respond_rx
                        .recv_timeout(Duration::from_secs(15))
                        .unwrap_or_else(|_| {
                            WireResponse::error(5, "Jotling did not respond in time\n")
                        })
                } else {
                    WireResponse::error(5, "Jotling window is shutting down\n")
                }
            }
            None => WireResponse::error(2, "Invalid IPC request\n"),
        };
        if let Some(bytes) = encode(&response) {
            let _ = writer.write_all(&bytes);
        }
    }
}

#[cfg(windows)]
mod imp {
    use std::ptr;
    use std::sync::mpsc::channel;

    use windows_sys::Win32::Foundation::{
        CloseHandle, ERROR_ACCESS_DENIED, ERROR_PIPE_CONNECTED, GENERIC_READ, GENERIC_WRITE,
        GetLastError, HANDLE, INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_FLAG_FIRST_PIPE_INSTANCE, FlushFileBuffers, OPEN_EXISTING,
        PIPE_ACCESS_DUPLEX, ReadFile, WriteFile,
    };
    use windows_sys::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
        PIPE_TYPE_BYTE, PIPE_WAIT,
    };

    use super::*;

    const PIPE_NAME: &str = r"\\.\pipe\com.jotling.app.ipc";

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn read_until_newline(handle: HANDLE) -> Option<Vec<u8>> {
        let mut out = Vec::new();
        let mut buf = [0u8; 8192];
        unsafe {
            loop {
                let mut read = 0u32;
                let ok = ReadFile(
                    handle,
                    buf.as_mut_ptr().cast(),
                    buf.len() as u32,
                    &mut read,
                    ptr::null_mut(),
                );
                if ok == 0 || read == 0 {
                    break;
                }
                out.extend_from_slice(&buf[..read as usize]);
                if out.len() > MAX_WIRE_BYTES {
                    return None;
                }
                if out.contains(&b'\n') {
                    break;
                }
            }
        }
        let pos = out.iter().position(|b| *b == b'\n').unwrap_or(out.len());
        out.truncate(pos);
        Some(out)
    }

    fn write_all(handle: HANDLE, mut bytes: &[u8]) -> bool {
        unsafe {
            while !bytes.is_empty() {
                let mut written = 0u32;
                let chunk = bytes.len().min(65536) as u32;
                if WriteFile(
                    handle,
                    bytes.as_ptr().cast(),
                    chunk,
                    &mut written,
                    ptr::null_mut(),
                ) == 0
                    || written == 0
                {
                    return false;
                }
                bytes = &bytes[written as usize..];
            }
            true
        }
    }

    pub fn try_send(wire: &WireRequest) -> Option<WireResponse> {
        let name = wide(PIPE_NAME);
        let handle = unsafe {
            CreateFileW(
                name.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                0,
                ptr::null(),
                OPEN_EXISTING,
                0,
                ptr::null_mut(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            return None;
        }
        let result = (|| {
            write_all(handle, &encode(wire)?).then_some(())?;
            unsafe {
                FlushFileBuffers(handle);
            }
            let raw = read_until_newline(handle)?;
            serde_json::from_slice(&raw).ok()
        })();
        unsafe {
            CloseHandle(handle);
        }
        result
    }

    pub fn start_server() -> ServerStart {
        let name = wide(PIPE_NAME);
        let first = unsafe {
            CreateNamedPipeW(
                name.as_ptr(),
                PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                1,
                65536,
                65536,
                0,
                ptr::null(),
            )
        };
        if first == INVALID_HANDLE_VALUE {
            return ServerStart::AlreadyRunning;
        }
        let (tx, rx) = channel::<GuiRequest>();
        let first_addr = first as usize;
        std::thread::Builder::new()
            .name("jotling-ipc".into())
            .spawn(move || {
                let mut handle = first_addr as HANDLE;
                loop {
                    let connected = unsafe { ConnectNamedPipe(handle, ptr::null_mut()) };
                    if connected == 0 && unsafe { GetLastError() } != ERROR_PIPE_CONNECTED {
                        unsafe {
                            CloseHandle(handle);
                        }
                        handle = unsafe {
                            CreateNamedPipeW(
                                name.as_ptr(),
                                PIPE_ACCESS_DUPLEX,
                                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                                1,
                                65536,
                                65536,
                                0,
                                ptr::null(),
                            )
                        };
                        if handle == INVALID_HANDLE_VALUE {
                            if unsafe { GetLastError() } == ERROR_ACCESS_DENIED {
                                std::thread::sleep(Duration::from_millis(500));
                                continue;
                            }
                            break;
                        }
                        continue;
                    }
                    let wire = read_until_newline(handle)
                        .and_then(|raw| serde_json::from_slice::<WireRequest>(&raw).ok());
                    let response = match wire {
                        Some(wire) => {
                            let (respond_tx, respond_rx) = channel();
                            if tx
                                .send(GuiRequest {
                                    wire,
                                    respond: respond_tx,
                                })
                                .is_ok()
                            {
                                respond_rx
                                    .recv_timeout(Duration::from_secs(15))
                                    .unwrap_or_else(|_| {
                                        WireResponse::error(5, "Jotling did not respond in time\n")
                                    })
                            } else {
                                WireResponse::error(5, "Jotling window is shutting down\n")
                            }
                        }
                        None => WireResponse::error(2, "Invalid IPC request\n"),
                    };
                    if let Some(bytes) = encode(&response) {
                        write_all(handle, &bytes);
                        unsafe {
                            FlushFileBuffers(handle);
                        }
                    }
                    unsafe {
                        DisconnectNamedPipe(handle);
                    }
                }
            })
            .ok();
        ServerStart::Started(rx)
    }
}

pub use imp::{start_server, try_send};
