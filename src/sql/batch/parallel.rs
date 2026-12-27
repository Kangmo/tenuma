use super::MAX_WORKERS;
use std::thread;

pub(super) fn check_limits(len: usize, workers: usize) -> Result<(), String> {
    if len == 0 || !(1..=MAX_WORKERS).contains(&workers) {
        return Err("ORA-00096: expected nonempty batch and 1..64 workers".into());
    }
    Ok(())
}

// Keep one lane on the caller. Join all started children even if an earlier
// lane fails. Read outcomes in input order so scheduling cannot reorder them.
pub(super) fn run<T: Send, R: Send>(
    inputs: impl IntoIterator<Item = T>,
    operation: impl Fn(T) -> Result<R, String> + Sync,
) -> Result<Vec<R>, String> {
    let mut lanes = inputs.into_iter();
    let first = lanes.next().ok_or("ORA-00096: no worker lanes")?;
    thread::scope(|scope| {
        let mut jobs = Vec::new();
        let mut failed = None;
        let operation = &operation;
        for lane in lanes {
            match thread::Builder::new().spawn_scoped(scope, move || operation(lane)) {
                Ok(job) => jobs.push(job),
                Err(error) => {
                    failed = Some(format!("ORA-00020: cannot start worker: {error}"));
                    break;
                }
            }
        }
        let mut outcomes = Vec::with_capacity(jobs.len() + 1);
        outcomes.push(match failed {
            Some(error) => Err(error),
            None => operation(first),
        });
        for job in jobs {
            outcomes.push(
                job.join()
                    .unwrap_or_else(|_| Err("ORA-00600: batch worker failed".into())),
            );
        }
        outcomes.into_iter().collect()
    })
}
