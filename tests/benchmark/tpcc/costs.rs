//! Only compiled for costs.sh. Keep tracing, allocation counting and timing
//! in separate processes. Never use the replay's aggregate clock in this mode.
use std::io::Write;
use std::time::Instant;

#[cfg(count_alloc)]
mod meter;
pub mod rows;

fn usage() -> libc::rusage {
    let mut result = std::mem::MaybeUninit::uninit();
    // SAFETY: getrusage initializes the entire struct on success.
    unsafe {
        assert_eq!(libc::getrusage(libc::RUSAGE_SELF, result.as_mut_ptr()), 0);
        result.assume_init()
    }
}

fn cpu(time: libc::timeval) -> i64 {
    time.tv_sec * 1_000_000 + time.tv_usec
}

pub struct Sample {
    label: String,
    before: libc::rusage,
    start: Instant,
    #[cfg(count_alloc)]
    counts: meter::Counts,
}

impl Sample {
    pub fn start(phase: &str, size: usize, reps: usize) -> Self {
        let label = format!("{phase} size={size} reps={reps}");
        let begin = format!("BEGIN {label}\n");
        let before = usage();
        std::io::stderr().write_all(begin.as_bytes()).unwrap();
        drop(begin);
        Self {
            label,
            before,
            start: Instant::now(),
            #[cfg(count_alloc)]
            counts: meter::snapshot(),
        }
    }

    pub fn finish(self) {
        #[cfg(count_alloc)]
        let counts = meter::snapshot();
        let ns = self.start.elapsed().as_nanos();
        std::io::stderr().write_all(b"END\n").unwrap();
        let after = usage();
        let user = cpu(after.ru_utime) - cpu(self.before.ru_utime);
        let kernel = cpu(after.ru_stime) - cpu(self.before.ru_stime);
        let faults = after.ru_minflt - self.before.ru_minflt;
        let switches =
            after.ru_nvcsw + after.ru_nivcsw - self.before.ru_nvcsw - self.before.ru_nivcsw;
        let total = user + kernel;
        eprint!("COST phase={} ns={ns} cpu_us={total} kernel_us={kernel} faults={faults} switches={switches}",self.label);
        #[cfg(count_alloc)]
        counts.report(self.counts);
        #[cfg(not(count_alloc))]
        eprintln!(" meter=off");
    }
}
