use fourdm_rtc::{Event, Session};
use std::{
    collections::BTreeSet,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

fn mesh(count: usize) -> Vec<Session> {
    mesh_with_delay(count, Arc::default())
}

fn mesh_with_delay(count: usize, delay: Arc<AtomicBool>) -> Vec<Session> {
    let (mut peers, relays): (Vec<_>, Vec<_>) = (1..=count as i64)
        .map(|n| Session::relayed(n).unwrap())
        .unzip();
    let targets: Vec<_> = relays
        .iter()
        .map(|r| (r.incoming.clone(), r.wake.clone()))
        .collect();
    for (i, relay) in relays.into_iter().enumerate() {
        let targets = targets.clone();
        let delay = delay.clone();
        thread::spawn(move || {
            for (to, data) in relay.outgoing {
                if i == 0 && data.len() > 1000 && delay.swap(false, Ordering::Relaxed) {
                    thread::sleep(Duration::from_millis(20));
                }
                let (tx, wake) = &targets[to as usize - 1];
                if tx.try_send((i as i64 + 1, data)).is_ok() {
                    let _ = wake.wake();
                }
            }
        });
    }
    connect(&mut peers);
    peers
}

fn connect(peers: &mut [Session]) {
    let count = peers.len();
    let ids: Vec<_> = (1..=count as i64).collect();
    for p in peers.iter_mut() {
        p.update_peers(&ids);
    }
    let mut connections = BTreeSet::new();
    let start = Instant::now();
    while connections.len() < count * (count - 1) {
        assert!(
            start.elapsed() < Duration::from_secs(8),
            "only connected {connections:?}"
        );
        for a in 0..count {
            while let Some(ev) = peers[a].poll() {
                match ev {
                    Event::Connected(b, true) => {
                        connections.insert((a + 1, b));
                    }
                    Event::Signal(b, data) => {
                        assert!(data.get("offer").or_else(|| data.get("answer")).is_some());
                        let msg =
                            serde_json::from_slice(&serde_json::to_vec(&data).unwrap()).unwrap();
                        peers[b as usize - 1].signal(a as i64 + 1, msg);
                    }
                    event => panic!("unexpected event {event:?}"),
                }
            }
        }
        thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn screen_installation_is_per_viewer_and_can_change_mid_call() {
    let mut peers = mesh(3);
    for ready in [false, true] {
        let status = format!(r#"{{"screen_plugin":{ready}}}"#).into_bytes();
        peers[1].send(3, status.clone());
        let deadline = Instant::now() + Duration::from_secs(4);
        loop {
            assert!(Instant::now() < deadline, "missing viewer status");
            if let Some(Event::Media(2, 3, bytes)) = peers[0].poll() {
                assert_eq!(bytes, status);
                break;
            }
            thread::sleep(Duration::from_millis(2));
        }
        let mut voice = false;
        let mut screens = [false; 2];
        loop {
            assert!(
                Instant::now() < deadline,
                "voice={voice}, screens={screens:?}"
            );
            peers[0].send(1, vec![0, 7]);
            peers[0].send(2, vec![0, 0, 1, 9, ready as u8]);
            thread::sleep(Duration::from_millis(20));
            for (i, peer) in peers[1..].iter_mut().enumerate() {
                while let Some(event) = peer.poll() {
                    match event {
                        Event::Media(1, 1, _) if i == 0 => voice = true,
                        Event::Media(1, 2, frame) => {
                            assert!(i != 0 || ready, "screen sent to viewer without plugin");
                            screens[i] |= frame.last() == Some(&(ready as u8));
                        }
                        _ => {}
                    }
                }
            }
            if voice && screens == [ready, true] {
                break;
            }
        }
    }
}

#[test]
fn leave_and_rejoin() {
    let mut peers = mesh(2);
    for p in &mut peers {
        p.update_peers(&[]);
    }
    let start = Instant::now();
    for p in &mut peers {
        while !matches!(p.poll(), Some(Event::Connected(_, false))) {
            assert!(start.elapsed() < Duration::from_secs(2));
            thread::sleep(Duration::from_millis(2));
        }
    }
    connect(&mut peers);
    peers[1].send(3, vec![42]);
    let start = Instant::now();
    loop {
        if let Some(Event::Media(2, 3, payload)) = peers[0].poll() {
            assert_eq!(payload, vec![42]);
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(2));
        thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn six_peer_mesh() {
    let mut peers = mesh(6);
    for (i, p) in peers.iter_mut().enumerate() {
        p.send(1, vec![i as u8; 120]);
        p.send(3, vec![i as u8; 45]);
    }
    let mut arrivals = BTreeSet::new();
    let start = Instant::now();
    while arrivals.len() < peers.len() * (peers.len() - 1) * 2 {
        assert!(
            start.elapsed() < Duration::from_secs(4),
            "only got {arrivals:?}"
        );
        for (i, p) in peers.iter_mut().enumerate() {
            if let Some(Event::Media(n, kind, data)) = p.poll() {
                assert_ne!(n, i as i64 + 1);
                assert_eq!(data, vec![n as u8 - 1; if kind == 1 { 120 } else { 45 }]);
                arrivals.insert((i, n, kind));
            }
        }
        thread::sleep(Duration::from_millis(2));
    }
    peers[0].update_peers(&[2, 3, 4, 5]);
    let start = Instant::now();
    while !matches!(peers[0].poll(), Some(Event::Connected(6, false))) {
        assert!(start.elapsed() < Duration::from_secs(1));
        thread::sleep(Duration::from_millis(2));
    }
}
#[test]
fn native_mic_negotiates_per_peer_and_keeps_system_audio_separate() {
    let mut peers = mesh(3);
    for (i, p) in peers.iter_mut().enumerate() {
        let state = serde_json::json!({"mic":true, "opus_red": i != 2});
        p.send(3, serde_json::to_vec(&state).unwrap());
    }
    let start = Instant::now();
    let mut ready = BTreeSet::new();
    while ready.len() < 6 {
        for (i, p) in peers.iter_mut().enumerate() {
            if let Some(Event::Media(peer, 3, _)) = p.poll() {
                ready.insert((i, peer));
            }
        }
        assert!(start.elapsed() < Duration::from_secs(3));
        thread::sleep(Duration::from_millis(1));
    }
    peers[0].send(1, vec![0, 90, 91]);
    peers[0].send(1, vec![1, 95, 96]);
    let mut received = BTreeSet::new();
    while received.len() < 4 {
        for (i, p) in peers.iter_mut().enumerate().skip(1) {
            match p.poll() {
                Some(Event::NativeOpus {
                    peer: 1,
                    missing: 0,
                    previous,
                    packet,
                }) if i == 1 => {
                    assert!(previous.is_empty());
                    assert_eq!(packet, [90, 91]);
                    received.insert((i, 0));
                }
                Some(Event::Media(1, 1, packet)) => {
                    if packet[0] == 0 {
                        assert_eq!(i, 2);
                        assert_eq!(packet, [0, 90, 91]);
                    } else {
                        assert_eq!(packet, [1, 95, 96]);
                    }
                    received.insert((i, packet[0]));
                }
                None => {}
                other => panic!("unexpected message {other:?}"),
            }
        }
        assert!(start.elapsed() < Duration::from_secs(5));
        thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn screen_fragmentation_and_audio_priority() {
    let delay = Arc::new(AtomicBool::new(false));
    let mut peers = mesh_with_delay(2, delay.clone());
    let start = Instant::now();
    let frame: Vec<_> = (0..2 * 1024 * 1024).map(|n| (n % 253) as u8).collect();
    // An idle interval must not count against a newly queued voice packet's
    // 60 ms lifetime when the first screen fragments fill the SCTP window.
    thread::sleep(Duration::from_millis(90));
    delay.store(true, Ordering::Relaxed);
    peers[0].send(2, frame.clone());
    thread::sleep(Duration::from_millis(1));
    peers[0].send(1, vec![90; 80]);
    peers[0].send(3, vec![42; 5]);
    let mut arrivals = vec![];
    while arrivals.len() < 3 {
        assert!(
            start.elapsed() < Duration::from_secs(15),
            "arrivals {arrivals:?}"
        );
        if let Some(Event::Media(1, k, d)) = peers[1].poll() {
            if k == 2 {
                assert!(d == frame);
            }
            arrivals.push((k, start.elapsed()));
        }
        thread::sleep(Duration::from_millis(1));
    }
    eprintln!("arrivals {arrivals:?}");
    assert!(arrivals[0].0 != 2 && arrivals[1].0 != 2);
}

/// Explicit test for mesh throughput, including per-peer Opus-sized payloads
/// and regular state updates during an active screen broadcast.
#[test]
#[ignore = "sustained local throughput benchmark"]
fn sustained_load() {
    let count = std::env::var("FOURDM_PEERS")
        .or_else(|_| std::env::var("ECHO_PEERS"))
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(6);
    assert!(count >= 2);
    let mut peers = mesh(count);
    for (fps, mbps) in [(30, 14), (60, 7)] {
        let seconds = 5;
        let frames = fps * seconds;
        let bytes = mbps * 1_000_000 / 8 / fps;
        let mut sent = 0;
        let mut audio = 0;
        let mut received = vec![0; count];
        let mut voice = 0;
        let mut delays = vec![];
        let mut voice_delays = vec![];
        let start = Instant::now();
        let mut drained = Duration::ZERO;
        while start.elapsed().as_secs_f64() < seconds as f64 + 2. {
            if sent < frames && start.elapsed() >= Duration::from_secs_f64(sent as f64 / fps as f64)
            {
                let mut frame = vec![sent as u8; bytes];
                frame[..8].copy_from_slice(&(start.elapsed().as_micros() as u64).to_le_bytes());
                peers[0].send(2, frame);
                sent += 1;
            }
            if audio < seconds * 50 && start.elapsed() >= Duration::from_millis((audio * 20) as u64)
            {
                for p in &mut peers {
                    if audio % 25 == 0 {
                        p.send(3, br#"{"mic":true,"opus_red":true}"#.to_vec());
                    }
                    // 20 ms at the desktop microphone's 96 kbps plus its tag.
                    let mut data = vec![0; 241];
                    data[1..9].copy_from_slice(&(start.elapsed().as_micros() as u64).to_le_bytes());
                    p.send(1, data);
                }
                audio += 1;
            }
            for (i, p) in peers.iter_mut().enumerate() {
                while let Some(event) = p.poll() {
                    match event {
                        Event::NativeOpus { packet, .. } => {
                            let timestamp = u64::from_le_bytes(packet[..8].try_into().unwrap());
                            voice += 1;
                            voice_delays.push(
                                (start.elapsed().as_micros() as u64).saturating_sub(timestamp),
                            );
                        }
                        Event::Media(_, kind, d) => {
                            let offset = usize::from(kind == 1);
                            let timestamp =
                                u64::from_le_bytes(d[offset..offset + 8].try_into().unwrap());
                            let delta =
                                (start.elapsed().as_micros() as u64).saturating_sub(timestamp);
                            if kind == 2 {
                                assert_eq!(d.len(), bytes);
                                received[i] += 1;
                                delays.push(delta);
                                drained = start.elapsed();
                            } else if kind == 1 {
                                voice += 1;
                                voice_delays.push(delta);
                            }
                        }
                        other => panic!("unexpected event during benchmark: {other:?}"),
                    }
                }
            }
            if voice == count * (count - 1) * 50 * seconds && delays.len() == (count - 1) * frames {
                break;
            }
            thread::sleep(Duration::from_millis(1));
        }
        delays.sort_unstable();
        voice_delays.sort_unstable();
        assert!(!delays.is_empty() && !voice_delays.is_empty());
        eprintln!(
            "{} peers, {} Mbps each, {} fps, {}/{} frames, per endpoint {:?}, last frame {:?}, screen latency p50/p95 {:?}/{:?}ms, audio {}/{}, latency p50/p95 {:?}/{:?}ms",
            count,
            mbps,
            fps,
            delays.len(),
            (count - 1) * frames,
            received,
            drained,
            delays[delays.len() / 2] / 1000,
            delays[delays.len() * 95 / 100] / 1000,
            voice,
            count * (count - 1) * 50 * seconds,
            voice_delays[voice / 2] / 1000,
            voice_delays[voice * 95 / 100] / 1000
        );
        for &n in &received[1..] {
            assert!(n * 100 >= frames * 95);
        }
        assert!(voice * 100 >= count * (count - 1) * 50 * seconds * 95);
    }
}
