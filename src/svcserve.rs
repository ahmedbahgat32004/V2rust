//! The service's end of the pipe.
//!
//! This is the skeleton, and it is honest about being one: it answers the
//! handshake and status, and refuses everything else in a sentence. The work
//! that matters - the core's lifetime, the adapter, the routes, the filters -
//! moves in behind the same interface, one step at a time, so the pipe and the
//! refusal paths are settled before anything privileged depends on them.
//!
//! `answer` is the whole decision, kept free of Windows so it can be tested:
//! what the service says to each verb, and what it says to a verb it has not
//! learned yet.

use crate::svcwire::{compatible, Rep, Req};

/// What the service answers, given the request and its own version.
pub fn answer(req: &Req, service_version: &str) -> Rep {
    match req {
        Req::Hello { version } => Rep::Hello {
            version: service_version.to_string(),
            compatible: compatible(version, service_version),
        },
        Req::Status => Rep::Status {
            phase: "idle".to_string(),
            server: String::new(),
            detail: "no session has been started by this service yet".to_string(),
        },
        // a verb the service knows the shape of but has not been taught to do:
        // saying so is better than closing the pipe, because the window can show
        // the sentence
        Req::Connect { .. } | Req::Disconnect => Rep::Err {
            message: "This version of the service only reports status. Turn service mode off in \
                      Settings and connect from the window."
                .to_string(),
        },
    }
}

#[cfg(windows)]
pub fn serve(handler: &mut dyn FnMut(&Req) -> Rep) -> std::io::Result<()> {
    use std::ptr::null_mut;
    use windows_sys::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_PIPE_CONNECTED, INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::Storage::FileSystem::{ReadFile, WriteFile, PIPE_ACCESS_DUPLEX};
    use windows_sys::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
        PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
    };

    let name: Vec<u16> = crate::svcpipe::PIPE
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    loop {
        // A null SECURITY_ATTRIBUTES means the default: SYSTEM and
        // Administrators. The interactive user needs an explicit allow entry
        // before a window can reach this pipe at all - that is the next step,
        // and until it lands this listener is only reachable elevated. When that
        // entry is added, the pipe has to learn who is on the other end before it
        // is ever widened: GetNamedPipeClientProcessId, the token of that
        // process, and the same-user check the rest of the app uses. Widening
        // first and checking later would hand the pipe to every process on the
        // machine for the length of the change.
        let h = unsafe {
            CreateNamedPipeW(
                name.as_ptr(),
                PIPE_ACCESS_DUPLEX,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                PIPE_UNLIMITED_INSTANCES,
                4096,
                4096,
                0,
                std::ptr::null(),
            )
        };
        if h == INVALID_HANDLE_VALUE {
            return Err(std::io::Error::last_os_error());
        }
        let connected = unsafe { ConnectNamedPipe(h, null_mut()) };
        if connected == 0 && unsafe { GetLastError() } != ERROR_PIPE_CONNECTED {
            unsafe { CloseHandle(h) };
            continue;
        }
        let mut buf = [0u8; 512];
        let mut read = 0u32;
        let ok = unsafe { ReadFile(h, buf.as_mut_ptr(), buf.len() as u32, &mut read, null_mut()) };
        if ok != 0 && read > 0 {
            let line = String::from_utf8_lossy(&buf[..read as usize]).to_string();
            let rep = match Req::parse(&line) {
                Some(r) => handler(&r),
                None => Rep::Err {
                    message: "the service does not understand that line".to_string(),
                },
            };
            let out = rep.encode();
            let mut written = 0u32;
            unsafe {
                WriteFile(h, out.as_ptr(), out.len() as u32, &mut written, null_mut());
            }
        }
        unsafe {
            DisconnectNamedPipe(h);
            CloseHandle(h);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::svcwire::VERSION;

    #[test]
    fn the_handshake_answers_with_the_services_own_version() {
        let req = Req::Hello { version: "1.86.0".to_string() };
        assert_eq!(
            answer(&req, "1.86.1"),
            Rep::Hello { version: "1.86.1".to_string(), compatible: true }
        );
    }

    #[test]
    fn a_window_from_another_version_is_told_so_and_not_refused_silently() {
        let req = Req::Hello { version: "1.90.0".to_string() };
        match answer(&req, "1.86.0") {
            Rep::Hello { version, compatible } => {
                assert!(!compatible);
                assert_eq!(version, "1.86.0");
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn status_answers_without_claiming_a_session() {
        match answer(&Req::Status, VERSION) {
            Rep::Status { phase, server, detail } => {
                assert_eq!(phase, "idle");
                assert!(server.is_empty());
                assert!(detail.contains("no session"));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_verb_this_version_cannot_do_is_refused_in_words() {
        for req in [Req::Connect { server: "01J8Z3K4Q5".to_string() }, Req::Disconnect] {
            match answer(&req, VERSION) {
                Rep::Err { message } => {
                    assert!(message.contains("only reports status"), "{message}");
                    assert!(message.ends_with('.'));
                }
                other => panic!("{other:?}"),
            }
        }
    }
}
