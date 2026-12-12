//! One JSON event per line on stdout, for a CI job or another program to read. The events are
//! those of `events.jsonl`, without the timestamp.

use tokio::sync::mpsc::UnboundedReceiver;

use crate::events::Event;

pub async fn run(mut rx: UnboundedReceiver<Event>) {
    while let Some(e) = rx.recv().await {
        // Progress and logs are frequent: only the changes of a cell go out.
        if matches!(e, Event::Progress { .. }) {
            continue;
        }
        if let Ok(line) = serde_json::to_string(&e) {
            println!("{line}");
        }
    }
}
