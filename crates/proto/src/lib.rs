//! Generated types for the shared Peerku protobuf definitions.
//!
//! The module nesting mirrors the protobuf package hierarchy
//! (`peerku.<domain>.v1`) because generated code refers to sibling packages
//! with relative `super::` paths.

#![allow(clippy::all, clippy::pedantic)]

pub mod peerku {
    pub mod common {
        pub mod v1 {
            tonic::include_proto!("peerku.common.v1");
        }
    }
    pub mod wire {
        pub mod v1 {
            tonic::include_proto!("peerku.wire.v1");
        }
    }
    pub mod edge {
        pub mod v1 {
            tonic::include_proto!("peerku.edge.v1");
        }
    }
    pub mod identity {
        pub mod v1 {
            tonic::include_proto!("peerku.identity.v1");
        }
    }
    pub mod keys {
        pub mod v1 {
            tonic::include_proto!("peerku.keys.v1");
        }
    }
    pub mod conversations {
        pub mod v1 {
            tonic::include_proto!("peerku.conversations.v1");
        }
    }
    pub mod messaging {
        pub mod v1 {
            tonic::include_proto!("peerku.messaging.v1");
        }
    }
}

pub use peerku::{common, conversations, edge, identity, keys, messaging, wire};
