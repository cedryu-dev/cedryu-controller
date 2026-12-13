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
    default_ipc_endpoint, read_frame, write_frame, IpcError, IpcRequest, IpcResponse,
};
use std::io::{BufReader, Read, Write};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ClientError {
    #[error("failed to connect to cedryu-core IPC at {endpoint}: {source}")]
    Connect {
        endpoint: String,
        #[source]
        source: std::io::Error,
    },
    #[error("IPC protocol error: {0}")]
    Ipc(#[from] IpcError),
}

pub fn send_request(endpoint: Option<&str>, request: &IpcRequest) -> Result<IpcResponse, ClientError> {
    let target = endpoint
        .map(ToOwned::to_owned)
        .unwrap_or_else(default_ipc_endpoint);
    let mut stream = connect(&target).map_err(|source| ClientError::Connect {
        endpoint: target,
        source,
    })?;

    write_frame(&mut stream, request)?;
    let mut reader = BufReader::new(stream);
    let response: IpcResponse = read_frame(&mut reader)?;
    Ok(response)
}

#[cfg(windows)]
mod platform {
    use super::*;
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::null_mut;
    use windows_sys::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_PIPE_BUSY, GENERIC_READ, GENERIC_WRITE, HANDLE,
        INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, ReadFile, WriteFile, FILE_ATTRIBUTE_NORMAL, OPEN_EXISTING,
    };
    use windows_sys::Win32::System::Pipes::WaitNamedPipeW;

    pub struct PipeStream {
        handle: HANDLE,
    }

    impl Drop for PipeStream {
        fn drop(&mut self) {
            if self.handle != INVALID_HANDLE_VALUE && !self.handle.is_null() {
                unsafe {
                    CloseHandle(self.handle);
                }
            }
        }
    }

    impl Read for PipeStream {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            let mut bytes_read: u32 = 0;
            let ok = unsafe {
                ReadFile(
                    self.handle,
                    buf.as_mut_ptr(),
                    buf.len().min(u32::MAX as usize) as u32,
                    &mut bytes_read,
                    null_mut(),
                )
            };
            if ok == 0 {
                let err = std::io::Error::last_os_error();
                if err.raw_os_error() == Some(109) {
                    // ERROR_BROKEN_PIPE => clean EOF
                    return Ok(0);
                }
                return Err(err);
            }
            Ok(bytes_read as usize)
        }
    }

    impl Write for PipeStream {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            let mut bytes_written: u32 = 0;
            let ok = unsafe {
                WriteFile(
                    self.handle,
                    buf.as_ptr(),
                    buf.len().min(u32::MAX as usize) as u32,
                    &mut bytes_written,
                    null_mut(),
                )
            };
            if ok == 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(bytes_written as usize)
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    pub fn connect(endpoint: &str) -> std::io::Result<PipeStream> {
        let wide: Vec<u16> = OsStr::new(endpoint)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();

        for _ in 0..3 {
            let handle = unsafe {
                CreateFileW(
                    wide.as_ptr(),
                    GENERIC_READ | GENERIC_WRITE,
                    0,
                    null_mut(),
                    OPEN_EXISTING,
                    FILE_ATTRIBUTE_NORMAL,
                    null_mut(),
                )
            };
            if handle != INVALID_HANDLE_VALUE {
                return Ok(PipeStream { handle });
            }
            let err_code = unsafe { GetLastError() };
            if err_code == ERROR_PIPE_BUSY {
                unsafe {
                    WaitNamedPipeW(wide.as_ptr(), 1000);
                }
                continue;
            }
            return Err(std::io::Error::from_raw_os_error(err_code as i32));
        }

        Err(std::io::Error::new(
            std::io::ErrorKind::TimedOut,
            "named pipe busy",
        ))
    }
}

#[cfg(unix)]
mod platform {
    use std::os::unix::net::UnixStream;

    pub fn connect(endpoint: &str) -> std::io::Result<UnixStream> {
        UnixStream::connect(endpoint)
    }
}

#[cfg(not(any(windows, unix)))]
mod platform {
    pub fn connect(_endpoint: &str) -> std::io::Result<std::io::Empty> {
        Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "IPC client is unsupported on this OS",
        ))
    }
}

use platform::connect;
