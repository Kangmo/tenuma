//! A turn spans SQL on a private snapshot and the durable publication.
//! Only admission and handoff take the queue mutex. Each waiting session
//! has one signal and no worker can join the queue twice.
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, OnceLock};

#[derive(Default)]
struct State {
    busy: bool,
    waiting: VecDeque<Arc<OnceLock<()>>>,
}

#[derive(Default)]
pub(super) struct Writers {
    state: Mutex<State>,
}

#[must_use]
pub(super) struct Turn<'a>(&'a Writers);

impl Writers {
    pub fn enter(&self) -> Turn<'_> {
        let mut state = self.state.lock().unwrap();
        if state.busy {
            let ready = Arc::new(OnceLock::new());
            state.waiting.push_back(Arc::clone(&ready));
            drop(state);
            // Handoff may precede wait. OnceLock remembers the signal.
            ready.wait();
        } else {
            state.busy = true;
        }
        Turn(self)
    }
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        let mut state = self.0.state.lock().unwrap();
        if let Some(next) = state.waiting.pop_front() {
            // Keep busy set so a new arrival cannot overtake this waiter.
            drop(state);
            next.set(()).expect("writer was already admitted");
        } else {
            state.busy = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn wait_for(writers: &Writers, count: usize) {
        let deadline = Instant::now() + Duration::from_secs(3);
        while writers.state.lock().unwrap().waiting.len() != count {
            assert!(Instant::now() < deadline);
            std::thread::yield_now();
        }
    }

    #[test]
    fn queued_batch_releases_idle_workers() {
        use crate::ha::{admission::Limits, lock_file, Engine, Session, Snapshot, Storage};
        use crate::{capacity::Capacity, sql::batch::ReplyBuffers};
        use std::{fs, path::PathBuf, sync::RwLock};

        let root = PathBuf::from(format!("work/writer-budget-{}", std::process::id()));
        fs::create_dir_all("work").unwrap();
        fs::create_dir(&root).unwrap();
        let engine = Engine {
            _writer: lock_file(&root.join("writer.lock")).unwrap(),
            member: 0,
            limits: Limits {
                batch_threads: Capacity::new(1),
                ..Limits::load().unwrap()
            },
            storage: Storage::open(&root).unwrap(),
            committed: RwLock::new(Arc::new(Snapshot::default())),
            writers: Writers::default(),
            publication: Mutex::new(lock_file(&root.join("publication.lock")).unwrap()),
        };
        let mut session = Session::default();
        assert!(session
            .execute("create table t(id int)", &engine)
            .contains("created"));
        let active = engine.writers.enter();
        std::thread::scope(|scope| {
            let job = scope.spawn(|| {
                let mut buffers = ReplyBuffers::default();
                Session::default()
                    .batch(
                        "insert into t values(1)\ninsert into t values(2)",
                        2,
                        &engine,
                        &mut buffers,
                    )
                    .map(|_| ())
            });
            wait_for(&engine.writers, 1);
            let reserved = engine.limits.batch_threads.reserve(1);
            drop(active);
            let result = job.join().unwrap();
            assert!(reserved.is_some(), "queued batch held a worker");
            assert!(result.unwrap_err().starts_with("ORA-00020"));
        });
        assert_eq!(
            session.execute("insert into t values(3)", &engine),
            "1 row inserted"
        );
        assert!(session
            .execute("select count(*) from t", &engine)
            .ends_with("\n1\n"));
        drop(engine);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn writer_turns_are_fifo_and_reusable_after_unwind() {
        let writers = Writers::default();
        let active = writers.enter();
        let order = Mutex::new(Vec::new());
        std::thread::scope(|scope| {
            for index in 0..4 {
                let (queue, output) = (&writers, &order);
                scope.spawn(move || {
                    let _turn = queue.enter();
                    output.lock().unwrap().push(index);
                });
                wait_for(&writers, index + 1);
            }
            assert!(order.lock().unwrap().is_empty());
            drop(active);
        });
        assert_eq!(order.into_inner().unwrap(), [0, 1, 2, 3]);
        let failed = std::panic::catch_unwind(|| {
            let _turn = writers.enter();
            panic!("before publication");
        });
        assert!(failed.is_err());
        assert!(!writers.state.lock().unwrap().busy);
        drop(writers.enter());
        assert!(!writers.state.lock().unwrap().busy);
    }
}
