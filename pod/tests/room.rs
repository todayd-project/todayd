//! A pod's room in its object store (docs/epics/beta-seeded-key.md,
//! LIMIT-5): what its lasting copy takes is counted, said to a device, and
//! at the limit a new file is refused with why while text and deletions go
//! on, so nothing I write is lost to a full pod and room can be made.

use std::sync::Arc;

use tempfile::TempDir;
use todayd_core::sync::api::Room;
use todayd_pod::{
    devices,
    durable::{
        Durable, Mode,
        objects::{Memory, Objects},
        seal::Keys,
    },
    journals, server,
};

struct Served {
    _folders: (TempDir, TempDir),
    memory: Arc<Memory>,
    durable: Arc<Durable>,
    address: String,
    token: String,
    journal: String,
    client: reqwest::Client,
}

async fn served(room: Option<u64>) -> Served {
    let (parent, data) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    let memory = Arc::new(Memory::new());
    let objects: Arc<dyn Objects> = memory.clone();
    let durable = Arc::new(Durable::new(objects, "pods/mine", Some(Keys::new(&[7; 32])), Mode::Encrypted, data.path()).unwrap().with_room(room));
    durable.start().unwrap();
    let pod = Arc::new(server::Pod::kept(parent.path().to_owned(), data.path().to_owned(), durable.clone()).unwrap());
    let journal = journals::add(parent.path(), data.path(), None, "Journal").unwrap().id;
    let token = devices::add(data.path(), "desktop").unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(axum::serve(listener, server::router(pod)).into_future());
    Served { _folders: (parent, data), memory, durable, address, token, journal, client: reqwest::Client::new() }
}

/// An answer's JSON (this crate's `reqwest` is built without its own).
async fn json<T: serde::de::DeserializeOwned>(answer: reqwest::Response) -> T {
    serde_json::from_slice(&answer.bytes().await.unwrap()).unwrap()
}

impl Served {
    fn file(&self, path: &str) -> String {
        format!("{}/api/v1/journals/{}/files/{path}", self.address, self.journal)
    }

    async fn put(&self, path: &str, body: Vec<u8>, rev: Option<u64>) -> reqwest::Response {
        let ask = self.client.put(self.file(path)).bearer_auth(&self.token).body(body);
        let ask = match rev {
            Some(rev) => ask.header("if-match", format!("\"{rev}\"")),
            None => ask.header("if-none-match", "*"),
        };
        ask.send().await.unwrap()
    }

    async fn rev(&self, answer: reqwest::Response) -> u64 {
        assert_eq!(answer.status().as_u16(), 200);
        json::<serde_json::Value>(answer).await["rev"].as_u64().unwrap()
    }

    async fn room(&self) -> Room {
        // Asked as the app asks (the client's own path to it).
        todayd_core::sync::client::Client::new(&self.address, &self.token).unwrap().room().await.unwrap().expect("a pod with a lasting copy says its room")
    }

    fn count(&self) -> u64 {
        self.durable.count().unwrap().used.unwrap()
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn what_is_taken_is_everything_under_the_prefix_and_follows_each_write() {
    let s = served(Some(1 << 20)).await;
    // Before the count nothing is known, and the room is said.
    assert_eq!(s.room().await, Room { used: None, room: Some(1 << 20) });
    // What a killed save left, named by no index, and another account's.
    s.memory.set_raw("pods/mine/j/left-behind", vec![0; 5000]);
    s.memory.set_raw("pods/other/j/theirs", vec![0; 900_000]);
    let rev = s.rev(s.put("2026-12-01.md", b"a day\n".to_vec(), None).await).await;
    let counted = s.count();
    let mine = |memory: &Memory| -> u64 { memory.names().iter().filter(|n| n.starts_with("pods/mine/")).map(|n| memory.raw(n).unwrap().len() as u64).sum() };
    assert_eq!(counted, mine(&s.memory));
    assert!(counted > 5000);
    assert_eq!(s.room().await.used, Some(counted));
    // Each write and deletion after is counted as it is made, with no listing.
    s.rev(s.put("attachments/2026-12-01/photo.png", vec![1; 100_000], None).await).await;
    s.rev(s.put("2026-12-01.md", b"a day, and more\n".to_vec(), Some(rev)).await).await;
    let used = s.room().await.used.unwrap();
    assert_eq!(used, mine(&s.memory));
    assert!(used > counted + 100_000);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_full_pod_refuses_new_files_and_goes_on_taking_text_and_deletions() {
    let s = served(Some(300_000)).await;
    let day = s.rev(s.put("2026-12-01.md", b"a day\n".to_vec(), None).await).await;
    let photo = s.rev(s.put("attachments/2026-12-01/first.png", vec![1; 200_000], None).await).await;
    // Not counted yet: nothing is refused for room.
    s.count();

    // A photo that would go over is refused with why, and isn't kept.
    let before = s.memory.size();
    let refused = s.put("attachments/2026-12-01/second.png", vec![2; 150_000], None).await;
    assert_eq!(refused.status().as_u16(), 507);
    let said: serde_json::Value = json(refused).await;
    assert_eq!(said["kind"], "full");
    let message = said["message"].as_str().unwrap();
    assert!(message.starts_with("Your storage is full (") && message.contains("text still is"), "{message}");
    assert_eq!(s.memory.size(), before);
    // A file for the agent the same.
    let upload = s.client.post(format!("{}/api/v1/journals/{}/uploads?name=keep.csv", s.address, s.journal)).bearer_auth(&s.token).body(vec![b'a'; 150_000]).send().await.unwrap();
    assert_eq!(upload.status().as_u16(), 507);
    assert_eq!(json::<serde_json::Value>(upload).await["kind"], "full");
    // One that still fits is taken.
    s.rev(s.put("attachments/2026-12-01/small.png", vec![3; 1000], None).await).await;

    // Text goes on being kept, at the limit and over it.
    let day = s.rev(s.put("2026-12-01.md", vec![b'x'; 120_000], Some(day)).await).await;
    assert!(s.room().await.used.unwrap() > 300_000);
    s.rev(s.put("2026-12-01.md", vec![b'y'; 121_000], Some(day)).await).await;
    s.rev(s.put("notes/Plans.md", b"a note\n".to_vec(), None).await).await;

    // And a deletion is taken: the way to make room.
    let deleted = s.client.delete(s.file("attachments/2026-12-01/first.png")).bearer_auth(&s.token).header("if-match", format!("\"{photo}\"")).send().await.unwrap();
    assert_eq!(deleted.status().as_u16(), 200);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pod_with_no_limit_said_refuses_nothing_for_room() {
    let s = served(None).await;
    s.count();
    s.rev(s.put("attachments/2026-12-01/photo.png", vec![1; 500_000], None).await).await;
    let room = s.room().await;
    assert!(room.used.unwrap() > 500_000 && room.room.is_none());
    assert_eq!(room.percent(), None);
}
