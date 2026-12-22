//! What the process that reads a file may still do, once it is confined.
//!
//! It runs as the same user as the server: without this, a file that takes
//! over a library could open the database and the master key, and send them
//! away. Nothing here can be undone by the process, nor by what it starts.

/// What the system refuses to the reader, as tried by the reader itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Isolation {
    /// The files of the server cannot be opened.
    pub files: bool,
    /// No connection can be opened, of any kind.
    pub network: bool,
}

impl Isolation {
    pub fn is_whole(self) -> bool {
        self.files && self.network
    }

    /// Tries what must be refused.
    pub(crate) fn observe() -> Self {
        let refused = |error: Option<std::io::Error>| {
            error.is_some_and(|e| e.kind() == std::io::ErrorKind::PermissionDenied)
        };
        Self {
            // Everybody may list it, so only the isolation can refuse.
            files: refused(std::fs::read_dir("/").err()),
            network: refused(std::net::UdpSocket::bind("127.0.0.1:0").err()),
        }
    }
}

/// Confines this process and everything it starts. Call it before any thread.
/// A system that cannot do a part of it leaves that part out:
/// [`Isolation::observe`] tells.
#[cfg(target_os = "linux")]
pub(crate) fn confine(ocr: Option<&crate::Ocr>) {
    // In this order: the first one opens files, and the second one is refused
    // to a process that could still gain rights.
    let _ = linux::confine_files(ocr);
    let _ = linux::refuse_calls();
}

#[cfg(not(target_os = "linux"))]
pub(crate) fn confine(_: Option<&crate::Ocr>) {}

#[cfg(target_os = "linux")]
mod linux {
    use std::collections::BTreeMap;
    use std::path::{Path, PathBuf};

    use landlock::{
        path_beneath_rules, Access, AccessFs, AccessNet, BitFlags, Ruleset, RulesetAttr,
        RulesetCreatedAttr, RulesetError, Scope, ABI,
    };
    use seccompiler::{
        BpfProgram, SeccompAction, SeccompCmpArgLen, SeccompCmpOp, SeccompCondition, SeccompFilter,
        SeccompRule,
    };

    use crate::Ocr;

    /// Programs and libraries of the system. Nothing in there is secret.
    const SYSTEM: [&str; 5] = ["/usr", "/bin", "/lib", "/lib64", "/etc/ld.so.cache"];
    /// Folders that an administrator named for tesseract.
    const NAMED: [&str; 2] = ["TESSDATA_PREFIX", "LD_LIBRARY_PATH"];

    /// Landlock: no file, except what tesseract needs when it is used. Newer
    /// rights are left out by the kernels that do not know them.
    pub fn confine_files(ocr: Option<&Ocr>) -> Result<(), RulesetError> {
        let newest = ABI::V6;
        let read = AccessFs::from_read(newest);
        let rules = Ruleset::default()
            .handle_access(AccessFs::from_all(newest))?
            .handle_access(AccessNet::from_all(newest))?
            .scope(Scope::from_all(newest))?
            .create()?;
        let open = ocr.map(needed_by).unwrap_or_default();
        let null: BitFlags<AccessFs> = AccessFs::ReadFile | AccessFs::WriteFile;
        let nulls: &[&str] = if open.is_empty() { &[] } else { &["/dev/null"] };
        rules
            // Folders that do not exist are skipped.
            .add_rules(path_beneath_rules(open, read))?
            .add_rules(path_beneath_rules(nulls, null))?
            .restrict_self()?;
        Ok(())
    }

    /// Empty when tesseract is not installed.
    fn needed_by(ocr: &Ocr) -> Vec<PathBuf> {
        // The program alone, not its folder: that one may hold anything.
        let program = if ocr.program.components().count() > 1 {
            Some(ocr.program.clone()).filter(|program| program.is_file())
        } else {
            let path = std::env::var_os("PATH").unwrap_or_default();
            std::env::split_paths(&path)
                .map(|folder| folder.join(&ocr.program))
                .find(|program| program.is_file())
        };
        let Some(program) = program else {
            return Vec::new();
        };
        let mut open = vec![program];
        open.extend(SYSTEM.iter().map(PathBuf::from));
        for name in NAMED {
            let value = std::env::var_os(name).unwrap_or_default();
            // An empty or a relative name would mean the folder of the server.
            let folders = std::env::split_paths(&value).filter(|path| path.is_absolute());
            open.extend(folders.filter(|path| path != Path::new("/")));
        }
        open
    }

    /// fchmodat2 (Linux 6.6) has the same number on every architecture, but
    /// libc only names it on some of them, x86_64 included and aarch64 not.
    const SYS_FCHMODAT2: libc::c_long = 452;

    /// Seccomp: what Landlock does not cover, or only on recent kernels.
    pub fn refuse_calls() -> Result<(), Box<dyn std::error::Error>> {
        let refused = [
            // Also UDP and the sockets of other programs, such as Docker.
            libc::SYS_socket,
            // Another way to open files and connections.
            libc::SYS_io_uring_setup,
            libc::SYS_truncate,
            libc::SYS_ptrace,
            libc::SYS_process_vm_readv,
            libc::SYS_process_vm_writev,
            // The server stops the group of the reader. What left it would
            // stay, and keep the server waiting for the end of the answer.
            libc::SYS_setpgid,
            libc::SYS_setsid,
            // The reader is the same user as the server, so it could stop it
            // or freeze it. Landlock only covers this from Linux 6.12. It also
            // keeps the reader from stopping tesseract: the server does it,
            // with the whole group.
            libc::SYS_kill,
            libc::SYS_tkill,
            libc::SYS_tgkill,
            libc::SYS_rt_sigqueueinfo,
            libc::SYS_rt_tgsigqueueinfo,
            libc::SYS_pidfd_send_signal,
            libc::SYS_pidfd_getfd,
            // The same with less noise: a server that gets no processor.
            libc::SYS_setpriority,
            libc::SYS_ioprio_set,
            libc::SYS_sched_setaffinity,
            libc::SYS_sched_setattr,
            libc::SYS_sched_setparam,
            libc::SYS_sched_setscheduler,
            // Rights, owner and dates of a file change without opening it, so
            // Landlock does not see them: the key readable by every account,
            // or the database closed to the server itself.
            libc::SYS_fchmod,
            libc::SYS_fchmodat,
            SYS_FCHMODAT2,
            libc::SYS_fchown,
            libc::SYS_fchownat,
            libc::SYS_utimensat,
            libc::SYS_setxattr,
            libc::SYS_lsetxattr,
            libc::SYS_removexattr,
            libc::SYS_lremovexattr,
        ];
        // The older names of the same calls, where they exist.
        #[cfg(target_arch = "x86_64")]
        let refused = refused.into_iter().chain([
            libc::SYS_chmod,
            libc::SYS_chown,
            libc::SYS_lchown,
            libc::SYS_utime,
            libc::SYS_utimes,
            libc::SYS_futimesat,
        ]);
        /// The same calls under their second number, on x86_64.
        const X32: i64 = 0x4000_0000;
        let always = refused.into_iter().map(|call| (call, Vec::new()));
        // Refused for some arguments only.
        let sometimes = [
            // A limit of processor time on another process is a signal too.
            // Zero is the reader itself.
            (libc::SYS_prlimit64, vec![argument(0, SeccompCmpOp::Ne, 0)?]),
            // A file can send any signal to any process when it is ready.
            (
                libc::SYS_fcntl,
                [libc::F_SETOWN, F_SETOWN_EX, F_SETSIG]
                    .into_iter()
                    .map(|command| argument(1, SeccompCmpOp::Eq, command))
                    .collect::<Result<_, _>>()?,
            ),
        ];
        let filter = SeccompFilter::new(
            always
                .chain(sometimes)
                .flat_map(|(call, rules)| [(call, rules.clone()), (call | X32, rules)])
                .collect::<BTreeMap<_, _>>(),
            SeccompAction::Allow,
            SeccompAction::Errno(libc::EACCES as u32),
            std::env::consts::ARCH.try_into()?,
        )?;
        let program: BpfProgram = filter.try_into()?;
        Ok(seccompiler::apply_filter(&program)?)
    }

    /// From `asm-generic/fcntl.h`, not in the `libc` crate.
    const F_SETSIG: libc::c_int = 10;
    const F_SETOWN_EX: libc::c_int = 15;

    /// A call whose argument at this place, read as the kernel reads it on 32
    /// bits, compares like this.
    fn argument(
        place: u8,
        operator: SeccompCmpOp,
        value: libc::c_int,
    ) -> Result<SeccompRule, seccompiler::BackendError> {
        let value = u64::from(value.unsigned_abs());
        let condition = SeccompCondition::new(place, SeccompCmpArgLen::Dword, operator, value)?;
        SeccompRule::new(vec![condition])
    }

    #[cfg(all(test, target_arch = "x86_64"))]
    #[test]
    fn fchmodat2_has_the_number_libc_gives_where_it_names_it() {
        assert_eq!(SYS_FCHMODAT2, libc::SYS_fchmodat2);
    }
}
