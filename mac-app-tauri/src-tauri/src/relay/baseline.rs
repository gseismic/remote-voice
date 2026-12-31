//! 桌面 v4 兼容测试。所有网络与音频依赖均由测试提供。
use super::*;
use crate::audio::baseline::TestSink;
use protocol::{FRAME_AUDIO, FRAME_PEER_STATE, FRAME_TALK, PEER_OFFLINE, PEER_ONLINE};

#[tokio::test]
async fn audio_is_independent_of_talk_but_confined_to_the_active_bridge() {
    // TALK 与采集线程独立，首尾允许交错。异常输入不能重启设备或误触发按键。
    let sink = Arc::new(TestSink::default());
    let events = Arc::new(Mutex::new(Vec::new()));
    let log = events.clone();
    let client = RelayClient::new(
        config::PERSONAL_SERVER.into(),
        String::new(),
        "test".into(),
        "a".repeat(64),
        Registration::default(),
        sink.clone(),
        Arc::new(move |e| log.lock().unwrap().push(e)),
    );
    let mut bridged = false;
    let script: &[(u8, &[u8])] = &[
        (FRAME_AUDIO, &[99, 0]),
        (FRAME_TALK, &[1]),
        (FRAME_PEER_STATE, &[PEER_ONLINE]),
        (FRAME_PEER_STATE, &[PEER_ONLINE]),
        (FRAME_AUDIO, &[1, 0]),
        (FRAME_TALK, &[1]),
        (FRAME_TALK, &[1]),
        (FRAME_TALK, &[]),
        (FRAME_TALK, &[2]),
        (FRAME_TALK, &[0, 1]),
        (FRAME_AUDIO, &[]),
        (FRAME_AUDIO, &[1]),
        (FRAME_AUDIO, &[2, 0]),
        (FRAME_TALK, &[0]),
        (FRAME_TALK, &[0]),
        (FRAME_AUDIO, &[3, 0]),
        (FRAME_PEER_STATE, &[PEER_OFFLINE]),
        (FRAME_PEER_STATE, &[PEER_OFFLINE]),
        (FRAME_AUDIO, &[99, 0]),
        (FRAME_TALK, &[1]),
        (FRAME_PEER_STATE, &[PEER_ONLINE]),
        (FRAME_AUDIO, &[4, 0]),
        (FRAME_PEER_STATE, &[PEER_OFFLINE]),
    ];
    for &(kind, data) in script {
        client
            .handle_frame(&mut tokio::io::sink(), &mut bridged, kind, data)
            .await
            .unwrap();
    }
    assert!(!bridged && !sink.active.load(Ordering::SeqCst));
    assert_eq!(*sink.output.lock().unwrap(), [1, 2, 3, 4]);
    assert_eq!(sink.stats().frames, 4);
    // 合法重复边沿交给控制器去重，第二桥只有 PCM，不得凭声音产生 TALK。
    use RelayEvent::*;
    assert!(matches!(
        events.lock().unwrap().as_slice(),
        [
            AudioReady,
            PeerOnline,
            PeerTalking { on: true },
            PeerTalking { on: true },
            PeerTalking { on: false },
            PeerTalking { on: false },
            PeerOffline,
            AudioReady,
            PeerOnline,
            PeerOffline
        ]
    ));
}

const SAMPLES: usize = 960;
const FRAMES: usize = 500;

// 100 ms 首尾标记分别为 400、2000 Hz，中段线性扫频便于发现错序或重复。
fn signal() -> Vec<i16> {
    (0..FRAMES * SAMPLES)
        .map(|i| {
            let t = i as f64 / 48_000.0;
            let phase = if t < 0.1 {
                400.0 * t
            } else if t >= 9.9 {
                2000.0 * t
            } else {
                (600.0 + 50.0 * t) * t
            };
            (8_000.0 * (std::f64::consts::TAU * phase).cos()).round() as i16
        })
        .collect()
}

#[tokio::test]
#[ignore = "由 scripts/test-desktop-baseline.sh 提供本地 Go 中继"]
async fn desktop_roundtrip() {
    // 模式选择沿用正式地址规则。两端的实际套接字只连子进程提供的回环端口。
    use std::io::BufRead;
    use std::process::{Command, Stdio};
    let mut relay = Command::new(std::env::var_os("RV_TEST_RELAY").unwrap())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut ports = String::new();
    std::io::BufReader::new(relay.stdout.take().unwrap())
        .read_line(&mut ports)
        .unwrap();
    let (shared, personal) = ports.trim().split_once(' ').unwrap();
    let mode = std::env::var("RV_TEST_AUDIO").unwrap();
    for (addr, paired) in [(shared, false), (personal, true)] {
        let addr: std::net::SocketAddr = addr.parse().unwrap();
        assert!(addr.ip().is_loopback());
        timeout(Duration::from_secs(30), roundtrip(addr, paired, &mode))
            .await
            .expect("桌面联测超时");
    }
    drop(relay.stdin.take());
    assert!(relay.wait().unwrap().success());
}

async fn connect_local(addr: std::net::SocketAddr, paired: bool) -> BufReader<TcpStream> {
    let socket = TcpStream::connect(addr).await.unwrap();
    socket.set_nodelay(true).unwrap();
    let mut stream = BufReader::new(socket);
    if paired {
        upgrade_https(&mut stream, &addr.to_string()).await.unwrap();
    }
    stream
}

async fn roundtrip(addr: std::net::SocketAddr, paired: bool, mode: &str) {
    use crate::{pairing::Pairing, secrets};
    let pair = Pairing {
        key: "a".repeat(64),
        secret: "b".repeat(32),
    };
    let (server, id, role, secret) = if paired {
        (
            config::PERSONAL_SERVER,
            pair.id(),
            "paired-phone",
            secrets::hash_of(&pair.secret),
        )
    } else {
        (
            "relay.example:9432",
            "shared-mac".into(),
            "phone",
            secrets::hash_of("test-only"),
        )
    };
    let pcm = signal();
    let fake = Arc::new(TestSink::default());
    let capture = (mode != "--fake").then(|| crate::audio::loopback::Capture::open(mode));
    let sink: Arc<dyn AudioSink> = match &capture {
        None => fake.clone(),
        Some(capture) => capture.sink(),
    };
    let (tx, mut events) = mpsc::unbounded_channel();
    let client = RelayClient::new(
        server.into(),
        String::new(),
        id.clone(),
        pair.key,
        Registration {
            name: "基准电脑".into(),
            password_hash: secret.clone(),
        },
        sink.clone(),
        Arc::new(move |event| {
            tx.send(event).unwrap();
        }),
    );
    let (mut reader, mut writer) = split(connect_local(addr, paired).await);
    let (send, mut frames) = mpsc::channel(256);
    let (ready, registered) = tokio::sync::oneshot::channel();
    let reads = tokio::spawn(async move {
        // 首次心跳在 REGISTER 后。收到 PONG 再让手机登录，避免未登记的竞态。
        let auth = protocol::read_frame(&mut reader).await.unwrap();
        send.send(auth).await.unwrap();
        let pong = protocol::read_frame(&mut reader).await.unwrap();
        assert_eq!(pong.0, protocol::FRAME_PONG);
        ready.send(()).unwrap();
        read_frames(reader, send).await;
    });
    let (stop, mut commands) = mpsc::unbounded_channel();
    let phone = async {
        registered.await.unwrap();
        let mut phone = connect_local(addr, paired).await;
        let auth = serde_json::json!({"proto":4, "role":role, "target":id, "secret":secret});
        protocol::write_frame(
            &mut phone,
            protocol::FRAME_AUTH,
            auth.to_string().as_bytes(),
        )
        .await
        .unwrap();
        let (kind, reply) = protocol::read_frame(&mut phone).await.unwrap();
        assert_eq!(kind, protocol::FRAME_AUTH_OK);
        assert_eq!(protocol::parse_auth_ok(&reply).unwrap().mac, "基准电脑");
        assert_eq!(
            protocol::read_frame(&mut phone).await.unwrap(),
            (FRAME_PEER_STATE, vec![PEER_ONLINE])
        );
        let mut talk = Vec::new();
        loop {
            match events.recv().await.unwrap() {
                RelayEvent::PeerOnline => break,
                RelayEvent::AudioError { message } => panic!("{message}"),
                _ => {}
            }
        }
        if let Some(capture) = &capture {
            capture.wait_for_input().await;
        }
        let mut sent = Vec::with_capacity(FRAMES);
        let start = Instant::now();
        for (n, samples) in pcm.chunks_exact(SAMPLES).enumerate() {
            tokio::time::sleep_until(start + Duration::from_millis(n as u64 * 20)).await;
            // 首帧比按下早，末帧比松开晚。
            if n == 1 || n == FRAMES - 1 {
                protocol::write_frame(&mut phone, FRAME_TALK, &[u8::from(n == 1)])
                    .await
                    .unwrap();
            }
            let payload: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
            sent.push(std::time::Instant::now());
            protocol::write_frame(&mut phone, FRAME_AUDIO, &payload)
                .await
                .unwrap();
        }
        loop {
            match events.recv().await.unwrap() {
                RelayEvent::PeerTalking { on } => talk.push(on),
                RelayEvent::AudioError { message } => panic!("{message}"),
                RelayEvent::AudioStats { stats } if stats.frames == FRAMES as u64 => break,
                _ => {}
            }
        }
        assert_eq!(talk, [true, false]);
        let stats = sink.stats();
        assert_eq!(
            (stats.frames, stats.bytes, stats.dropped_frames),
            (500, 960_000, 0)
        );
        if let Some(capture) = capture {
            sleep(Duration::from_secs(1)).await;
            capture.verify(&pcm, &sent);
        } else {
            assert!(
                fake.output.lock().unwrap().as_slice() == pcm,
                "回调样本不连续"
            );
        }
        drop(phone);
        assert!(matches!(
            events.recv().await.unwrap(),
            RelayEvent::PeerOffline
        ));
        if mode == "--fake" {
            assert!(!fake.active.load(Ordering::SeqCst));
        }
        println!(
            "{role} {mode} 收到 {} 帧，丢弃 {} 帧，核对 {} 个样本",
            stats.frames,
            stats.dropped_frames,
            pcm.len()
        );
        stop.send(ClientCommand::Stop).unwrap();
    };
    let receive = client.drive_connection(&mut writer, &mut frames, &mut commands);
    let (result, ()) = tokio::join!(receive, phone);
    assert!(matches!(result, Err(RelayFailure::Stopped)));
    reads.abort();
    let _ = reads.await;
}
