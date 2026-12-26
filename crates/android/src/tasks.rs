// SPDX-License-Identifier: MPL-2.0

//! Runs the tasks of GPUI: some in the main thread, the others beside it.

use std::collections::{BinaryHeap, VecDeque};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::{self, ThreadId};
use std::time::{Duration, Instant};

use android_activity::AndroidAppWaker;
use gpui::{PlatformDispatcher, Priority, RunnableVariant};

pub struct Dispatcher {
    main: Arc<Tasks>,
    beside: Arc<Tasks>,
    timers: Sender<Timer>,
    waker: AndroidAppWaker,
    main_thread: ThreadId,
}

/// Tasks that wait for their turn: urgent, usual and unimportant ones. GPUI has the same, but not for Android.
#[derive(Default)]
pub struct Tasks {
    waiting: Mutex<[VecDeque<RunnableVariant>; 3]>,
    more: Condvar,
}

impl Tasks {
    fn add(&self, priority: Priority, task: RunnableVariant) {
        let place = match priority {
            Priority::Medium => 1,
            Priority::Low => 2,
            _ => 0,
        };
        let mut waiting = self.waiting.lock().unwrap_or_else(PoisonError::into_inner);
        waiting[place].push_back(task);
        self.more.notify_one();
    }

    pub fn next(&self) -> Option<RunnableVariant> {
        let mut waiting = self.waiting.lock().unwrap_or_else(PoisonError::into_inner);
        waiting.iter_mut().find_map(VecDeque::pop_front)
    }

    fn wait(&self) -> RunnableVariant {
        let mut waiting = self.waiting.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            if let Some(task) = waiting.iter_mut().find_map(VecDeque::pop_front) {
                return task;
            }
            waiting = self
                .more
                .wait(waiting)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }
}

struct Timer {
    due: Instant,
    task: RunnableVariant,
}

// The heap has the greatest on top, which is the one that is due first.
impl Ord for Timer {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        other.due.cmp(&self.due)
    }
}

impl PartialOrd for Timer {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for Timer {
    fn eq(&self, other: &Self) -> bool {
        self.due == other.due
    }
}

impl Eq for Timer {}

impl Dispatcher {
    /// Also returns the tasks for the main thread, which is the one that calls this. The waker ends its sleep.
    pub fn new(waker: AndroidAppWaker) -> (Self, Arc<Tasks>) {
        let (main, beside) = (Arc::<Tasks>::default(), Arc::<Tasks>::default());
        let workers = thread::available_parallelism().map_or(2, |n| n.get().max(2));
        for number in 0..workers {
            let work = beside.clone();
            start(format!("Worker-{number}"), move || {
                loop {
                    work.wait().run();
                }
            });
        }
        let (timers, new) = mpsc::channel();
        start("Timer".into(), move || run_timers(&new));
        let dispatcher = Self {
            main: main.clone(),
            beside,
            timers,
            waker,
            main_thread: thread::current().id(),
        };
        (dispatcher, main)
    }
}

fn start(name: String, work: impl FnOnce() + Send + 'static) {
    if let Err(e) = thread::Builder::new().name(name).spawn(work) {
        log::error!(target: "app", "A thread cannot be started: {e}");
    }
}

fn run_timers(new: &mpsc::Receiver<Timer>) {
    let mut waiting = BinaryHeap::<Timer>::new();
    loop {
        let now = Instant::now();
        while waiting.peek().is_some_and(|t| t.due <= now) {
            if let Some(timer) = waiting.pop() {
                timer.task.run();
            }
        }
        let next = match waiting.peek() {
            Some(timer) => new.recv_timeout(timer.due.saturating_duration_since(Instant::now())),
            None => new.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match next {
            Ok(timer) => waiting.push(timer),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

impl PlatformDispatcher for Dispatcher {
    fn is_main_thread(&self) -> bool {
        thread::current().id() == self.main_thread
    }

    fn dispatch(&self, task: RunnableVariant, priority: Priority) {
        self.beside.add(priority, task);
    }

    fn dispatch_on_main_thread(&self, task: RunnableVariant, priority: Priority) {
        self.main.add(priority, task);
        self.waker.wake();
    }

    fn dispatch_after(&self, duration: Duration, task: RunnableVariant) {
        let due = Instant::now() + duration;
        if let Err(e) = self.timers.send(Timer { due, task }) {
            // Whoever waits for a dropped task would crash.
            std::mem::forget(e);
        }
    }

    fn spawn_realtime(&self, work: Box<dyn FnOnce() + Send>) {
        // Android gives apps no real-time threads. Sound has its own, from the system.
        start("Realtime".into(), work);
    }
}
