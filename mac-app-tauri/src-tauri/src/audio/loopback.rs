//! 独立 CPAL 录音流。测试只打开精确匹配的虚拟端点，不录系统默认麦克风。
use super::*;
use std::time::{Duration, Instant};

// 私有 Pulse 路由请求 1440 样本，按实测周期记录。Mac 使用原包的默认协商。
const PERIOD: cpal::BufferSize = if cfg!(target_os = "linux") {
    cpal::BufferSize::Fixed(1440)
} else {
    cpal::BufferSize::Default
};

/// 复用正式输出流与队列。每次喂入记录同一主机单调时钟，用于对齐回录。
pub(crate) struct Loopback {
    sink: CpalSink,
    device: cpal::Device,
    opened: Mutex<Option<Instant>>,
    arrivals: Mutex<Vec<Instant>>,
}

impl AudioSink for Loopback {
    fn start(&self) -> Result<(), AudioError> {
        *self.opened.lock().unwrap() = Some(Instant::now());
        self.sink.start_with(|| {
            let stream = self.sink.build_stream_on(&self.device, PERIOD)?;
            println!("实际输出周期 {:?}", stream.buffer_size());
            Ok(stream)
        })
    }

    fn stop(&self) {
        self.sink.stop();
    }

    fn feed(&self, payload: &[u8]) -> Result<(), AudioError> {
        self.arrivals.lock().unwrap().push(Instant::now());
        self.sink.feed(payload)
    }

    fn stats(&self) -> SinkStats {
        self.sink.stats()
    }
}

#[derive(Default)]
struct Recording {
    samples: Vec<f32>,
    /// 回调结束位置（不含）和收到此批样本的时间。
    batches: Vec<(usize, Instant)>,
    error: Option<String>,
}

pub(crate) struct Capture {
    stream: Stream,
    data: Arc<Mutex<Recording>>,
    output: Arc<Loopback>,
}

fn unique(devices: impl Iterator<Item = cpal::Device>, name: &str) -> cpal::Device {
    let mut matched = devices.filter(|d| d.description().is_ok_and(|desc| desc.name() == name));
    let device = matched.next().unwrap_or_else(|| panic!("缺少 {name}"));
    assert!(matched.next().is_none(), "{name} 有多个候选");
    device
}

impl Capture {
    pub(crate) fn open(mode: &str) -> Self {
        let (input, output) = match mode {
            "--blackhole" if cfg!(target_os = "macos") => ("BlackHole 2ch", "BlackHole 2ch"),
            "--pulse" if cfg!(target_os = "linux") => ("rv_baseline_in", "rv_baseline_out"),
            _ => panic!("当前平台不支持 {mode}"),
        };
        let host = cpal::default_host();
        let mic = unique(host.input_devices().unwrap(), input);
        let device = unique(host.output_devices().unwrap(), output);
        let data = Arc::new(Mutex::new(Recording {
            samples: Vec::with_capacity(48_000 * 30),
            batches: Vec::with_capacity(8192),
            error: None,
        }));
        let record = data.clone();
        let errors = data.clone();
        let config = cpal::StreamConfig {
            channels: 2,
            sample_rate: SAMPLE_RATE,
            buffer_size: PERIOD,
        };
        let stream = mic
            .build_input_stream(
                config,
                move |samples: &[f32], _| {
                    let now = Instant::now();
                    let mut recording = record.lock().unwrap();
                    recording.samples.extend(samples.iter().step_by(2).copied());
                    let end = recording.samples.len();
                    recording.batches.push((end, now));
                },
                move |error| errors.lock().unwrap().error = Some(error.to_string()),
                None,
            )
            .unwrap();
        println!("实际输入周期 {:?}", stream.buffer_size());
        stream.play().unwrap();
        let output = Arc::new(Loopback {
            sink: CpalSink::new(output),
            device,
            opened: Mutex::new(None),
            arrivals: Mutex::new(Vec::with_capacity(500)),
        });
        Self {
            stream,
            data,
            output,
        }
    }

    pub(crate) fn sink(&self) -> Arc<dyn AudioSink> {
        self.output.clone()
    }

    pub(crate) async fn wait_for_input(&self) {
        // 至少收到 250 ms 前导，不能把尚未启动的录音当作静音。
        loop {
            {
                let data = self.data.lock().unwrap();
                assert!(data.error.is_none(), "录音失败 {:?}", data.error);
                if data.samples.len() >= 12_000
                    && self
                        .output
                        .sink
                        .queue
                        .lock()
                        .unwrap()
                        .first_callback
                        .is_some()
                {
                    return;
                }
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    pub(crate) fn verify(self, expected: &[i16], sent: &[Instant]) {
        drop(self.stream);
        let data = self.data.lock().unwrap();
        assert!(data.error.is_none(), "录音失败 {:?}", data.error);
        assert_eq!(self.output.sink.last_error(), None);
        let (callback, gaps) = {
            let queue = self.output.sink.queue.lock().unwrap();
            (queue.first_callback.unwrap(), queue.gap_samples)
        };
        let startup = callback - self.output.opened.lock().unwrap().unwrap();
        println!("打开输出至首次回调 {startup:?}，帧间补零 {gaps} 样本");
        let offset = check_samples(&data.samples, expected).unwrap();
        let arrivals = self.output.arrivals.lock().unwrap();
        let captured_at = |index: usize| {
            let batch = data.batches.partition_point(|(end, _)| *end <= index);
            data.batches[batch].1
        };
        assert_eq!(gaps, 0);
        assert_eq!(arrivals.len() * 960, expected.len());
        assert_eq!(arrivals.len(), sent.len());
        let mut network: Vec<_> = arrivals
            .iter()
            .zip(sent)
            .map(|(arrival, sent)| *arrival - *sent)
            .collect();
        network.sort();
        let mut delays: Vec<_> = arrivals
            .iter()
            .enumerate()
            .map(|(i, arrived)| {
                captured_at(offset + i * 960)
                    .checked_duration_since(*arrived)
                    .expect("回录早于输入")
            })
            .collect();
        let tail = captured_at(offset + expected.len()) - *arrivals.last().unwrap();
        delays.sort();
        let rank = (95 * delays.len()).div_ceil(100) - 1;
        let p95 = delays[rank];
        println!("本机发送至收帧 p95 {:?}", network[rank]);
        println!(
            "连续回录 {} 样本，收帧至录音回调 p95 {p95:?}，末帧至静音 {tail:?}",
            expected.len()
        );
        assert!(p95 <= Duration::from_millis(250));
        assert!(tail <= Duration::from_millis(500));
    }
}

// 仅在同为 48 kHz、无重采样的虚拟回路使用。首样本从正峰开始，按幅度对齐。
// 允许浮点转换引入的量化误差，核对完整信号及两侧静音，不能只匹配首尾。
fn check_samples(actual: &[f32], expected: &[i16]) -> Result<usize, String> {
    let silent = |x: &f32| x.abs() <= 2.0 / 32768.0;
    let offset = actual
        .iter()
        .position(|x| !silent(x))
        .ok_or("没有录到标记")?;
    let end = offset + expected.len();
    if offset < 12_000 || actual.len() < end + 24_000 {
        return Err(format!(
            "录音时长不足，起点 {offset}，总长 {}",
            actual.len()
        ));
    }
    for (i, (&sample, &wanted)) in actual[offset..end].iter().zip(expected).enumerate() {
        if !silent(&(sample - wanted as f32 / 32768.0)) {
            let gap = actual[offset + i..]
                .iter()
                .take_while(|s| silent(s))
                .count();
            let span = actual.iter().rposition(|s| !silent(s)).unwrap() + 1 - offset;
            return Err(format!(
                "第 {} 帧的第 {} 个样本不匹配，起点 {offset}，此处连续静音 {gap} 样本，首尾跨度 {span} 样本",
                i / 960 + 1,
                i % 960 + 1
            ));
        }
    }
    if !actual[end..].iter().all(silent) {
        return Err("尾音之后仍有信号".into());
    }
    Ok(offset)
}

#[test]
fn recording_rejects_missing_repeated_and_truncated_samples() {
    // 验证判据本身能识别丢首、断音、丢尾、重放和不足半秒的静音。
    let expected = [8000, -4000, 2000, -1000];
    let mut recording = vec![0.0; 12_000];
    recording.extend(expected.map(|s| s as f32 / 32768.0));
    recording.extend([0.0; 24_000]);
    assert_eq!(check_samples(&recording, &expected), Ok(12_000));
    for i in [12_000, 12_001, 12_003] {
        let mut missing = recording.clone();
        missing[i] = 0.0;
        assert!(check_samples(&missing, &expected).is_err());
    }
    assert!(check_samples(&recording[..recording.len() - 1], &expected).is_err());
    recording.push(0.25);
    assert!(check_samples(&recording, &expected).is_err());
}
