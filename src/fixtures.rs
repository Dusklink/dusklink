//! Local TCP fixtures shared by desktop integration tests.
use crate::{
    client::Client,
    room::{COMPONENT, MAGIC},
};
use dusklink_server::Server;
use serde_json::{Value, json};
use std::{
    fs,
    io::{Read, Write},
    net::TcpListener,
    thread,
};

fn listener() -> (TcpListener, Client) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    (
        listener,
        Client {
            addr,
            ..Default::default()
        },
    )
}

pub fn server(tls: bool) -> (TcpListener, Client, Server) {
    let (listener, mut client) = listener();
    let mut server = Server::default();
    if tls {
        let temp = tempfile::tempdir().unwrap();
        let cert = rcgen::generate_simple_self_signed(vec!["127.0.0.1".into()]).unwrap();
        let chain = temp.path().join("test.pem");
        let key = temp.path().join("test.key");
        fs::write(&chain, cert.cert.pem()).unwrap();
        fs::write(&key, cert.signing_key.serialize_pem()).unwrap();
        server = server.with_tls(&chain, &key).unwrap();
        client.addr = format!("tls://{}", client.addr);
        client.trust = Some(crate::client::make_config(Some(chain)).unwrap());
    }
    (listener, client, server)
}

pub fn register(base: &Client, name: &str) -> (Client, Value) {
    let mut client = base.clone();
    let account = client
        .rpc(json!({"op":"register","name":name,"password":"test-password"}))
        .unwrap();
    client.token = account["token"].as_str().unwrap().to_owned();
    (client, account)
}

pub fn component_reply(id: u8, reply: Vec<u8>) -> (Client, thread::JoinHandle<()>) {
    let (listener, client) = listener();
    let worker = thread::spawn(move || {
        let mut stream = listener.accept().unwrap().0;
        let mut header = [0; 5];
        stream.read_exact(&mut header).unwrap();
        assert_eq!(&header[..4], MAGIC);
        assert_eq!(header[4], COMPONENT);
        stream.write_all(MAGIC).unwrap();
        let mut request = [0];
        stream.read_exact(&mut request).unwrap();
        assert_eq!(request[0], id);
        stream.write_all(&reply).unwrap();
    });
    (client, worker)
}
