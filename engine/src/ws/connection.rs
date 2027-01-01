use std::future::Future;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt;
use log::{debug, info, warn};
use tokio::net::TcpStream;
use tokio::sync::broadcast::error::RecvError;
use tokio::time::{interval, timeout, MissedTickBehavior};
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tokio_tungstenite::tungstenite::http::header::{HeaderValue, CONNECTION, CONTENT_LENGTH};
use tokio_tungstenite::tungstenite::http::StatusCode;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::Error as WsError;
use tokio_tungstenite::{accept_hdr_async_with_config, WebSocketStream};
use tokio_util::sync::CancellationToken;

use crate::config;
use crate::sampler::StatsReceiver;
use crate::ws::origin::OriginPolicy;
use crate::ws::process_stream;
use crate::ws::read;
use crate::ws::sink::ConnectionSink;
use crate::ws::{AppContext, ClientStreams};

/// Serves one browser: static payloads first, then the shared stats stream.
pub async fn handle(raw_stream: TcpStream, addr: SocketAddr, ctx: Arc<AppContext>) {
    let permit = match Arc::clone(&ctx.connection_slots).try_acquire_owned() {
        Ok(permit) => permit,
        Err(_) => {
            warn!(
                "Refusing connection from {}: already serving the maximum of {} clients",
                addr,
                config::MAX_CONNECTIONS
            );
            return;
        }
    };

    let handshake = handshake(raw_stream, addr, &ctx.origins);
    let Some(ws_stream) =
        finish_in_time(handshake, config::HANDSHAKE_TIMEOUT, &ctx.shutdown, addr).await
    else {
        return;
    };

    info!("New socket connection: {}", addr);

    let (write, read_half) = ws_stream.split();
    let sink = Arc::new(ConnectionSink::new(addr, write));
    let connection = ctx.shutdown.child_token();
    let streams = Arc::new(ClientStreams::new());
    let missed_pongs = Arc::new(AtomicU32::new(0));

    // Subscribing before the static payloads go out means the sampler is
    // already running during the boot window, so the first frame this client
    // actually sees covers a full interval instead of being empty.
    let receiver = ctx.stats.subscribe();

    ctx.tracker.spawn(read::run(
        read_half,
        Arc::clone(&sink),
        Arc::clone(&ctx),
        Arc::clone(&streams),
        Arc::clone(&missed_pongs),
        connection.clone(),
        addr,
    ));

    ctx.tracker.spawn(ping_loop(
        Arc::clone(&sink),
        Arc::clone(&missed_pongs),
        connection.clone(),
        addr,
    ));

    ctx.tracker.spawn(process_stream::run(
        Arc::clone(&sink),
        Arc::clone(&ctx.processes),
        streams.processes.watch(),
        connection.clone(),
    ));

    serve(&ctx, &sink, receiver, &connection, addr).await;

    streams.stop_all().await;
    connection.cancel();
    sink.close("engine closing connection").await;
    drop(permit);
    info!("Connection with {} closed", addr);
}

/// Completes the WebSocket handshake. Yields `None`, after logging why, when it
/// fails or the request comes from a web page the policy refuses.
async fn handshake(
    raw_stream: TcpStream,
    addr: SocketAddr,
    origins: &OriginPolicy,
) -> Option<WebSocketStream<TcpStream>> {
    let ws_config = WebSocketConfig::default()
        .read_buffer_size(config::READ_BUFFER_SIZE)
        .max_message_size(Some(config::MAX_MESSAGE_SIZE))
        .max_frame_size(Some(config::MAX_MESSAGE_SIZE));

    let check_origin = |request: &Request, response: Response| {
        if origins.admits(request.headers()) {
            return Ok(response);
        }
        origins.log_refusal(request.headers(), addr);
        Err(forbidden())
    };

    match accept_hdr_async_with_config(raw_stream, check_origin, Some(ws_config)).await {
        Ok(ws_stream) => Some(ws_stream),
        Err(WsError::Http(_)) => None,
        Err(e) => {
            warn!("WebSocket handshake with {} failed: {}", addr, e);
            None
        }
    }
}

/// Abandons a handshake that exceeds the limit or is overtaken by shutdown,
/// which drops its connection.
async fn finish_in_time<T>(
    handshake: impl Future<Output = Option<T>>,
    limit: Duration,
    shutdown: &CancellationToken,
    addr: SocketAddr,
) -> Option<T> {
    tokio::select! {
        _ = shutdown.cancelled() => None,
        finished = timeout(limit, handshake) => match finished {
            Ok(accepted) => accepted,
            Err(_) => {
                debug!("Client {} did not finish its handshake within {:?}", addr, limit);
                None
            }
        },
    }
}

/// An empty `403 Forbidden` that announces the end of the connection.
fn forbidden() -> ErrorResponse {
    let mut response = ErrorResponse::new(None);
    *response.status_mut() = StatusCode::FORBIDDEN;
    let headers = response.headers_mut();
    headers.insert(CONTENT_LENGTH, HeaderValue::from_static("0"));
    headers.insert(CONNECTION, HeaderValue::from_static("close"));
    response
}

async fn serve(
    ctx: &Arc<AppContext>,
    sink: &Arc<ConnectionSink>,
    mut receiver: StatsReceiver,
    connection: &CancellationToken,
    addr: SocketAddr,
) {
    // The front-end builds its gauges from this message and indexes every later
    // reading against it, so it must be the first thing the client receives.
    if !sink
        .send_text(ctx.topology.system_data_json.to_string())
        .await
    {
        return;
    }

    let system_info = ctx.info_template.snapshot();
    let system_info_json = match serde_json::to_string(&system_info) {
        Ok(json) => json,
        Err(e) => {
            warn!("Failed to serialize system info for {}: {}", addr, e);
            return;
        }
    };

    if !sink.send_text(system_info_json).await {
        return;
    }

    // The panel runs a 5 s boot animation that the first stats frame cuts
    // short, so the stream is held back for exactly that long.
    tokio::select! {
        _ = connection.cancelled() => return,
        _ = tokio::time::sleep(config::CLIENT_STREAM_DELAY) => {}
    }

    // Frames produced during the boot window are stale by now.
    while receiver.try_recv().is_ok() {}

    let mut lag_events: u32 = 0;

    loop {
        let snapshot = tokio::select! {
            _ = connection.cancelled() => return,
            received = receiver.recv() => received,
        };

        match snapshot {
            Ok(snapshot) => {
                if !sink.send_text(snapshot.json.to_string()).await {
                    return;
                }
            }
            Err(RecvError::Lagged(skipped)) => {
                lag_events += 1;
                warn!(
                    "Client {} fell behind and lost {} frame(s) ({} lag event(s))",
                    addr, skipped, lag_events
                );
                if lag_events > config::MAX_LAG_EVENTS {
                    warn!("Client {} cannot keep up, dropping connection", addr);
                    return;
                }
            }
            Err(RecvError::Closed) => {
                debug!("Stats stream closed, ending the stream to {}", addr);
                return;
            }
        }
    }
}

/// Keeps the connection honest: a client that stops answering pings is dropped
/// instead of being fed frames forever.
async fn ping_loop(
    sink: Arc<ConnectionSink>,
    missed_pongs: Arc<AtomicU32>,
    connection: CancellationToken,
    addr: SocketAddr,
) {
    let mut ticker = interval(config::PING_INTERVAL);
    ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);
    // `interval` fires immediately; the first ping belongs one period out.
    ticker.tick().await;

    loop {
        tokio::select! {
            _ = connection.cancelled() => return,
            _ = ticker.tick() => {}
        }

        if missed_pongs.load(Ordering::Acquire) >= config::MAX_MISSED_PONGS {
            warn!(
                "Client {} missed {} keepalive pongs, dropping connection",
                addr,
                config::MAX_MISSED_PONGS
            );
            break;
        }

        missed_pongs.fetch_add(1, Ordering::AcqRel);

        match timeout(config::PING_INTERVAL, sink.send_ping()).await {
            Ok(true) => {}
            Ok(false) => break,
            Err(_) => {
                warn!("Keepalive ping to {} timed out", addr);
                break;
            }
        }
    }

    connection.cancel();
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use futures::SinkExt;
    use serde_json::{json, Value};
    use sysinfo::Components;
    use tokio::io::AsyncReadExt;
    use tokio::net::TcpListener;
    use tokio::sync::{broadcast, Semaphore};
    use tokio_tungstenite::client_async;
    use tokio_tungstenite::tungstenite::client::IntoClientRequest;
    use tokio_tungstenite::tungstenite::http::header::ORIGIN;
    use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
    use tokio_tungstenite::tungstenite::Message;
    use tokio_util::task::TaskTracker;

    use super::*;
    use crate::disk_temps::DiskTempRegistry;
    use crate::docker_mon::DockerMonitor;
    use crate::logfiles;
    use crate::logfiles::recorder::Recorder;
    use crate::processes::tests::sample;
    use crate::processes::{ProcessFeed, ProcessFrames};
    use crate::system_info::SystemInfoTemplate;
    use crate::temperatures::init_temp_sensors;
    use crate::topology::Topology;

    type Client = WebSocketStream<TcpStream>;

    /// Upper bound on any single wait, so a broken engine fails the test
    /// instead of hanging it.
    const PATIENCE: Duration = Duration::from_secs(10);

    const LISTED_ORIGIN: &str = "https://panel.example";

    async fn within_patience<T>(step: &str, future: impl Future<Output = T>) -> T {
        match timeout(PATIENCE, future).await {
            Ok(value) => value,
            Err(_) => panic!("timed out waiting for {}", step),
        }
    }

    /// The real connection handler on a loopback port, serving a machine with
    /// no disks, sensors or Docker.
    struct TestEngine {
        addr: SocketAddr,
        shutdown: CancellationToken,
        processes: Arc<ProcessFeed>,
    }

    impl TestEngine {
        async fn start() -> Self {
            let docker = DockerMonitor::unavailable();
            let (stats, _) = broadcast::channel(config::BROADCAST_CAPACITY);
            let shutdown = CancellationToken::new();
            let processes = Arc::new(ProcessFeed::new());
            let ctx = Arc::new(AppContext {
                topology: Arc::new(Topology {
                    disk_names: HashSet::new(),
                    counted_interfaces: HashSet::new(),
                    temp_registry: init_temp_sensors(&Components::new()),
                    disk_temp_registry: DiskTempRegistry::unavailable(),
                    has_battery: false,
                    system_data_json: Arc::from(r#"{"data_type":0}"#),
                }),
                info_template: Arc::new(SystemInfoTemplate::probe(docker.version())),
                docker: Arc::new(docker),
                stats,
                processes: Arc::clone(&processes),
                log_index: logfiles::new_log_index(),
                recorder: Arc::new(Recorder::new()),
                tracker: TaskTracker::new(),
                shutdown: shutdown.clone(),
                connection_slots: Arc::new(Semaphore::new(config::MAX_CONNECTIONS)),
                origins: OriginPolicy::new(LISTED_ORIGIN),
            });

            let listener = TcpListener::bind("127.0.0.1:0")
                .await
                .expect("a loopback port is available");
            let addr = listener.local_addr().expect("the listener is bound");

            tokio::spawn(async move {
                while let Ok((stream, peer)) = listener.accept().await {
                    ctx.tracker.spawn(handle(stream, peer, Arc::clone(&ctx)));
                }
            });

            Self {
                addr,
                shutdown,
                processes,
            }
        }

        /// Returns `None` when the engine refuses the client.
        async fn try_connect(&self) -> Option<Client> {
            let stream = TcpStream::connect(self.addr).await.ok()?;
            let handshake = client_async(format!("ws://{}", self.addr), stream);
            let (client, _) = within_patience("the handshake", handshake).await.ok()?;
            Some(client)
        }

        /// Connects the way a browser does for a page of the given origin.
        async fn connect_from_page(&self, origin: &str) -> Result<Client, WsError> {
            let mut request = format!("ws://{}", self.addr)
                .into_client_request()
                .expect("the address is a valid WebSocket URL");
            let origin = HeaderValue::from_str(origin).expect("the origin is a valid header");
            request.headers_mut().insert(ORIGIN, origin);
            let stream = TcpStream::connect(self.addr)
                .await
                .expect("the engine is listening");
            let (client, _) =
                within_patience("the handshake", client_async(request, stream)).await?;
            Ok(client)
        }

        /// Connects and consumes the two static payloads, after which the
        /// engine is known to be serving this client.
        async fn connect(&self) -> Client {
            let mut client = self
                .try_connect()
                .await
                .expect("the engine accepts the client");
            next_data_type(&mut client).await;
            next_data_type(&mut client).await;
            client
        }

        fn publish_process(&self, pid: u32) {
            let frames = ProcessFrames::build(&[sample(pid, Some(1.0), Some(1))])
                .expect("the sample serializes");
            self.processes.publish(frames);
        }

        async fn wait_for_process_subscription(&self, expected: bool) {
            within_patience("the process subscription to change", async {
                while self.processes.has_subscribers() != expected {
                    tokio::time::sleep(Duration::from_millis(2)).await;
                }
            })
            .await;
        }
    }

    async fn request(client: &mut Client, name: &str, message: u64) {
        let request = format!(r#"{{"type":"{name}","message":{message}}}"#);
        client
            .send(Message::text(request))
            .await
            .expect("the request is sent");
    }

    async fn next_payload(client: &mut Client) -> Value {
        let message = within_patience("a message", client.next())
            .await
            .expect("the connection is open")
            .expect("the message is readable");
        let text = message.into_text().expect("the engine sends text");
        serde_json::from_str(&text).expect("the engine sends JSON")
    }

    async fn next_data_type(client: &mut Client) -> u64 {
        next_payload(client).await["data_type"]
            .as_u64()
            .expect("every message has a numeric data_type")
    }

    /// A valid container list request padded with whitespace to `size` bytes.
    fn container_request(size: usize) -> Message {
        let request = r#"{"type":"get_containers","message":0}"#;
        let padding = " ".repeat(size - request.len());
        Message::text(format!("{request}{padding}"))
    }

    #[tokio::test]
    async fn system_data_is_sent_first_and_system_info_second() {
        let engine = TestEngine::start().await;
        let mut client = engine
            .try_connect()
            .await
            .expect("the engine accepts the client");
        let first = next_data_type(&mut client).await;
        let second = next_data_type(&mut client).await;
        assert_eq!((first, second), (0, 2));
    }

    #[tokio::test]
    async fn a_message_of_exactly_the_size_limit_is_answered() {
        let engine = TestEngine::start().await;
        let mut client = engine.connect().await;
        client
            .send(container_request(config::MAX_MESSAGE_SIZE))
            .await
            .expect("the request is sent");
        assert_eq!(next_data_type(&mut client).await, 5);
    }

    /// The send result is ignored because the engine may hang up before the
    /// whole message is written.
    #[tokio::test]
    async fn a_message_one_byte_over_the_size_limit_ends_the_connection() {
        let engine = TestEngine::start().await;
        let mut client = engine.connect().await;
        let _ = client
            .send(container_request(config::MAX_MESSAGE_SIZE + 1))
            .await;
        let reply = within_patience("the connection to end", client.next()).await;
        assert!(
            matches!(reply, None | Some(Err(_)) | Some(Ok(Message::Close(_)))),
            "expected the connection to end, got {:?}",
            reply
        );
    }

    #[tokio::test]
    async fn a_client_beyond_the_connection_limit_is_refused() {
        let engine = TestEngine::start().await;
        let mut clients = Vec::with_capacity(config::MAX_CONNECTIONS);
        for _ in 0..config::MAX_CONNECTIONS {
            clients.push(engine.connect().await);
        }
        assert!(engine.try_connect().await.is_none());
    }

    #[tokio::test]
    async fn the_own_page_and_listed_origins_are_served() {
        let engine = TestEngine::start().await;
        for origin in [format!("http://{}", engine.addr), LISTED_ORIGIN.to_string()] {
            let mut client = engine
                .connect_from_page(&origin)
                .await
                .expect("the engine accepts the page");
            assert_eq!(next_data_type(&mut client).await, 0, "{origin}");
        }
    }

    #[tokio::test]
    async fn a_foreign_page_is_refused_with_403() {
        let engine = TestEngine::start().await;
        let refusal = engine.connect_from_page("http://evil.example").await;
        let Err(WsError::Http(response)) = refusal else {
            panic!("expected an HTTP refusal, got {:?}", refusal);
        };
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        assert_eq!(response.headers()[CONTENT_LENGTH], "0");
        assert_eq!(response.headers()[CONNECTION], "close");
    }

    #[tokio::test]
    async fn refused_pages_do_not_use_up_connection_slots() {
        let engine = TestEngine::start().await;
        for _ in 0..=config::MAX_CONNECTIONS {
            let refusal = engine.connect_from_page("http://evil.example").await;
            assert!(matches!(refusal, Err(WsError::Http(_))));
        }
        engine.connect().await;
    }

    /// A connection whose client never sends its handshake, as the engine sees
    /// it, together with the client's end.
    async fn silent_connection() -> (TcpStream, TcpStream, SocketAddr) {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("a loopback port is available");
        let addr = listener.local_addr().expect("the listener is bound");
        let client = TcpStream::connect(addr)
            .await
            .expect("the listener accepts");
        let (stream, peer) = listener.accept().await.expect("a client is waiting");
        (stream, client, peer)
    }

    #[tokio::test]
    async fn a_client_that_never_sends_its_handshake_is_dropped() {
        let (stream, mut client, peer) = silent_connection().await;
        let policy = OriginPolicy::new("");
        let limit = Duration::from_millis(20);
        let handshake = handshake(stream, peer, &policy);
        let shutdown = CancellationToken::new();
        let accepted = within_patience(
            "the limit",
            finish_in_time(handshake, limit, &shutdown, peer),
        )
        .await;
        assert!(accepted.is_none());
        let received = within_patience("the connection to end", client.read(&mut [0; 1])).await;
        assert_eq!(received.expect("the connection ends cleanly"), 0);
    }

    #[tokio::test]
    async fn shutdown_drops_a_client_that_is_still_in_its_handshake() {
        let engine = TestEngine::start().await;
        let mut silent = TcpStream::connect(engine.addr)
            .await
            .expect("the engine is listening");
        engine.connect().await;
        engine.shutdown.cancel();
        let received = within_patience("the connection to end", silent.read(&mut [0; 1])).await;
        assert_eq!(received.expect("the connection ends cleanly"), 0);
    }

    #[tokio::test]
    async fn shutdown_closes_clients_with_going_away() {
        let engine = TestEngine::start().await;
        let mut client = engine.connect().await;
        engine.shutdown.cancel();
        let message = within_patience("the close frame", client.next())
            .await
            .expect("a close frame precedes the end of the stream")
            .expect("the close frame is readable");
        let Message::Close(Some(frame)) = message else {
            panic!("expected a close frame with a code, got {:?}", message);
        };
        assert_eq!(frame.code, CloseCode::Away);
    }

    #[tokio::test]
    async fn a_started_process_list_is_sent_in_the_requested_order() {
        let engine = TestEngine::start().await;
        let mut client = engine.connect().await;
        request(&mut client, "start_process_list", 1).await;
        engine.wait_for_process_subscription(true).await;
        engine.publish_process(7);
        let list = next_payload(&mut client).await;
        assert_eq!(
            (&list["data_type"], &list["order"]),
            (&json!(6), &json!("ram"))
        );
    }

    #[tokio::test]
    async fn changing_the_order_resends_the_stored_list() {
        let engine = TestEngine::start().await;
        let mut client = engine.connect().await;
        request(&mut client, "start_process_list", 0).await;
        engine.wait_for_process_subscription(true).await;
        engine.publish_process(7);
        next_payload(&mut client).await;
        request(&mut client, "start_process_list", 1).await;
        assert_eq!(next_payload(&mut client).await["order"], "ram");
    }

    #[tokio::test]
    async fn stopping_the_process_list_ends_the_subscription() {
        let engine = TestEngine::start().await;
        let mut client = engine.connect().await;
        request(&mut client, "start_process_list", 0).await;
        engine.wait_for_process_subscription(true).await;
        request(&mut client, "stop_process_list", 0).await;
        engine.wait_for_process_subscription(false).await;
    }

    #[tokio::test]
    async fn a_closed_connection_ends_its_process_subscription() {
        let engine = TestEngine::start().await;
        let mut client = engine.connect().await;
        request(&mut client, "start_process_list", 0).await;
        engine.wait_for_process_subscription(true).await;
        drop(client);
        engine.wait_for_process_subscription(false).await;
    }

    #[tokio::test]
    async fn an_unknown_process_order_is_ignored() {
        let engine = TestEngine::start().await;
        let mut client = engine.connect().await;
        request(&mut client, "start_process_list", 2).await;
        request(&mut client, "get_containers", 0).await;
        assert_eq!(next_data_type(&mut client).await, 5);
        assert!(!engine.processes.has_subscribers());
    }

    #[tokio::test]
    async fn a_client_that_did_not_ask_gets_no_process_list() {
        let engine = TestEngine::start().await;
        let mut asking = engine.connect().await;
        let mut silent = engine.connect().await;
        request(&mut asking, "start_process_list", 0).await;
        engine.wait_for_process_subscription(true).await;
        engine.publish_process(7);
        next_payload(&mut asking).await;
        request(&mut silent, "get_containers", 0).await;
        assert_eq!(next_data_type(&mut silent).await, 5);
    }
}
