// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Cedryu Contributors
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.
//
// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE. See the
// GNU General Public License for more details.
use cedryu_common::ipc::{
    read_frame, write_frame, DaemonStatus, IpcCommand, IpcError, IpcErrorCode, IpcPayload,
    IpcRequest, IpcResponse, IPC_PROTOCOL_VERSION,
};
use cedryu_common::CanonicalInputState;
use std::io::{BufReader, Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

pub trait IpcHandler: Send + Sync + 'static {
    fn get_status(&self) -> DaemonStatus;
    fn get_input_snapshot(&self, slot: u8) -> Option<CanonicalInputState>;
    fn toggle_mouse(&self, enabled: Option<bool>) -> bool;
    fn heartbeat(&self);
}

pub struct IpcServerHandle {
    shutdown: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl IpcServerHandle {
    pub fn stop(&mut self) {
        self.shutdown.store(true, Ordering::Release);
        if let Some(handle) = self.join.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for IpcServerHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

pub fn spawn_ipc_server<H: IpcHandler>(
    endpoint: String,
    handler: Arc<H>,
) -> std::io::Result<IpcServerHandle> {
    let shutdown = Arc::new(AtomicBool::new(false));
    let shutdown_flag = Arc::clone(&shutdown);

    let join = std::thread::Builder::new()
        .name("cedryu-ipc".to_string())
        .spawn(move || {
            if let Err(err) = platform::serve(&endpoint, handler, shutdown_flag) {
                tracing::error!(%err, "IPC server terminated with error");
            }
        })?;

    Ok(IpcServerHandle {
        shutdown,
        join: Some(join),
    })
}

fn handle_stream<S, H>(stream: S, handler: &H)
where
    S: Read + Write,
    H: IpcHandler,
{
    let shared = Arc::new(Mutex::new(stream));
    struct SharedStream<S>(Arc<Mutex<S>>);
    impl<S: Read> Read for SharedStream<S> {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            self.0.lock().expect("ipc stream lock").read(buf)
        }
    }
    impl<S: Write> Write for SharedStream<S> {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.lock().expect("ipc stream lock").write(buf)
        }
        fn flush(&mut self) -> std::io::Result<()> {
            self.0.lock().expect("ipc stream lock").flush()
        }
    }

    let mut reader = BufReader::new(SharedStream(Arc::clone(&shared)));
    let mut writer = SharedStream(shared);

    loop {
        let req: IpcRequest = match read_frame(&mut reader) {
            Ok(req) => req,
            Err(IpcError::Disconnected) => break,
            Err(err) => {
                tracing::debug!(%err, "IPC request read failed");
                let resp = IpcResponse::err(0, IpcErrorCode::InvalidRequest, err.to_string());
                let _ = write_frame(&mut writer, &resp);
                break;
            }
        };

        let resp = if req.version != IPC_PROTOCOL_VERSION {
            IpcResponse::err(
                req.id,
                IpcErrorCode::VersionMismatch,
                format!(
                    "protocol version {} unsupported; expected {}",
                    req.version, IPC_PROTOCOL_VERSION
                ),
            )
        } else {
            match req.command {
                IpcCommand::GetStatus => {
                    IpcResponse::ok(req.id, IpcPayload::Status(handler.get_status()))
                }
                IpcCommand::GetInputSnapshot { slot } => IpcResponse::ok(
                    req.id,
                    IpcPayload::InputSnapshot {
                        slot,
                        input: handler.get_input_snapshot(slot),
                    },
                ),
                IpcCommand::ToggleMouse { enabled } => {
                    let mouse_enabled = handler.toggle_mouse(enabled);
                    IpcResponse::ok(req.id, IpcPayload::MouseToggled { mouse_enabled })
                }
                IpcCommand::Heartbeat => {
                    handler.heartbeat();
                    IpcResponse::ok(req.id, IpcPayload::Ack)
                }
            }
        };

        if let Err(err) = write_frame(&mut writer, &resp) {
            tracing::debug!(%err, "IPC response write failed");
            break;
        }
    }
}

#[cfg(windows)]
mod platform {
    use super::{handle_stream, IpcHandler};
    use std::ffi::OsStr;
    use std::io::{Read, Write};
    use std::mem::{size_of, zeroed};
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::{null, null_mut};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use windows_sys::Win32::Foundation::{
        CloseHandle, GetLastError, LocalFree, ERROR_BROKEN_PIPE, ERROR_INSUFFICIENT_BUFFER,
        ERROR_IO_PENDING, ERROR_PIPE_CONNECTED, HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0,
        WAIT_TIMEOUT,
    };
    use windows_sys::Win32::Security::Authorization::{
        ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
    };
    use windows_sys::Win32::Security::{
        GetTokenInformation, TokenUser, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY,
        TOKEN_USER,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        FlushFileBuffers, ReadFile, WriteFile, FILE_FLAG_OVERLAPPED,
    };
    use windows_sys::Win32::System::IO::{CancelIo, GetOverlappedResult, OVERLAPPED};
    use windows_sys::Win32::Storage::FileSystem::PIPE_ACCESS_DUPLEX;
    use windows_sys::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe,
        PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES,
        PIPE_WAIT,
    };
    use windows_sys::Win32::System::Threading::{
        CreateEventW, GetCurrentProcess, OpenProcessToken, WaitForSingleObject,
    };

    struct SecurityDescriptorGuard(PSECURITY_DESCRIPTOR);
    impl Drop for SecurityDescriptorGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    LocalFree(self.0);
                }
            }
        }
    }

    struct PipeConnection {
        handle: HANDLE,
    }

    impl Drop for PipeConnection {
        fn drop(&mut self) {
            unsafe {
                FlushFileBuffers(self.handle);
                DisconnectNamedPipe(self.handle);
                CloseHandle(self.handle);
            }
        }
    }

    impl Read for PipeConnection {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            let event = unsafe { CreateEventW(null(), 1, 0, null()) };
            if event.is_null() {
                return Err(std::io::Error::last_os_error());
            }
            let mut overlapped: OVERLAPPED = unsafe { zeroed() };
            overlapped.hEvent = event;
            let mut read_bytes = 0u32;

            let ok = unsafe {
                ReadFile(
                    self.handle,
                    buf.as_mut_ptr(),
                    buf.len().min(u32::MAX as usize) as u32,
                    &mut read_bytes,
                    &mut overlapped,
                )
            };
            let res = if ok != 0 {
                Ok(read_bytes as usize)
            } else {
                let err = unsafe { GetLastError() };
                if err == ERROR_IO_PENDING {
                    let mut transferred = 0u32;
                    let ov_ok =
                        unsafe { GetOverlappedResult(self.handle, &overlapped, &mut transferred, 1) };
                    if ov_ok != 0 {
                        Ok(transferred as usize)
                    } else {
                        let ov_err = unsafe { GetLastError() };
                        if ov_err == ERROR_BROKEN_PIPE {
                            Ok(0)
                        } else {
                            Err(std::io::Error::from_raw_os_error(ov_err as i32))
                        }
                    }
                } else if err == ERROR_BROKEN_PIPE {
                    Ok(0)
                } else {
                    Err(std::io::Error::from_raw_os_error(err as i32))
                }
            };
            unsafe { CloseHandle(event) };
            res
        }
    }

    impl Write for PipeConnection {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            let event = unsafe { CreateEventW(null(), 1, 0, null()) };
            if event.is_null() {
                return Err(std::io::Error::last_os_error());
            }
            let mut overlapped: OVERLAPPED = unsafe { zeroed() };
            overlapped.hEvent = event;
            let mut written = 0u32;

            let ok = unsafe {
                WriteFile(
                    self.handle,
                    buf.as_ptr(),
                    buf.len().min(u32::MAX as usize) as u32,
                    &mut written,
                    &mut overlapped,
                )
            };
            let res = if ok != 0 {
                Ok(written as usize)
            } else {
                let err = unsafe { GetLastError() };
                if err == ERROR_IO_PENDING {
                    let mut transferred = 0u32;
                    let ov_ok =
                        unsafe { GetOverlappedResult(self.handle, &overlapped, &mut transferred, 1) };
                    if ov_ok != 0 {
                        Ok(transferred as usize)
                    } else {
                        Err(std::io::Error::last_os_error())
                    }
                } else {
                    Err(std::io::Error::from_raw_os_error(err as i32))
                }
            };
            unsafe { CloseHandle(event) };
            res
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// Builds a protected DACL allowing Generic All ONLY to NT AUTHORITY\SYSTEM and current user SID.
    fn build_strict_dacl() -> std::io::Result<SecurityDescriptorGuard> {
        let mut token: HANDLE = null_mut();
        if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
            return Err(std::io::Error::last_os_error());
        }

        let mut needed = 0u32;
        unsafe {
            GetTokenInformation(token, TokenUser, null_mut(), 0, &mut needed);
        }
        let err = unsafe { GetLastError() };
        if err != ERROR_INSUFFICIENT_BUFFER || needed == 0 {
            unsafe { CloseHandle(token) };
            return Err(std::io::Error::from_raw_os_error(err as i32));
        }

        let mut buf = vec![0u8; needed as usize];
        let ok = unsafe {
            GetTokenInformation(
                token,
                TokenUser,
                buf.as_mut_ptr() as *mut _,
                needed,
                &mut needed,
            )
        };
        unsafe { CloseHandle(token) };
        if ok == 0 {
            return Err(std::io::Error::last_os_error());
        }

        let token_user = unsafe { &*(buf.as_ptr() as *const TOKEN_USER) };
        let mut sid_ptr: *mut u16 = null_mut();
        if unsafe { ConvertSidToStringSidW(token_user.User.Sid, &mut sid_ptr) } == 0 {
            return Err(std::io::Error::last_os_error());
        }

        let sid_string = unsafe {
            let mut len = 0usize;
            while *sid_ptr.add(len) != 0 {
                len += 1;
            }
            let slice = std::slice::from_raw_parts(sid_ptr, len);
            let s = String::from_utf16_lossy(slice);
            LocalFree(sid_ptr as *mut _);
            s
        };

        let sddl = format!("D:P(A;;GA;;;SY)(A;;GA;;;{sid_string})");
        let sddl_wide: Vec<u16> = OsStr::new(&sddl)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();

        let mut sd: PSECURITY_DESCRIPTOR = null_mut();
        if unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl_wide.as_ptr(),
                SDDL_REVISION_1,
                &mut sd,
                null_mut(),
            )
        } == 0
        {
            return Err(std::io::Error::last_os_error());
        }

        Ok(SecurityDescriptorGuard(sd))
    }

    pub fn serve<H: IpcHandler>(
        endpoint: &str,
        handler: Arc<H>,
        shutdown: Arc<AtomicBool>,
    ) -> std::io::Result<()> {
        let pipe_wide: Vec<u16> = OsStr::new(endpoint)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();

        let sd_guard = build_strict_dacl()?;
        let sa = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: sd_guard.0,
            bInheritHandle: 0,
        };

        let connect_event = unsafe { CreateEventW(null(), 1, 0, null()) };
        if connect_event.is_null() {
            return Err(std::io::Error::last_os_error());
        }

        tracing::info!(%endpoint, "Windows Named Pipe IPC listening (strict user+SYSTEM DACL)");

        while !shutdown.load(Ordering::Acquire) {
            let pipe = unsafe {
                CreateNamedPipeW(
                    pipe_wide.as_ptr(),
                    PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED,
                    PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                    PIPE_UNLIMITED_INSTANCES,
                    4096,
                    4096,
                    0,
                    &sa,
                )
            };
            if pipe == INVALID_HANDLE_VALUE {
                let err = std::io::Error::last_os_error();
                unsafe { CloseHandle(connect_event) };
                return Err(err);
            }

            let mut overlapped: OVERLAPPED = unsafe { zeroed() };
            overlapped.hEvent = connect_event;

            let connected = unsafe { ConnectNamedPipe(pipe, &mut overlapped) } != 0;
            let ready = if connected {
                true
            } else {
                let err = unsafe { GetLastError() };
                if err == ERROR_PIPE_CONNECTED {
                    true
                } else if err == ERROR_IO_PENDING {
                    loop {
                        let wait = unsafe { WaitForSingleObject(connect_event, 200) };
                        if wait == WAIT_OBJECT_0 {
                            let mut dummy = 0u32;
                            break unsafe { GetOverlappedResult(pipe, &overlapped, &mut dummy, 0) }
                                != 0;
                        } else if wait == WAIT_TIMEOUT {
                            if shutdown.load(Ordering::Acquire) {
                                unsafe { CancelIo(pipe) };
                                break false;
                            }
                        } else {
                            break false;
                        }
                    }
                } else {
                    false
                }
            };

            if !ready {
                unsafe { CloseHandle(pipe) };
                continue;
            }

            let h = Arc::clone(&handler);
            let pipe_raw = pipe as usize;
            std::thread::spawn(move || {
                let conn = PipeConnection { handle: pipe_raw as _ };
                handle_stream(conn, h.as_ref());
            });
        }

        unsafe { CloseHandle(connect_event) };
        Ok(())
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use super::{handle_stream, IpcHandler};
    use std::fs;
    use std::mem::{size_of, zeroed};
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::io::AsRawFd;
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::Path;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::time::Duration;

    fn verify_peer_uid(stream: &UnixStream) -> std::io::Result<()> {
        let mut cred: libc::ucred = unsafe { zeroed() };
        let mut len = size_of::<libc::ucred>() as libc::socklen_t;
        let rc = unsafe {
            libc::getsockopt(
                stream.as_raw_fd(),
                libc::SOL_SOCKET,
                libc::SO_PEERCRED,
                (&mut cred as *mut libc::ucred) as *mut libc::c_void,
                &mut len,
            )
        };
        if rc != 0 {
            return Err(std::io::Error::last_os_error());
        }
        let my_uid = unsafe { libc::geteuid() };
        if cred.uid != my_uid && cred.uid != 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                format!("unauthorized peer uid {}", cred.uid),
            ));
        }
        Ok(())
    }

    pub fn serve<H: IpcHandler>(
        endpoint: &str,
        handler: Arc<H>,
        shutdown: Arc<AtomicBool>,
    ) -> std::io::Result<()> {
        let path = Path::new(endpoint);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        if path.exists() {
            let _ = fs::remove_file(path);
        }

        let listener = UnixListener::bind(path)?;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
        listener.set_nonblocking(true)?;

        tracing::info!(%endpoint, "Linux Unix Socket IPC listening (0600 + SO_PEERCRED)");

        while !shutdown.load(Ordering::Acquire) {
            match listener.accept() {
                Ok((stream, _)) => {
                    if let Err(err) = verify_peer_uid(&stream) {
                        tracing::warn!(%err, "rejected unauthorized IPC peer");
                        continue;
                    }
                    let _ = stream.set_nonblocking(false);
                    let h = Arc::clone(&handler);
                    std::thread::spawn(move || handle_stream(stream, h.as_ref()));
                }
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(100));
                }
                Err(err) => return Err(err),
            }
        }

        let _ = fs::remove_file(path);
        Ok(())
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod platform {
    use super::IpcHandler;
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;

    pub fn serve<H: IpcHandler>(
        _endpoint: &str,
        _handler: Arc<H>,
        _shutdown: Arc<AtomicBool>,
    ) -> std::io::Result<()> {
        Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "IPC server unsupported on this OS",
        ))
    }
}
