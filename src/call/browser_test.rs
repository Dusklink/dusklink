//! Echo the fake browser microphone through the production signaling and
//! native Opus track. No desktop audio devices are opened.
use super::*;
use std::net::TcpListener;

#[test]
#[ignore = "requires node, playwright-core and a Chromium browser"]
fn browser_voice_round_trip() {
    let (tcp, base, server) = crate::fixtures::server(false);
    let http = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", http.local_addr().unwrap());
    server.start_web(http, None).unwrap();
    thread::spawn(move || server.run(tcp));
    let (client, user) = crate::fixtures::register(&base, "Desktop");
    let me = user["id"].as_i64().unwrap();
    let group = client
        .rpc(json!({"op":"create_server","name":"Testing"}))
        .unwrap();
    let channels = client
        .rpc(json!({"op":"channels","server":group["id"]}))
        .unwrap();
    let channel = &channels["items"][1]["id"];
    let (mut rtc, relay) = Session::relayed(me).unwrap();
    let (signals, out) = mpsc::channel();
    let (input, roster) = mpsc::channel();
    let stop = Arc::new(AtomicBool::new(false));
    let closed = stop.clone();
    let target = json!({"channel":channel});
    let sender =
        thread::spawn(move || signaling(client, target, relay, closed, out, input, |_| {}));
    let mut child = std::process::Command::new("node")
        .args([
            "server/tests/mixed-voice.cjs",
            &url,
            group["invite"].as_str().unwrap(),
        ])
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(55);
    let mut mic = false;
    let mut echoed = 0;
    let mut decoded = false;
    let mut audio = Audio::configured(None, Some("dusklink-test-no-speaker"));
    audio.deafen(true);
    let result = loop {
        if let Some(done) = child.try_wait().unwrap() {
            break done;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("browser timed out");
        }
        for reply in roster.try_iter() {
            let reply = reply.unwrap();
            rtc.update_roster(
                reply["peers"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|p| {
                        assert_eq!(p["web"], true);
                        (
                            p["id"].as_i64().unwrap(),
                            (p["generation"].as_str().unwrap().to_owned(), true),
                        )
                    })
                    .collect(),
            );
            for msg in reply["signals"].as_array().unwrap() {
                rtc.signal(msg["from"].as_i64().unwrap(), msg["data"].clone());
            }
        }
        while let Some(e) = rtc.poll() {
            match e {
                Event::Signal(to, data) => signals.send((to, data)).unwrap(),
                Event::Connected(_, true) => {
                    rtc.send(STATE, json!({"mic":false}).to_string().into_bytes())
                }
                Event::Media(_, STATE, bytes) => {
                    mic = serde_json::from_slice::<V>(&bytes).unwrap()["mic"] == true;
                    rtc.send(STATE, bytes);
                }
                Event::BrowserOpus {
                    peer,
                    sequence,
                    timestamp,
                    mut packet,
                } if mic => {
                    decoded |= audio.receive_rtp(peer, sequence, timestamp, &packet);
                    packet.insert(0, 0);
                    rtc.send(OPUS, packet);
                    echoed += 1;
                }
                _ => (),
            }
        }
        thread::sleep(Duration::from_millis(3));
    };
    stop.store(true, Ordering::Release);
    sender.join().unwrap();
    assert!(result.success(), "echoed {echoed} packets");
    println!("echoed {echoed} packets");
    assert!(echoed >= 10 && decoded);
}

// Both native signaling and TURN must share the production TLS listener.
#[test]
fn native_and_turn_share_tls_port() {
    use std::io::{Read, Write};
    let (listener, client, server) = crate::fixtures::server(true);
    let addr = listener.local_addr().unwrap();
    thread::spawn(move || server.run(listener));
    let user = client
        .rpc(json!({"op":"register","name":"TLS","password":"test-password"}))
        .unwrap();
    assert!(user["id"].is_i64());
    let conn = rustls::ClientConnection::new(client.trust.unwrap(), addr.ip().into()).unwrap();
    let mut socket =
        rustls::StreamOwned::new(conn, crate::room::connect(&addr.to_string()).unwrap());
    // An empty STUN Binding request, with a known transaction ID.
    let request = [
        0, 1, 0, 0, 0x21, 0x12, 0xa4, 0x42, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12,
    ];
    socket.write_all(&request).unwrap();
    socket.flush().unwrap();
    let mut response = [0; 20];
    socket.read_exact(&mut response).unwrap();
    assert_eq!(&response[..2], &[1, 1]);
    assert_eq!(&response[4..], &request[4..]);
}
