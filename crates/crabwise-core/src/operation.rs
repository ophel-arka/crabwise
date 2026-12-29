//! Per-invocation controls. Only the cancellation token crosses threads.
use std::{
    cell::Cell,
    fmt,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

#[derive(Clone, Default)]
pub struct Cancellation(Arc<AtomicBool>);

impl Cancellation {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Reading,
    Binary,
    Table,
    Preparing,
    Myers,
    Anchors,
    Matrix,
    Classifying,
    Merging,
    Rendering,
    Saving,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    Cancelled,
    TimedOut,
    Memory,
    MyersWork,
}

impl fmt::Display for Stop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Cancelled => "operation cancelled",
            Self::TimedOut => "operation timed out",
            Self::Memory => "memory budget exceeded",
            Self::MyersWork => "Myers work limit exceeded",
        })
    }
}

impl std::error::Error for Stop {}

impl From<Stop> for String {
    fn from(stop: Stop) -> Self {
        stop.to_string()
    }
}

/// One operation spans reading, all comparisons (including local insertions),
/// rendering and publication. Use a fresh instance for each independent job.
/// Memory is a deterministic charge for modeled data and scratch space, not RSS.
pub struct Operation {
    token: Cancellation,
    deadline: Option<Instant>,
    progress: Option<Box<dyn Fn(Stage) + Send>>,
    last_stage: Cell<Option<Stage>>,
    bytes_left: Cell<usize>,
    myers_left: Cell<u64>,
}

impl Default for Operation {
    fn default() -> Self {
        Self::new(usize::MAX, u64::MAX)
    }
}

impl Operation {
    /// Application defaults. The library's Default remains unlimited.
    pub const DEFAULT_MEMORY_MIB: usize = 512;
    pub const DEFAULT_MYERS_WORK: u64 = 100_000_000;

    pub fn bounded() -> Self {
        Self::new(
            Self::DEFAULT_MEMORY_MIB * 1024 * 1024,
            Self::DEFAULT_MYERS_WORK,
        )
    }

    pub fn new(memory_bytes: usize, myers_work: u64) -> Self {
        Self {
            token: Cancellation::default(),
            deadline: None,
            progress: None,
            last_stage: Cell::new(None),
            bytes_left: Cell::new(memory_bytes),
            myers_left: Cell::new(myers_work),
        }
    }

    pub fn with_timeout(mut self, duration: Duration) -> Result<Self, String> {
        self.deadline = Some(
            Instant::now()
                .checked_add(duration)
                .ok_or("timeout too large")?,
        );
        Ok(self)
    }

    pub fn with_progress(mut self, report: impl Fn(Stage) + Send + 'static) -> Self {
        self.progress = Some(Box::new(report));
        self
    }

    pub fn cancellation(&self) -> Cancellation {
        self.token.clone()
    }

    #[inline]
    pub fn check(&self) -> Result<(), Stop> {
        if self.token.0.load(Ordering::Relaxed) {
            return Err(Stop::Cancelled);
        }
        if self.deadline.is_some_and(|end| Instant::now() >= end) {
            return Err(Stop::TimedOut);
        }
        Ok(())
    }

    pub fn stage(&self, stage: Stage) -> Result<(), Stop> {
        self.check()?;
        if let Some(report) = &self.progress
            && self.last_stage.replace(Some(stage)) != Some(stage)
        {
            report(stage);
        }
        self.check()
    }

    pub fn remaining_bytes(&self) -> usize {
        self.bytes_left.get()
    }

    /// Compare one pair in a batch. Only a small verdict escapes the closure.
    /// Reclaim its text buffers while sharing cancellation, deadline and Myers work.
    pub fn with_temporary_buffers<T: Copy>(
        &self,
        compare: impl FnOnce() -> Result<T, String>,
    ) -> Result<T, String> {
        let before = self.remaining_bytes();
        let verdict = compare();
        self.bytes_left.set(before);
        verdict
    }

    pub fn reserve(&self, bytes: usize) -> Result<(), Stop> {
        self.bytes_left.set(
            self.remaining_bytes()
                .checked_sub(bytes)
                .ok_or(Stop::Memory)?,
        );
        Ok(())
    }

    pub(crate) fn scratch(&self, bytes: usize) -> Result<(), Stop> {
        if bytes > self.remaining_bytes() {
            return Err(Stop::Memory);
        }
        self.check()
    }

    pub(crate) fn myers(&self, work: usize) -> Result<(), Stop> {
        self.myers_left.set(
            self.myers_left
                .get()
                .checked_sub(work as u64)
                .ok_or(Stop::MyersWork)?,
        );
        self.check()
    }

    #[inline]
    pub(crate) fn checkpoint(&self, i: usize) -> Result<(), Stop> {
        if i.is_multiple_of(512) {
            self.check()?;
        }
        Ok(())
    }
}
