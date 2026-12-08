//! TLS 1.3 connection to a gateway: framing and request/response matching.

use std::{
    collections::HashMap,
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use anyhow::Context;
use bytes::Bytes;
use futures::{SinkExt, StreamExt, stream::SplitSink};
use prost::Message;
use proto::{
    common::v1::{Envelope, ErrorCode},
    wire::v1::{ClientFrame, ServerFrame, client_frame, server_frame},
};
use tokio::{net::TcpStream, sync::mpsc};
use tokio_rustls::{
    TlsConnector,
    client::TlsStream,
    rustls::{
        ClientConfig, RootCertStore,
        pki_types::{CertificateDer, ServerName, pem::PemObject},
    },
};
use tokio_util::codec::{Framed, LengthDelimitedCodec};

const MAX_FRAME: usize = 72 * 1024;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Debug, thiserror::Error)]
pub enum NetError {
    #[error("{message}")]
    Server { code: ErrorCode, message: String },
    #[error("connection closed")]
    Closed,
    #[error("the server did not answer in time")]
    Timeout,
}

/// Things the server tells us without being asked.
pub enum NetEvent {
    Delivery(Box<Envelope>),
    Goodbye(ErrorCode),
    Closed,
}

type Sink = SplitSink<Framed<TlsStream<TcpStream>, LengthDelimitedCodec>, Bytes>;
type Pending = Arc<Mutex<HashMap<u64, mpsc::UnboundedSender<server_frame::Body>>>>;

pub struct Connection {
    sink: tokio::sync::Mutex<Sink>,
    pending: Pending,
    next_id: AtomicU64,
}

impl Connection {
    pub async fn connect(
        server: &str,
        ca: &Path,
        events: mpsc::UnboundedSender<NetEvent>,
    ) -> anyhow::Result<Self> {
        let pem = std::fs::read(ca)
            .with_context(|| format!("cannot read CA certificate {}", ca.display()))?;
        let mut roots = RootCertStore::empty();
        for cert in CertificateDer::pem_slice_iter(&pem) {
            roots.add(cert.context("bad certificate in CA file")?)?;
        }
        let config = ClientConfig::builder_with_provider(Arc::new(
            tokio_rustls::rustls::crypto::ring::default_provider(),
        ))
        .with_protocol_versions(&[&tokio_rustls::rustls::version::TLS13])?
        .with_root_certificates(roots)
        .with_no_client_auth();

        let host = server
            .rsplit_once(':')
            .map_or(server, |(h, _)| h)
            .to_owned();
        let tcp = tokio::time::timeout(REQUEST_TIMEOUT, TcpStream::connect(server))
            .await
            .map_err(|_| NetError::Timeout)
            .and_then(|r| r.map_err(|_| NetError::Closed))
            .with_context(|| format!("cannot reach {server}"))?;
        tcp.set_nodelay(true)?;
        let tls = TlsConnector::from(Arc::new(config))
            .connect(ServerName::try_from(host)?, tcp)
            .await
            .context("TLS handshake failed (is the CA certificate right?)")?;

        let codec = LengthDelimitedCodec::builder()
            .big_endian()
            .length_field_length(4)
            .max_frame_length(MAX_FRAME)
            .new_codec();
        let (sink, mut stream) = Framed::new(tls, codec).split();
        let pending: Pending = Arc::default();

        let routes = pending.clone();
        tokio::spawn(async move {
            while let Some(Ok(bytes)) = stream.next().await {
                let Ok(frame) = ServerFrame::decode(bytes.freeze()) else {
                    break;
                };
                match frame.body {
                    Some(server_frame::Body::Delivery(d)) => {
                        if let Some(env) = d.envelope {
                            let _ = events.send(NetEvent::Delivery(Box::new(env)));
                        }
                    }
                    Some(server_frame::Body::Goodbye(g)) => {
                        let reason =
                            ErrorCode::try_from(g.reason).unwrap_or(ErrorCode::Unspecified);
                        let _ = events.send(NetEvent::Goodbye(reason));
                    }
                    Some(body) => {
                        if let Some(tx) =
                            routes.lock().expect("pending lock").get(&frame.request_id)
                        {
                            let _ = tx.send(body);
                        }
                    }
                    None => {}
                }
            }
            routes.lock().expect("pending lock").clear(); // wakes every waiting request
            let _ = events.send(NetEvent::Closed);
        });

        Ok(Self {
            sink: tokio::sync::Mutex::new(sink),
            pending,
            next_id: AtomicU64::new(1),
        })
    }

    /// Sends a request and returns the first reply; a server error becomes `Err`.
    pub async fn request(&self, body: client_frame::Body) -> anyhow::Result<server_frame::Body> {
        Ok(self.request_n(body, 1).await?.remove(0))
    }

    /// Like `request`, for the handshake where one request yields two frames.
    pub async fn request_n(
        &self,
        body: client_frame::Body,
        count: usize,
    ) -> anyhow::Result<Vec<server_frame::Body>> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, mut rx) = mpsc::unbounded_channel();
        self.pending.lock().expect("pending lock").insert(id, tx);

        let sent = {
            let frame = ClientFrame {
                request_id: id,
                body: Some(body),
            };
            self.sink
                .lock()
                .await
                .send(Bytes::from(frame.encode_to_vec()))
                .await
        };
        let result = async {
            sent.map_err(|_| NetError::Closed)?;
            let mut out = Vec::with_capacity(count);
            while out.len() < count {
                let body = tokio::time::timeout(REQUEST_TIMEOUT, rx.recv())
                    .await
                    .map_err(|_| NetError::Timeout)?
                    .ok_or(NetError::Closed)?;
                if let server_frame::Body::Error(e) = body {
                    let code = ErrorCode::try_from(e.code).unwrap_or(ErrorCode::Internal);
                    return Err(NetError::Server {
                        code,
                        message: e.message,
                    });
                }
                out.push(body);
            }
            Ok(out)
        }
        .await;
        self.pending.lock().expect("pending lock").remove(&id);
        Ok(result?)
    }
}
