//! End-to-end test of the handshake state machine against a fake CM server
//! that speaks the real wire protocol (framing + the three handshake
//! messages). It cannot verify RSA decryption - that needs Valve's private
//! key, which is the entire point of the exchange - but it does verify
//! every byte *we* control: framing, header fields, and that the
//! `ChannelEncryptResponse` we send is shaped exactly per the protocol
//! (right EMsg, echoed protocol_version, a 128-byte RSA-1024 ciphertext,
//! and a correct CRC-32 of it).

use steam_cm::emsg::{
    K_EMSG_CHANNEL_ENCRYPT_REQUEST, K_EMSG_CHANNEL_ENCRYPT_RESPONSE, K_EMSG_CHANNEL_ENCRYPT_RESULT,
};
use steam_cm::framing::{read_packet, write_packet};
use steam_cm::header::{MsgHeader, HEADER_LEN};
use steam_cm::{CmConnection, ConnectError};
use tokio::net::{TcpListener, TcpStream};

const K_EUNIVERSE_PUBLIC: u32 = 1;

/// Plays the server side of the handshake. Returns the `protocol_version`
/// and `encrypted_key` the client sent, so the test can assert on them.
async fn run_fake_server(mut stream: TcpStream, result: u32) -> (u32, Vec<u8>) {
    // 1. Send ChannelEncryptRequest(protocol_version=2, universe=Public, nonce).
    let mut request_packet = MsgHeader::new(K_EMSG_CHANNEL_ENCRYPT_REQUEST)
        .encode()
        .to_vec();
    request_packet.extend_from_slice(&2u32.to_le_bytes()); // protocol_version
    request_packet.extend_from_slice(&K_EUNIVERSE_PUBLIC.to_le_bytes());
    request_packet.extend_from_slice(&[0xAAu8; 16]); // nonce
    write_packet(&mut stream, &request_packet).await.unwrap();

    // 2. Receive & sanity-check ChannelEncryptResponse.
    let packet = read_packet(&mut stream).await.unwrap();
    let header = MsgHeader::decode(&packet).unwrap();
    assert_eq!(header.emsg, K_EMSG_CHANNEL_ENCRYPT_RESPONSE);

    let body = &packet[HEADER_LEN..];
    let protocol_version = u32::from_le_bytes(body[0..4].try_into().unwrap());
    let key_len = u32::from_le_bytes(body[4..8].try_into().unwrap()) as usize;
    let encrypted_key = body[8..8 + key_len].to_vec();
    let crc = u32::from_le_bytes(body[8 + key_len..12 + key_len].try_into().unwrap());
    assert_eq!(crc, crc32fast::hash(&encrypted_key));

    // 3. Reply with the handshake result the test asked for.
    let mut result_packet = MsgHeader::new(K_EMSG_CHANNEL_ENCRYPT_RESULT).encode().to_vec();
    result_packet.extend_from_slice(&result.to_le_bytes());
    write_packet(&mut stream, &result_packet).await.unwrap();

    (protocol_version, encrypted_key)
}

#[tokio::test]
async fn successful_handshake_produces_a_connected_session() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    let server = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        run_fake_server(stream, 1 /* k_EResultOK */).await
    });

    let connection = CmConnection::connect(addr).await.expect("handshake should succeed");
    assert_eq!(connection.universe, K_EUNIVERSE_PUBLIC);

    let (protocol_version, encrypted_key) = server.await.unwrap();
    assert_eq!(protocol_version, 2, "client must echo back the server's protocol_version");
    // RSA-1024 OAEP ciphertexts are always exactly 128 bytes.
    assert_eq!(encrypted_key.len(), 128);
}

#[tokio::test]
async fn server_rejection_is_surfaced_as_an_error() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    let server = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        run_fake_server(stream, 2 /* k_EResultFail */).await
    });

    let err = CmConnection::connect(addr)
        .await
        .expect_err("a failing EResult must surface as an error");
    assert!(matches!(err, ConnectError::Rejected(2)));

    server.await.unwrap();
}
