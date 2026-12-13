//! Sanity check that the generated protobuf types actually encode/decode -
//! not just that `build.rs` ran without panicking.

use prost::Message;
use steam_protos::{CMsgClientLogon, CMsgMulti, CMsgProtoBufHeader};

#[test]
fn client_logon_roundtrips() {
    let msg = CMsgClientLogon {
        protocol_version: Some(65580),
        client_language: Some("english".to_string()),
        should_remember_password: Some(true),
        ..Default::default()
    };

    let mut buf = Vec::new();
    msg.encode(&mut buf).expect("encode CMsgClientLogon");

    let decoded = CMsgClientLogon::decode(buf.as_slice()).expect("decode CMsgClientLogon");
    assert_eq!(decoded.protocol_version, Some(65580));
    assert_eq!(decoded.client_language.as_deref(), Some("english"));
    assert_eq!(decoded.should_remember_password, Some(true));
}

#[test]
fn proto_buf_header_roundtrips() {
    let header = CMsgProtoBufHeader {
        steamid: Some(76561197960265728),
        client_sessionid: Some(1),
        ..Default::default()
    };

    let mut buf = Vec::new();
    header.encode(&mut buf).expect("encode CMsgProtoBufHeader");

    let decoded = CMsgProtoBufHeader::decode(buf.as_slice()).expect("decode CMsgProtoBufHeader");
    assert_eq!(decoded.steamid, Some(76561197960265728));
}

#[test]
fn multi_message_roundtrips() {
    let multi = CMsgMulti {
        size_unzipped: Some(0),
        message_body: Some(prost::bytes::Bytes::from_static(b"payload")),
    };

    let mut buf = Vec::new();
    multi.encode(&mut buf).expect("encode CMsgMulti");

    let decoded = CMsgMulti::decode(buf.as_slice()).expect("decode CMsgMulti");
    assert_eq!(decoded.message_body.as_deref(), Some(b"payload".as_slice()));
}
