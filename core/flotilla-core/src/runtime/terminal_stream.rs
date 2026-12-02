//! Ordered, bounded binary PTY stream for attaching terminal UIs (`TerminalController`)
//! without routing raw PTY bytes through the JSON `Event` bus.

use std::collections::HashMap;
use std::ffi::CString;
use std::os::fd::RawFd;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Error))]
pub enum TerminalStreamError {
    FailedToOpenPty { message: String },
    InvalidPath { message: String },
    AlreadyDetached,
}

impl std::fmt::Display for TerminalStreamError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::FailedToOpenPty { message } => write!(f, "Failed to open PTY: {message}"),
            Self::InvalidPath { message } => write!(f, "Invalid path or argument: {message}"),
            Self::AlreadyDetached => write!(f, "Terminal stream is already detached"),
        }
    }
}

impl std::error::Error for TerminalStreamError {}

#[cfg_attr(feature = "ffi", uniffi::export(with_foreign))]
pub trait TerminalStreamSink: Send + Sync {
    fn on_output(&self, data: Vec<u8>);
    fn on_exit(&self, exit_code: i32);
}

#[cfg_attr(feature = "ffi", derive(uniffi::Object))]
pub struct CoreTerminalStream {
    master_fd: Mutex<Option<RawFd>>,
    child_pid: libc::pid_t,
    running: Arc<AtomicBool>,
    detached: Arc<AtomicBool>,
    last_input_ms: Mutex<Option<i64>>,
    last_resize_ms: Mutex<Option<i64>>,
    reader: Mutex<Option<JoinHandle<()>>>,
}

fn now_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg_attr(feature = "ffi", uniffi::export)]
impl CoreTerminalStream {
    #[cfg_attr(feature = "ffi", uniffi::constructor)]
    pub fn attach(
        executable: String,
        arguments: Vec<String>,
        environment: HashMap<String, String>,
        working_directory: String,
        cols: u16,
        rows: u16,
        sink: Arc<dyn TerminalStreamSink>,
    ) -> Result<Arc<Self>, TerminalStreamError> {
        let exe_c = CString::new(executable.clone())
            .map_err(|e| TerminalStreamError::InvalidPath { message: e.to_string() })?;
        let cwd_c = CString::new(working_directory)
            .map_err(|e| TerminalStreamError::InvalidPath { message: e.to_string() })?;

        let mut argv_c = Vec::with_capacity(arguments.len() + 1);
        argv_c.push(exe_c.clone());
        for arg in arguments {
            argv_c.push(
                CString::new(arg)
                    .map_err(|e| TerminalStreamError::InvalidPath { message: e.to_string() })?,
            );
        }
        let mut argv_ptrs: Vec<*const libc::c_char> = argv_c.iter().map(|s| s.as_ptr()).collect();
        argv_ptrs.push(std::ptr::null());

        // Merge current environment with overrides before forkpty for async-signal safety.
        let mut merged_env: HashMap<String, String> = std::env::vars().collect();
        for (k, v) in environment {
            merged_env.insert(k, v);
        }
        let mut env_c = Vec::with_capacity(merged_env.len());
        for (k, v) in merged_env {
            if let Ok(entry) = CString::new(format!("{k}={v}")) {
                env_c.push(entry);
            }
        }
        let mut env_ptrs: Vec<*const libc::c_char> = env_c.iter().map(|s| s.as_ptr()).collect();
        env_ptrs.push(std::ptr::null());

        let mut ws = libc::winsize {
            ws_row: rows.max(1),
            ws_col: cols.max(1),
            ws_xpixel: 0,
            ws_ypixel: 0,
        };
        let mut master_fd: RawFd = -1;

        let pid = unsafe {
            libc::forkpty(
                &mut master_fd,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut ws,
            )
        };
        if pid < 0 {
            return Err(TerminalStreamError::FailedToOpenPty {
                message: std::io::Error::last_os_error().to_string(),
            });
        }
        if pid == 0 {
            unsafe {
                let _ = libc::chdir(cwd_c.as_ptr());
                #[cfg(target_os = "macos")]
                {
                    unsafe extern "C" {
                        static mut environ: *mut *mut libc::c_char;
                    }
                    environ = env_ptrs.as_ptr() as *mut *mut libc::c_char;
                    libc::execvp(exe_c.as_ptr(), argv_ptrs.as_ptr());
                }
                #[cfg(not(target_os = "macos"))]
                {
                    libc::execve(exe_c.as_ptr(), argv_ptrs.as_ptr(), env_ptrs.as_ptr());
                }
                libc::_exit(127);
            }
        }

        let running = Arc::new(AtomicBool::new(true));
        let detached = Arc::new(AtomicBool::new(false));
        let stream = Arc::new(Self {
            master_fd: Mutex::new(Some(master_fd)),
            child_pid: pid,
            running: running.clone(),
            detached: detached.clone(),
            last_input_ms: Mutex::new(None),
            last_resize_ms: Mutex::new(None),
            reader: Mutex::new(None),
        });

        let weak = Arc::downgrade(&stream);
        let reader = std::thread::Builder::new()
            .name("flotilla-pty-reader".into())
            .spawn(move || {
                let mut buf = [0u8; 4096];
                loop {
                    let n = unsafe {
                        libc::read(master_fd, buf.as_mut_ptr() as *mut libc::c_void, buf.len())
                    };
                    if n > 0 {
                        sink.on_output(buf[..n as usize].to_vec());
                    } else if n == 0 {
                        break;
                    } else {
                        let err = std::io::Error::last_os_error();
                        if err.raw_os_error() == Some(libc::EINTR) {
                            continue;
                        }
                        break;
                    }
                }

                if let Some(s) = weak.upgrade() {
                    if let Some(fd) = s.master_fd.lock().unwrap_or_else(|e| e.into_inner()).take() {
                        unsafe {
                            libc::close(fd);
                        }
                    }
                } else {
                    unsafe {
                        libc::close(master_fd);
                    }
                }

                let mut status: libc::c_int = 0;
                unsafe {
                    libc::waitpid(pid, &mut status, 0);
                }
                let exit_code = if libc::WIFEXITED(status) {
                    libc::WEXITSTATUS(status)
                } else if libc::WIFSIGNALED(status) {
                    128 + libc::WTERMSIG(status)
                } else {
                    -1
                };
                running.store(false, Ordering::SeqCst);
                if !detached.load(Ordering::SeqCst) {
                    sink.on_exit(exit_code);
                }
            })
            .map_err(|e| TerminalStreamError::FailedToOpenPty { message: e.to_string() })?;

        *stream.reader.lock().unwrap_or_else(|e| e.into_inner()) = Some(reader);
        Ok(stream)
    }

    pub fn write_input(&self, data: Vec<u8>) -> bool {
        if data.is_empty() || !self.running.load(Ordering::SeqCst) {
            return false;
        }
        let fd = {
            let guard = self.master_fd.lock().unwrap_or_else(|e| e.into_inner());
            match *guard {
                Some(fd) => fd,
                None => return false,
            }
        };
        let mut offset = 0;
        while offset < data.len() {
            let written = unsafe {
                libc::write(
                    fd,
                    data[offset..].as_ptr() as *const libc::c_void,
                    data.len() - offset,
                )
            };
            if written > 0 {
                offset += written as usize;
            } else {
                let err = std::io::Error::last_os_error();
                if err.raw_os_error() == Some(libc::EINTR) {
                    continue;
                }
                return false;
            }
        }
        *self.last_input_ms.lock().unwrap_or_else(|e| e.into_inner()) = Some(now_unix_ms());
        true
    }

    pub fn resize(&self, cols: u16, rows: u16) -> bool {
        if !self.running.load(Ordering::SeqCst) {
            return false;
        }
        let fd = {
            let guard = self.master_fd.lock().unwrap_or_else(|e| e.into_inner());
            match *guard {
                Some(fd) => fd,
                None => return false,
            }
        };
        let ws = libc::winsize {
            ws_row: rows.max(1),
            ws_col: cols.max(1),
            ws_xpixel: 0,
            ws_ypixel: 0,
        };
        let rc = unsafe { libc::ioctl(fd, libc::TIOCSWINSZ, &ws) };
        if rc == 0 {
            *self.last_resize_ms.lock().unwrap_or_else(|e| e.into_inner()) = Some(now_unix_ms());
            true
        } else {
            false
        }
    }

    pub fn detach(&self) {
        self.detached.store(true, Ordering::SeqCst);
        if self.running.load(Ordering::SeqCst) {
            unsafe {
                libc::kill(self.child_pid, libc::SIGHUP);
            }
        }
        if let Some(fd) = self.master_fd.lock().unwrap_or_else(|e| e.into_inner()).take() {
            unsafe {
                libc::close(fd);
            }
        }
        if let Some(handle) = self.reader.lock().unwrap_or_else(|e| e.into_inner()).take() {
            if handle.thread().id() != std::thread::current().id() {
                let _ = handle.join();
            }
        }
    }

    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    pub fn last_input_at_unix_ms(&self) -> Option<i64> {
        *self.last_input_ms.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn last_resize_at_unix_ms(&self) -> Option<i64> {
        *self.last_resize_ms.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl Drop for CoreTerminalStream {
    fn drop(&mut self) {
        self.detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    struct TestSink {
        out_tx: mpsc::Sender<Vec<u8>>,
        exit_tx: mpsc::Sender<i32>,
    }

    impl TerminalStreamSink for TestSink {
        fn on_output(&self, data: Vec<u8>) {
            let _ = self.out_tx.send(data);
        }

        fn on_exit(&self, exit_code: i32) {
            let _ = self.exit_tx.send(exit_code);
        }
    }

    #[test]
    fn pty_stream_writes_resizes_and_reports_exit() {
        let (out_tx, out_rx) = mpsc::channel();
        let (exit_tx, exit_rx) = mpsc::channel();
        let sink = Arc::new(TestSink { out_tx, exit_tx });

        let stream = CoreTerminalStream::attach(
            "/bin/sh".into(),
            vec!["-c".into(), "cat".into()],
            HashMap::new(),
            "/tmp".into(),
            80,
            24,
            sink,
        )
        .expect("attach pty");

        assert!(stream.is_running());
        assert!(stream.resize(120, 40));
        assert!(stream.last_resize_at_unix_ms().is_some());

        assert!(stream.write_input(b"hello-pty\n".to_vec()));
        assert!(stream.last_input_at_unix_ms().is_some());

        let mut collected = Vec::new();
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        while std::time::Instant::now() < deadline {
            if let Ok(chunk) = out_rx.recv_timeout(Duration::from_millis(100)) {
                collected.extend_from_slice(&chunk);
                if String::from_utf8_lossy(&collected).contains("hello-pty") {
                    break;
                }
            }
        }
        assert!(
            String::from_utf8_lossy(&collected).contains("hello-pty"),
            "expected echoed output, got: {:?}",
            String::from_utf8_lossy(&collected)
        );

        // Send Ctrl-D (EOF) to exit `cat`.
        assert!(stream.write_input(vec![4]));
        let code = exit_rx.recv_timeout(Duration::from_secs(3)).expect("exit callback");
        assert_eq!(code, 0);
        assert!(!stream.is_running());
    }
}
