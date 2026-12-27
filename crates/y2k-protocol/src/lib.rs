//! Local GGAP daemon.
pub mod adapters;
pub mod domain;
pub mod ports;
pub mod services;
use axum::{routing::get, Router};
use services::Broker;
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};

type Job = Box<dyn FnOnce(&mut Broker) + Send>;
#[derive(Clone)]
pub struct App {
    jobs: mpsc::Sender<Job>,
    heartbeat: Duration,
}
impl App {
    pub fn open(path: &str, heartbeat: Duration) -> Result<Self, String> {
        if heartbeat.is_zero() {
            return Err("zero heartbeat timeout".into());
        }
        // One owner serializes presence, DB transactions and publication.
        // Synchronous SQLite calls never occupy a Tokio executor thread.
        let mut broker = Broker::new(Box::new(adapters::sqlite_repo::Sqlite::open(path)?))?;
        let (jobs, mut queue) = mpsc::channel::<Job>(256);
        std::thread::spawn(move || {
            while let Some(job) = queue.blocking_recv() {
                job(&mut broker)
            }
        });
        Ok(Self { jobs, heartbeat })
    }
    async fn run<T: Send + 'static>(
        &self,
        f: impl FnOnce(&mut Broker) -> T + Send + 'static,
    ) -> Option<T> {
        let (tx, rx) = oneshot::channel();
        self.jobs
            .send(Box::new(move |b| {
                let _ = tx.send(f(b));
            }))
            .await
            .ok()?;
        rx.await.ok()
    }
    pub fn router(self) -> Router {
        Router::new()
            .route("/", get(adapters::http_ui::index))
            .route("/events", get(adapters::http_ui::events))
            .route("/profile/{id}", get(adapters::http_ui::profile))
            .route("/ws", get(adapters::ws_server::upgrade))
            .with_state(self)
    }
}
