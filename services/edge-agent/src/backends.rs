//! Lazily-connected mTLS gRPC clients for the four backend services.

use anyhow::Context;
use common::{Settings, settings::env, tls};
use proto::{
    conversations::v1::conversations_service_client::ConversationsServiceClient,
    identity::v1::identity_service_client::IdentityServiceClient,
    keys::v1::keys_service_client::KeysServiceClient,
    messaging::v1::messaging_service_client::MessagingServiceClient,
};
use tonic::transport::{Channel, Endpoint};

#[derive(Clone)]
pub struct Backends {
    pub identity: IdentityServiceClient<Channel>,
    pub keys: KeysServiceClient<Channel>,
    pub conversations: ConversationsServiceClient<Channel>,
    pub messaging: MessagingServiceClient<Channel>,
}

impl Backends {
    pub fn connect_lazy(settings: &Settings) -> anyhow::Result<Self> {
        let channel = |name: &str, var: &str, port: u16| -> anyhow::Result<Channel> {
            let scheme = if settings.tls.is_some() {
                "https"
            } else {
                "http"
            };
            let url = env(var).unwrap_or_else(|| format!("{scheme}://{name}:{port}"));
            let mut endpoint = Endpoint::from_shared(url.clone())
                .with_context(|| format!("{var}={url} is not a valid URL"))?;
            if let Some(paths) = &settings.tls {
                // The certificate SAN is the service name, regardless of the address used.
                endpoint = endpoint.tls_config(tls::client_tls(paths, name)?)?;
            }
            Ok(endpoint.connect_lazy())
        };
        Ok(Self {
            identity: IdentityServiceClient::new(channel(
                "identity",
                "PEERKU_IDENTITY_URL",
                50051,
            )?),
            keys: KeysServiceClient::new(channel("keys", "PEERKU_KEYS_URL", 50052)?),
            conversations: ConversationsServiceClient::new(channel(
                "conversations",
                "PEERKU_CONVERSATIONS_URL",
                50053,
            )?),
            messaging: MessagingServiceClient::new(channel(
                "messaging",
                "PEERKU_MESSAGING_URL",
                50054,
            )?),
        })
    }
}
