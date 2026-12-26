use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;

use crate::error::SimResult;
use crate::model::*;
use crate::searcher::Searcher;
use crate::simulator::{search_charm_impl, search_extra_skill_impl, Simulator};

pub enum JobOutput {
    Search {
        searcher: Box<Searcher>,
        // Every result was found.
        all: bool,
    },
    Extra(Vec<Skill>),
    Charm(Vec<EquipSet>),
}

pub struct JobResult {
    pub output: SimResult<JobOutput>,
    pub canceled: bool,
}

pub enum JobState {
    Running,
    Done(JobResult),
    // The thread ended without a result.
    Lost,
}

// A search running on its own thread.
pub struct Job {
    rx: Receiver<JobResult>,
    cancel: Arc<AtomicBool>,
    progress: Arc<AtomicUsize>,
    total: usize,
}

impl Job {
    fn spawn(
        total: usize,
        run: impl FnOnce(&AtomicBool, &AtomicUsize) -> SimResult<JobOutput> + Send + 'static,
    ) -> Job {
        let cancel = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(AtomicUsize::new(0));
        let (tx, rx) = mpsc::channel();
        let (flag, count) = (cancel.clone(), progress.clone());
        std::thread::spawn(move || {
            let output = run(&flag, &count);
            let canceled = flag.load(Ordering::Relaxed);
            let _ = tx.send(JobResult { output, canceled });
        });
        Job {
            rx,
            cancel,
            progress,
            total,
        }
    }

    pub fn poll(&self) -> JobState {
        match self.rx.try_recv() {
            Ok(result) => JobState::Done(result),
            Err(TryRecvError::Empty) => JobState::Running,
            Err(TryRecvError::Disconnected) => JobState::Lost,
        }
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    // From 0 to 1, or None when the amount of work is unknown.
    pub fn progress(&self) -> Option<f32> {
        let done = self.progress.load(Ordering::Relaxed) as f32;
        (self.total > 0).then(|| (done / self.total as f32).clamp(0.0, 1.0))
    }
}

impl Simulator {
    pub fn start_search(&self, condition: SearchCondition, limit: i32) -> SimResult<Job> {
        let range = build_search_range(&condition, &self.masters);
        Ok(search_job(Searcher::new(condition, range)?, limit))
    }

    // Continues the last search. None when there is none.
    pub fn start_search_more(&mut self, limit: i32) -> Option<Job> {
        Some(search_job(self.take_searcher()?, limit))
    }

    pub fn start_extra_search(&self, condition: SearchCondition) -> Job {
        let (masters, logic) = (self.masters.clone(), self.logic.clone());
        Job::spawn(masters.skills.len(), move |cancel, progress| {
            search_extra_skill_impl(&masters, &logic, &condition, cancel, Some(progress))
                .map(JobOutput::Extra)
        })
    }

    // Looks for charms that make the last search possible. None when there is none.
    pub fn start_charm_search(&self) -> Option<Job> {
        let condition = self.current_condition()?;
        let (masters, logic) = (self.masters.clone(), self.logic.clone());
        Some(Job::spawn(0, move |cancel, _| {
            search_charm_impl(&masters, &logic, &condition, cancel, None).map(JobOutput::Charm)
        }))
    }
}

fn search_job(mut searcher: Searcher, limit: i32) -> Job {
    Job::spawn(0, move |cancel, _| {
        let all = searcher.exec_search(limit, Some(cancel));
        Ok(JobOutput::Search {
            searcher: Box::new(searcher),
            all,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wait(job: &Job) -> JobState {
        loop {
            match job.poll() {
                JobState::Running => std::thread::yield_now(),
                state => return state,
            }
        }
    }

    #[test]
    fn cancel_reaches_the_thread_and_is_reported() {
        let job = Job::spawn(4, |cancel, progress| {
            progress.fetch_add(1, Ordering::Relaxed);
            while !cancel.load(Ordering::Relaxed) {
                std::thread::yield_now();
            }
            Ok(JobOutput::Extra(Vec::new()))
        });
        assert!(matches!(job.poll(), JobState::Running));
        job.cancel();
        assert!(matches!(wait(&job), JobState::Done(result) if result.canceled));
        assert_eq!(job.progress(), Some(0.25));
    }

    #[test]
    fn dead_thread_is_reported() {
        let job = Job::spawn(0, |_, _| panic!("expected by the test"));
        assert!(matches!(wait(&job), JobState::Lost));
        assert_eq!(job.progress(), None);
    }
}
