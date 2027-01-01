use std::sync::Arc;

use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

use crate::processes::{FramesReceiver, ProcessFeed, ProcessOrder};
use crate::ws::sink::ConnectionSink;

/// What one connection has asked for: no process list, or one in an order.
/// Quick changes collapse into the last one.
pub struct ProcessRequest {
    order: watch::Sender<Option<ProcessOrder>>,
}

impl ProcessRequest {
    pub fn new() -> Self {
        Self {
            order: watch::Sender::new(None),
        }
    }

    pub fn start(&self, order: ProcessOrder) {
        self.set(Some(order));
    }

    pub fn stop(&self) {
        self.set(None);
    }

    pub fn watch(&self) -> watch::Receiver<Option<ProcessOrder>> {
        self.order.subscribe()
    }

    fn set(&self, requested: Option<ProcessOrder>) {
        self.order.send_if_modified(|current| {
            let is_change = *current != requested;
            *current = requested;
            is_change
        });
    }
}

/// Sends the process list to one connection while it asks for it. There is one
/// such task per connection, so a client never holds more than one
/// subscription, and it ends with the connection.
pub async fn run(
    sink: Arc<ConnectionSink>,
    feed: Arc<ProcessFeed>,
    requested: watch::Receiver<Option<ProcessOrder>>,
    connection: CancellationToken,
) {
    tokio::select! {
        _ = connection.cancelled() => {}
        _ = forward_requested(&sink, &feed, requested) => {}
    }
}

/// Returns when the connection is unusable. A change of order resends the
/// stored list, so the panel does not wait for the next read.
async fn forward_requested(
    sink: &ConnectionSink,
    feed: &ProcessFeed,
    mut requested: watch::Receiver<Option<ProcessOrder>>,
) {
    let mut subscription: Option<FramesReceiver> = None;
    loop {
        let order = *requested.borrow_and_update();
        let Some(order) = order else {
            subscription = None;
            if requested.changed().await.is_err() {
                return;
            }
            continue;
        };

        let frames = subscription.get_or_insert_with(|| feed.subscribe());
        let list = frames
            .borrow_and_update()
            .as_ref()
            .map(|frames| frames.in_order(order));
        if let Some(list) = list {
            if !sink.send_text(list.to_string()).await {
                return;
            }
        }

        let is_open = tokio::select! {
            changed = requested.changed() => changed.is_ok(),
            changed = frames.changed() => changed.is_ok(),
        };
        if !is_open {
            return;
        }
    }
}
