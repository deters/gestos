//! Lines in the log for when each of Gestos's processes starts and ends, with its process ID and
//! why, so that whoever reads the log can tell why several are running, and which is which.

/// The name a process has, as the kernel keeps it, or "unknown".
fn process_name(pid: u32) -> String {
    std::fs::read_to_string(format!("/proc/{pid}/comm"))
        .map(|name| name.trim_end().to_string())
        .unwrap_or_else(|_| "unknown".to_string())
}

/// The line for a process that started: its program, what it's for, its ID, and what started it.
pub fn started_line(program: &str, role: &str, pid: u32, parent: u32, parent_name: &str) -> String {
    format!("{program}: Started as {role}, PID {pid}, by \"{parent_name}\" (PID {parent}).")
}

/// Logs that this process started, and what for.
pub fn started(program: &str, role: &str) {
    let parent = std::os::unix::process::parent_id();
    println!("{}", started_line(program, role, std::process::id(), parent, &process_name(parent)));
}

/// Logs that this process is ending, and why.
pub fn exiting(program: &str, why: &str) {
    println!("{program}: Exiting, PID {}: {why}.", std::process::id());
}

/// Logs why this process ends, and ends it with this status.
pub fn exit(program: &str, status: i32, why: &str) -> ! {
    exiting(program, why);
    std::process::exit(status)
}

/// The start of the line written when a signal ends the process, set once before the handler is.
static mut SIGNAL_LINE: [u8; 160] = [0; 160];
static SIGNAL_LINE_LENGTH: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Writes a number in decimal at the start of `out`, returning how many bytes it took. Safe in a
/// signal handler, as it doesn't allocate.
fn write_number(mut number: u64, out: &mut [u8]) -> usize {
    let mut digits = [0u8; 20];
    let mut count = 0;
    loop {
        digits[count] = b'0' + (number % 10) as u8;
        count += 1;
        number /= 10;
        if number == 0 {
            break;
        }
    }
    let count = count.min(out.len());
    for (index, digit) in digits[..count].iter().rev().enumerate() {
        out[index] = *digit;
    }
    count
}

/// The name of a signal that ends a process.
fn signal_name(signal: i32) -> &'static [u8] {
    match signal {
        libc::SIGTERM => b"SIGTERM",
        libc::SIGINT => b"SIGINT",
        libc::SIGHUP => b"SIGHUP",
        _ => b"a signal",
    }
}

extern "C" fn log_signal(signal: i32, info: *mut libc::siginfo_t, _: *mut libc::c_void) {
    let mut line = [0u8; 256];
    let start = SIGNAL_LINE_LENGTH.load(std::sync::atomic::Ordering::Relaxed);
    // Set once, before this handler was.
    let prefix = unsafe { &*std::ptr::addr_of!(SIGNAL_LINE) };
    line[..start].copy_from_slice(&prefix[..start]);
    let mut length = start;
    let name = signal_name(signal);
    line[length..length + name.len()].copy_from_slice(name);
    length += name.len();
    let sender = if info.is_null() { 0 } else { unsafe { (*info).si_pid() } };
    if sender > 0 {
        let from = b" from PID ";
        line[length..length + from.len()].copy_from_slice(from);
        length += from.len();
        length += write_number(sender as u64, &mut line[length..]);
    }
    line[length] = b'.';
    line[length + 1] = b'\n';
    length += 2;
    unsafe {
        libc::write(1, line.as_ptr().cast(), length);
        // Ends as the signal would have ended it, so whatever started it sees the same.
        libc::signal(signal, libc::SIG_DFL);
        libc::raise(signal);
    }
}

/// Logs which signal ends this process, and who sent it, as when another `gestosd` replaces it or
/// the service is stopped. The process still ends as the signal ends it.
pub fn log_signals(program: &str) {
    let prefix = format!("{program}: Exiting, PID {}: stopped by ", std::process::id());
    let length = prefix.len().min(160);
    unsafe {
        let line = &mut *std::ptr::addr_of_mut!(SIGNAL_LINE);
        line[..length].copy_from_slice(&prefix.as_bytes()[..length]);
    }
    SIGNAL_LINE_LENGTH.store(length, std::sync::atomic::Ordering::Relaxed);
    for signal in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
        unsafe {
            let mut action: libc::sigaction = std::mem::zeroed();
            action.sa_sigaction = log_signal as *const () as usize;
            action.sa_flags = libc::SA_SIGINFO;
            libc::sigemptyset(&mut action.sa_mask);
            libc::sigaction(signal, &action, std::ptr::null_mut());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_start_says_what_for_and_what_started_it() {
        assert_eq!(
            started_line("gestosd", "the gestures daemon", 812, 1, "systemd"),
            "gestosd: Started as the gestures daemon, PID 812, by \"systemd\" (PID 1)."
        );
    }

    #[test]
    fn numbers_are_written_in_full() {
        let mut out = [0u8; 20];
        let length = write_number(40213, &mut out);
        assert_eq!(&out[..length], b"40213");
        assert_eq!(write_number(0, &mut out), 1);
        assert_eq!(out[0], b'0');
    }

    #[test]
    fn a_signal_ends_the_process_with_a_line_saying_who_sent_it() {
        // In a child, which the signal ends.
        let program = std::env::current_exe().unwrap();
        if std::env::var_os("GESTOS_SIGNAL_TEST").is_some() {
            log_signals("gestos-test");
            unsafe { libc::raise(libc::SIGTERM) };
            std::thread::sleep(std::time::Duration::from_secs(5));
            return;
        }
        let output = std::process::Command::new(program)
            .args(["--exact", "process_log::tests::a_signal_ends_the_process_with_a_line_saying_who_sent_it", "--nocapture"])
            .env("GESTOS_SIGNAL_TEST", "1")
            .output()
            .unwrap();
        use std::os::unix::process::ExitStatusExt;
        assert_eq!(output.status.signal(), Some(libc::SIGTERM));
        let text = String::from_utf8_lossy(&output.stdout);
        assert!(text.contains(": stopped by SIGTERM from PID "), "{text}");
    }
}
