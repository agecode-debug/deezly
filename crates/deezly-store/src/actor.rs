//! Dedicated worker thread and bounded request queue for the store actor.

use std::collections::VecDeque;
use std::future::Future;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::pin::Pin;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::task::{Context, Poll, Waker};
use std::thread::{self, JoinHandle};

use deezly_domain::store::StoreError;
use rusqlite::Connection;

/// Capacity of the bounded request queue between callers and the store thread.
const QUEUE_CAPACITY: usize = 64;

/// A unit of work executed on the store thread with the single connection.
type Job = Box<dyn FnOnce(&mut Connection) + Send + 'static>;

/// Handle to the store actor and its worker thread.
#[expect(
    clippy::redundant_pub_crate,
    reason = "crate-internal item in a private module; pub would trip unreachable_pub"
)]
pub(crate) struct Actor {
    shared: Arc<Shared>,
}

struct Shared {
    queue: Mutex<Queue>,
    ready: Condvar,
    worker: Mutex<Option<JoinHandle<()>>>,
}

struct Queue {
    jobs: VecDeque<Job>,
    send_waiters: VecDeque<Waker>,
    capacity: usize,
    closed: bool,
}

impl Actor {
    /// Starts the worker thread that owns `connection`.
    pub(crate) fn spawn(connection: Connection) -> Result<Self, StoreError> {
        let shared = Arc::new(Shared {
            queue: Mutex::new(Queue {
                jobs: VecDeque::new(),
                send_waiters: VecDeque::new(),
                capacity: QUEUE_CAPACITY,
                closed: false,
            }),
            ready: Condvar::new(),
            worker: Mutex::new(None),
        });
        let worker_shared = Arc::clone(&shared);
        let handle = thread::Builder::new()
            .name("deezly-store".to_owned())
            .spawn(move || worker_loop(connection, &worker_shared))
            .map_err(StoreError::backend)?;
        *lock_or_recover(&shared.worker) = Some(handle);
        Ok(Self { shared })
    }

    /// Submits a job and returns a future for its reply.
    ///
    /// The future does not block: when the bounded queue is full it registers
    /// its waker and is woken when a slot frees up.
    pub(crate) fn submit<T, F>(&self, job: F) -> CallFuture<T>
    where
        T: Send + 'static,
        F: FnOnce(&mut Connection) -> Result<T, StoreError> + Send + 'static,
    {
        let slot = Arc::new(ReplySlot::new());
        let handle = ReplyHandle {
            slot: Arc::clone(&slot),
        };
        let boxed: Job = Box::new(move |connection| {
            let result = job(connection);
            handle.complete(result);
        });
        CallFuture {
            shared: Arc::clone(&self.shared),
            job: Some(boxed),
            slot,
            enqueued: false,
        }
    }
}

impl Drop for Actor {
    fn drop(&mut self) {
        let waiters = {
            let mut queue = lock_or_recover(&self.shared.queue);
            queue.closed = true;
            queue.send_waiters.drain(..).collect::<Vec<_>>()
        };
        self.shared.ready.notify_all();
        for waker in waiters {
            waker.wake();
        }
        let handle = lock_or_recover(&self.shared.worker).take();
        if let Some(handle) = handle {
            let _ = handle.join();
        }
    }
}

fn worker_loop(mut connection: Connection, shared: &Arc<Shared>) {
    loop {
        let next = {
            let mut queue = lock_or_recover(&shared.queue);
            loop {
                if let Some(job) = queue.jobs.pop_front() {
                    let waiter = queue.send_waiters.pop_front();
                    break Some((job, waiter));
                }
                if queue.closed {
                    break None;
                }
                queue = wait_ready(shared, queue);
            }
        };
        let Some((job, waiter)) = next else {
            break;
        };
        if let Some(waker) = waiter {
            waker.wake();
        }
        // A panicking job unwinds its reply handle, which reports `Closed` to
        // the caller; the worker thread stays alive for later jobs.
        let _ = catch_unwind(AssertUnwindSafe(|| job(&mut connection)));
    }
}

fn wait_ready<'a>(shared: &'a Shared, queue: MutexGuard<'a, Queue>) -> MutexGuard<'a, Queue> {
    match shared.ready.wait(queue) {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

fn lock_or_recover<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

/// Future returned by [`Actor::submit`].
#[expect(
    clippy::redundant_pub_crate,
    reason = "crate-internal item in a private module; pub would trip unreachable_pub"
)]
pub(crate) struct CallFuture<T: Send + 'static> {
    shared: Arc<Shared>,
    job: Option<Job>,
    slot: Arc<ReplySlot<T>>,
    enqueued: bool,
}

impl<T: Send + 'static> Future for CallFuture<T> {
    type Output = Result<T, StoreError>;

    fn poll(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        if !self.enqueued {
            let shared = Arc::clone(&self.shared);
            let mut queue = lock_or_recover(&shared.queue);
            if queue.closed {
                drop(queue);
                return Poll::Ready(Err(StoreError::Closed));
            }
            if queue.jobs.len() < queue.capacity {
                let Some(job) = self.job.take() else {
                    drop(queue);
                    return Poll::Ready(Err(StoreError::Closed));
                };
                queue.jobs.push_back(job);
                drop(queue);
                shared.ready.notify_one();
                self.enqueued = true;
            } else {
                queue.send_waiters.push_back(context.waker().clone());
                drop(queue);
                return Poll::Pending;
            }
        }
        self.slot.poll(context)
    }
}

struct ReplySlot<T: Send + 'static> {
    state: Mutex<ReplyState<T>>,
}

struct ReplyState<T: Send + 'static> {
    result: Option<Result<T, StoreError>>,
    waker: Option<Waker>,
}

impl<T: Send + 'static> ReplySlot<T> {
    const fn new() -> Self {
        Self {
            state: Mutex::new(ReplyState {
                result: None,
                waker: None,
            }),
        }
    }

    fn resolve(&self, result: Result<T, StoreError>) {
        let waker = {
            let mut state = lock_or_recover(&self.state);
            if state.result.is_some() {
                return;
            }
            let waker = state.waker.take();
            state.result = Some(result);
            waker
        };
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    fn poll(&self, context: &Context<'_>) -> Poll<Result<T, StoreError>> {
        let mut state = lock_or_recover(&self.state);
        if let Some(result) = state.result.take() {
            return Poll::Ready(result);
        }
        state.waker = Some(context.waker().clone());
        Poll::Pending
    }
}

struct ReplyHandle<T: Send + 'static> {
    slot: Arc<ReplySlot<T>>,
}

impl<T: Send + 'static> ReplyHandle<T> {
    fn complete(self, result: Result<T, StoreError>) {
        self.slot.resolve(result);
    }
}

impl<T: Send + 'static> Drop for ReplyHandle<T> {
    fn drop(&mut self) {
        // If the job was dropped without completing (channel closed or panic),
        // the caller must not wait forever.
        self.slot.resolve(Err(StoreError::Closed));
    }
}
