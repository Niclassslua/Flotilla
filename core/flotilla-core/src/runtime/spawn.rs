//! Shared process launch. On macOS, never run Rust or Apple library code in a
//! forked child of the multithreaded app: even Command::pre_exec forces Rust's
//! fork/exec fallback, which can crash before the executable starts.

use std::io;
use std::process::Command;

#[cfg(target_os = "macos")]
pub(crate) use macos::Child;
#[cfg(not(target_os = "macos"))]
pub(crate) use std::process::Child;

/// The runner captures output and owns a process group; the owned tmux server
/// uses null stdio and retains its existing process-group behavior.
#[cfg(not(target_os = "macos"))]
pub(crate) fn spawn_child(
    cmd: &mut Command,
    capture: bool,
    input: bool,
    process_group: bool,
) -> io::Result<Child> {
    use std::process::Stdio;
    cmd.stdin(if input { Stdio::piped() } else { Stdio::null() })
        .stdout(if capture {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stderr(if capture {
            Stdio::piped()
        } else {
            Stdio::null()
        });
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        if process_group {
            cmd.process_group(0);
        }
        // Keep the existing Linux spawn semantics and clear the inherited mask
        // only in the child (the parent thread's mask must not change).
        unsafe {
            cmd.pre_exec(|| {
                let mut set = std::mem::zeroed();
                libc::sigemptyset(&mut set);
                let result = libc::pthread_sigmask(libc::SIG_SETMASK, &set, std::ptr::null_mut());
                if result == 0 {
                    Ok(())
                } else {
                    Err(io::Error::from_raw_os_error(result))
                }
            });
        }
    }
    cmd.spawn()
}

#[cfg(target_os = "macos")]
pub(crate) use macos::spawn_child;

#[cfg(target_os = "macos")]
mod macos {
    use super::*;
    use std::collections::BTreeMap;
    use std::ffi::{CString, OsStr, OsString};
    use std::fs::OpenOptions;
    use std::io::{PipeReader, PipeWriter};
    use std::mem::MaybeUninit;
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::process::ExitStatusExt;
    use std::path::{Path, PathBuf};
    use std::process::ExitStatus;
    use std::ptr;

    fn checked(code: libc::c_int) -> io::Result<()> {
        if code == 0 {
            Ok(())
        } else {
            Err(io::Error::from_raw_os_error(code))
        }
    }

    fn cstring(value: &OsStr) -> io::Result<CString> {
        CString::new(value.as_bytes()).map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))
    }

    struct Actions(libc::posix_spawn_file_actions_t);
    impl Actions {
        fn new() -> io::Result<Self> {
            let mut value = MaybeUninit::uninit();
            // SAFETY: init writes the opaque Darwin handle on success.
            unsafe {
                checked(libc::posix_spawn_file_actions_init(value.as_mut_ptr()))?;
                Ok(Self(value.assume_init()))
            }
        }
        fn dup(&mut self, fd: &impl AsRawFd, target: i32) -> io::Result<()> {
            // Keep all action sources above stdio even if the caller began with
            // a closed standard descriptor. The caller retains these clones
            // until spawn returns.
            unsafe {
                checked(libc::posix_spawn_file_actions_adddup2(
                    &mut self.0,
                    fd.as_raw_fd(),
                    target,
                ))?;
                checked(libc::posix_spawn_file_actions_addclose(
                    &mut self.0,
                    fd.as_raw_fd(),
                ))
            }
        }
    }
    impl Drop for Actions {
        fn drop(&mut self) {
            unsafe {
                libc::posix_spawn_file_actions_destroy(&mut self.0);
            }
        }
    }

    struct Attrs(libc::posix_spawnattr_t);
    impl Attrs {
        fn new(process_group: bool) -> io::Result<Self> {
            let mut value = MaybeUninit::uninit();
            unsafe {
                checked(libc::posix_spawnattr_init(value.as_mut_ptr()))?;
                let mut attrs = Self(value.assume_init());
                let mut empty = MaybeUninit::uninit();
                if libc::sigemptyset(empty.as_mut_ptr()) != 0 {
                    return Err(io::Error::last_os_error());
                }
                let mut defaults = empty.assume_init();
                checked(libc::posix_spawnattr_setsigmask(&mut attrs.0, &defaults))?;
                // Match std::process::Command: restore the default SIGPIPE
                // disposition in the child, even when the host ignores it.
                if libc::sigaddset(&mut defaults, libc::SIGPIPE) != 0 {
                    return Err(io::Error::last_os_error());
                }
                checked(libc::posix_spawnattr_setsigdefault(&mut attrs.0, &defaults))?;
                let mut flags = libc::POSIX_SPAWN_SETSIGMASK
                    | libc::POSIX_SPAWN_SETSIGDEF
                    | libc::POSIX_SPAWN_CLOEXEC_DEFAULT;
                if process_group {
                    checked(libc::posix_spawnattr_setpgroup(&mut attrs.0, 0))?;
                    flags |= libc::POSIX_SPAWN_SETPGROUP;
                }
                checked(libc::posix_spawnattr_setflags(&mut attrs.0, flags as _))?;
                Ok(attrs)
            }
        }
    }
    impl Drop for Attrs {
        fn drop(&mut self) {
            unsafe {
                libc::posix_spawnattr_destroy(&mut self.0);
            }
        }
    }

    fn child_fd(fd: &impl AsRawFd) -> io::Result<OwnedFd> {
        // A CLOEXEC clone above fd 2 makes dup2 actions independent of the
        // original standard-descriptor layout. Darwin's CLOEXEC_DEFAULT also
        // closes unrelated inherited fds in the child.
        let raw = unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_DUPFD_CLOEXEC, 3) };
        if raw < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(unsafe { OwnedFd::from_raw_fd(raw) })
    }

    pub(crate) struct Child {
        pid: libc::pid_t,
        status: Option<ExitStatus>,
        pub(crate) stdin: Option<PipeWriter>,
        pub(crate) stdout: Option<PipeReader>,
        pub(crate) stderr: Option<PipeReader>,
    }
    impl Child {
        pub(crate) fn id(&self) -> u32 {
            self.pid as u32
        }
        pub(crate) fn kill(&mut self) -> io::Result<()> {
            if self.status.is_some() {
                return Ok(());
            }
            if unsafe { libc::kill(self.pid, libc::SIGKILL) } == 0 {
                Ok(())
            } else {
                Err(io::Error::last_os_error())
            }
        }
        fn reap(&mut self, flags: i32) -> io::Result<Option<ExitStatus>> {
            if self.status.is_some() {
                return Ok(self.status);
            }
            loop {
                let mut raw = 0;
                let result = unsafe { libc::waitpid(self.pid, &mut raw, flags) };
                if result == self.pid {
                    self.status = Some(ExitStatus::from_raw(raw));
                    return Ok(self.status);
                }
                if result == 0 {
                    return Ok(None);
                }
                let err = io::Error::last_os_error();
                if err.kind() != io::ErrorKind::Interrupted {
                    return Err(err);
                }
            }
        }
        pub(crate) fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
            self.reap(libc::WNOHANG)
        }
        pub(crate) fn wait(&mut self) -> io::Result<ExitStatus> {
            drop(self.stdin.take());
            // A blocking waitpid on an owned child cannot return 0.
            self.reap(0)
                .map(|status| status.expect("blocking waitpid returned no status"))
        }
    }

    fn executable_candidates(
        program: &OsStr,
        cwd: &Path,
        env: &BTreeMap<OsString, OsString>,
    ) -> Vec<PathBuf> {
        let path = Path::new(program);
        if program.as_bytes().contains(&b'/') {
            return vec![cwd.join(path)];
        }
        // posix_spawnp searches the parent's PATH, not the supplied envp.
        // Resolve candidates against the *child's* PATH and cwd before calling
        // posix_spawn. Absolute paths also avoid Darwin's relative-path/chdir bug.
        let path = env
            .get(OsStr::new("PATH"))
            .map(OsString::as_os_str)
            .unwrap_or(OsStr::new("/usr/bin:/bin"));
        std::env::split_paths(path)
            .map(|dir| cwd.join(dir).join(program))
            .collect()
    }

    pub(crate) fn spawn_child(
        cmd: &mut Command,
        capture: bool,
        input: bool,
        process_group: bool,
    ) -> io::Result<Child> {
        let mut env: BTreeMap<OsString, OsString> = std::env::vars_os().collect();
        for (key, value) in cmd.get_envs() {
            if let Some(value) = value {
                env.insert(key.to_owned(), value.to_owned());
            } else {
                env.remove(key);
            }
        }
        let cwd = match cmd.get_current_dir() {
            Some(path) if path.is_absolute() => path.to_owned(),
            Some(path) => std::env::current_dir()?.join(path),
            None => std::env::current_dir()?,
        };
        let program = cmd.get_program();
        if program.is_empty() {
            return Err(io::Error::from_raw_os_error(libc::ENOENT));
        }
        let candidates = executable_candidates(program, &cwd, &env);
        let argv: Vec<CString> = std::iter::once(program)
            .chain(cmd.get_args())
            .map(cstring)
            .collect::<io::Result<_>>()?;
        let envp: Vec<CString> = env
            .into_iter()
            .map(|(key, value)| {
                let mut entry = key.into_encoded_bytes();
                if entry.contains(&b'=') || entry.is_empty() {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "invalid environment key",
                    ));
                }
                entry.push(b'=');
                entry.extend(value.into_encoded_bytes());
                CString::new(entry).map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))
            })
            .collect::<io::Result<_>>()?;
        let argv_ptrs: Vec<*mut libc::c_char> = argv
            .iter()
            .map(|s| s.as_ptr().cast_mut())
            .chain(std::iter::once(ptr::null_mut()))
            .collect();
        let env_ptrs: Vec<*mut libc::c_char> = envp
            .iter()
            .map(|s| s.as_ptr().cast_mut())
            .chain(std::iter::once(ptr::null_mut()))
            .collect();
        let cwd_c = cstring(cwd.as_os_str())?;

        let null = OpenOptions::new()
            .read(true)
            .write(true)
            .open("/dev/null")?;
        let (stdin_fd, stdin) = if input {
            let (read, write) = io::pipe()?;
            (child_fd(&read)?, Some(write))
        } else {
            (child_fd(&null)?, None)
        };
        let output = || -> io::Result<(OwnedFd, Option<PipeReader>)> {
            if capture {
                let (read, write) = io::pipe()?;
                Ok((child_fd(&write)?, Some(read)))
            } else {
                Ok((child_fd(&null)?, None))
            }
        };
        let (stdout_fd, stdout) = output()?;
        let (stderr_fd, stderr) = output()?;
        let mut actions = Actions::new()?;
        actions.dup(&stdin_fd, libc::STDIN_FILENO)?;
        actions.dup(&stdout_fd, libc::STDOUT_FILENO)?;
        actions.dup(&stderr_fd, libc::STDERR_FILENO)?;
        unsafe {
            checked(libc::posix_spawn_file_actions_addchdir_np(
                &mut actions.0,
                cwd_c.as_ptr(),
            ))?;
        }
        let attrs = Attrs::new(process_group)?;
        let mut denied = false;
        for candidate in candidates {
            let path = cstring(candidate.as_os_str())?;
            let mut pid = 0;
            // SAFETY: the C strings, null-terminated pointer arrays, action
            // descriptors and attrs all remain alive until posix_spawn returns.
            let mut result = unsafe {
                libc::posix_spawn(
                    &mut pid,
                    path.as_ptr(),
                    &actions.0,
                    &attrs.0,
                    argv_ptrs.as_ptr(),
                    env_ptrs.as_ptr(),
                )
            };
            // execvp used to interpret executable text files without a shebang
            // via /bin/sh. Preserve that behavior without a fork fallback.
            if result == libc::ENOEXEC {
                let shell = c"/bin/sh";
                let shell_argv: Vec<_> = [shell.as_ptr().cast_mut(), path.as_ptr().cast_mut()]
                    .into_iter()
                    .chain(argv_ptrs.iter().skip(1).copied())
                    .collect();
                result = unsafe {
                    libc::posix_spawn(
                        &mut pid,
                        shell.as_ptr(),
                        &actions.0,
                        &attrs.0,
                        shell_argv.as_ptr(),
                        env_ptrs.as_ptr(),
                    )
                };
                checked(result)?;
            }
            match result {
                0 => {
                    return Ok(Child {
                        pid,
                        status: None,
                        stdin,
                        stdout,
                        stderr,
                    });
                }
                libc::ENOENT | libc::ENOTDIR => {}
                libc::EACCES => denied = true,
                other => return Err(io::Error::from_raw_os_error(other)),
            }
        }
        Err(io::Error::from_raw_os_error(if denied {
            libc::EACCES
        } else {
            libc::ENOENT
        }))
    }
}
