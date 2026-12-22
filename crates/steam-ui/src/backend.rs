//! The UI side of the bridge to `steam-backend`.
//!
//! [`Bridge::start`] creates the two channels, spawns the backend actor as
//! an iced task and returns the bridge plus that task (the app adds it to
//! its startup task). The app sends [`Command`]s with [`Bridge::send`] and
//! receives [`Event`]s through one long-lived subscription.

use std::future::pending;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex};

use iced::futures::SinkExt;
use iced::{Subscription, Task};
pub use steam_backend::{Command, Event};
use tokio::sync::mpsc;

/// Capacity of both channels between the UI and backend.
const CHANNEL_CAPACITY: usize = 64;

/// Subscription identity. Every rebuild of the subscription list produces a
/// new [`EventsHandle`], so it hashes to one fixed key: iced then keeps the
/// already-running event stream instead of creating a second one.
const EVENTS_KEY: &str = "rustysteam.backend-events";

pub struct Bridge {
    commands: mpsc::Sender<Command>,
    incoming: Arc<Mutex<Option<mpsc::Receiver<Event>>>>,
}

struct EventsHandle {
    incoming: Arc<Mutex<Option<mpsc::Receiver<Event>>>>,
}

impl Hash for EventsHandle {
    fn hash<H: Hasher>(&self, state: &mut H) {
        EVENTS_KEY.hash(state);
    }
}

impl Bridge {
    /// Start the backend actor. The returned task runs it and must be added
    /// to the app's startup task; it ends when the bridge is dropped.
    pub fn start() -> (Self, Task<()>) {
        let (commands, command_rx) = mpsc::channel(CHANNEL_CAPACITY);
        let (event_tx, event_rx) = mpsc::channel(CHANNEL_CAPACITY);
        let task = Task::future(steam_backend::run(command_rx, event_tx));
        let bridge = Self {
            commands,
            incoming: Arc::new(Mutex::new(Some(event_rx))),
        };
        (bridge, task)
    }

    /// Send a command to the backend. Never blocks the UI: when the queue is
    /// full the command is dropped.
    pub fn send(&self, command: Command) {
        let _ = self.commands.try_send(command);
    }

    /// The backend's events as a subscription.
    pub fn subscription(&self) -> Subscription<Event> {
        Subscription::run_with(
            EventsHandle {
                incoming: self.incoming.clone(),
            },
            events_stream,
        )
    }
}

fn events_stream(handle: &EventsHandle) -> impl iced::futures::Stream<Item = Event> + 'static {
    let incoming = handle.incoming.clone();
    iced::stream::channel(
        CHANNEL_CAPACITY,
        async move |mut output: iced::futures::channel::mpsc::Sender<Event>| {
            // The receiver is taken exactly once: the stream is built once
            // and kept alive by iced for the whole run.
            let Some(mut receiver) = incoming.lock().ok().and_then(|mut slot| slot.take()) else {
                pending::<()>().await;
                return;
            };
            while let Some(event) = receiver.recv().await {
                if output.send(event).await.is_err() {
                    break;
                }
            }
        },
    )
}
