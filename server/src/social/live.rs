//! A revision signals a fresh read, never carries a message or grants access.
//! Subscribe and commit under the same DB lock so updates cannot be missed.
use super::*;
use tokio::sync::watch;

#[derive(Copy, Clone, PartialEq, Eq, Hash)]
pub(super) enum History {
    Channel(Id),
    Direct(Id, Id),
}
pub(super) fn direct(a: Id, b: Id) -> History {
    History::Direct(a.min(b), a.max(b))
}

#[derive(Default)]
pub(super) struct Changes(Mutex<HashMap<History, watch::Sender<Uuid>>>);
impl Changes {
    pub(super) fn notify(&self, key: History) {
        if let Some(tx) = self.0.lock().unwrap().get(&key) {
            tx.send_replace(Uuid::new_v4());
        }
    }
    fn subscribe(&self, key: History) -> watch::Receiver<Uuid> {
        let mut map = self.0.lock().unwrap();
        if map.len() >= 4096 {
            map.retain(|_, tx| tx.receiver_count() > 0)
        }
        map.entry(key)
            .or_insert_with(|| watch::channel(Uuid::new_v4()).0)
            .subscribe()
    }
}

impl Social {
    pub(crate) fn watch_history(
        &self,
        q: &Value,
    ) -> std::result::Result<watch::Receiver<Uuid>, Value> {
        self.subscribe(q).map_err(|e| match e {
            Client(s) => json!({"error":s}),
            Error::Database(_) => json!({"error":"无法订阅消息"}),
        })
    }
    fn subscribe(&self, q: &Value) -> Result<watch::Receiver<Uuid>> {
        let db = self.connection()?;
        let me = session_user(&db, &digest(field(q, "token")?))?;
        let history = conversation(&db, me, "messages", q)?;
        Ok(self.live.subscribe(history))
    }
}
