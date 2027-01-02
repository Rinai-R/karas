//! Connections over named pipes, used as Unix sockets are elsewhere.
//!
//! Windows does one thing at a time with a pipe that was opened the plain way, so a read that waits
//! would hold up each write. These are opened for several at once, and each call waits for its own.

use std::io::{self, Read, Write};
use std::mem::zeroed;
use std::net::Shutdown;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::ptr::{null, null_mut};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use windows_sys::Win32::Foundation::{
    ERROR_BROKEN_PIPE, ERROR_IO_PENDING, ERROR_NO_DATA, ERROR_OPERATION_ABORTED, ERROR_PIPE_BUSY,
    ERROR_PIPE_NOT_CONNECTED, GENERIC_READ, GENERIC_WRITE, GetLastError, HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0,
    WAIT_TIMEOUT,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_OVERLAPPED, OPEN_EXISTING, ReadFile, SECURITY_IDENTIFICATION, SECURITY_SQOS_PRESENT,
    WriteFile,
};
use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows_sys::Win32::System::Pipes::WaitNamedPipeW;
use windows_sys::Win32::System::Threading::{CreateEventW, INFINITE, SetEvent, WaitForMultipleObjects, WaitForSingleObject};
use windows_sys::core::BOOL;

use super::{check, wide};

/// A connection to herdr-core. It is over once all its clones are gone.
#[derive(Debug)]
pub struct Stream(Arc<Pipe>);

#[derive(Debug)]
struct Pipe {
    handle: OwnedHandle,
    /// Set once this end hung up.
    hung_up: OwnedHandle,
    /// Milliseconds, `INFINITE` without a limit.
    read_limit: AtomicU32,
    write_limit: AtomicU32,
}

fn event() -> io::Result<OwnedHandle> {
    // SAFETY: the handle is checked before it is owned.
    unsafe {
        let event = CreateEventW(null(), 1, 0, null());
        if event.is_null() { Err(io::Error::last_os_error()) } else { Ok(OwnedHandle::from_raw_handle(event)) }
    }
}

impl Pipe {
    /// # Safety
    /// `handle` is an open pipe that nobody else owns.
    unsafe fn new(handle: HANDLE) -> io::Result<Self> {
        // SAFETY: as above.
        let handle = unsafe { OwnedHandle::from_raw_handle(handle) };
        Ok(Self { handle, hung_up: event()?, read_limit: INFINITE.into(), write_limit: INFINITE.into() })
    }

    /// Does one thing and waits for it. Nothing was read or written if the other end is gone or this
    /// one hung up.
    fn wait_for(&self, limit: &AtomicU32, begin: impl FnOnce(HANDLE, *mut OVERLAPPED) -> BOOL) -> io::Result<usize> {
        let (pipe, hung_up) = (self.handle.as_raw_handle(), self.hung_up.as_raw_handle());
        let done = event()?;
        // SAFETY: zeroed is a valid one of these. The system uses it and the buffer until the result
        // is there, which this doesn't return without.
        unsafe {
            if WaitForSingleObject(hung_up, 0) == WAIT_OBJECT_0 {
                return Ok(0);
            }
            let mut state: OVERLAPPED = zeroed();
            state.hEvent = done.as_raw_handle();
            let mut why = WAIT_OBJECT_0 + 1;
            if begin(pipe, &mut state) == 0 {
                match GetLastError() {
                    ERROR_IO_PENDING => {
                        let either = [hung_up, state.hEvent];
                        why = WaitForMultipleObjects(2, either.as_ptr(), 0, limit.load(Ordering::Relaxed));
                        if why != WAIT_OBJECT_0 + 1 {
                            CancelIoEx(pipe, &state);
                        }
                    }
                    error => return ended(error),
                }
            }
            let mut count = 0;
            // It may have been done just before it was given up.
            if GetOverlappedResult(pipe, &state, &mut count, 1) != 0 {
                return Ok(count as usize);
            }
            match GetLastError() {
                ERROR_OPERATION_ABORTED if why == WAIT_TIMEOUT => Err(io::ErrorKind::TimedOut.into()),
                ERROR_OPERATION_ABORTED => Ok(0),
                error => ended(error),
            }
        }
    }
}

fn ended(error: u32) -> io::Result<usize> {
    match error {
        ERROR_BROKEN_PIPE | ERROR_NO_DATA | ERROR_PIPE_NOT_CONNECTED => Ok(0),
        error => Err(io::Error::from_raw_os_error(error as i32)),
    }
}

impl Stream {
    pub fn connect(name: impl AsRef<Path>) -> io::Result<Self> {
        const TRIES: usize = 50;
        const EACH_MS: u32 = 100;
        let name = wide(name.as_ref().as_os_str());
        // Whoever has this name can't act as this user.
        let flags = FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION;
        for _ in 0..TRIES {
            // SAFETY: the name ends in a zero, and the handle is checked before it is owned.
            unsafe {
                let access = GENERIC_READ | GENERIC_WRITE;
                let pipe = CreateFileW(name.as_ptr(), access, 0, null(), OPEN_EXISTING, flags, null_mut());
                if pipe != INVALID_HANDLE_VALUE {
                    return Ok(Self(Arc::new(Pipe::new(pipe)?)));
                }
                if GetLastError() != ERROR_PIPE_BUSY {
                    return Err(io::Error::last_os_error());
                }
                // There is room again once the core has taken the one before.
                WaitNamedPipeW(name.as_ptr(), EACH_MS);
            }
        }
        // Nothing was told yet, so whoever asks can be sure of that.
        Err(io::ErrorKind::ConnectionRefused.into())
    }

    pub fn try_clone(&self) -> io::Result<Self> {
        Ok(Self(self.0.clone()))
    }

    /// Hangs up. What waits in any clone ends. A pipe has no way to close only one direction.
    pub fn shutdown(&self, _: Shutdown) -> io::Result<()> {
        // SAFETY: the event is open for as long as this is.
        check(unsafe { SetEvent(self.0.hung_up.as_raw_handle()) })
    }

    pub fn set_read_timeout(&self, limit: Option<Duration>) -> io::Result<()> {
        self.0.read_limit.store(millis(limit), Ordering::Relaxed);
        Ok(())
    }

    pub fn set_write_timeout(&self, limit: Option<Duration>) -> io::Result<()> {
        self.0.write_limit.store(millis(limit), Ordering::Relaxed);
        Ok(())
    }
}

fn millis(limit: Option<Duration>) -> u32 {
    limit.map_or(INFINITE, |limit| limit.as_millis().clamp(1, u128::from(INFINITE - 1)) as u32)
}

fn length(of: &[u8]) -> u32 {
    of.len().try_into().unwrap_or(u32::MAX)
}

impl Read for &Stream {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        // SAFETY: the system writes at most the length of `into`, which outlives the call.
        self.0.wait_for(&self.0.read_limit, |pipe, state| unsafe {
            ReadFile(pipe, into.as_mut_ptr(), length(into), null_mut(), state)
        })
    }
}

impl Write for &Stream {
    fn write(&mut self, from: &[u8]) -> io::Result<usize> {
        // SAFETY: the system reads at most the length of `from`, which outlives the call.
        let count = self.0.wait_for(&self.0.write_limit, |pipe, state| unsafe {
            WriteFile(pipe, from.as_ptr(), length(from), null_mut(), state)
        })?;
        if count == 0 && !from.is_empty() { Err(io::ErrorKind::BrokenPipe.into()) } else { Ok(count) }
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Read for Stream {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        (&*self).read(into)
    }
}

impl Write for Stream {
    fn write(&mut self, from: &[u8]) -> io::Result<usize> {
        (&*self).write(from)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub(crate) use listener::CoreListener;

/// Listens as a socket does.
mod listener {
    use std::collections::VecDeque;

    use parking_lot::Mutex;
    use windows_sys::Win32::Foundation::ERROR_PIPE_CONNECTED;
    use windows_sys::Win32::Storage::FileSystem::PIPE_ACCESS_DUPLEX;
    use windows_sys::Win32::System::Pipes::{ConnectNamedPipe, CreateNamedPipeW, PIPE_REJECT_REMOTE_CLIENTS, PIPE_UNLIMITED_INSTANCES};

    use super::*;

    /// As many can connect before one is accepted.
    const WAITING: usize = 8;

    pub(crate) struct CoreListener {
        name: Vec<u16>,
        waiting: Mutex<VecDeque<Waiting>>,
    }

    struct Waiting {
        pipe: Arc<Pipe>,
        /// Set once someone connected.
        _came: OwnedHandle,
        /// `None` if they did at once.
        state: Option<Box<OVERLAPPED>>,
    }

    // SAFETY: the state only has a handle and what the system keeps in there.
    unsafe impl Send for Waiting {}

    impl CoreListener {
        pub fn bind(name: impl AsRef<Path>) -> io::Result<Self> {
            let name = wide(name.as_ref().as_os_str());
            let waiting = (0..WAITING).map(|_| wait_at(&name)).collect::<io::Result<_>>()?;
            Ok(Self { name, waiting: Mutex::new(waiting) })
        }

        /// The one that connected first, as they take those that wait in their order.
        pub fn accept(&self) -> io::Result<(Stream, ())> {
            let mut waiting = self.waiting.lock();
            let first = waiting.pop_front().unwrap();
            waiting.push_back(wait_at(&self.name)?);
            drop(waiting);
            if let Some(state) = &first.state {
                let mut count = 0;
                // SAFETY: the state is the one this wait began with.
                check(unsafe { GetOverlappedResult(first.pipe.handle.as_raw_handle(), &**state, &mut count, 1) })?;
            }
            Ok((Stream(first.pipe.clone()), ()))
        }

        pub fn incoming(&self) -> impl Iterator<Item = io::Result<Stream>> + '_ {
            std::iter::from_fn(|| Some(self.accept().map(|(stream, ())| stream)))
        }
    }

    fn wait_at(name: &[u16]) -> io::Result<Waiting> {
        const ROOM: u32 = 64 * 1024;
        let came = event()?;
        // SAFETY: the name ends in a zero, the handle is checked before it is owned, and the state
        // stays where it is until the pipe is closed.
        unsafe {
            let mode = PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED;
            let pipe = CreateNamedPipeW(name.as_ptr(), mode, PIPE_REJECT_REMOTE_CLIENTS, PIPE_UNLIMITED_INSTANCES, ROOM, ROOM, 0, null());
            if pipe == INVALID_HANDLE_VALUE {
                return Err(io::Error::last_os_error());
            }
            let pipe = Arc::new(Pipe::new(pipe)?);
            let mut state: Box<OVERLAPPED> = Box::new(zeroed());
            state.hEvent = came.as_raw_handle();
            let at_once = ConnectNamedPipe(pipe.handle.as_raw_handle(), &mut *state) != 0;
            let state = match GetLastError() {
                _ if at_once => None,
                ERROR_PIPE_CONNECTED => None,
                ERROR_IO_PENDING => Some(state),
                error => return Err(io::Error::from_raw_os_error(error as i32)),
            };
            Ok(Waiting { pipe, _came: came, state })
        }
    }

    impl Drop for Waiting {
        fn drop(&mut self) {
            if let Some(state) = &self.state {
                // SAFETY: the system is through with the state once the result is there. If it was
                // accepted it already is.
                unsafe {
                    CancelIoEx(self.pipe.handle.as_raw_handle(), &**state);
                    GetOverlappedResult(self.pipe.handle.as_raw_handle(), &**state, &mut 0, 1);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;
    use crate::platform::{is_listening, socket_in};
    use crate::testing::Folder;

    #[test]
    fn a_read_that_waits_holds_up_no_write_and_ends_in_time_or_when_this_end_hangs_up() {
        let dir = Folder::new();
        let name = socket_in(&dir);
        assert!(!is_listening(&name) && Stream::connect(&name).is_err());
        let listener = CoreListener::bind(&name).unwrap();
        assert!(is_listening(&name));
        let mut here = Stream::connect(&name).unwrap();
        let (mut there, ()) = listener.accept().unwrap();

        here.set_read_timeout(Some(Duration::from_millis(100))).unwrap();
        let err = here.read(&mut [0; 8]).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::TimedOut);

        here.set_read_timeout(None).unwrap();
        let mut reads = here.try_clone().unwrap();
        let waits = std::thread::spawn(move || reads.read(&mut [0; 8]));
        std::thread::sleep(Duration::from_millis(100));
        let since = Instant::now();
        here.write_all(b"hello").unwrap();
        let mut heard = [0; 5];
        there.read_exact(&mut heard).unwrap();
        assert!(heard == *b"hello" && since.elapsed() < Duration::from_secs(2));

        here.shutdown(Shutdown::Both).unwrap();
        assert_eq!(waits.join().unwrap().unwrap(), 0);
        drop(here);
        assert_eq!(there.read(&mut [0; 8]).unwrap(), 0);
    }
}
