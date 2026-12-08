//! Unix domain socket server. Framing: big-endian u32 length + protobuf.

use std::os::unix::fs::PermissionsExt;

use anyhow::Context;
use common::limits::Limits;
use futures::{SinkExt, StreamExt};
use prost::Message;
use proto::edge::v1::{EdgeFrame, GatewayFrame};
use tokio::{net::UnixListener, sync::mpsc};
use tokio_util::codec::{Framed, LengthDelimitedCodec};

use crate::dispatch::Dispatcher;

pub async fn serve(path: &str, dispatcher: Dispatcher) -> anyhow::Result<()> {
    // A stale socket from a previous run would make bind() fail.
    let _ = std::fs::remove_file(path);
    let listener = UnixListener::bind(path).with_context(|| format!("binding {path}"))?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o660))?;
    tracing::info!(socket = path, "edge-agent listening");

    let shutdown = common::server::shutdown_signal();
    tokio::pin!(shutdown);
    loop {
        tokio::select! {
            accepted = listener.accept() => {
                let (stream, _) = accepted?;
                tokio::spawn(connection(stream, dispatcher.clone()));
            }
            () = &mut shutdown => break,
        }
    }
    let _ = std::fs::remove_file(path);
    tracing::info!("edge-agent stopped");
    Ok(())
}

async fn connection(stream: tokio::net::UnixStream, dispatcher: Dispatcher) {
    let codec = LengthDelimitedCodec::builder()
        .big_endian()
        .length_field_length(4)
        .max_frame_length(Limits::get().messages.max_frame_bytes)
        .new_codec();
    let (mut sink, mut source) = Framed::new(stream, codec).split();

    // One writer task so replies and future pushes never interleave mid-frame.
    let (tx, mut rx) = mpsc::channel::<EdgeFrame>(256);
    let writer = tokio::spawn(async move {
        while let Some(frame) = rx.recv().await {
            if sink
                .send(bytes::Bytes::from(frame.encode_to_vec()))
                .await
                .is_err()
            {
                break;
            }
        }
    });

    while let Some(next) = source.next().await {
        let bytes = match next {
            Ok(bytes) => bytes,
            Err(err) => {
                tracing::warn!(error = %err, "bad frame from gateway; closing");
                break;
            }
        };
        let frame = match GatewayFrame::decode(bytes.freeze()) {
            Ok(frame) => frame,
            Err(err) => {
                tracing::warn!(error = %err, "undecodable GatewayFrame; closing");
                break;
            }
        };
        let (dispatcher, tx) = (dispatcher.clone(), tx.clone());
        tokio::spawn(async move {
            if let Some(reply) = dispatcher.handle(frame, tx.clone()).await {
                let _ = tx.send(reply).await;
            }
        });
    }
    drop(tx);
    let _ = writer.await;
}
