use super::*;

#[test]
fn memory_lows_are_logged_a_step_apart() {
    let mut watched = Watched::default();
    let at = |available_mb| Memory { total_mb: 688, available_mb, volumes_mb: Some(40) };
    assert_eq!(new_low(&mut watched, at(300)).as_deref(), Some("memory 300 of 688 MB available, 40 MB in its folders, the least this session"));
    // Lower, but within a step of the last line: kept, not logged.
    assert_eq!(new_low(&mut watched, at(290)), None);
    assert_eq!(new_low(&mut watched, at(310)), None);
    assert!(new_low(&mut watched, at(284)).is_some());
    assert_eq!(watched.low.map(|low| low.available_mb), Some(284));
    assert!(summary(&watched).ends_with("; memory at its least 284 of 688 MB available"), "{}", summary(&watched));
    assert_eq!(summary(&Watched::default()), "");
}

#[test]
fn the_front_is_told_204_or_404_and_nothing_else() {
    // As the front's router reads it (route/src/locate.rs, `runs`): 204 is yes.
    assert_eq!(running_answer(true).as_u16(), 204);
    assert_eq!(running_answer(false).as_u16(), 404);
}

#[test]
fn a_pods_name_is_what_nitro_pod_takes() {
    for fine in ["test", "a", "pod-2", "0x"] {
        assert!(is_name(fine), "{fine}");
    }
    for bad in ["", "-a", "Test", "a.b", "a/b", "../x", "a b", &"a".repeat(32)] {
        assert!(!is_name(bad), "{bad}");
    }
}

#[test]
fn a_pod_is_stopped_by_its_own_signals() {
    let (quiet, wake, working) = (Duration::from_secs(600), Duration::from_secs(60), Duration::from_secs(1800));
    let pod = |body: &str| serde_json::from_str::<Activity>(body).unwrap();
    assert_eq!(to_stop(&pod(r#"{ "idle": 599, "working": false, "mine": 599 }"#), quiet, wake, working), None);
    assert_eq!(to_stop(&pod(r#"{ "idle": 600, "working": false, "mine": 900 }"#), quiet, wake, working), Some(Stop::Idle(600)));
    // A run in progress holds it, until nothing came from me for long.
    assert_eq!(to_stop(&pod(r#"{ "idle": 0, "working": true, "mine": 1200 }"#), quiet, wake, working), None);
    assert_eq!(to_stop(&pod(r#"{ "idle": 0, "working": true, "mine": 1800, "stopping": false }"#), quiet, wake, working), Some(Stop::Mine(1800)));
    // Only wakes used it: a minute after its work, not ten.
    assert_eq!(to_stop(&pod(r#"{ "idle": 0, "working": true, "mine": 300, "wake": true }"#), quiet, wake, working), None);
    assert_eq!(to_stop(&pod(r#"{ "idle": 59, "working": false, "mine": 300, "wake": true }"#), quiet, wake, working), None);
    assert_eq!(to_stop(&pod(r#"{ "idle": 60, "working": false, "mine": 300, "wake": true }"#), quiet, wake, working), Some(Stop::Woken(60)));
    assert_eq!(to_stop(&pod(r#"{ "idle": 60, "working": false, "mine": 60 }"#), quiet, wake, working), None);
}

#[test]
fn the_roles_credentials_are_read_from_the_metadata() {
    let body = r#"{ "Code": "Success", "AccessKeyId": "ASIA1", "SecretAccessKey": "s", "Token": "t", "Expiration": "2026-11-19T12:00:00Z" }"#;
    let credentials = from_metadata(body).unwrap();
    assert_eq!((credentials.access_key.as_str(), credentials.secret_key.as_str(), credentials.session_token.as_str()), ("ASIA1", "s", "t"));
    assert!(from_metadata(r#"{ "Code": "Success" }"#).is_err());
    assert!(from_metadata("<html>").is_err());
}

/// Sandboxes in memory: each pod here, with the boot it runs if it runs.
/// The tests' host: pods that are up or not, with what a test sets of it.
#[derive(Default, Clone)]
struct Stand(Arc<Stood>);

#[derive(Default)]
struct Stood {
    pods: std::sync::Mutex<HashMap<String, Option<String>>>,
    makes: bool,
    boots: std::sync::atomic::AtomicUsize,
    /// What the host's pool holds, if it says.
    holds: Option<usize>,
    /// How long a start takes.
    start_takes: Duration,
    /// Starts under way now, and the most there were at once.
    starting: std::sync::atomic::AtomicUsize,
    most_starting: std::sync::atomic::AtomicUsize,
    /// A pod whose start fails, and comes up by itself after, as a unit
    /// that restarts does.
    broken: Option<&'static str>,
    /// Each pod's plain port, where a test serves one.
    plains: std::sync::Mutex<HashMap<String, String>>,
    /// The host's pool and the image new pods are made with, if it says.
    pool_mib: Option<u64>,
    image: Option<&'static str>,
}

#[async_trait::async_trait]
impl Sandboxes for Stand {
    fn exists(&self, pod: &str) -> bool {
        self.0.pods.lock().unwrap().contains_key(pod)
    }

    fn makes(&self) -> bool {
        self.0.makes
    }

    fn list(&self) -> Vec<String> {
        self.0.pods.lock().unwrap().keys().cloned().collect()
    }

    fn holds(&self) -> Option<usize> {
        self.0.holds
    }

    fn pool_mib(&self) -> Option<u64> {
        self.0.pool_mib
    }

    fn image(&self) -> Option<String> {
        self.0.image.map(str::to_owned)
    }

    async fn start(&self, pod: &str) -> Result<(), String> {
        use std::sync::atomic::Ordering::SeqCst;
        if !self.exists(pod) && !self.0.makes {
            return Err("no such pod".into());
        }
        let now = self.0.starting.fetch_add(1, SeqCst) + 1;
        self.0.most_starting.fetch_max(now, SeqCst);
        tokio::time::sleep(self.0.start_takes).await;
        self.0.starting.fetch_sub(1, SeqCst);
        let boot = self.0.boots.fetch_add(1, SeqCst) + 1;
        self.0.pods.lock().unwrap().insert(pod.into(), Some(format!("boot-{boot}")));
        if self.0.broken == Some(pod) { Err("the control process exited".into()) } else { Ok(()) }
    }

    async fn stop(&self, pod: &str) -> Result<(), String> {
        if let Some(boot) = self.0.pods.lock().unwrap().get_mut(pod) {
            *boot = None;
        }
        Ok(())
    }

    async fn delete(&self, pod: &str) -> Result<(), String> {
        self.0.pods.lock().unwrap().remove(pod);
        Ok(())
    }

    async fn active(&self, pod: &str) -> bool {
        self.0.pods.lock().unwrap().get(pod).is_some_and(Option::is_some)
    }

    async fn running(&self, pod: &str) -> bool {
        self.active(pod).await
    }

    async fn boot(&self, pod: &str) -> Option<String> {
        self.0.pods.lock().unwrap().get(pod).cloned().flatten()
    }

    fn plain(&self, pod: &str) -> Option<String> {
        Some(self.0.plains.lock().unwrap().get(pod).cloned().unwrap_or_else(|| "http://127.0.0.1:9".into()))
    }
}

fn settings(env: &[(&str, &str)]) -> Settings {
    let mut all = vec![("TODAYD_STORE_BUCKET", "bucket"), ("TODAYD_STORE_REGION", "here")];
    all.extend_from_slice(env);
    Settings::from(|name| all.iter().find(|(n, _)| *n == name).map(|(_, v)| v.to_string())).unwrap()
}

/// Behind the control plane the credentials aren't the host's to give: for
/// the tests that have no metadata service to ask.
const OFF: [(&str, &str); 1] = [("TODAYD_SESSION_CREDENTIALS", "off")];

/// The service on a port of its own, with `pods` made and none running.
async fn service(settings: Settings, pods: &[&str], makes: bool) -> String {
    service_on(settings, pods, Stood { makes, ..Stood::default() }).await.0
}

/// The same on a host as given, which the test keeps a hold of.
async fn service_on(settings: Settings, pods: &[&str], stood: Stood) -> (String, Stand) {
    let stand = Stand(Arc::new(stood));
    for pod in pods {
        stand.0.pods.lock().unwrap().insert(pod.to_string(), None);
    }
    let host = Host::new(settings, Box::new(stand.clone())).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(serve(listener, host));
    (address, stand)
}

async fn post_from(from: &str, url: String, body: Value) -> (u16, Value) {
    let client = reqwest::Client::builder().local_address(from.parse::<IpAddr>().unwrap()).build().unwrap();
    let response = client.post(url).header("content-type", "application/json").body(body.to_string()).send().await.unwrap();
    let status = response.status().as_u16();
    (status, serde_json::from_str(&response.text().await.unwrap()).unwrap_or(Value::Null))
}

async fn get_status(url: String) -> (u16, String) {
    let response = reqwest::get(url).await.unwrap();
    (response.status().as_u16(), response.text().await.unwrap())
}

#[tokio::test]
async fn a_start_a_second_ask_no_room_and_a_stop() {
    let at = service(settings(&[("TODAYD_SESSION_CONTROL", "127.0.0.1")]), &["a", "b"], false).await;
    let ask = |pod: &str, start: bool| post_from("127.0.0.1", format!("{at}/session"), json!({ "pod": pod, "start": start }));
    // Asleep, and asked without a start.
    assert_eq!(ask("a", false).await.1["kind"], "asleep");
    // Started; the second ask finds the first sandbox.
    let (status, first) = ask("a", true).await;
    assert_eq!((status, first["started"].clone(), first["boot"].clone()), (200, json!(true), json!("boot-1")));
    assert_eq!(first["store"], json!({ "bucket": "bucket", "region": "here" }));
    // Behind the control plane, the credentials are its to give.
    assert!(first.get("credentials").is_none(), "{first}");
    let (_, second) = ask("a", true).await;
    assert_eq!((second["started"].clone(), second["boot"].clone()), (json!(false), json!("boot-1")));
    assert_eq!(get_status(format!("{at}/runs/a")).await.0, 204);
    let room = serde_json::from_str::<Room>(&get_status(format!("{at}/room")).await.1).unwrap();
    assert_eq!((room.slots, room.running), (1, vec!["a".to_owned()]));
    // One slot: no room for b.
    let (status, busy) = ask("b", true).await;
    assert_eq!((status, busy["kind"].clone()), (409, json!("busy")));
    // A pod that isn't here, and isn't made here.
    assert_eq!(ask("c", true).await.0, 404);
    // The control plane's stop: a is ended, and b has room.
    assert_eq!(post_from("127.0.0.1", format!("{at}/stop/a"), json!({})).await.0, 204);
    assert_eq!(get_status(format!("{at}/runs/a")).await.0, 404);
    assert_eq!(ask("b", true).await.0, 200);
    // A stop for a pod that doesn't run is no error.
    assert_eq!(post_from("127.0.0.1", format!("{at}/stop/a"), json!({})).await.0, 204);
}

#[tokio::test]
async fn a_deleted_pod_is_ended_and_removed_and_a_pod_not_here_is_no_error() {
    let (at, stand) = service_on(settings(&[("TODAYD_SESSION_CONTROL", "127.0.0.1")]), &["a", "b"], Stood::default()).await;
    let ask = |pod: &str| post_from("127.0.0.1", format!("{at}/session"), json!({ "pod": pod, "start": true }));
    assert_eq!(ask("a").await.0, 200);
    let (status, said) = post_from("127.0.0.1", format!("{at}/delete/a"), json!({})).await;
    assert_eq!((status, said), (200, json!({ "here": true, "store": { "bucket": "bucket", "region": "here" } })));
    assert!(!stand.exists("a"));
    assert_eq!(get_status(format!("{at}/runs/a")).await.0, 404);
    // Its end is kept, as one the control plane asked for.
    assert_eq!(ended_after(&at, 0).await.ended.iter().map(|e| (e.pod.as_str(), e.why)).collect::<Vec<_>>(), vec![("a", Why::Stopped)]);
    // Again, and a pod never here: removed already, the same bucket said.
    assert_eq!(post_from("127.0.0.1", format!("{at}/delete/a"), json!({})).await.1["here"], json!(false));
    // A pod asleep is removed with no end kept.
    assert_eq!(post_from("127.0.0.1", format!("{at}/delete/b"), json!({})).await.1["here"], json!(true));
    assert!(!stand.exists("b"));
    assert_eq!(post_from("127.0.0.1", format!("{at}/delete/..x"), json!({})).await.0, 404);
}

#[tokio::test]
async fn a_caller_that_isnt_the_control_plane_is_refused() {
    let at = service(settings(&[("TODAYD_SESSION_CONTROL", "127.0.0.2")]), &["a"], false).await;
    let (status, said) = post_from("127.0.0.1", format!("{at}/session"), json!({ "pod": "a" })).await;
    assert_eq!((status, said["message"].clone()), (403, json!("not the control plane")));
    assert_eq!(post_from("127.0.0.1", format!("{at}/stop/a"), json!({})).await.0, 403);
    assert_eq!(post_from("127.0.0.1", format!("{at}/delete/a"), json!({})).await.0, 403);
    assert_eq!(get_status(format!("{at}/room")).await.0, 403);
    assert_eq!(post_from("127.0.0.2", format!("{at}/session"), json!({ "pod": "a" })).await.0, 200);
}

#[tokio::test]
async fn an_accounts_pod_is_made_at_its_first_session_and_slots_are_a_setting() {
    let at = service(settings(&[("TODAYD_SESSION_CREDENTIALS", "off"), ("TODAYD_SESSION_SLOTS", "2")]), &[], true).await;
    let ask = |pod: &str| post_from("127.0.0.1", format!("{at}/session"), json!({ "pod": pod }));
    assert_eq!(ask("maple-harbor").await.1["started"], json!(true));
    assert_eq!(ask("cedar-lantern").await.0, 200);
    let (status, busy) = ask("quiet-orbit").await;
    assert_eq!(status, 409);
    assert!(busy["message"].as_str().unwrap().contains("2 pods"), "{busy}");
    // What can't be a pod's name is made nowhere.
    assert_eq!(ask("../x").await.0, 404);
}

#[test]
fn with_no_new_setting_it_is_what_it_was() {
    let today = settings(&[]);
    // No number of slots: what the host's pool holds.
    assert!(today.control.is_empty() && today.credentials && today.slots.is_none());
    assert_eq!(settings(&[("TODAYD_SESSION_SLOTS", "2")]).slots, Some(2));
    assert_eq!((today.quiet.as_secs(), today.wake_quiet.as_secs(), today.working.as_secs()), (600, 60, 1800));
    // Behind the control plane, no credentials unless said.
    let behind = settings(&[("TODAYD_SESSION_CONTROL", "10.0.0.5, ::ffff:10.0.0.6")]);
    assert_eq!(behind.control, ["10.0.0.5".parse::<IpAddr>().unwrap(), "10.0.0.6".parse().unwrap()]);
    assert!(!behind.credentials);
    assert!(settings(&[("TODAYD_SESSION_CONTROL", "10.0.0.5"), ("TODAYD_SESSION_CREDENTIALS", "on")]).credentials);
    let fails = |name: &str, value: &str| Settings::from(|n| match n {
        "TODAYD_STORE_BUCKET" | "TODAYD_STORE_REGION" => Some("x".into()),
        n if n == name => Some(value.into()),
        _ => None,
    });
    assert!(fails("TODAYD_SESSION_SLOTS", "0").is_err());
    assert!(fails("TODAYD_SESSION_CONTROL", "front.example").is_err());
    assert!(fails("TODAYD_SESSION_CREDENTIALS", "maybe").is_err());
    assert!(Settings::from(|_| None).is_err());
    // Without an image, only pods made by hand are served.
    assert!(!NitroPods::from(|_| None).unwrap().makes());
    assert_eq!(NitroPods::from(|n| (n == "TODAYD_SESSION_IMAGE").then(|| "abc".into())).unwrap().memory, 1024);
}

#[test]
fn the_pool_says_how_many_sandboxes_a_host_holds() {
    // The first host, 2026-11-26: a 4 GB pool, 4 slots of 10, sandboxes of 1024 MiB. Three ran; a fourth has no room.
    assert_eq!(held(4096, 4, 10, 1024), 3);
    // A larger pool is more of them, with nothing else changed.
    assert_eq!(held(6656, 4, 10, 1024), 6);
    // Past the slots a parent starts with, a step of them costs 128 MiB: five of 768 would fit but for that.
    assert_eq!(held(4096, 4, 10, 768), 4);
    assert_eq!(held(4096 + 128, 4, 10, 768), 5);
    // Never more than the parent's slots, whatever the pool; none in a pool too small.
    assert_eq!(held(1 << 20, 4, 10, 1024), 10);
    assert_eq!(held(1024, 4, 10, 1024), 0);
}

#[tokio::test]
async fn a_host_runs_as_many_as_its_pool_holds_and_a_setting_cant_say_more() {
    let (at, _) = service_on(settings(&OFF), &["a", "b", "c", "d"], Stood { holds: Some(3), ..Stood::default() }).await;
    let ask = |pod: &str| post_from("127.0.0.1", format!("{at}/session"), json!({ "pod": pod }));
    for pod in ["a", "b", "c"] {
        assert_eq!(ask(pod).await.0, 200, "{pod}");
    }
    let (status, busy) = ask("d").await;
    assert_eq!((status, busy["kind"].clone()), (409, json!("busy")));
    let room = serde_json::from_str::<Room>(&get_status(format!("{at}/room")).await.1).unwrap();
    assert_eq!((room.slots, room.running), (3, vec!["a".to_owned(), "b".into(), "c".into()]));
    // Five asked for on a host that holds three: three.
    let (at, _) = service_on(settings(&[OFF[0], ("TODAYD_SESSION_SLOTS", "5")]), &[], Stood { holds: Some(3), ..Stood::default() }).await;
    assert_eq!(serde_json::from_str::<Room>(&get_status(format!("{at}/room")).await.1).unwrap().slots, 3);
    // Fewer than it holds is the setting's to say.
    let (at, _) = service_on(settings(&[OFF[0], ("TODAYD_SESSION_SLOTS", "2")]), &[], Stood { holds: Some(3), ..Stood::default() }).await;
    assert_eq!(serde_json::from_str::<Room>(&get_status(format!("{at}/room")).await.1).unwrap().slots, 2);
    // A pool that holds none is said at the start, not at the first session.
    assert!(Host::new(settings(&OFF), Box::new(Stand(Arc::new(Stood { holds: Some(0), ..Stood::default() })))).is_err());
}

#[tokio::test]
async fn pods_start_side_by_side_one_start_for_each_and_a_starting_one_has_its_slot() {
    use std::sync::atomic::Ordering::SeqCst;
    let stood = Stood { holds: Some(3), start_takes: Duration::from_millis(300), ..Stood::default() };
    let (at, stand) = service_on(settings(&OFF), &["a", "b", "c", "d"], stood).await;
    let ask = |pod: &'static str| {
        let at = at.clone();
        tokio::spawn(async move { post_from("127.0.0.1", format!("{at}/session"), json!({ "pod": pod })).await })
    };
    // Two devices of a's account and one each of b's and c's, together.
    let together = [ask("a"), ask("a"), ask("b"), ask("c")];
    // While they start, d has no slot: the three are taken already.
    tokio::time::sleep(Duration::from_millis(100)).await;
    let (status, busy) = ask("d").await.unwrap();
    assert_eq!((status, busy["kind"].clone()), (409, json!("busy")), "{busy}");
    let mut answers = Vec::new();
    for asked in together {
        answers.push(asked.await.unwrap());
    }
    assert!(answers.iter().all(|(status, _)| *status == 200), "{answers:?}");
    // The two asks for a: one sandbox, started once.
    assert_eq!(answers[0].1["boot"], answers[1].1["boot"]);
    assert_eq!(answers[..2].iter().filter(|(_, said)| said["started"] == json!(true)).count(), 1);
    assert_eq!(stand.0.boots.load(SeqCst), 3);
    // Not one after another.
    assert_eq!(stand.0.most_starting.load(SeqCst), 3);
}

/// A pod's plain port: what it says of its activity, and whether it takes
/// a stop, at which it ends by itself.
async fn plain_port(stand: &Stand, pod: &'static str, activity: Value, takes_stop: bool) {
    plain_port_ending(stand, pod, activity, takes_stop, takes_stop).await
}

/// The same, with whether it ends once it took a stop apart: one that
/// takes it and goes on running is killed late.
async fn plain_port_ending(stand: &Stand, pod: &'static str, activity: Value, takes_stop: bool, ends: bool) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    stand.0.plains.lock().unwrap().insert(pod.into(), format!("http://{}", listener.local_addr().unwrap()));
    let stand = stand.clone();
    let app = Router::new().route("/activity", get(move || async move { Json(activity) })).route(
        "/stop",
        post(move || async move {
            if !takes_stop {
                return StatusCode::CONFLICT;
            }
            if ends {
                *stand.0.pods.lock().unwrap().get_mut(pod).unwrap() = None;
            }
            StatusCode::ACCEPTED
        }),
    );
    tokio::spawn(async move { axum::serve(listener, app).await });
}

#[tokio::test]
async fn each_of_several_is_ended_by_its_own_signals() {
    let (at, stand) = service_on(settings(&OFF), &["idle", "busy", "back", "next"], Stood { holds: Some(3), ..Stood::default() }).await;
    // One quiet for longer than ten minutes, one at work, and one quiet that long whose owner is back as the stop comes.
    plain_port(&stand, "idle", json!({ "idle": 700, "working": false, "mine": 700 }), true).await;
    plain_port(&stand, "busy", json!({ "idle": 0, "working": true, "mine": 30 }), true).await;
    plain_port(&stand, "back", json!({ "idle": 700, "working": false, "mine": 700 }), false).await;
    let ask = |pod: &str| post_from("127.0.0.1", format!("{at}/session"), json!({ "pod": pod }));
    for pod in ["idle", "busy", "back"] {
        assert_eq!(ask(pod).await.0, 200, "{pod}");
    }
    assert_eq!(ask("next").await.0, 409);
    // A few looks of the watch later: the quiet one has ended, the others run, nothing is left of the one that ended.
    let room = || async { serde_json::from_str::<Room>(&get_status(format!("{at}/room")).await.1).unwrap().running };
    let begun = Instant::now();
    while room().await.len() == 3 && begun.elapsed() < Duration::from_secs(10) {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(room().await, ["back", "busy"]);
    assert_eq!(get_status(format!("{at}/runs/idle")).await.0, 404);
    // Its slot is free for the next.
    assert_eq!(ask("next").await.0, 200);
    assert_eq!(room().await, ["back", "busy", "next"]);
}

#[tokio::test]
async fn a_start_that_fails_leaves_nothing_running_in_a_slot_nobody_counted() {
    let (at, _) = service_on(settings(&OFF), &["a", "b"], Stood { holds: Some(1), broken: Some("a"), ..Stood::default() }).await;
    let ask = |pod: &str| post_from("127.0.0.1", format!("{at}/session"), json!({ "pod": pod }));
    assert_eq!(ask("a").await.0, 502);
    assert_eq!(get_status(format!("{at}/runs/a")).await.0, 404);
    // The one slot is b's to have.
    assert_eq!(ask("b").await.0, 200);
}

fn wall() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs()
}

async fn room_of(at: &str) -> Value {
    serde_json::from_str(&get_status(format!("{at}/room")).await.1).unwrap()
}

async fn ended_after(at: &str, after: u64) -> Ended {
    serde_json::from_str(&get_status(format!("{at}/ended?after={after}")).await.1).unwrap()
}

/// Waits until `held` is true of what `ask` answers, for up to ten seconds.
async fn until<T, F: std::future::Future<Output = T>>(ask: impl Fn() -> F, held: impl Fn(&T) -> bool) -> T {
    let begun = Instant::now();
    loop {
        let answer = ask().await;
        if held(&answer) || begun.elapsed() > Duration::from_secs(10) {
            return answer;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test]
async fn the_room_says_the_pool_the_image_and_what_the_watch_last_saw() {
    let stood = Stood { holds: Some(3), pool_mib: Some(4096), image: Some("03ed93732968"), ..Stood::default() };
    let (at, stand) = service_on(settings(&OFF), &["mine", "woken"], stood).await;
    plain_port(&stand, "mine", json!({ "idle": 120, "working": false, "mine": 120, "memory": { "total_mb": 1024, "available_mb": 412 } }), false).await;
    plain_port(&stand, "woken", json!({ "idle": 0, "working": true, "mine": 900, "wake": true, "memory": { "total_mb": 1024, "available_mb": 500 } }), false).await;
    let before = wall();
    assert_eq!(post_from("127.0.0.1", format!("{at}/session"), json!({ "pod": "mine" })).await.0, 200);
    assert_eq!(post_from("127.0.0.1", format!("{at}/session"), json!({ "pod": "woken", "wake": true })).await.0, 200);
    let room = until(|| room_of(&at), |room| room["sandboxes"].as_array().is_some_and(|all| all.len() == 2 && all.iter().all(|s| s.get("idle_s").is_some()))).await;
    assert_eq!((room["slots"].clone(), room["running"].clone(), room["pool_mib"].clone(), room["image"].clone()), (json!(3), json!(["mine", "woken"]), json!(4096), json!("03ed93732968")));
    let mine = &room["sandboxes"][0];
    assert_eq!(mine["pod"], "mine");
    assert!(mine["since"].as_u64().unwrap().abs_diff(before) <= 2, "{mine}");
    assert!(mine["start_ms"].is_u64(), "{mine}");
    assert_eq!((mine["by"].clone(), mine["idle_s"].clone(), mine["working"].clone(), mine["ending"].clone()), (json!("owner"), json!(120), json!(false), json!(false)));
    assert_eq!((mine["available_mb"].clone(), mine["low_mb"].clone(), mine["total_mb"].clone()), (json!(412), json!(412), json!(1024)));
    // Only wakes used it: so it says, until its owner's ask comes.
    assert_eq!((room["sandboxes"][1]["by"].clone(), room["sandboxes"][1]["working"].clone()), (json!("wake"), json!(true)));
    // The old fields, read as an old control plane reads them.
    let old: Room = serde_json::from_value(room).unwrap();
    assert_eq!(old.running, ["mine", "woken"]);
}

#[tokio::test]
async fn every_end_is_kept_with_why_it_ended() {
    let stood = Stood { holds: Some(8), broken: Some("failed"), ..Stood::default() };
    let pods = ["idle", "woken", "working", "stopped", "silent", "late", "gone", "failed"];
    let (at, stand) = service_on(settings(&[OFF[0], ("TODAYD_SESSION_CONTROL", "127.0.0.1")]), &pods, stood).await;
    plain_port(&stand, "idle", json!({ "idle": 700, "working": false, "mine": 700, "memory": { "total_mb": 1024, "available_mb": 300 } }), true).await;
    plain_port(&stand, "woken", json!({ "idle": 60, "working": false, "mine": 300, "wake": true }), true).await;
    plain_port(&stand, "working", json!({ "idle": 0, "working": true, "mine": 1800 }), true).await;
    plain_port(&stand, "stopped", json!({ "idle": 0, "working": false, "mine": 0 }), false).await;
    plain_port(&stand, "gone", json!({ "idle": 0, "working": false, "mine": 0 }), false).await;
    plain_port_ending(&stand, "late", json!({ "idle": 700, "working": false, "mine": 700 }), true, false).await;
    // `silent` has no plain port: it never answers.
    let before = wall();
    for pod in pods {
        let wake = pod == "woken";
        let status = post_from("127.0.0.1", format!("{at}/session"), json!({ "pod": pod, "wake": wake })).await.0;
        assert_eq!(status, if pod == "failed" { 502 } else { 200 }, "{pod}");
    }
    // The control plane's stop, and one that ends with nobody asking.
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(post_from("127.0.0.1", format!("{at}/stop/stopped"), json!({})).await.0, 204);
    *stand.0.pods.lock().unwrap().get_mut("gone").unwrap() = None;
    let all = until(|| ended_after(&at, 0), |ended| ended.ended.len() >= 8).await;
    let why: HashMap<&str, Why> = all.ended.iter().map(|end| (end.pod.as_str(), end.why)).collect();
    let expected = [("idle", Why::Idle), ("woken", Why::Woken), ("working", Why::Working), ("stopped", Why::Stopped), ("silent", Why::Silent), ("late", Why::Late), ("gone", Why::Gone), ("failed", Why::Failed)];
    assert_eq!(why, expected.into_iter().collect(), "{:?}", all.ended);
    // Numbered in the order they ended, each with its times.
    assert_eq!(all.ended.iter().map(|end| end.n).collect::<Vec<_>>(), (1..=8).collect::<Vec<_>>());
    for end in &all.ended {
        assert!(end.started.is_some_and(|started| started >= before && started <= end.ended), "{end:?}");
        assert_eq!(end.by, if end.pod == "woken" { By::Wake } else { By::Owner }, "{end:?}");
        // A start that failed isn't a start to count.
        assert_eq!(end.start_ms.is_some(), end.pod != "failed", "{end:?}");
    }
    let idle = all.ended.iter().find(|end| end.pod == "idle").unwrap();
    assert_eq!((idle.low_mb, idle.total_mb), (Some(300), Some(1024)));
    // Asked from a number on: only those after it, from the same run.
    let later = ended_after(&at, 5).await;
    assert_eq!((later.run.clone(), later.ended.iter().map(|end| end.n).collect::<Vec<_>>()), (all.run.clone(), vec![6, 7, 8]));
    assert_eq!(all.run.len(), 32);
    // Nothing runs, and the room says so.
    assert!(room_of(&at).await["sandboxes"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn a_restarted_service_lists_its_ends_anew_and_watches_what_still_runs() {
    let (at, stand) = service_on(settings(&OFF), &["a"], Stood { holds: Some(2), ..Stood::default() }).await;
    plain_port(&stand, "a", json!({ "idle": 5, "working": false, "mine": 5 }), false).await;
    assert_eq!(post_from("127.0.0.1", format!("{at}/session"), json!({ "pod": "a" })).await.0, 200);
    let first = ended_after(&at, 0).await;
    // The service restarted: its sandbox runs on, and is watched from now.
    let host = Host::new(settings(&OFF), Box::new(stand.clone())).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let again = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(serve(listener, host));
    let after = ended_after(&again, 0).await;
    assert!(after.ended.is_empty() && after.run != first.run);
    let room = until(|| room_of(&again), |room| room["sandboxes"][0].get("since").is_some()).await;
    let a = &room["sandboxes"][0];
    assert_eq!((a["pod"].clone(), a["by"].clone(), a["idle_s"].clone()), (json!("a"), json!("owner"), json!(5)));
    // Not started by this run of the service: no time for its start.
    assert!(a.get("start_ms").is_none(), "{a}");
}

#[tokio::test]
async fn a_sandbox_stopped_while_the_watch_asks_it_ends_once() {
    let (at, stand) = service_on(settings(&[OFF[0], ("TODAYD_SESSION_CONTROL", "127.0.0.1")]), &["slow"], Stood { holds: Some(1), ..Stood::default() }).await;
    // It answers its activity late: the watch's ask is under way when the stop comes.
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    stand.0.plains.lock().unwrap().insert("slow".into(), format!("http://{}", listener.local_addr().unwrap()));
    let app = Router::new().route(
        "/activity",
        get(|| async {
            tokio::time::sleep(Duration::from_millis(400)).await;
            Json(json!({ "idle": 0, "working": false, "mine": 0 }))
        }),
    );
    tokio::spawn(async move { axum::serve(listener, app).await });
    assert_eq!(post_from("127.0.0.1", format!("{at}/session"), json!({ "pod": "slow" })).await.0, 200);
    tokio::time::sleep(Duration::from_millis(250)).await;
    assert_eq!(post_from("127.0.0.1", format!("{at}/stop/slow"), json!({})).await.0, 204);
    // Long enough for the late answer, and two looks after it.
    tokio::time::sleep(Duration::from_millis(800)).await;
    let ended = ended_after(&at, 0).await.ended;
    assert_eq!(ended.iter().map(|end| (end.pod.as_str(), end.why)).collect::<Vec<_>>(), [("slow", Why::Stopped)], "{ended:?}");
    assert!(room_of(&at).await["sandboxes"].as_array().unwrap().is_empty());
}
