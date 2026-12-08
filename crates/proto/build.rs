//! Compiles every `.proto` under `<repo>/proto` into Rust.
//! Requires `protoc` on PATH (`brew install protobuf`).

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let proto_root = std::path::Path::new("../../proto");
    let files = [
        "peerku/common/v1/common.proto",
        "peerku/wire/v1/wire.proto",
        "peerku/edge/v1/edge.proto",
        "peerku/identity/v1/identity.proto",
        "peerku/keys/v1/keys.proto",
        "peerku/conversations/v1/conversations.proto",
        "peerku/messaging/v1/messaging.proto",
    ];
    let paths: Vec<_> = files.iter().map(|f| proto_root.join(f)).collect();
    tonic_prost_build::configure().compile_protos(&paths, &[proto_root.to_path_buf()])?;
    println!("cargo:rerun-if-changed=../../proto");
    Ok(())
}
