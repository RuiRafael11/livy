use super::Bus;
use serde_json::json;
use std::{
    fs::File,
    hash::{DefaultHasher, Hash, Hasher},
    io::{Read, Write},
    os::windows::io::{AsRawHandle, FromRawHandle},
    path::Path,
};
use windows::Win32::{
    Foundation::HANDLE,
    Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_INBOUND},
    System::Pipes::*,
};
use windows_core::HSTRING;

/// Returns false when another Livy already owns this profile and took the address.
/// The default pipe permissions only let the same user or an administrator write.
pub fn claim(root: &Path, address: &str, bus: Bus) -> bool {
    let mut hash = DefaultHasher::new();
    root.hash(&mut hash);
    let name = format!(r"\\.\pipe\livy-{:016x}", hash.finish());
    let handle = unsafe {
        CreateNamedPipeW(
            &HSTRING::from(&name),
            PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_TYPE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            0,
            8192,
            0,
            None,
        )
    };
    if handle.is_invalid() {
        for _ in 0..20 {
            if let Ok(mut pipe) = File::options().write(true).open(&name) {
                let _ = pipe.write_all(address.as_bytes());
                return false;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        // The owner is not answering, so opening a window is more useful than nothing.
        return true;
    }
    let mut pipe = unsafe { File::from_raw_handle(handle.0) };
    std::thread::spawn(move || {
        loop {
            let handle = HANDLE(pipe.as_raw_handle());
            // An error can mean that the client connected before this call.
            let _ = unsafe { ConnectNamedPipe(handle, None) };
            let mut text = String::new();
            let _ = (&mut pipe).take(8192).read_to_string(&mut text);
            let url = super::destination(&text, "").filter(|_| text.contains("://"));
            let _ = unsafe { DisconnectNamedPipe(handle) };
            if bus.send_event(json!(["open", url])).is_err() {
                return;
            }
        }
    });
    true
}
