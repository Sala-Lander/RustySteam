use std::future::pending;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex};

use iced::futures::SinkExt;
use iced::{Subscription, Task};
pub use steam_backend::{Command, Event};
use tokio::sync::mpsc;

const CHANNEL_CAPACITY: usize = 64;

const EVENTS_KEY: &str = "rustysteam.backend-events";

pub struct Bridge {

    commands: mpsc::UnboundedSender<Command>,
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

    pub fn start() -> (Self, Task<()>) {
        let (commands, mut ui_rx) = mpsc::unbounded_channel();
        let (command_tx, command_rx) = mpsc::channel(CHANNEL_CAPACITY);
        let (event_tx, event_rx) = mpsc::channel(CHANNEL_CAPACITY);

        let forwarder = Task::future(async move {
            while let Some(command) = ui_rx.recv().await {
                if command_tx.send(command).await.is_err() {
                    break;
                }
            }
        });
        let task = Task::batch([forwarder, Task::future(steam_backend::run(command_rx, event_tx))]);
        let bridge = Self {
            commands,
            incoming: Arc::new(Mutex::new(Some(event_rx))),
        };
        (bridge, task)
    }

    pub fn send(&self, command: Command) {
        let _ = self.commands.send(command);
    }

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
