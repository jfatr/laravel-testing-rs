// The jobs of the application in Rust, for the evaluator (jobs.rs): a crate of its own, so that a change of the tests doesn't
// compile them again. `suite rust` writes its `JOBS`, below.

use laravel::queue::__queueable::ModelRows;
use laravel::queue::{Attempt, Job, JobList, JobOptions, QueueFake};
use laravel_core::db::callbacks;
use laravel_queue::queue::{EncodedJob, Outcome, Payload, Place};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Mutex, PoisonError};

pub type Json = serde_json::Value;
pub type Work<'a, T> = Pin<Box<dyn Future<Output = laravel::Result<T>> + Send + 'a>>;
pub type Body = Box<dyn for<'a> FnOnce(&'a Attempt) -> Work<'a, ()> + Send>;

/// A job of the application in Rust. `suite rust` lists them in `JOBS`.
pub struct AppJob {
    /// Where it is: `app::jobs::SendInvoice`.
    pub name: &'static str,
    /// What its documentation writes as code, where a port names the class it comes from.
    pub says: &'static [&'static str],
    /// The fields and their types.
    pub fields: &'static [(&'static str, &'static str)],
    pub queued_as: fn() -> &'static str,
    pub options: fn() -> JobOptions,
    pub builds: fn(Json) -> Work<'static, ()>,
    pub unique_id: fn(Json) -> Work<'static, String>,
    pub body: fn(Json, Option<laravel::Error>) -> Body,
    pub send: fn(Json, bool) -> Work<'static, ()>,
    /// The fields, the queue and the seconds of delay of each one.
    pub recorded: fn(&QueueFake) -> laravel::Result<Vec<(Json, String, u64)>>,
    /// The jobs that wait for each one of `recorded`, in its order.
    pub chains: fn(&QueueFake) -> Vec<JobList>,
    /// The fields of the job at this place of a chain, when it is one of these.
    pub chained: fn(&JobList, usize) -> laravel::Result<Option<Json>>,
    pub only: fn(QueueFake) -> QueueFake,
    pub except: fn(QueueFake) -> QueueFake,
}

pub const fn job<J: Job>(name: &'static str, says: &'static [&'static str], fields: &'static [(&'static str, &'static str)]) -> AppJob {
    AppJob {
        name,
        says,
        fields,
        queued_as: || J::NAME,
        options: J::options,
        builds: |fields| Box::pin(async move { J::__restore(fields).await.map(drop) }),
        unique_id: |fields| Box::pin(async move { Ok(J::__restore(fields).await?.unique_id()) }),
        body: |fields, error| {
            Box::new(move |attempt| {
                Box::pin(async move {
                    let job = J::__restore(fields).await?;
                    match error {
                        Some(error) => job.failed(&error, attempt).await,
                        None => job.handle(attempt).await,
                    }
                })
            })
        },
        send: |fields, now| {
            Box::pin(async move {
                let job = J::__restore(fields).await?;
                if now { laravel::queue::dispatch_sync(job).await } else { laravel::queue::dispatch(job).await.map(drop) }
            })
        },
        recorded: |fake| {
            let pushed = fake.pushed::<J>().into_iter().map(|job| Ok((job.job().__store(&mut ModelRows::new())?, job.queue().to_owned(), std::time::Duration::from(job.delay()).as_secs())));
            // PHP pushes the jobs of a batch too; those have no queue of their own here.
            let batched = fake.batched_jobs::<J>().into_iter().map(|job| Ok((job.__store(&mut ModelRows::new())?, "default".to_owned(), 0)));
            pushed.chain(batched).collect()
        },
        chains: |fake| fake.pushed::<J>().iter().map(|job| job.chain().clone()).collect(),
        chained: |chain, index| chain.get::<J>(index).map(|job| job.__store(&mut ModelRows::new())).transpose(),
        only: |fake| fake.only::<J>(),
        except: |fake| fake.except::<J>(),
    }
}

// PHP calls handle() itself, without the middleware of the queue, and failed() with an error of the test's. In Rust both
// want the attempt that only a run of the queue has: this job lends its own.
pub static BODIES: Mutex<(u64, Vec<(u64, Body)>)> = Mutex::new((0, Vec::new()));

#[derive(laravel::queue::Queueable)]
pub struct Lent {
    pub id: u64,
}

#[laravel::queue::job(name = "laravel-testing.lent")]
impl Lent {
    async fn handle(self, attempt: &Attempt) -> laravel::Result<()> {
        let body = {
            let mut bodies = BODIES.lock().unwrap_or_else(PoisonError::into_inner);
            let index = bodies.1.iter().position(|(id, _)| *id == self.id).ok_or_else(|| laravel::Error::msg("the job ran twice"))?;
            bodies.1.swap_remove(index).1
        };
        body(attempt).await
    }
}

/// How a call of handle() or failed() ended.
pub enum Ended {
    Done,
    Deleted,
    /// `$this->release(60)`: the seconds.
    Released(u64),
    /// `$this->fail($error)`, or an error that says that it is over.
    Failed(laravel::Error),
    Threw(laravel::Error),
}

/// Runs a job of the queue as `sync` does, given what the queue has of it. An error for what only a worker does after it.
pub async fn run_queued(payload: &str) -> laravel::Result<()> {
    let queued: Json = serde_json::from_str(payload)?;
    let has = |name: &str| queued.get(name).is_some_and(|part| !part.is_null());
    if let Some(part) = ["chain", "batch", "unique"].into_iter().find(|part| has(part)) {
        return Err(laravel::Error::msg(format!("needs PHP (Event::listen(JobProcessing) of a job with its {part})")));
    }
    let payload: Payload = serde_json::from_str(payload)?;
    match payload.run(Place { connection: "sync", queue: "default", number: 1 }).await.outcome {
        Outcome::Failed { error, .. } => Err(laravel::Error::msg(format!("needs PHP (Event::listen(JobProcessing) of a job that fails: {error:#})"))),
        Outcome::Released(_) | Outcome::Settled(_) => Err(laravel::Error::msg("needs PHP (Event::listen(JobProcessing) of a job that doesn't end)")),
        _ => Ok(()),
    }
}

/// Calls the body as PHP does: with no connection of a queue, since a job that knows it runs on `sync` may do otherwise.
/// It is in the transaction that the test has open, as in PHP, where the queue would leave it.
pub async fn by_hand(app: laravel::Application, body: Body, attempt: u32) -> laravel::Result<Ended> {
    let body: Body = match callbacks::current() {
        Some(open) => Box::new(move |attempt| Box::pin(async move { callbacks::scope(open, body(attempt)).await })),
        None => body,
    };
    let id = {
        let mut bodies = BODIES.lock().unwrap_or_else(PoisonError::into_inner);
        bodies.0 += 1;
        let id = bodies.0;
        bodies.1.push((id, body));
        id
    };
    let ran = app
        .scope(async move || {
            let payload = Payload::new(EncodedJob::new(Lent { id })?, &Default::default());
            Ok::<_, laravel::Error>(payload.run(Place { connection: "", queue: "default", number: attempt }).await)
        })
        .await?;
    Ok(match ran.outcome {
        Outcome::Released(delay) => Ended::Released(delay.as_secs()),
        Outcome::Deleted => Ended::Deleted,
        Outcome::Failed { error, retry: false } | Outcome::Settled(error) => Ended::Failed(error),
        Outcome::Failed { error, .. } => Ended::Threw(error),
        _ => Ended::Done,
    })
}
