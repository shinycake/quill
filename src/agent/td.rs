//! Agent requests to TDLib, kept apart from the UI's.
//!
//! An agent request goes to the live client of an account with an `@extra`
//! of its own (`quill-agent:<n>`). The shared receive loop hands any
//! envelope carrying such an `@extra` to [`intercept`] before parsing, so the
//! answer reaches the waiting agent thread and never the UI's session.

use crate::ids::AccountKey;
use crate::telegram::client::LiveTdJson;
use crate::telegram::ffi::TdJson;
use crate::telegram::hub::TdHub;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{self, SyncSender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const EXTRA_PREFIX: &str = "quill-agent:";
/// How long one agent request waits for TDLib.
pub const CALL_TIMEOUT: Duration = Duration::from_secs(30);

/// One account's live TDLib client.
#[derive(Clone)]
pub struct Client {
    api: Arc<TdJson>,
    hub: Arc<TdHub>,
    client_id: i32,
}

impl Client {
    pub fn id(&self) -> i32 {
        self.client_id
    }

    fn alive(&self) -> bool {
        self.hub.routes().is_registered(self.client_id)
    }
}

/// Why a TDLib call failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TdError {
    /// TDLib answered with an `error` object.
    Td { code: i64, message: String },
    /// No answer within [`CALL_TIMEOUT`].
    Timeout,
    /// The request could not be handed to TDLib.
    Send,
}

static CLIENTS: Mutex<Vec<(AccountKey, Client)>> = Mutex::new(Vec::new());
/// Waiting agent requests: request id → (the client it went to, its waiter).
type Waiting = HashMap<u64, (i32, SyncSender<Value>)>;
static PENDING: Mutex<Option<Waiting>> = Mutex::new(None);
static PENDING_WAITERS: AtomicUsize = AtomicUsize::new(0);
/// Set once the first agent TDLib request is registered in this process. Until
/// then, [`intercept`] returns `false` in O(1) without scanning any JSON. Once
/// set, late agent responses arriving after `PENDING_WAITERS` returns to `0`
/// (timeout or `client_closed`) are still intercepted and dropped without
/// locking `PENDING` so they can never leak into the UI `Session`.
static EVER_REGISTERED: AtomicBool = AtomicBool::new(false);
static NEXT_ID: AtomicU64 = AtomicU64::new(0);

fn insert_pending(id: u64, client_id: i32, tx: SyncSender<Value>) {
    let mut guard = crate::locks::lock_or_recover(&PENDING);
    let map = guard.get_or_insert_with(HashMap::new);
    map.insert(id, (client_id, tx));
    PENDING_WAITERS.store(map.len(), Ordering::Release);
    EVER_REGISTERED.store(true, Ordering::Release);
}

fn remove_pending(id: u64) -> Option<(i32, SyncSender<Value>)> {
    let mut guard = crate::locks::lock_or_recover(&PENDING);
    let map = guard.as_mut()?;
    let removed = map.remove(&id);
    PENDING_WAITERS.store(map.len(), Ordering::Release);
    removed
}

fn remove_pending_for_client(client_id: i32) -> Vec<SyncSender<Value>> {
    let mut guard = crate::locks::lock_or_recover(&PENDING);
    let Some(pending) = guard.as_mut() else {
        return Vec::new();
    };
    let ids: Vec<u64> = pending
        .iter()
        .filter(|(_, (client, _))| *client == client_id)
        .map(|(id, _)| *id)
        .collect();
    let ended: Vec<SyncSender<Value>> = ids
        .iter()
        .filter_map(|id| pending.remove(id))
        .map(|(_, tx)| tx)
        .collect();
    PENDING_WAITERS.store(pending.len(), Ordering::Release);
    ended
}

/// Make `live` the client agents use for `account`. Called when the
/// account's client opens, before its first request.
pub fn register_client(account: &AccountKey, live: &LiveTdJson) {
    let client = Client {
        api: live.api.clone(),
        hub: live.hub.clone(),
        client_id: live.client_id,
    };
    let mut clients = crate::locks::lock_or_recover(&CLIENTS);
    clients.retain(|(key, old)| key != account && old.alive());
    clients.push((account.clone(), client));
}

/// The live client of `account`, while its route on the hub is open.
pub fn client_for(account: &AccountKey) -> Option<Client> {
    let clients = crate::locks::lock_or_recover(&CLIENTS);
    clients
        .iter()
        .find(|(key, client)| key == account && client.alive())
        .map(|(_, client)| client.clone())
}

/// Send `request` to `client` and wait for its answer.
pub fn call(client: &Client, request: Value) -> Result<Value, TdError> {
    call_waiting(client, request, CALL_TIMEOUT)
}

/// [`call`] with a timeout of its own, for slow requests (downloads).
pub fn call_waiting(
    client: &Client,
    mut request: Value,
    timeout: Duration,
) -> Result<Value, TdError> {
    let id = NEXT_ID.fetch_add(1, Ordering::SeqCst).wrapping_add(1);
    let Some(object) = request.as_object_mut() else {
        return Err(TdError::Send);
    };
    object.insert(
        "@extra".into(),
        Value::String(format!("{EXTRA_PREFIX}{id}")),
    );
    let (tx, rx) = mpsc::sync_channel(1);
    insert_pending(id, client.client_id, tx);
    // The route may have closed before the request was filed: nothing would
    // wake the waiter then.
    if !client.alive() {
        forget(id);
        return Err(TdError::Send);
    }
    if client
        .api
        .send(client.client_id, &request.to_string())
        .is_err()
    {
        forget(id);
        return Err(TdError::Send);
    }
    let answer = rx.recv_timeout(timeout);
    forget(id);
    let answer = answer.map_err(|why| match why {
        mpsc::RecvTimeoutError::Timeout => TdError::Timeout,
        mpsc::RecvTimeoutError::Disconnected => TdError::Send,
    })?;
    if answer.get("@type").and_then(Value::as_str) == Some("error") {
        return Err(TdError::Td {
            code: answer.get("code").and_then(Value::as_i64).unwrap_or(0),
            message: answer
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
        });
    }
    Ok(answer)
}

fn forget(id: u64) {
    let _ = remove_pending(id);
}

/// The client's route closed (log-out, account removed): end its waiting
/// requests now, as a send failure, instead of at their timeout.
pub fn client_closed(client_id: i32) {
    let ended = remove_pending_for_client(client_id);
    crate::locks::lock_or_recover(&CLIENTS).retain(|(_, client)| client.client_id != client_id);
    super::events::forget_client(client_id);
    super::tools::forget_client(client_id);
    // Dropping the senders wakes each waiter with a disconnect.
    drop(ended);
}

fn agent_request_id(envelope: &Value) -> Option<u64> {
    envelope
        .get("@extra")?
        .as_str()?
        .strip_prefix(EXTRA_PREFIX)?
        .parse()
        .ok()
}

/// Take `json` when it answers an agent request. True means the envelope is
/// the agent's (delivered, or late after its caller gave up or its client
/// closed) and must not reach the UI. Returns `false` in O(1) without scanning
/// `json` until this process has registered at least one agent request.
pub fn intercept(json: &str) -> bool {
    if !EVER_REGISTERED.load(Ordering::Acquire) {
        return false;
    }
    if !json.contains(EXTRA_PREFIX) {
        return false;
    }
    let Ok(envelope) = serde_json::from_str::<Value>(json) else {
        return false;
    };
    let Some(id) = agent_request_id(&envelope) else {
        return false;
    };
    if PENDING_WAITERS.load(Ordering::Acquire) == 0 {
        return true;
    }
    let waiter = remove_pending(id);
    if let Some((_, tx)) = waiter {
        let _ = tx.try_send(envelope);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::{
        EVER_REGISTERED, PENDING_WAITERS, client_closed, forget, insert_pending, intercept,
    };
    use serde_json::json;
    use std::sync::Mutex;
    use std::sync::atomic::Ordering;
    use std::sync::mpsc;

    static TEST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn agent_answers_are_taken_and_ui_envelopes_pass() {
        let _guard = crate::locks::lock_or_recover(&TEST_LOCK);
        assert_eq!(PENDING_WAITERS.load(Ordering::Acquire), 0);
        // Simulate a fresh process before any agent request: O(1) fast-path
        // skips JSON scanning completely.
        EVER_REGISTERED.store(false, Ordering::Release);
        assert!(!intercept(
            r#"{"@type":"ok","@extra":"quill-agent:9000002"}"#
        ));
        let (tx, rx) = mpsc::sync_channel(1);
        let (keep_tx, _keep_rx) = mpsc::sync_channel(1);
        insert_pending(9_000_001, 1, tx);
        insert_pending(9_000_003, 1, keep_tx);
        assert_eq!(PENDING_WAITERS.load(Ordering::Acquire), 2);
        assert!(EVER_REGISTERED.load(Ordering::Acquire));
        assert!(intercept(
            r#"{"@type":"ok","@extra":"quill-agent:9000001","@client_id":1}"#
        ));
        assert_eq!(
            rx.try_recv().ok(),
            Some(json!({"@type":"ok","@extra":"quill-agent:9000001","@client_id":1}))
        );
        assert_eq!(PENDING_WAITERS.load(Ordering::Acquire), 1);
        // While another waiter is active, a late answer is still taken.
        assert!(intercept(
            r#"{"@type":"ok","@extra":"quill-agent:9000002"}"#
        ));
        // The UI's numeric extras and message text that mentions the prefix pass.
        assert!(!intercept(r#"{"@type":"ok","@extra":17}"#));
        assert!(!intercept(
            r#"{"@type":"updateNewMessage","message":{"content":{"text":{"text":"quill-agent:5"}}}}"#
        ));
        forget(9_000_003);
        assert_eq!(PENDING_WAITERS.load(Ordering::Acquire), 0);
        // After PENDING_WAITERS drops to 0 (timeout / forget / client_closed),
        // late agent responses are still intercepted and dropped so they never
        // leak into the UI Session, while normal UI envelopes still pass.
        assert!(intercept(
            r#"{"@type":"ok","@extra":"quill-agent:9000002"}"#
        ));
        assert!(!intercept(r#"{"@type":"ok","@extra":17}"#));
        assert!(!intercept(
            r#"{"@type":"updateNewMessage","message":{"content":{"text":{"text":"quill-agent:5"}}}}"#
        ));
    }

    #[test]
    fn a_closed_client_ends_only_its_own_waiting_requests() {
        let _guard = crate::locks::lock_or_recover(&TEST_LOCK);
        use std::sync::mpsc::TryRecvError;
        let (mine, mine_rx) = mpsc::sync_channel::<serde_json::Value>(1);
        let (other, other_rx) = mpsc::sync_channel::<serde_json::Value>(1);
        insert_pending(9_100_001, 71, mine);
        insert_pending(9_100_002, 72, other);
        assert_eq!(PENDING_WAITERS.load(Ordering::Acquire), 2);
        client_closed(71);
        assert_eq!(PENDING_WAITERS.load(Ordering::Acquire), 1);
        assert_eq!(mine_rx.try_recv(), Err(TryRecvError::Disconnected));
        assert_eq!(other_rx.try_recv(), Err(TryRecvError::Empty));
        client_closed(72);
        assert_eq!(PENDING_WAITERS.load(Ordering::Acquire), 0);
        assert_eq!(other_rx.try_recv(), Err(TryRecvError::Disconnected));
    }
}
