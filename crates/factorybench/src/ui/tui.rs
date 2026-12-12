use crate::engine::Control;
use crate::events::Event;
use anyhow::Result;
use std::sync::Arc;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio_util::sync::CancellationToken;
pub fn run(
    mut rx: UnboundedReceiver<Event>,
    _c: CancellationToken,
    _k: Arc<Control>,
    _p: usize,
) -> Result<()> {
    while rx.blocking_recv().is_some() {}
    Ok(())
}
