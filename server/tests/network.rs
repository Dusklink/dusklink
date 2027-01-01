//! End-to-end tests use an isolated loopback listener and a fresh DB per test.
use dusklink_server::Server;
use dusklink_server::protocol::{self, Packet};
use serde_json::{Value, json};
use std::{
    io::{Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

// Keep operation names and wire field names explicit at each call site.
macro_rules! req {
    (@value $key:ident) => { $key };
    (@value $key:ident: $value:expr) => { $value };
    ($op:ident $(, $key:ident $(: $value:expr)?)* $(,)?) => {
        json!({"op":stringify!($op) $(, (stringify!($key)): req!(@value $key $(: $value)?))*})
    };
}

// Keep SQLite WAL files and the component cache in an isolated directory too.
fn persistent_server() -> (tempfile::TempDir, PathBuf, Running) {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("dusklink.sqlite3");
    let server = Running::start(&db);
    (dir, db, server)
}
struct Running {
    address: SocketAddr,
    stop: Arc<AtomicBool>,
    worker: Option<thread::JoinHandle<()>>,
}
impl Running {
    fn start(path: &Path) -> Self {
        Self::with_registration(path, true)
    }
    fn with_registration(path: &Path, registration: bool) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = Server::open_with_registration(path, registration).unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let done = stop.clone();
        let worker = thread::spawn(move || {
            for incoming in listener.incoming() {
                let stream = incoming.unwrap();
                if done.load(Ordering::Acquire) {
                    break;
                }
                server.accept(stream);
            }
        });
        Self {
            address,
            stop,
            worker: Some(worker),
        }
    }
    fn rpc(&self, bytes: &[u8]) -> Value {
        let mut socket = TcpStream::connect_timeout(&self.address, Duration::from_secs(2)).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(30)))
            .unwrap();
        socket.set_nodelay(true).unwrap();
        socket.write_all(b"DUSK\x03").unwrap();
        let mut buf = [0; 4];
        socket.read_exact(&mut buf).unwrap();
        assert_eq!(&buf, b"DUSK");
        socket
            .write_all(&(bytes.len() as u32).to_be_bytes())
            .unwrap();
        socket.write_all(bytes).unwrap();
        socket.read_exact(&mut buf).unwrap();
        let size = u32::from_be_bytes(buf) as usize;
        assert!((1..=12 * 1024 * 1024).contains(&size));
        let mut payload = vec![0; size];
        socket.read_exact(&mut payload).unwrap();
        assert_eq!(socket.read(&mut buf).unwrap(), 0);
        serde_json::from_slice(&payload).unwrap()
    }
    fn invoke(&self, user: &Value, mut req: Value) -> Value {
        req["token"] = user["token"].clone();
        self.rpc(&serde_json::to_vec(&req).unwrap())
    }
    fn ok(&self, user: &Value, req: Value) -> Value {
        let reply = self.invoke(user, req.clone());
        assert!(
            reply.is_object() && reply["error"].is_null(),
            "{} returned: {}",
            req["op"],
            reply
        );
        reply
    }
    fn deny(&self, user: &Value, req: Value) {
        let reply = self.invoke(user, req.clone());
        assert!(
            reply["error"].is_string(),
            "{} should have been denied",
            req["op"]
        );
    }
    fn befriend(&self, a: &Value, b: &Value) {
        self.ok(a, req!(add_friend, name: b["name"]));
        self.ok(b, req!(accept_friend, user: a["id"]));
    }
    fn login(&self, name: &str) -> Value {
        self.ok(&Value::Null, req!(login, name, password: "sample-password"))
    }
    fn users<const N: usize>(&self, names: [&str; N]) -> [Value; N] {
        names.map(|name| self.register(name))
    }
    fn register(&self, name: &str) -> Value {
        self.ok(
            &Value::Null,
            req!(register, name, password: "sample-password"),
        )
    }
}
impl Drop for Running {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        let _ = TcpStream::connect(self.address);
        self.worker.take().unwrap().join().unwrap();
    }
}

fn array(value: &Value) -> &[Value] {
    value.as_array().unwrap()
}

fn enter_room(
    server: &Running,
    code: Option<[u8; 16]>,
    name: &str,
) -> (TcpStream, usize, [u8; 16]) {
    let mut socket = TcpStream::connect(server.address).unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    socket.set_nodelay(true).unwrap();
    let action = if code.is_some() {
        protocol::ENTER
    } else {
        protocol::CREATE
    };
    socket.write_all(protocol::MAGIC).unwrap();
    socket.write_all(&[action]).unwrap();
    let mut magic = [0; 4];
    socket.read_exact(&mut magic).unwrap();
    assert_eq!(&magic, protocol::MAGIC);
    if let Some(id) = code {
        socket.write_all(&id).unwrap();
    }
    Packet(protocol::JOIN, 0, name.as_bytes().to_vec())
        .write(&mut socket)
        .unwrap();
    let id = protocol::read_status(&mut socket).unwrap();
    let mut uuid = [0; 16];
    socket.read_exact(&mut uuid).unwrap();
    assert!(code.is_none_or(|requested| requested == uuid));
    (socket, id, uuid)
}

#[test]
fn temporary_room_extended_ids_full_roster_and_rejoin() {
    use protocol::{JOIN, LEFT, MIC, TEXT};
    let server = Running::start(Path::new(":memory:"));
    let (mut owner, id, code) = enter_room(&server, None, "user0");
    assert_eq!(id, 0);
    let mut guests = Vec::new();
    // Initial snapshot exceeds the 24-packet live media queue.
    for i in 1..=16 {
        let name = format!("user{i}");
        let (mut socket, id, _) = enter_room(&server, Some(code), &name);
        assert_eq!(id, i);
        let Packet(kind, actual, bytes) = Packet::read(&mut owner).unwrap();
        assert_eq!((kind, actual, bytes), (JOIN, id, name.into_bytes()));
        for j in 0..i {
            let Packet(kind, actual, bytes) = Packet::read(&mut socket).unwrap();
            assert_eq!(
                (kind, actual, bytes),
                (JOIN, j, format!("user{j}").into_bytes())
            );
            assert!(matches!(Packet::read(&mut socket).unwrap(), Packet(MIC,id,_) if id==j));
        }
        guests.push(socket);
    }
    // Identity comes from the connection, even when the packet claims a large ID.
    Packet(TEXT, 65537, b"hello".to_vec())
        .write(&mut guests[5])
        .unwrap();
    assert!(matches!(Packet::read(&mut owner).unwrap(), Packet(TEXT,6,body) if body==b"hello"));
    drop(guests.remove(3));
    assert!(matches!(
        Packet::read(&mut owner).unwrap(),
        Packet(LEFT, 4, _)
    ));
    let (_socket, id, _) = enter_room(&server, Some(code), "back");
    assert_eq!(id, 4);
    assert!(matches!(
        Packet::read(&mut owner).unwrap(),
        Packet(JOIN, 4, _)
    ));
}

#[test]
fn persistence_session_and_message_pagination() {
    let (_dir, db, server) = persistent_server();
    let guest = Value::Null;
    assert_eq!(
        server.ok(&guest, req!(hello))["version"],
        env!("CARGO_PKG_VERSION")
    );
    assert!(server.rpc(b"not JSON")["error"].is_string());
    server.deny(&guest, req!(servers));
    server.deny(&guest, req!(register, name: "user", password: "123"));
    let user = server.register("User");
    server.deny(
        &guest,
        req!(register, name: "user", password: "sample-password"),
    );
    server.deny(
        &guest,
        req!(login, name: "User", password: "wrong-password"),
    );
    let community = server.ok(&user, req!(create_server, name: "山海社区"));
    let channels = server.ok(&user, req!(channels, server: community["id"]));
    assert_eq!(channels["items"][0]["kind"], "text");
    assert_eq!(channels["items"][1]["kind"], "voice");
    let channel = &channels["items"][0]["id"];
    for i in 1..=103 {
        assert_eq!(
            server.ok(&user, req!(send, channel, text: i.to_string()))["id"],
            i
        );
    }
    drop(server);
    let reopened = Running::start(&db);
    assert_eq!(
        reopened.ok(&user, req!(servers))["items"][0]["name"],
        "山海社区"
    );
    let recent = reopened.ok(&user, req!(messages, channel));
    assert_eq!(array(&recent["items"]).len(), 100);
    assert_eq!(recent["items"][0]["text"], "4");
    assert_eq!(recent["items"][99]["text"], "103");
    let context = reopened.ok(&user, req!(messages, channel, around: 53));
    assert_eq!(array(&context["items"]).len(), 21);
    assert_eq!(context["items"][0]["id"], 43);
    assert_eq!(context["items"][10]["id"], 53);
    assert_eq!(context["items"][20]["id"], 63);
    let first = reopened.ok(&user, req!(messages, channel, around: 1));
    assert_eq!(array(&first["items"]).len(), 11);
    reopened.deny(&user, req!(messages, channel, around: 1, query: "x"));
    let older = reopened.ok(&user, req!(messages, channel, before: 4));
    assert_eq!(array(&older["items"]).len(), 3);
    let newer = reopened.ok(&user, req!(messages, channel, after: 2));
    assert_eq!(newer["items"][0]["text"], "3");
    assert_eq!(newer["items"][99]["text"], "102");
    reopened.ok(&user, req!(logout));
    reopened.deny(&user, req!(servers));
    let second = reopened.login("user");
    assert_eq!(second["id"], user["id"]);
    assert_ne!(second["token"], user["token"]);
}

#[test]
fn custom_community_invites() {
    let s = Running::start(Path::new(":memory:"));
    assert_eq!(s.ok(&Value::Null, req!(hello))["custom_invites"], true);
    let [owner, guest] = s.users(["创建者", "来客"]);
    let create = |invite: Value| req!(create_server, name: "小队", invite);
    for bad in [
        json!("abc"),
        json!("two words"),
        json!("foo#bar"),
        json!("x".repeat(25)),
        json!(1234),
    ] {
        s.deny(&owner, create(bad));
    }
    let group = s.ok(&owner, create(json!("  Go_7  ")));
    assert_eq!(group["invite"], "go_7");
    let rotate = |invite: &str| req!(rotate_invite, server: group["id"], invite);
    let join = |invite: &str| req!(join_server, invite);
    s.deny(&guest, create(json!("GO_7")));
    let other = s.ok(&guest, create(json!("abcd")));
    s.deny(&owner, rotate("ABCD"));
    s.deny(&owner, rotate("go_7"));
    s.deny(&owner, rotate("bad/format"));
    assert_eq!(s.ok(&guest, join(" Go_7 "))["id"], group["id"]);
    s.deny(&guest, rotate("guest-123"));
    let next = "new-12345678901234567890";
    assert_eq!(s.ok(&owner, rotate(next))["invite"], next);
    s.deny(&guest, join("go_7"));
    s.deny(&guest, create(json!("go_7")));
    s.deny(
        &guest,
        req!(rotate_invite, server: other["id"], invite: "Go_7"),
    );
    assert_eq!(s.ok(&guest, join(next))["id"], group["id"]);
    let generated = s.ok(&owner, rotate("  "));
    let code = generated["invite"].as_str().unwrap();
    assert_eq!(code.len(), 32);
    s.deny(&guest, join(next));
    assert_eq!(s.ok(&guest, join(code))["id"], group["id"]);
    s.ok(&owner, rotate("go_7"));
    s.deny(&guest, join(code));
    assert_eq!(s.ok(&guest, join("GO_7"))["id"], group["id"]);
}

#[test]
fn community_edits_check_each_permission_and_keep_channel_history() {
    use dusklink_server::social::permissions as p;
    let (_dir, db, s) = persistent_server();
    let [owner, guest] = s.users(["社区所有者", "编辑者"]);
    let group = s.ok(&owner, req!(create_server, name: "小队", invite: "team-a"));
    let server = &group["id"];
    let other = s.ok(
        &owner,
        req!(create_server, name: "其他社区", invite: "team-b"),
    );
    s.ok(&guest, req!(join_server, invite: "team-a"));
    let channels = req!(channels, server);
    let initial = s.ok(&owner, channels.clone());
    let text = &initial["items"][0]["id"];
    let voice = &initial["items"][1]["id"];
    let edit = |name: &str, invite: &str| req!(edit_server, server, name, invite);
    let rename = |channel: &Value, name: &str| req!(edit_channel, server, channel, name);
    let snapshot = |s: &Running| s.ok(&owner, req!(servers))["items"][0].clone();
    s.deny(&guest, edit("无权修改", ""));
    s.deny(&guest, rename(text, "无权修改"));
    s.deny(&owner, edit(" ", ""));
    s.deny(&owner, rename(text, &"长".repeat(49)));
    s.ok(&owner, req!(send, channel: text, text: "保留记录"));
    let save = |id: i64, permissions: i64| req!(save_group, server, id, name: "协管", permissions);
    let gid = s.ok(&owner, save(0, p::CHANNELS))["id"].as_i64().unwrap();
    s.ok(
        &owner,
        req!(assign_group, server, user: guest["id"], id: gid),
    );
    drop(s);
    // Simulate the old constraint and a populated group assignment during upgrade.
    rusqlite::Connection::open(&db)
        .unwrap()
        .execute_batch(
            "PRAGMA foreign_keys=OFF;
         CREATE TABLE old_groups(id INTEGER PRIMARY KEY AUTOINCREMENT,server INTEGER NOT NULL,
            name TEXT NOT NULL,permissions INTEGER NOT NULL CHECK(permissions BETWEEN 0 AND 1023),
            UNIQUE(server,id),UNIQUE(server,name));
         INSERT INTO old_groups SELECT * FROM role_groups;
         DROP TABLE role_groups;
         ALTER TABLE old_groups RENAME TO role_groups;
         PRAGMA user_version=2;",
        )
        .unwrap();
    let s = Running::start(&db);
    s.deny(&guest, edit("越权", ""));
    s.ok(&guest, rename(text, "新讨论区"));
    s.ok(&guest, rename(voice, "新语音区"));
    let updated = s.ok(&guest, channels);
    assert_eq!(updated["items"][0]["name"], "新讨论区");
    assert_eq!(updated["items"][1]["name"], "新语音区");
    assert_eq!(updated["items"][1]["kind"], "voice");
    assert_eq!(
        s.ok(&owner, req!(messages, channel: text))["items"][0]["text"],
        "保留记录"
    );
    let foreign = s.ok(&owner, req!(channels, server: other["id"]));
    s.deny(&guest, rename(&foreign["items"][0]["id"], "越界"));
    s.ok(&owner, save(gid, p::EDIT_SERVER));
    s.deny(&guest, rename(text, "权限已收回"));
    s.ok(&guest, edit("新名称", "  "));
    s.deny(&guest, edit("越权换码", "oops"));
    assert_eq!(snapshot(&s)["name"], "新名称");
    assert_eq!(snapshot(&s)["invite"], "team-a");
    assert!(s.ok(&guest, req!(servers))["items"][0]["invite"].is_null());
    s.ok(&owner, save(gid, p::EDIT_SERVER | p::INVITE | p::ROTATE));
    s.deny(&guest, edit("重码应回滚", "team-b"));
    assert_eq!(snapshot(&s)["name"], "新名称");
    s.ok(&guest, edit("新队伍", "team-c"));
    s.deny(&guest, req!(join_server, invite: "team-a"));
    drop(s);
    let s = Running::start(&db);
    assert_eq!(snapshot(&s)["name"], "新队伍");
    assert_eq!(snapshot(&s)["invite"], "team-c");
    s.ok(&owner, req!(delete_group, server, id: gid));
    s.deny(&guest, edit("已删组", ""));
}

#[test]
fn community_roles_attachments_and_private_messages() {
    let server = Running::start(Path::new(":memory:"));
    let [owner, member, stranger] = server.users(["所有者", "朋友", "其他用户"]);
    let group = server.ok(&owner, req!(create_server, name: "开黑房"));
    let id = &group["id"];
    let channel = server.ok(&owner, req!(channels, server: id))["items"][0]["id"].clone();
    server.deny(&stranger, req!(members, server: id));
    server.deny(&stranger, req!(send, channel, text: "hi"));
    server.deny(&owner, req!(leave_server, server: id));
    let invite = server.ok(&owner, req!(rotate_invite, server: id));
    server.deny(&member, req!(join_server, invite: group["invite"]));
    server.ok(&member, req!(join_server, invite: invite["invite"]));
    server.deny(
        &member,
        req!(create_channel, server: id, name: "音乐", kind: "voice"),
    );
    let file = server.ok(
        &owner,
        req!(send, channel, text: "图纸", filename: "file.txt", data: "SGVsbG8="),
    );
    let download = req!(download, file: file["id"]);
    assert_eq!(server.ok(&member, download.clone())["data"], "SGVsbG8=");
    server.deny(&stranger, download.clone());
    server.deny(&member, req!(delete_message, id: file["id"]));
    server.deny(
        &member,
        req!(send, channel, filename: "../bad", data: "YQ=="),
    );
    server.deny(
        &member,
        req!(send, channel, filename: "bad.png", data: "%%"),
    );
    server.deny(
        &member,
        req!(set_role, server: id, user: member["id"], role: "admin"),
    );
    server.ok(
        &owner,
        req!(set_role, server: id, user: member["id"], role: "admin"),
    );
    server.deny(&member, req!(kick, server: id, user: owner["id"]));
    let new = server.ok(
        &member,
        req!(create_channel, server: id, name: "音乐", kind: "voice"),
    );
    server.ok(
        &member,
        req!(delete_channel, server: id, channel: new["id"]),
    );
    server.ok(&owner, req!(kick, server: id, user: member["id"]));
    server.deny(&member, download);
    server.deny(&member, req!(messages, channel));
    server.ok(&owner, req!(delete_message, id: file["id"]));
    server.deny(&owner, req!(send, user: member["id"], text: "未加好友"));
    server.ok(&owner, req!(add_friend, name: member["name"]));
    server.deny(&owner, req!(accept_friend, user: member["id"]));
    assert_eq!(
        server.ok(&member, req!(friends))["items"][0]["status"],
        "incoming"
    );
    server.ok(&member, req!(accept_friend, user: owner["id"]));
    let dm = server.ok(
        &owner,
        req!(send, user: member["id"], filename: "dm.txt", data: "YQ=="),
    );
    let dm_download = req!(download, file: dm["id"]);
    server.deny(&stranger, dm_download.clone());
    server.deny(&member, req!(delete_message, id: dm["id"]));
    assert_eq!(
        server.ok(&member, dm_download.clone())["filename"],
        "dm.txt"
    );
    assert_eq!(
        server.ok(&member, req!(messages, user: owner["id"]))["items"][0]["file"],
        dm["id"]
    );
    server.ok(&owner, req!(remove_friend, user: member["id"]));
    server.deny(&member, dm_download);
}

#[test]
fn voice_rules_are_channel_scoped_persistent_and_apply_to_live_calls() {
    use dusklink_server::social::voice_rules::{EFFECTS, SCREEN, SYSTEM};
    let (_dir, db, s) = persistent_server();
    let [owner, member] = s.users(["频道所有者", "普通听众"]);
    let community = s.ok(&owner, req!(create_server, name: "活动组"));
    let server = &community["id"];
    s.ok(&member, req!(join_server, invite: community["invite"]));
    let list = req!(channels, server);
    let channels = s.ok(&member, list.clone());
    let text = &channels["items"][0]["id"];
    let default_voice = &channels["items"][1]["id"];
    assert_eq!(channels["items"][1]["voice_restrictions"], 0);
    let create =
        req!(create_channel, kind: "voice", name: "原声区", server, voice_restrictions: EFFECTS);
    s.deny(&member, create.clone());
    let channel = s.ok(&owner, create)["id"].clone();
    let edit = |channel: &Value, voice_restrictions: i64| req!(edit_channel, name: "新频道名", server, channel, voice_restrictions);
    s.deny(&owner, edit(text, EFFECTS));
    s.deny(&owner, edit(&channel, 8));
    s.deny(&owner, edit(&channel, -1));
    s.deny(&member, edit(&channel, 0));
    assert_eq!(s.ok(&owner, list.clone())["items"][2]["name"], "原声区");
    s.ok(&owner, req!(edit_channel, server, channel, name: "原声"));
    drop(s);
    let s = Running::start(&db);
    let channels = s.ok(&member, list);
    assert_eq!(channels["items"][2]["voice_restrictions"], EFFECTS);
    assert_eq!(channels["items"][0]["name"], "综合讨论");
    let seat = |op: &str| json!({"op":op,"channel":channel,"session":"a".repeat(32),"voice_rules":true,"relay_only":true});
    let legacy = req!(rtc_join, relay_only: true, channel, session: "b".repeat(32));
    s.deny(&member, legacy.clone());
    let mut other = legacy;
    other["channel"] = default_voice.clone();
    assert_eq!(s.ok(&member, other)["voice_restrictions"], 0);
    assert_eq!(
        s.ok(&member, seat("rtc_join"))["voice_restrictions"],
        EFFECTS
    );
    s.deny(&member, seat("web_join"));
    s.ok(&owner, seat("web_join"));
    s.ok(&owner, edit(&channel, SCREEN | SYSTEM));
    for op in ["rtc_poll", "web_poll"] {
        let mut request = seat(op);
        request["voice_restrictions"] = json!(0);
        assert_eq!(
            s.ok(if op == "rtc_poll" { &member } else { &owner }, request)["voice_restrictions"],
            SCREEN | SYSTEM
        );
    }
    let mut signal = seat("web_signal");
    signal["to"] = member["id"].clone();
    let roster = s.ok(&owner, seat("web_poll"));
    assert_eq!(roster["peers"][0]["web"], false);
    signal["generation"] = roster["peers"][0]["generation"].clone();
    signal["data"] = json!({"source":"screen"});
    s.deny(&owner, signal.clone());
    s.ok(&owner, edit(&channel, 0));
    s.ok(&owner, signal);
    assert_eq!(s.ok(&member, seat("rtc_poll"))["voice_restrictions"], 0);
}

#[test]
fn voice_signals_lifecycle_and_revocation() {
    let server = Running::start(Path::new(":memory:"));
    let [owner, guest] = server.users(["房主", "小明"]);
    let group = server.ok(&owner, req!(create_server, name: "聊天室"));
    let channels = server.ok(&owner, req!(channels, server: group["id"]));
    let channel = &channels["items"][1]["id"];
    let session = uuid::Uuid::new_v4().simple().to_string();
    let join = req!(rtc_join, relay_only: true, channel, session);
    let poll = req!(rtc_poll, channel, session);
    let signal =
        req!(rtc_signal, channel, session, to: guest["id"], data: json!({"sdp":"synthetic"}));
    server.deny(&guest, join.clone());
    server.deny(
        &owner,
        req!(rtc_join, relay_only: true, channel: channels["items"][0]["id"], session),
    );
    server.ok(&owner, join.clone());
    server.ok(&guest, req!(join_server, invite: group["invite"]));
    assert_eq!(
        server.ok(&guest, join.clone())["peers"][0]["name"],
        owner["name"]
    );
    server.ok(&owner, signal.clone());
    assert_eq!(
        server.ok(&guest, poll.clone())["signals"],
        json!([{"from":owner["id"],"data":{"sdp":"synthetic"}}])
    );
    assert_eq!(server.ok(&guest, poll.clone())["signals"], json!([]));
    server.ok(&guest, req!(rtc_leave, channel, session));
    server.deny(&owner, signal.clone());
    server.ok(&guest, join);
    server.ok(
        &guest,
        req!(rtc_signal, channel, session, to: owner["id"], data: json!({"sdp":"obsolete"})),
    );
    server.ok(&owner, req!(kick, server: group["id"], user: guest["id"]));
    server.deny(&guest, poll.clone());
    let after = server.ok(&owner, poll);
    assert_eq!(after["peers"], json!([]));
    assert_eq!(after["signals"], json!([]));
    server.deny(&owner, signal);
}

#[test]
fn six_voice_members_session_binding_and_logout() {
    let server = Running::start(Path::new(":memory:"));
    let users = server.users(["user0", "user1", "user2", "user3", "user4", "user5"]);
    let group = server.ok(&users[0], req!(create_server, name: "game"));
    let channel =
        server.ok(&users[0], req!(channels, server: group["id"]))["items"][1]["id"].clone();
    let make = |op: &str, i: usize| json!({"op":op,"channel":channel,"session":format!("{i:032x}"),"relay_only":true});
    for (i, u) in users.iter().enumerate() {
        if i > 0 {
            server.ok(u, req!(join_server, invite: group["invite"]));
        }
        let peers = server.ok(u, make("rtc_join", i));
        assert_eq!(array(&peers["peers"]).len(), i);
    }
    for (i, u) in users.iter().enumerate() {
        let roster = server.ok(u, make("rtc_poll", i));
        let peers = array(&roster["peers"]);
        assert_eq!(peers.len(), users.len() - 1);
        for peer in peers {
            assert_ne!(peer["id"], u["id"]);
            let mut message = make("rtc_signal", i);
            message["to"] = peer["id"].clone();
            message["data"] = json!({"offer":i});
            server.ok(u, message);
        }
        assert_eq!(array(&roster["signals"]).len(), i);
    }
    let channels = server.ok(&users[0], req!(channels, server: group["id"]));
    assert_eq!(array(&channels["items"][1]["participants"]).len(), 6);
    server.ok(&users[5], make("rtc_leave", 5));
    let after = server.ok(&users[0], make("rtc_poll", 0));
    assert_eq!(array(&after["peers"]).len(), 4);
    assert_eq!(array(&after["signals"]).len(), 4);
    assert!(
        array(&after["signals"])
            .iter()
            .all(|s| s["from"] != users[5]["id"])
    );
    server.deny(&users[5], make("rtc_poll", 5));
    assert_eq!(
        array(&server.ok(&users[5], make("rtc_join", 5))["peers"]).len(),
        5
    );
    server.deny(&users[0], make("rtc_poll", 1));
    let alt = server.login("user1");
    server.deny(&alt, make("rtc_poll", 1));
    server.deny(&alt, make("rtc_join", 1));
    server.ok(&users[1], req!(logout));
    server.deny(&users[1], make("rtc_poll", 1));
    server.ok(&users[4], make("rtc_join", 4));
    server.ok(&users[4], req!(leave_server, server: group["id"]));
    server.ok(&alt, make("rtc_join", 1));
    server.ok(
        &users[0],
        req!(delete_channel, server: group["id"], channel),
    );
    server.deny(&alt, make("rtc_poll", 1));
    server.deny(&users[0], make("rtc_join", 0));
}

#[test]
fn replies_search_edits_and_read_positions_share_the_conversation_scope() {
    let (_dir, db, s) = persistent_server();
    let [a, b, outsider] = s.users(["Ivy", "Pine", "Guest"]);
    let g = s.ok(&a, req!(create_server, name: "Club"));
    let channels = req!(channels, server: g["id"]);
    let list = s.ok(&a, channels.clone());
    let ch = &list["items"][0]["id"];
    let other = &list["items"][1]["id"];
    s.ok(&a, req!(send, channel: ch, text: "before joining"));
    s.ok(&b, req!(join_server, invite: g["invite"]));
    assert_eq!(s.ok(&b, channels.clone())["items"][0]["unread"], 0);
    let first = s.ok(&a, req!(send, channel: ch, text: "20%_OFF"));
    let second = s.ok(&a, req!(send, channel: ch, text: "20 percent"));
    let reply = s.ok(
        &b,
        req!(send, channel: ch, text: "收到", reply_to: first["id"]),
    );
    assert_eq!(s.ok(&b, req!(servers))["items"][0]["unread"], 2);
    assert_eq!(s.ok(&a, channels.clone())["items"][0]["unread"], 1);
    s.deny(&b, req!(mark_read, channel: other, id: first["id"]));
    s.deny(
        &a,
        req!(send, channel: other, reply_to: first["id"], text: "oops"),
    );
    s.deny(
        &a,
        req!(edit_message, channel: ch, id: reply["id"], text: "moderator"),
    );
    s.deny(
        &a,
        req!(edit_message, channel: ch, id: first["id"], text: " "),
    );
    s.deny(&outsider, req!(messages, channel: ch, query: "20"));
    for mid in [&second["id"], &first["id"]] {
        s.ok(&b, req!(mark_read, channel: ch, id: mid));
    }
    assert_eq!(s.ok(&b, channels.clone())["items"][0]["unread"], 0);
    let search = req!(messages, channel: ch, query: "%_off");
    assert_eq!(array(&s.ok(&a, search.clone())["items"]).len(), 1);
    s.ok(
        &a,
        req!(edit_message, channel: ch, id: first["id"], text: "八点见"),
    );
    assert_eq!(s.ok(&a, search)["items"], json!([]));
    let history = req!(messages, channel: ch);
    let messages = s.ok(&b, history.clone());
    assert!(messages["items"][1]["edited_at"].is_number());
    assert_eq!(messages["items"][3]["reply"]["text"], "八点见");
    s.ok(&a, req!(delete_message, id: first["id"]));
    assert_eq!(
        s.ok(&b, history)["items"][2]["reply"],
        json!({"deleted":true})
    );
    s.deny(
        &b,
        req!(send, channel: ch, text: "oops", reply_to: first["id"]),
    );
    s.befriend(&a, &b);
    let dm = s.ok(
        &a,
        req!(send, user: b["id"], filename: "排班表.txt", data: "WA=="),
    );
    let friends = req!(friends);
    assert_eq!(s.ok(&b, friends.clone())["items"][0]["unread"], 1);
    s.deny(&b, req!(send, channel: ch, reply_to: dm["id"], text: "no"));
    s.deny(
        &b,
        req!(edit_message, user: a["id"], id: dm["id"], text: "no"),
    );
    s.ok(
        &b,
        req!(send, user: a["id"], reply_to: dm["id"], text: "确认"),
    );
    let found = s.ok(&b, req!(messages, user: a["id"], query: "排班"));
    assert_eq!(found["items"][0]["id"], dm["id"]);
    assert_eq!(array(&found["items"]).len(), 1);
    assert_eq!(
        s.ok(&b, req!(messages, user: a["id"], query: "pine"))["items"][0]["reply"]["text"],
        "排班表.txt"
    );
    s.ok(&b, req!(mark_read, user: a["id"], id: dm["id"]));
    drop(s);
    let s = Running::start(&db);
    assert_eq!(s.ok(&b, friends.clone())["items"][0]["unread"], 0);
    assert_eq!(s.ok(&a, friends)["items"][0]["unread"], 1);
    assert_eq!(s.ok(&b, channels)["items"][0]["unread"], 0);
    s.ok(&b, req!(remove_friend, user: a["id"]));
    s.deny(&b, req!(messages, user: a["id"], query: "排班"));
}

#[test]
fn upgrading_history_starts_read_and_preserves_new_unread_after_restart() {
    let (_dir, db, s) = persistent_server();
    let [a, b] = s.users(["Admin", "Member"]);
    let g = s.ok(&a, req!(create_server, name: "Club"));
    s.ok(&b, req!(join_server, invite: g["invite"]));
    let ch = s.ok(&a, req!(channels, server: g["id"]))["items"][0]["id"].clone();
    let send = req!(send, channel: ch, text: "hello");
    s.ok(&a, send.clone());
    drop(s);
    rusqlite::Connection::open(&db).unwrap().execute_batch(
        "DROP TABLE message_replies; DROP TABLE message_edits; DROP TABLE channel_reads; DROP TABLE dm_reads; PRAGMA user_version=1;"
    ).unwrap();
    let s = Running::start(&db);
    let servers = req!(servers);
    assert_eq!(s.ok(&b, servers.clone())["items"][0]["unread"], 0);
    s.ok(&a, send);
    drop(s);
    let s = Running::start(&db);
    assert_eq!(s.ok(&b, servers)["items"][0]["unread"], 1);
}

#[test]
fn reactions_are_idempotent_and_follow_channel_permissions() {
    let (_dir, _, s) = persistent_server();
    let [a, b, outsider] = s.users(["Admin", "Friend", "Other"]);
    let g = s.ok(&a, req!(create_server, name: "Club"));
    let channels = s.ok(&a, req!(channels, server: g["id"]));
    let ch = &channels["items"][0]["id"];
    let other = &channels["items"][1]["id"];
    s.ok(&b, req!(join_server, invite: g["invite"]));
    let msg = s.ok(&a, req!(send, channel: ch, text: "今晚开黑"));
    let mid = &msg["id"];
    let mut react = req!(set_reaction, id: mid, channel: ch, emoji: "👍", active: true);
    s.deny(&outsider, react.clone());
    for (field, value) in [
        ("emoji", json!("no")),
        ("active", json!(1)),
        ("channel", other.clone()),
    ] {
        let mut bad = react.clone();
        bad[field] = value;
        s.deny(&b, bad);
    }
    for actor in [&a, &b, &b] {
        s.ok(actor, react.clone());
    }
    let history = req!(messages, channel: ch);
    let result = s.ok(&b, history.clone());
    assert_eq!(
        result["items"][0]["reactions"],
        json!([{"emoji":"👍","count":2,"mine":true}])
    );
    react["active"] = json!(false);
    s.ok(&a, react.clone());
    s.ok(&a, react.clone());
    assert_eq!(
        s.ok(&a, history.clone())["items"][0]["reactions"],
        json!([{"emoji":"👍","count":1,"mine":false}])
    );
    assert_eq!(s.ok(&b, req!(servers))["items"][0]["unread"], 1);
    s.ok(&a, req!(kick, server: g["id"], user: b["id"]));
    s.deny(&b, react);
    s.deny(&b, history);
}

#[test]
fn channel_pins_saved_messages_and_file_filters_preserve_scope_after_restart() {
    let (_dir, db, s) = persistent_server();
    let [a, b] = s.users(["Alice", "Bob"]);
    let g = s.ok(&a, req!(create_server, name: "Club"));
    let channels = s.ok(&a, req!(channels, server: g["id"]));
    let ch = &channels["items"][0]["id"];
    let other = &channels["items"][1]["id"];
    s.ok(&b, req!(join_server, invite: g["invite"]));
    let note = s.ok(&b, req!(send, channel: ch, text: "agenda"));
    let mid = &note["id"];
    let file = s.ok(
        &b,
        req!(send, channel: ch, filename: "会议.txt", data: "YQ=="),
    );
    let mut pin = req!(set_pin, channel: ch, id: mid, active: true);
    s.deny(&b, pin.clone());
    s.deny(&a, req!(set_pin, channel: other, id: mid, active: true));
    s.ok(&a, pin.clone());
    let save = req!(set_bookmark, channel: ch, id: mid, active: true);
    s.ok(&b, save.clone());
    s.ok(&b, save);
    s.ok(
        &b,
        req!(set_reaction, channel: ch, emoji: "❤️", id: mid, active: true),
    );
    drop(s);
    let s = Running::start(&db);
    let saved = req!(messages, channel: ch, filter: "saved");
    let pins = req!(messages, channel: ch, filter: "pinned");
    assert_eq!(s.ok(&a, saved.clone())["items"], json!([]));
    let row = s.ok(&a, pins.clone());
    assert_eq!(row["items"][0]["saved"], false);
    assert_eq!(row["items"][0]["reactions"][0]["count"], 1);
    assert_eq!(s.ok(&b, saved.clone())["items"][0]["pinned"], true);
    s.deny(&a, req!(messages, channel: ch, filter: "invalid"));
    s.deny(
        &a,
        req!(messages, channel: ch, filter: "saved", around: mid),
    );
    s.ok(&b, req!(edit_message, channel: ch, id: mid, text: "日程"));
    assert_eq!(s.ok(&a, pins.clone())["items"][0]["text"], "日程");
    let files = s.ok(
        &b,
        req!(messages, channel: ch, filter: "files", query: "会议"),
    );
    assert_eq!(files["items"][0]["id"], file["id"]);
    assert!(files["items"][0].get("data").is_none());
    assert_eq!(
        s.ok(
            &b,
            req!(messages, channel: ch, filter: "files", before: file["id"])
        )["items"],
        json!([])
    );
    pin["active"] = json!(false);
    s.ok(&a, pin.clone());
    assert_eq!(s.ok(&b, pins.clone())["items"], json!([]));
    pin["active"] = json!(true);
    s.ok(&a, pin);
    s.ok(&a, req!(delete_message, id: mid));
    assert_eq!(s.ok(&b, saved)["items"], json!([]));
    assert_eq!(s.ok(&b, pins)["items"], json!([]));
    let conn = rusqlite::Connection::open(&db).unwrap();
    for table in ["bookmarks", "message_pins", "message_reactions"] {
        let n: i64 = conn
            .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 0);
    }
}

#[test]
fn private_bookmarks_cannot_be_shared_or_retrieved_after_unfriending() {
    let (_dir, _, s) = persistent_server();
    let [a, b] = s.users(["Alice", "Bob"]);
    s.befriend(&a, &b);
    let msg = s.ok(&a, req!(send, user: b["id"], text: "小组讨论"));
    let mid = &msg["id"];
    let saved = req!(messages, user: a["id"], filter: "saved");
    let mut save = req!(set_bookmark, user: a["id"], id: mid, active: true);
    let react = req!(set_reaction, user: a["id"], id: mid, active: true, emoji: "🎉");
    s.ok(&b, save.clone());
    s.ok(&b, react.clone());
    s.deny(&b, req!(set_pin, user: a["id"], id: mid, active: true));
    assert_eq!(
        s.ok(&a, req!(messages, user: b["id"], filter: "saved"))["items"],
        json!([])
    );
    assert_eq!(s.ok(&b, saved.clone())["items"][0]["id"], *mid);
    save["active"] = json!(false);
    s.ok(&b, save.clone());
    assert_eq!(s.ok(&b, saved.clone())["items"], json!([]));
    save["active"] = json!(true);
    s.ok(&b, save.clone());
    s.ok(&a, req!(remove_friend, user: b["id"]));
    s.deny(&b, saved);
    s.deny(&b, react);
    s.deny(&b, save);
}

#[test]
fn direct_calls_require_friendship_and_expire_with_the_invitation() {
    let (_dir, _, s) = persistent_server();
    let [a, b, other] = s.users(["Caller", "Receiver", "Other"]);
    let sa = "a".repeat(32);
    let sb = "b".repeat(32);
    let start = req!(rtc_join, relay_only: true, user: b["id"], session: sa);
    let poll = req!(rtc_poll, user: b["id"], session: sa);
    let friends = req!(friends);
    s.deny(&a, start.clone());
    s.ok(&a, req!(add_friend, name: "Receiver"));
    s.deny(&a, start.clone());
    s.ok(&b, req!(accept_friend, user: a["id"]));
    s.ok(&a, start.clone());
    let ring = s.ok(&b, friends.clone())["items"][0]["incoming_call"].clone();
    assert!(ring.is_string());
    let mut answer = req!(rtc_join, relay_only: true, user: a["id"], answer: ring, session: sb);
    s.deny(&other, answer.clone());
    s.ok(
        &b,
        req!(rtc_decline, user: a["id"], answer: ring, session: sb),
    );
    s.deny(&a, poll.clone());
    s.deny(&b, answer.clone());
    s.ok(&a, start.clone());
    s.deny(&b, answer.clone());
    answer["answer"] = s.ok(&b, friends.clone())["items"][0]["incoming_call"].clone();
    let joined = s.ok(&b, answer);
    assert_eq!(joined["peers"][0]["id"], a["id"]);
    assert!(s.ok(&b, friends)["items"][0]["incoming_call"].is_null());
    s.ok(
        &b,
        req!(rtc_signal, user: a["id"], session: sb, to: a["id"], data: json!({"test":true})),
    );
    assert_eq!(s.ok(&a, poll.clone())["signals"][0]["from"], b["id"]);
    s.ok(&b, req!(rtc_leave, user: a["id"], session: sb));
    s.deny(&a, poll.clone());
    s.ok(&a, start.clone());
    s.ok(&b, req!(remove_friend, user: a["id"]));
    s.deny(&a, poll);
    s.deny(&a, start);
}

#[test]
fn avatars_and_presence_follow_membership_and_logout() {
    let (_dir, db, s) = persistent_server();
    let [a, b] = s.users(["Alice", "Bob"]);
    let group = s.ok(&a, req!(create_server, name: "Club"));
    let pixels = "A".repeat(49152);
    s.deny(&a, req!(set_avatar, pixels: "YQ=="));
    s.ok(&a, req!(set_avatar, pixels));
    let get = req!(avatars, ids: [&a["id"]]);
    assert_eq!(s.ok(&b, get.clone())["items"], json!([]));
    s.ok(&b, req!(join_server, invite: group["invite"]));
    let members = req!(members, server: group["id"]);
    let roster = s.ok(&b, members.clone());
    assert_eq!(roster["items"][0]["online"], true);
    let images = s.ok(&b, get.clone());
    assert_eq!(images["items"][0]["avatar"], roster["items"][0]["avatar"]);
    assert_eq!(images["items"][0]["pixels"], pixels);
    s.ok(&a, req!(logout));
    assert_eq!(s.ok(&b, members)["items"][0]["online"], false);
    drop(s);
    let s = Running::with_registration(&db, false);
    assert_eq!(s.ok(&Value::Null, req!(hello))["registration"], false);
    s.deny(
        &Value::Null,
        req!(register, name: "extra", password: "sample-password"),
    );
    let a = s.login("Alice");
    assert_eq!(s.ok(&b, get.clone())["items"][0]["pixels"], pixels);
    s.ok(&a, req!(set_avatar, pixels: Value::Null));
    assert_eq!(s.ok(&b, get)["items"], json!([]));
}

#[test]
fn scoped_permissions_persist_and_revoke_active_voice() {
    use dusklink_server::social::permissions as p;
    let (_dir, db, s) = persistent_server();
    let [owner, guest, victim] = s.users(["组主", "协助者", "成员"]);
    let group = s.ok(&owner, req!(create_server, name: "小队"));
    let server = &group["id"];
    let other = s.ok(&owner, req!(create_server, name: "另一队"));
    for u in [&guest, &victim] {
        s.ok(u, req!(join_server, invite: group["invite"]));
    }
    let channels = s.ok(&owner, req!(channels, server));
    let ch = &channels["items"][0]["id"];
    let vc = &channels["items"][1]["id"];
    let join = req!(rtc_join, relay_only: true, channel: vc, session: "f".repeat(32));
    s.ok(&owner, join.clone());
    s.ok(&guest, join.clone());
    let message = s.ok(&owner, req!(send, channel: ch, text: "公告"));
    let create = req!(save_group, id: 0, server, name: "值班", permissions: p::PIN | p::SEND);
    s.deny(&guest, create.clone());
    let role = s.ok(&owner, create.clone());
    s.deny(&owner, create);
    let gid = &role["id"];
    let assign = req!(assign_group, server, id: gid, user: guest["id"]);
    s.deny(&guest, assign.clone());
    s.deny(
        &owner,
        req!(assign_group, server, id: gid, user: owner["id"]),
    );
    s.deny(
        &owner,
        req!(save_group, server: other["id"], id: gid, name: "盗用", permissions: p::ALL),
    );
    s.deny(
        &owner,
        req!(save_group, server, id: gid, name: "非法", permissions: -1),
    );
    s.ok(&owner, assign);
    s.deny(&guest, join.clone());
    assert_eq!(
        s.ok(&owner, req!(rtc_poll, channel: vc, session: "f".repeat(32)))["peers"],
        json!([])
    );
    let pin = req!(set_pin, channel: ch, id: message["id"], active: true);
    let send = req!(send, channel: ch, text: "收到");
    let del = req!(delete_message, id: message["id"]);
    s.ok(&guest, pin.clone());
    s.ok(&guest, send.clone());
    s.deny(&guest, del.clone());
    s.deny(&guest, req!(send, channel: ch, filename: "a", data: "YQ=="));
    s.deny(
        &guest,
        req!(set_reaction, channel: ch, id: message["id"], emoji: "👍", active: true),
    );
    s.deny(
        &guest,
        req!(create_channel, server, kind: "text", name: "跳过授权"),
    );
    s.deny(&guest, req!(kick, server, user: victim["id"]));
    s.deny(&guest, req!(rotate_invite, server));
    drop(s);
    let s = Running::start(&db);
    let entry = &s.ok(&guest, req!(servers))["items"][0];
    assert!(entry["invite"].is_null());
    assert_eq!(entry["permissions"], p::PIN | p::SEND);
    assert_eq!(s.ok(&owner, req!(members, server))["groups"][0]["id"], *gid);
    s.ok(
        &owner,
        req!(save_group, server, id: gid, name: "协管", permissions: p::MODERATE | p::KICK),
    );
    s.deny(&guest, send.clone());
    s.deny(&guest, pin);
    s.ok(&guest, del);
    s.ok(&guest, req!(kick, server, user: victim["id"]));
    s.deny(&guest, req!(kick, server, user: owner["id"]));
    s.ok(&owner, req!(delete_group, server, id: gid));
    assert_eq!(
        s.ok(&guest, req!(servers))["items"][0]["permissions"],
        p::MEMBER
    );
    s.ok(&guest, send);
    s.ok(&guest, join);
}

#[test]
fn inbox_search_respects_memberships_friendships_and_read_positions() {
    let (_dir, _, s) = persistent_server();
    let [a, b, c] = s.users(["Amber", "Blue", "Cyan"]);
    let group = s.ok(&a, req!(create_server, name: "开源社区"));
    let server = &group["id"];
    let channel = s.ok(&a, req!(channels, server))["items"][0]["id"].clone();
    s.ok(&b, req!(join_server, invite: group["invite"]));
    let root = s.ok(&b, req!(send, channel, text: "hello"));
    let reply = s.ok(
        &a,
        req!(send, channel, text: "100%_好", reply_to: root["id"]),
    );
    s.ok(&a, req!(set_pin, channel, id: reply["id"], active: true));
    s.ok(
        &b,
        req!(set_bookmark, channel, id: reply["id"], active: true),
    );
    for peer in [&b, &c] {
        s.befriend(&a, peer);
        s.ok(
            &a,
            req!(send, user: peer["id"], filename: "plan.TXT", data: "MQ=="),
        );
    }
    let sent = s.ok(&b, req!(send, user: a["id"], text: "收到"));
    let hits = |actor: &Value, filter: &str, query: &str| {
        s.ok(actor, req!(inbox, filter, query))["items"]
            .as_array()
            .unwrap()
            .clone()
    };
    assert_eq!(hits(&b, "all", "").len(), 4);
    assert_eq!(hits(&b, "all", "开源").len(), 2);
    assert_eq!(hits(&b, "all", "%_")[0]["id"], reply["id"]);
    assert_eq!(hits(&b, "replies", "")[0]["id"], reply["id"]);
    assert_eq!(hits(&b, "pinned", "")[0]["server"], *server);
    assert_eq!(hits(&b, "saved", "")[0]["source"], "综合讨论");
    assert!(hits(&a, "saved", "").is_empty());
    assert_eq!(hits(&b, "all", "")[0]["id"], sent["id"]);
    let files = hits(&b, "files", "PLAN.txt");
    assert_eq!(files.len(), 1);
    assert_eq!(files[0]["target"], a["id"]);
    assert!(files[0].get("data").is_none());
    assert_eq!(hits(&c, "all", "").len(), 1);
    assert_eq!(hits(&b, "unread", "").len(), 2);
    s.ok(&b, req!(mark_read, channel, id: reply["id"]));
    assert_eq!(hits(&b, "unread", "").len(), 1);
    s.ok(&a, req!(kick, server, user: b["id"]));
    assert!(hits(&b, "saved", "").is_empty());
    s.ok(&a, req!(remove_friend, user: b["id"]));
    assert!(hits(&b, "all", "").is_empty());
    for bad in [
        json!({"filter":"unknown"}),
        json!({"query":"a".repeat(129)}),
        json!({"before":0}),
    ] {
        let mut req = bad;
        req["op"] = json!("inbox");
        s.deny(&b, req);
    }
}

#[test]
fn inbox_limits_matching_rows_and_merges_interleaved_histories() {
    let (_dir, _, s) = persistent_server();
    let [a, b] = s.users(["Reader", "Writer"]);
    let group = s.ok(&a, req!(create_server, name: "Team"));
    s.ok(&b, req!(join_server, invite: group["invite"]));
    s.befriend(&a, &b);
    let channels = s.ok(&a, req!(channels, server: group["id"]));
    let ch = &channels["items"][0]["id"];
    let first = s.ok(&b, req!(send, channel: ch, text: "needle"));
    let dm = s.ok(&b, req!(send, user: a["id"], text: "needle"));
    let mut expected = vec![first["id"].clone(), dm["id"].clone()];
    for _ in 0..16 {
        for req in [
            req!(send, channel: ch, text: "match"),
            req!(send, user: a["id"], text: "match"),
        ] {
            expected.push(s.ok(&b, req)["id"].clone());
        }
    }
    // Push both incoming histories beyond a page of newer outgoing messages.
    for _ in 0..32 {
        s.ok(&a, req!(send, channel: ch, text: "mine"));
        s.ok(&a, req!(send, user: b["id"], text: "mine"));
    }
    let ids = |result: &Value| {
        array(&result["items"])
            .iter()
            .map(|item| item["id"].clone())
            .collect::<Vec<_>>()
    };
    let rare = s.ok(&a, req!(inbox, query: "NEEDLE"));
    assert_eq!(ids(&rare), [dm["id"].clone(), first["id"].clone()]);
    expected.reverse();
    for (filter, query) in [("unread", ""), ("all", "match"), ("unread", "writer")] {
        let mut req = req!(inbox, filter, query);
        let page = s.ok(&a, req.clone());
        assert_eq!(ids(&page), expected[..30]);
        assert_eq!(page["more"], true);
        req["before"] = expected[29].clone();
        let page = s.ok(&a, req);
        assert_eq!(page["more"], false);
        let end = if query == "match" { 32 } else { 34 };
        assert_eq!(ids(&page), expected[30..end]);
    }
    let around = s.ok(&a, req!(messages, user: b["id"], around: expected[0]));
    assert_eq!(array(&around["items"]).len(), 21);
    assert_eq!(around["items"][10]["id"], expected[0]);
    assert_eq!(around["items"][11]["sender"], a["id"]);
    let reverse = s.ok(&b, req!(messages, user: a["id"], around: expected[0]));
    assert_eq!(ids(&around), ids(&reverse));
}

#[test]
fn nested_threads_and_inbox_paging_keep_conversations_separate() {
    let (_dir, _, s) = persistent_server();
    let a = s.register("Owner");
    let group = s.ok(&a, req!(create_server, name: "Space"));
    let channels = s.ok(&a, req!(channels, server: group["id"]));
    let ch = &channels["items"][0]["id"];
    let other = &channels["items"][1]["id"];
    let send = |parent: &Value| {
        s.ok(&a, req!(send, channel: ch, text: "test", reply_to: parent))["id"].clone()
    };
    let root = send(&Value::Null);
    let first = send(&root);
    let nested = send(&first);
    for _ in 0..30 {
        send(&Value::Null);
    }
    let page = s.ok(&a, req!(inbox));
    assert_eq!(page["more"], true);
    let next = s.ok(&a, req!(inbox, before: page["items"][29]["id"]));
    assert_eq!(next["more"], false);
    assert_eq!(next["items"][0]["id"], nested);
    let thread = |channel: &Value| s.ok(&a, req!(messages, channel, thread: root))["items"].clone();
    assert_eq!(thread(other), json!([]));
    let items = thread(ch);
    assert_eq!(items.as_array().unwrap().len(), 3);
    assert_eq!(items[0]["reply_count"], 1);
    assert_eq!(items[2]["id"], nested);
    assert_eq!(
        s.ok(&a, req!(messages, channel: ch, thread: root, before: first))["items"],
        json!([items[0]])
    );
    s.deny(&a, req!(messages, channel: ch, thread: root, around: first));
    s.ok(&a, req!(delete_message, id: first));
    assert_eq!(thread(ch).as_array().unwrap().len(), 1);
    s.ok(&a, req!(delete_message, id: root));
    assert_eq!(thread(ch), json!([]));
}

#[test]
fn sends_are_deduplicated_across_connections_and_restarts() {
    let (_dir, db, s) = persistent_server();
    let [a, b] = s.users(["sender", "member"]);
    let server = s.ok(&a, req!(create_server, name: "retry"));
    s.ok(&b, req!(join_server, invite: server["invite"]));
    let channels = s.ok(&a, req!(channels, server: server["id"]));
    let ch = &channels["items"][0]["id"];
    let nonce = uuid::Uuid::new_v4().to_string();
    let mut send = req!(send, channel: ch, text: "one", nonce, filename: "a.txt", data: "YQ==");
    let mid = thread::scope(|scope| {
        let tasks: Vec<_> = (0..5)
            .map(|_| scope.spawn(|| s.ok(&b, send.clone())))
            .collect();
        let results: Vec<_> = tasks.into_iter().map(|t| t.join().unwrap()).collect();
        assert_eq!(results.iter().filter(|r| r["duplicate"] == true).count(), 4);
        assert!(results.iter().all(|r| r["id"] == results[0]["id"]));
        results[0]["id"].clone()
    });
    assert_eq!(
        array(&s.ok(&a, req!(messages, channel: ch))["items"]).len(),
        1
    );
    assert_ne!(s.ok(&a, send.clone())["id"], mid);
    s.ok(&b, req!(edit_message, channel: ch, id: mid, text: "two"));
    drop(s);
    let s = Running::start(&db);
    assert_eq!(s.ok(&b, send.clone())["id"], mid);
    for (k, v) in [
        ("channel", channels["items"][1]["id"].clone()),
        ("data", json!("Yg==")),
        ("text", json!("two")),
        ("nonce", json!("invalid")),
    ] {
        let mut changed = send.clone();
        changed[k] = v;
        s.deny(&b, changed);
    }
    s.ok(&b, req!(delete_message, id: mid));
    s.deny(&b, send.clone());
    send["nonce"] = json!(uuid::Uuid::new_v4().to_string());
    s.ok(&b, send.clone());
    s.ok(&a, req!(kick, server: server["id"], user: b["id"]));
    s.deny(&b, send);
}

#[test]
fn browser_and_native_share_friend_calls_and_revoke_both_seats() {
    let (_dir, _, s) = persistent_server();
    let [a, b] = s.users(["caller", "callee"]);
    let sa = "a".repeat(32);
    let sb = "b".repeat(32);
    let web = req!(web_join, user: b["id"], session: sa, relay_only: true);
    s.deny(&a, web.clone());
    s.befriend(&a, &b);
    s.ok(&a, web);
    s.deny(
        &a,
        req!(rtc_join, relay_only: true, user: b["id"], session: sa),
    );
    let f = s.ok(&b, req!(friends));
    let friend = &f["items"][0];
    let ring = &friend["incoming_call"];
    assert!(ring.is_string());
    assert_eq!(ring, &friend["web_incoming_call"]);
    let mut answer = req!(rtc_join, user: a["id"], session: sb, answer: ring);
    s.deny(&b, answer.clone());
    answer["relay_only"] = json!(true);
    let joined = s.ok(&b, answer);
    assert_eq!(joined["peers"][0]["web"], true);
    let mut signal = req!(rtc_signal, user: a["id"], session: sb, to: a["id"],
                          data: json!({"seq":1}), generation: "stale");
    s.deny(&b, signal.clone());
    signal["generation"] = joined["peers"][0]["generation"].clone();
    s.ok(&b, signal);
    let native_poll = req!(rtc_poll, user: a["id"], session: sb);
    let web_poll = req!(web_poll, user: b["id"], session: sa);
    s.deny(
        &a,
        req!(rtc_poll, user: b["id"], session: sa, renew_relay: true),
    );
    let poll = s.ok(&a, web_poll.clone());
    assert_eq!(poll["signals"][0]["data"]["seq"], 1);
    assert_eq!(poll["peers"][0]["web"], false);
    assert!(poll["relay_ticket"].is_null());
    s.ok(
        &a,
        req!(web_signal, user: b["id"], session: sa, to: b["id"],
             generation: poll["peers"][0]["generation"], data: json!({"seq":2})),
    );
    assert_eq!(
        s.ok(&b, native_poll.clone())["signals"][0]["data"]["seq"],
        2
    );
    s.ok(&a, req!(remove_friend, user: b["id"]));
    s.befriend(&a, &b);
    s.deny(&a, web_poll);
    s.deny(&b, native_poll);
}

#[test]
fn account_controls_revoke_only_intended_sessions_and_calls() {
    let s = Running::start(Path::new(":memory:"));
    let empty = &Value::Null;
    assert_eq!(s.ok(empty, req!(hello))["account_controls"], true);
    let [me, other] = s.users(["owner", "friend"]);
    let login = req!(login, name: "owner", password: "sample-password");
    let alt = s.ok(empty, login.clone());
    let group = s.ok(&me, req!(create_server, name: "test"));
    let channels = req!(channels, server: group["id"]);
    let voice = s.ok(&me, channels.clone())["items"][1]["id"].clone();
    let join = req!(rtc_join, relay_only: true, channel: voice, session: "s".repeat(32));
    s.ok(&alt, join.clone());
    let change = req!(change_password, password: "sample-password", new_password: "new-password");
    s.deny(empty, change.clone());
    for (old, new) in [
        ("wrong-password", "new-password"),
        ("sample-password", "short"),
        ("sample-password", "sample-password"),
    ] {
        s.deny(&me, req!(change_password, password: old, new_password: new));
    }
    s.ok(&alt, channels.clone());
    assert_eq!(
        s.ok(&me, req!(logout_others, user: other["id"]))["revoked"],
        1
    );
    s.deny(&alt, channels.clone());
    s.deny(&alt, change.clone());
    s.ok(&me, join.clone());
    let alt = s.ok(empty, login.clone());
    s.ok(&me, change);
    let servers = req!(servers);
    s.deny(&me, servers.clone());
    s.deny(&alt, servers.clone());
    s.ok(&other, servers);
    s.deny(empty, login);
    let fresh = s.ok(empty, req!(login, name: "owner", password: "new-password"));
    assert_eq!(fresh["id"], me["id"]);
    s.ok(&fresh, join);
}

#[test]
fn live_backup_restores_data_without_sessions_and_never_overwrites() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("live.sqlite3");
    let dest = dir.path().join("备份.sqlite3");
    let backup = || {
        std::process::Command::new(env!("CARGO_BIN_EXE_dusklink-server"))
            .current_dir(dir.path())
            .args(["--db", "live.sqlite3", "--backup-to", "备份.sqlite3"])
            .output()
            .unwrap()
    };
    assert!(!backup().status.success());
    assert!(!source.exists() && !dest.exists());
    let live = Running::start(&source);
    let owner = live.register("owner");
    let group = live.ok(&owner, req!(create_server, name: "persist"));
    let channels = live.ok(&owner, req!(channels, server: group["id"]));
    let channel = &channels["items"][0]["id"];
    live.ok(&owner, req!(send, channel, text: "snapshot"));
    let result = backup();
    assert!(result.status.success(), "{:?}", result);
    live.ok(&owner, req!(send, channel, text: "later"));
    assert!(!backup().status.success());
    let restored = Running::start(&dest);
    let messages = req!(messages, channel);
    restored.deny(&owner, messages.clone());
    let user = restored.login("owner");
    let page = restored.ok(&user, messages.clone());
    assert_eq!(array(&page["items"]).len(), 1);
    assert_eq!(page["items"][0]["text"], "snapshot");
    assert_eq!(array(&live.ok(&owner, messages)["items"]).len(), 2);
}
