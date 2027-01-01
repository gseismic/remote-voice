//! 每条连接独占一个音频工作线程。网络线程只提交目标和 PCM，不等待系统设备操作。
use super::*;
use routes::Target;
use serde::Serialize;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const PREPARE_LIMIT: Duration = Duration::from_millis(200);
const MAX_PENDING: usize = SAMPLE_RATE as usize / 5;
const RETRY: Duration = Duration::from_secs(5);
const CALLBACK_TIMEOUT: Duration = Duration::from_secs(3);

/// 与中继状态独立的输出快照。接收数和实际入队数分开，避免误报录音成功。
#[derive(Debug, Clone, Serialize, PartialEq)]
pub(crate) struct AudioState {
    pub state: &'static str,
    pub code: &'static str,
    pub output_label: Option<String>,
    pub input_label: Option<String>,
    pub received_frames: u64,
    /// 收到静音帧同样表示传输正常，不能用峰值判断是否收帧。
    pub recent_pcm: bool,
    pub not_ready_frames: u64,
    pub expired_frames: u64,
    pub invalid_frames: u64,
    pub dropped_frames: u64,
    /// 统计周期内实际输出的 i16 峰值，最大值 32768。
    pub peak: u16,
}

impl Default for AudioState {
    fn default() -> Self {
        Self {
            state: "idle",
            code: "",
            output_label: None,
            input_label: None,
            received_frames: 0,
            recent_pcm: false,
            not_ready_frames: 0,
            expired_frames: 0,
            invalid_frames: 0,
            dropped_frames: 0,
            peak: 0,
        }
    }
}

/// 连接内唯一的期望状态。换路由、离桥和重建均废弃旧代号，无任务队列堆积。
struct Session {
    target: Target,
    revision: u64,
    bridged: bool,
    closed: bool,
    queue: Option<Arc<Mutex<QueueState>>>,
    /// 仅初次准备期间允许当前桥短暂等待，切换或失败后绝不补播。
    buffer_cold: bool,
    pending: VecDeque<(Instant, Vec<u8>)>,
    pending_samples: usize,
    retry_at: Option<Instant>,
    last_pcm: Option<Instant>,
    status: AudioState,
    error: String,
    stats: SinkStats,
}

impl Session {
    fn new(target: Target) -> Self {
        Self {
            target,
            revision: 1,
            bridged: false,
            closed: false,
            queue: None,
            buffer_cold: true,
            pending: VecDeque::new(),
            pending_samples: 0,
            retry_at: None,
            last_pcm: None,
            status: AudioState {
                state: "preparing",
                ..AudioState::default()
            },
            error: String::new(),
            stats: SinkStats::default(),
        }
    }

    fn invalidate(&mut self, phase: &'static str) {
        self.revision += 1;
        if let Some(queue) = self.queue.take() {
            if let Ok(mut q) = queue.lock() {
                q.samples.clear();
            }
        }
        self.status.not_ready_frames += self.pending.len() as u64;
        self.pending.clear();
        self.pending_samples = 0;
        self.buffer_cold = false;
        self.retry_at = None;
        self.last_pcm = None;
        self.status.state = phase;
        self.status.code = "";
        self.status.peak = 0;
        self.status.output_label = None;
        self.status.input_label = None;
        self.error.clear();
    }

    fn fail(&mut self, failure: AudioError, now: Instant) {
        let (code, retry) = match failure {
            AudioError::Missing(_) => ("device_missing", false),
            AudioError::Ambiguous(_) => ("ambiguous_device", false),
            AudioError::Route(_) => ("route_changed", false),
            AudioError::UnsupportedFormat => ("format_unsupported", false),
            AudioError::Device(_) => ("stream_failed", true),
            AudioError::InvalidFrame => return,
        };
        self.invalidate(if retry { "retrying" } else { "blocked" });
        self.error = failure.to_string();
        self.status.code = code;
        self.retry_at = retry.then(|| now + RETRY);
    }

    fn push(&mut self, bytes: &[u8]) {
        let Some(queue) = &self.queue else {
            self.status.not_ready_frames += 1;
            return;
        };
        let Ok(mut q) = queue.lock() else {
            self.status.not_ready_frames += 1;
            return;
        };
        let drops = q.dropped_frames;
        if !cfg!(target_os = "macos") {
            let excess = (q.samples.len() + bytes.len() / 2).saturating_sub(MAX_PENDING);
            if excess > 0 {
                q.samples.drain(..excess);
                self.stats.dropped_frames += 1;
            }
        }
        q.enqueue(bytes);
        self.stats.frames += 1;
        self.stats.bytes += bytes.len() as u64;
        self.stats.dropped_frames += q.dropped_frames - drops;
    }

    fn feed(&mut self, bytes: &[u8], now: Instant) -> Result<(), AudioError> {
        if !self.bridged || self.closed {
            return Ok(());
        }
        if !cfg!(target_os = "macos") && bytes.len() / 2 > MAX_PENDING {
            self.status.invalid_frames += 1;
            return Err(AudioError::InvalidFrame);
        }
        if let Err(error) = validate_pcm(bytes) {
            self.status.invalid_frames += 1;
            return Err(error);
        }
        self.status.received_frames += 1;
        self.last_pcm = Some(now);
        if self.status.state == "ready" {
            self.push(bytes);
        } else if self.buffer_cold
            && self.status.state == "preparing"
            && bytes.len() / 2 <= MAX_PENDING
        {
            while self.pending_samples + bytes.len() / 2 > MAX_PENDING {
                let (_, old) = self.pending.pop_front().unwrap();
                self.pending_samples -= old.len() / 2;
                self.status.expired_frames += 1;
            }
            self.pending.push_back((now, bytes.to_vec()));
            self.pending_samples += bytes.len() / 2;
        } else {
            self.status.not_ready_frames += 1;
        }
        Ok(())
    }

    fn ready(&mut self, revision: u64, queue: Arc<Mutex<QueueState>>, name: String, now: Instant) {
        if self.revision != revision || self.closed {
            return;
        }
        self.queue = Some(queue);
        self.status.state = "ready";
        self.status.code = "";
        self.error.clear();
        self.status.input_label = if let Ok(Some(route)) = self.target.saved() {
            route
                .input_label
                .or_else(|| route.input_id.map(|_| name.clone()))
        } else {
            (name == "BlackHole 2ch").then(|| name.clone())
        };
        self.status.output_label = Some(name);
        self.buffer_cold = false;
        while let Some((when, bytes)) = self.pending.pop_front() {
            if self.bridged && now.duration_since(when) < PREPARE_LIMIT {
                self.push(&bytes)
            } else {
                self.status.expired_frames += 1
            }
        }
        self.pending_samples = 0;
    }

    fn retry(&mut self, now: Instant, manual: bool) -> bool {
        if self.closed
            || !((manual && matches!(self.status.state, "blocked" | "retrying"))
                || self.retry_at.is_some_and(|deadline| now >= deadline))
        {
            return false;
        }
        self.invalidate("preparing");
        true
    }

    fn snapshot(&self) -> (AudioState, String, SinkStats) {
        let mut status = self.status.clone();
        status.recent_pcm = self
            .last_pcm
            .is_some_and(|t| t.elapsed() < Duration::from_millis(300));
        if !status.recent_pcm {
            status.peak = 0;
        }
        status.dropped_frames =
            status.expired_frames + status.not_ready_frames + self.stats.dropped_frames;
        (status, self.error.clone(), self.stats)
    }
}

/// 控制器与中继共享这个入口，实际流和关闭操作始终留在创建流的线程。
pub(crate) struct DesktopSink {
    session: Arc<Mutex<Session>>,
    worker: Option<JoinHandle<()>>,
}

impl DesktopSink {
    pub fn spawn(
        target: Target,
        notify: impl Fn() + Send + 'static,
    ) -> Result<Self, std::io::Error> {
        let session = Arc::new(Mutex::new(Session::new(target)));
        let background = session.clone();
        let worker = thread::Builder::new()
            .name("desktop-audio".into())
            .spawn(move || run(background, notify))?;
        Ok(Self {
            session,
            worker: Some(worker),
        })
    }
    fn wake(&self) {
        if let Some(worker) = &self.worker {
            worker.thread().unpark();
        }
    }
    pub fn switch(&self, target: Target) {
        if let Ok(mut s) = self.session.lock() {
            if s.closed {
                return;
            }
            s.invalidate("preparing");
            s.target = target;
        }
        self.wake();
    }
    pub fn retry(&self) {
        if let Ok(mut s) = self.session.lock() {
            if !s.retry(Instant::now(), true) {
                return;
            }
        }
        self.wake();
    }
    pub fn snapshot(&self) -> Option<(AudioState, String, SinkStats)> {
        self.session.lock().ok().map(|s| s.snapshot())
    }
    pub fn close(&self) {
        if let Ok(mut s) = self.session.lock() {
            s.closed = true;
            s.bridged = false;
            s.invalidate("idle");
        }
        self.wake();
    }
}

impl Drop for DesktopSink {
    fn drop(&mut self) {
        self.close();
        if let Some(worker) = self.worker.take() {
            if worker.thread().id() != thread::current().id() {
                let _ = worker.join();
            }
        }
    }
}

impl AudioSink for DesktopSink {
    fn manages_output(&self) -> bool {
        true
    }
    fn start(&self) -> Result<(), AudioError> {
        let mut s = self
            .session
            .lock()
            .map_err(|_| AudioError::Device("音频状态锁已损坏".into()))?;
        if s.closed || s.bridged {
            return Ok(());
        }
        s.bridged = true;
        if s.status.state == "idle" {
            s.invalidate("preparing");
            s.buffer_cold = true;
        }
        drop(s);
        self.wake();
        Ok(())
    }
    fn stop(&self) {
        if let Ok(mut s) = self.session.lock() {
            s.bridged = false;
            s.invalidate("idle");
        }
        self.wake();
    }
    fn feed(&self, bytes: &[u8]) -> Result<(), AudioError> {
        self.session
            .lock()
            .map_err(|_| AudioError::Device("音频状态锁已损坏".into()))?
            .feed(bytes, Instant::now())
    }
    fn stats(&self) -> SinkStats {
        self.session.lock().map(|s| s.stats).unwrap_or_default()
    }
}

/// 一轮建流只关联自己的队列。play 返回后仍需等首回调，超时或回调中断均关闭重试。
struct Output {
    revision: u64,
    sink: CpalSink,
    name: String,
    opened: Instant,
    #[cfg(target_os = "linux")]
    pulse: Option<linux::Stream>,
}

impl Output {
    fn open(revision: u64, target: Target) -> Result<Self, AudioError> {
        #[cfg(target_os = "linux")]
        if target.saved()?.is_some_and(|r| r.kind == "managed") {
            let sink = CpalSink::for_target(target);
            if let Ok(mut queue) = sink.queue.lock() {
                queue.startup_remaining = STARTUP_SAMPLES;
            }
            let pulse = linux::Stream::open(sink.queue.clone())?;
            return Ok(Self {
                revision,
                sink,
                name: "Remote Voice Output".into(),
                opened: Instant::now(),
                pulse: Some(pulse),
            });
        }
        let device = target.device()?;
        let name = device
            .description()
            .map_err(|e| AudioError::Device(e.to_string()))?
            .name()
            .to_owned();
        let sink = CpalSink::for_target(target);
        sink.start_with(|| sink.build_stream_on(&device, cpal::BufferSize::Default))?;
        Ok(Self {
            revision,
            sink,
            name,
            opened: Instant::now(),
            #[cfg(target_os = "linux")]
            pulse: None,
        })
    }
    fn check(&self, now: Instant, meter: bool) -> Result<(bool, u16), AudioError> {
        #[cfg(target_os = "linux")]
        if let Some(stream) = &self.pulse {
            stream.pump()?;
        }
        if let Some(error) = self.sink.last_error() {
            return Err(AudioError::Device(error));
        }
        let mut queue = self
            .sink
            .queue
            .lock()
            .map_err(|_| AudioError::Device("输出锁已损坏".into()))?;
        if now.duration_since(queue.last_callback.unwrap_or(self.opened)) >= CALLBACK_TIMEOUT {
            return Err(AudioError::Device("未收到音频回调".into()));
        }
        let peak = if meter {
            std::mem::take(&mut queue.peak)
        } else {
            0
        };
        Ok((queue.first_callback.is_some(), peak))
    }
}

fn run(shared: Arc<Mutex<Session>>, notify: impl Fn()) {
    let mut output: Option<Output> = None;
    let mut last_tick = Instant::now();
    let mut published = None;
    loop {
        let (revision, target) = {
            let Ok(mut s) = shared.lock() else { return };
            if s.closed {
                return;
            }
            s.retry(Instant::now(), false);
            (
                s.revision,
                (s.status.state == "preparing"
                    && output.as_ref().map(|o| o.revision) != Some(s.revision))
                .then(|| s.target.clone()),
            )
        };
        if output.as_ref().is_some_and(|o| o.revision != revision) {
            output = None;
        }
        if let Some(target) = target {
            if published != Some((revision, "preparing")) {
                notify();
                published = Some((revision, "preparing"));
            }
            let result = Output::open(revision, target);
            let Ok(mut s) = shared.lock() else { return };
            if s.closed {
                return;
            }
            if s.revision != revision {
                continue;
            }
            match result {
                Ok(stream) => output = Some(stream),
                Err(error) => s.fail(error, Instant::now()),
            }
        }
        let now = Instant::now();
        let tick = now.duration_since(last_tick) >= Duration::from_millis(250);
        let health = output.as_ref().map(|o| o.check(now, tick));
        let (phase, delay) = {
            let Ok(mut s) = shared.lock() else { return };
            if s.closed {
                return;
            }
            if let (Some(o), Some(result)) = (&output, health) {
                if o.revision != s.revision {
                    continue;
                }
                match result {
                    Err(error) => s.fail(error, now),
                    Ok((true, peak)) => {
                        if s.status.state != "ready" {
                            s.ready(o.revision, o.sink.queue.clone(), o.name.clone(), now);
                        }
                        if tick {
                            s.status.peak = peak;
                        }
                    }
                    Ok((false, _)) => {}
                }
            }
            let delay = match s.status.state {
                "preparing" => Duration::from_millis(5),
                "ready" if cfg!(target_os = "linux") => Duration::from_millis(4),
                "ready" => Duration::from_millis(50),
                _ => Duration::from_millis(250),
            };
            ((s.revision, s.status.state), delay)
        };
        if output.as_ref().is_some_and(|o| o.revision != phase.0) {
            output = None;
        }
        if (tick && phase.1 != "idle") || published != Some(phase) {
            notify();
            published = Some(phase);
            last_tick = now;
        }
        thread::park_timeout(delay);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn connected() -> Session {
        let mut session = Session::new(Target {
            legacy: "测试设备".into(),
            route: None,
        });
        session.bridged = true;
        session
    }

    #[test]
    fn old_completion_and_old_pcm_cannot_move_to_a_new_route() {
        // 旧流还在打开时换设备，迟到的成功、准备期输入都不能进入新队列。
        let now = Instant::now();
        let mut s = connected();
        let old = s.revision;
        let queue = Arc::new(Mutex::new(QueueState::default()));
        s.feed(&[1, 0], now).unwrap();
        s.invalidate("preparing");
        s.ready(old, queue.clone(), "旧".into(), now);
        assert!(s.queue.is_none());
        s.feed(&[2, 0], now).unwrap();
        s.ready(s.revision, queue.clone(), "新".into(), now);
        s.feed(&[3, 0], now).unwrap();
        assert_eq!(queue.lock().unwrap().samples, [3]);
        assert_eq!(s.status.not_ready_frames, 2);
        s.invalidate("idle");
        assert!(queue.lock().unwrap().samples.is_empty());
    }

    #[test]
    fn cold_buffer_expires_and_never_exceeds_200_ms() {
        // 样本数和单调时钟分别约束上限，失效帧不能在首次回调后补播。
        let now = Instant::now();
        let mut s = connected();
        for _ in 0..11 {
            s.feed(&[0; 1920], now).unwrap();
        }
        assert_eq!(s.pending_samples, MAX_PENDING);
        assert_eq!(s.status.expired_frames, 1);
        s.ready(
            s.revision,
            Arc::new(Mutex::new(QueueState::default())),
            "输出".into(),
            now + PREPARE_LIMIT,
        );
        assert_eq!(s.stats.frames, 0);
        assert_eq!(s.status.expired_frames, 11);
        assert!(s.feed(&[1], now).is_err());
        assert_eq!(s.status.invalid_frames, 1);
        assert_eq!(s.status.received_frames, 11);
    }

    #[test]
    fn retry_needs_no_pcm_and_does_not_loop_on_missing_device() {
        // 无须继续说话即可恢复；重复重试合并，关闭后不能重启。
        let now = Instant::now();
        let mut s = connected();
        s.fail(AudioError::Device("短暂占用".into()), now);
        assert!(!s.retry(now, false));
        assert!(s.retry(now + RETRY, false));
        assert!(!s.retry(now + RETRY, true));
        s.fail(AudioError::Route("设备缺失".into()), now);
        assert!(!s.retry(now + RETRY, false));
        assert!(s.retry(now, true));
        s.closed = true;
        s.fail(AudioError::Device("晚到".into()), now);
        assert!(!s.retry(now + RETRY, true));
    }
}

/// 真机显式检查，只打开精确核实的 BlackHole 输出，不采集麦克风、不注入语音。
#[cfg(all(test, target_os = "macos"))]
#[test]
#[ignore = "需要空闲的 BlackHole 2ch"]
fn blackhole_worker_silent_start_stop() {
    let route = routes::probe()
        .unwrap()
        .into_iter()
        .find(|r| r.input_id.is_some())
        .expect("需要已核实的 BlackHole 2ch");
    let sink = DesktopSink::spawn(
        Target {
            legacy: "BlackHole".into(),
            route: Some(serde_json::to_value(route).unwrap()),
        },
        || {},
    )
    .unwrap();
    for _ in 0..2 {
        sink.start().unwrap();
        let begin = Instant::now();
        loop {
            let (status, error, _) = sink.snapshot().unwrap();
            assert!(error.is_empty(), "{error}");
            if status.state == "ready" {
                assert_eq!(status.input_label.as_deref(), Some("BlackHole 2ch"));
                break;
            }
            assert!(begin.elapsed() < Duration::from_secs(5));
            thread::sleep(Duration::from_millis(10));
        }
        sink.stop();
        assert_eq!(sink.snapshot().unwrap().0.state, "idle");
    }
    sink.close();
}
