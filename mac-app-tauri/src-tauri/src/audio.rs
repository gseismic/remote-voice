pub(crate) mod desktop;
#[cfg(target_os="linux")]
pub(crate) mod linux;
pub(crate) mod routes;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, Stream};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use thiserror::Error;

const SAMPLE_RATE: u32 = 48_000;
const MAX_QUEUE_SAMPLES: usize = SAMPLE_RATE as usize;
const FRAME_SAMPLES: usize = SAMPLE_RATE as usize / 50;
/// BlackHole 实测一帧余量仍有欠载，增加到两帧。Pulse 保留原来的一帧。
const STARTUP_SAMPLES: usize = if cfg!(target_os = "macos") {
    2 * FRAME_SAMPLES
} else if cfg!(target_os = "linux") {
    FRAME_SAMPLES
} else {
    0
};

#[derive(Debug, Error, Clone)]
pub enum AudioError {
    #[error("音频设备不可用: {0}")]
    Device(String),
    #[error("{0}")]
    Route(String),
    #[error("{0}")]
    Missing(String),
    #[error("{0}")]
    Ambiguous(String),
    #[error("音频帧格式错误")]
    InvalidFrame,
    #[error("音频输出格式不支持")]
    UnsupportedFormat,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct SinkStats {
    pub frames: u64,
    pub bytes: u64,
    pub dropped_frames: u64,
}

/// 网络核心依赖的最小音频接口；实现必须线程安全，feed 不得无限制缓存输入。
pub trait AudioSink: Send + Sync {
    fn start(&self) -> Result<(), AudioError>;
    fn stop(&self);
    fn feed(&self, payload: &[u8]) -> Result<(), AudioError>;
    fn stats(&self) -> SinkStats;
    /// 真实桌面设备由本地工作线程管理就绪与重试，网络侧不再驱动恢复。
    fn manages_output(&self) -> bool {
        false
    }
}

#[derive(Default)]
struct QueueState {
    samples: VecDeque<i16>,
    /// 首帧到达后按回调请求的样本数倒计时，短按只有一帧也不需要等待下一帧。
    startup_remaining: usize,
    /// 连续欠载达到一帧才重新预留，避免一次轻微晚到额外插入整段起播静音。
    idle_samples: usize,
    /// 由输出回调更新时间戳，不能用 play() 返回成功代替实际就绪。
    first_callback: Option<std::time::Instant>,
    last_callback: Option<std::time::Instant>,
    /// 本轮统计期实际送到回调的单声道峰值。
    peak: u16,
    /// 回录测试只计两次入队之间补入的静音，忽略正常的前导和尾随静音。
    #[cfg(test)]
    gap_samples: usize,
    #[cfg(test)]
    trailing_silence: usize,
    frames: u64,
    bytes: u64,
    dropped_frames: u64,
}

/// 兼容不足 20 ms 的末帧。空包和不完整的 i16 样本不能当作成功入队。
fn validate_pcm(payload: &[u8]) -> Result<(), AudioError> {
    if payload.is_empty() || payload.len() % 2 != 0 || payload.len() / 2 > MAX_QUEUE_SAMPLES {
        return Err(AudioError::InvalidFrame);
    }
    Ok(())
}

impl QueueState {
    /// 调用方已校验单帧。保留 0.4.1 按样本淘汰、按发生溢出的入队次数计数的语义。
    fn enqueue(&mut self, payload: &[u8]) {
        #[cfg(test)]
        {
            if self.frames != 0 {
                self.gap_samples += self.trailing_silence;
            }
            self.trailing_silence = 0;
        }
        let overflow = (self.samples.len() + payload.len() / 2).saturating_sub(MAX_QUEUE_SAMPLES);
        if overflow > 0 {
            self.samples.drain(..overflow);
            self.dropped_frames = self.dropped_frames.saturating_add(1);
        }
        self.samples.extend(
            payload
                .chunks_exact(2)
                .map(|bytes| i16::from_le_bytes([bytes[0], bytes[1]])),
        );
        self.frames = self.frames.saturating_add(1);
        self.bytes = self.bytes.saturating_add(payload.len() as u64);
    }
}

/// cpal 输出实现。队列按单声道样本限制为约 1 秒，延迟不会无限增长。
pub struct CpalSink {
    target: routes::Target,
    queue: Arc<Mutex<QueueState>>,
    stream: Mutex<Option<Stream>>,
    last_error: Arc<Mutex<Option<String>>>,
}

impl CpalSink {
    #[cfg(test)]
    pub fn new(device_name: impl Into<String>) -> Self {
        Self::for_target(routes::Target {
            legacy: device_name.into(),
            route: None,
        })
    }

    fn for_target(target: routes::Target) -> Self {
        Self {
            target,
            queue: Arc::new(Mutex::new(QueueState {
                samples: VecDeque::with_capacity(MAX_QUEUE_SAMPLES),
                ..QueueState::default()
            })),
            stream: Mutex::new(None),
            last_error: Arc::new(Mutex::new(None)),
        }
    }

    fn build_stream(&self) -> Result<Stream, AudioError> {
        let device = self.target.device()?;
        self.build_stream_on(&device, cpal::BufferSize::Default)
    }

    fn build_stream_on(
        &self,
        device: &cpal::Device,
        buffer_size: cpal::BufferSize,
    ) -> Result<Stream, AudioError> {
        let config_range = device
            .supported_output_configs()
            .map_err(|error| AudioError::Device(error.to_string()))?
            .filter(|range| {
                range.channels() > 0
                    && range.channels() <= 2
                    && range.min_sample_rate() <= SAMPLE_RATE
                    && range.max_sample_rate() >= SAMPLE_RATE
                    && matches!(
                        range.sample_format(),
                        SampleFormat::I16 | SampleFormat::I32 | SampleFormat::F32
                    )
            })
            .max_by_key(|range| {
                let format_score = match range.sample_format() {
                    SampleFormat::F32 => 3,
                    SampleFormat::I16 => 2,
                    SampleFormat::I32 => 1,
                    _ => 0,
                };
                (format_score, range.channels())
            })
            .ok_or(AudioError::UnsupportedFormat)?;
        let sample_format = config_range.sample_format();
        let mut config = config_range.with_sample_rate(SAMPLE_RATE).config();
        config.buffer_size = buffer_size;
        let channels = config.channels as usize;
        let queue = Arc::clone(&self.queue);
        let error_slot = self.last_error.clone();
        let error_callback = move |error: cpal::Error| {
            if let Ok(mut slot) = error_slot.lock() {
                *slot = Some(error.to_string());
            }
        };

        // cpal 的回调类型由设备运行时决定，因此在这里把三种常见格式展开。
        let stream = match sample_format {
            SampleFormat::I16 => device
                .build_output_stream(
                    config,
                    move |data: &mut [i16], _| fill_i16(data, channels, &queue),
                    error_callback,
                    None,
                )
                .map_err(|error| AudioError::Device(error.to_string()))?,
            SampleFormat::I32 => {
                let queue = Arc::clone(&self.queue);
                let error_slot = self.last_error.clone();
                device
                    .build_output_stream(
                        config,
                        move |data: &mut [i32], _| fill_i32(data, channels, &queue),
                        move |error| {
                            if let Ok(mut slot) = error_slot.lock() {
                                *slot = Some(error.to_string());
                            }
                        },
                        None,
                    )
                    .map_err(|error| AudioError::Device(error.to_string()))?
            }
            SampleFormat::F32 => {
                let queue = Arc::clone(&self.queue);
                let error_slot = self.last_error.clone();
                device
                    .build_output_stream(
                        config,
                        move |data: &mut [f32], _| fill_f32(data, channels, &queue),
                        move |error| {
                            if let Ok(mut slot) = error_slot.lock() {
                                *slot = Some(error.to_string());
                            }
                        },
                        None,
                    )
                    .map_err(|error| AudioError::Device(error.to_string()))?
            }
            _ => return Err(AudioError::UnsupportedFormat),
        };
        Ok(stream)
    }

    /// 记录启动/播放失败原因，使后续 feed 返回同一消息（配合 relay 侧去重，避免刷屏）
    fn remember_error(&self, error: AudioError) -> AudioError {
        if let Ok(mut slot) = self.last_error.lock() {
            *slot = Some(error.to_string());
        }
        error
    }

    pub fn last_error(&self) -> Option<String> {
        self.last_error.lock().ok().and_then(|slot| slot.clone())
    }

    fn start_with(
        &self,
        build: impl FnOnce() -> Result<Stream, AudioError>,
    ) -> Result<(), AudioError> {
        let mut stream_slot = self
            .stream
            .lock()
            .map_err(|_| AudioError::Device("音频状态锁已损坏".to_string()))?;
        let had_error = self
            .last_error
            .lock()
            .map(|error| error.is_some())
            .unwrap_or(true);
        if stream_slot.is_some() && !had_error {
            return Ok(());
        }
        // 流存活但 last_error 粘滞（CoreAudio 瞬时错误）时必须重建，
        // 否则 feed 会一直命中 last_error，整个会话都无法恢复
        *stream_slot = None;
        if let Ok(mut error) = self.last_error.lock() {
            *error = None;
        }
        let stream = match build() {
            Ok(stream) => stream,
            Err(error) => return Err(self.remember_error(error)),
        };
        if let Ok(mut queue) = self.queue.lock() {
            queue.startup_remaining = STARTUP_SAMPLES;
            queue.idle_samples = 0;
        }
        if let Err(error) = stream.play() {
            return Err(self.remember_error(AudioError::Device(error.to_string())));
        }
        *stream_slot = Some(stream);
        Ok(())
    }
}

impl AudioSink for CpalSink {
    fn start(&self) -> Result<(), AudioError> {
        self.start_with(|| self.build_stream())
    }

    fn stop(&self) {
        if let Ok(mut queue) = self.queue.lock() {
            queue.samples.clear();
            queue.startup_remaining = 0;
            queue.idle_samples = 0;
        }
        if let Ok(mut stream) = self.stream.lock() {
            stream.take();
        }
    }

    fn feed(&self, payload: &[u8]) -> Result<(), AudioError> {
        validate_pcm(payload)?;
        if let Some(error) = self.last_error() {
            return Err(AudioError::Device(error));
        }
        if self
            .stream
            .lock()
            .map_err(|_| AudioError::Device("音频状态锁已损坏".to_string()))?
            .is_none()
        {
            return Err(AudioError::Device("音频输出尚未启动".to_string()));
        }
        let mut queue = self
            .queue
            .lock()
            .map_err(|_| AudioError::Device("音频队列锁已损坏".to_string()))?;
        queue.enqueue(payload);
        Ok(())
    }

    fn stats(&self) -> SinkStats {
        self.queue
            .lock()
            .map(|queue| SinkStats {
                frames: queue.frames,
                bytes: queue.bytes,
                dropped_frames: queue.dropped_frames,
            })
            .unwrap_or_default()
    }
}

/// 测试和无音频设备环境使用的 sink；仍统计帧，确保桥接测试不依赖声卡。
#[cfg(test)]
#[derive(Default)]
pub struct NullSink {
    stats: Mutex<SinkStats>,
}

#[cfg(test)]
impl AudioSink for NullSink {
    fn start(&self) -> Result<(), AudioError> {
        Ok(())
    }

    fn stop(&self) {}

    fn feed(&self, payload: &[u8]) -> Result<(), AudioError> {
        validate_pcm(payload)?;
        let mut stats = self
            .stats
            .lock()
            .map_err(|_| AudioError::Device("统计锁已损坏".to_string()))?;
        stats.frames += 1;
        stats.bytes += payload.len() as u64;
        Ok(())
    }

    fn stats(&self) -> SinkStats {
        self.stats.lock().map(|stats| *stats).unwrap_or_default()
    }
}

/// 旧配置只允许唯一的完整名称。Mac 的历史默认值特指 BlackHole 2ch。
fn legacy_output<T>(
    devices: impl Iterator<Item = (String, T)>,
    name: &str,
    mac: bool,
) -> Result<T, AudioError> {
    let name = match name.trim() {
        "BlackHole" if mac => "BlackHole 2ch",
        "" | "BlackHole" => return Err(AudioError::Route("请先选择虚拟输出设备".into())),
        value => value,
    };
    let mut matches = devices.filter(|(candidate, _)| candidate == name);
    let (_, device) = matches
        .next()
        .ok_or_else(|| AudioError::Missing(format!("未找到输出设备 {name}")))?;
    if matches.next().is_some() {
        return Err(AudioError::Ambiguous(format!(
            "存在多个同名输出设备 {name}，请重新选择"
        )));
    }
    Ok(device)
}

pub fn list_output_devices() -> Result<Vec<String>, AudioError> {
    cpal::default_host()
        .output_devices()
        .map_err(|error| AudioError::Device(error.to_string()))
        .map(|devices| {
            devices
                .filter_map(|device| device.description().ok().map(|desc| desc.name().to_owned()))
                .collect()
        })
}

fn fill_i16(data: &mut [i16], channels: usize, queue: &Mutex<QueueState>) {
    fill(data, channels, queue, |sample| sample);
}

fn fill_i32(data: &mut [i32], channels: usize, queue: &Mutex<QueueState>) {
    fill(data, channels, queue, |sample| (sample as i32) << 16);
}

fn fill_f32(data: &mut [f32], channels: usize, queue: &Mutex<QueueState>) {
    fill(data, channels, queue, |sample| sample as f32 / 32_768.0);
}

fn fill<T, F>(data: &mut [T], channels: usize, queue: &Mutex<QueueState>, convert: F)
where
    T: Copy + Default,
    F: Fn(i16) -> T,
{
    let Ok(mut queue) = queue.lock() else {
        data.fill(T::default());
        return;
    };
    let channels = channels.max(1);
    let requested = data.len().div_ceil(channels);
    let lead = queue.startup_remaining.min(requested);
    let shortage = (requested - lead).saturating_sub(queue.samples.len());
    let now = std::time::Instant::now();
    queue.first_callback.get_or_insert(now);
    queue.last_callback = Some(now);
    #[cfg(test)]
    {
        queue.trailing_silence += shortage;
    }
    if !queue.samples.is_empty() {
        queue.idle_samples = 0;
        queue.startup_remaining -= lead;
    }
    queue.idle_samples = queue.idle_samples.saturating_add(shortage);
    if queue.idle_samples >= FRAME_SAMPLES {
        queue.startup_remaining = STARTUP_SAMPLES;
    }
    let (silence, output) = data.split_at_mut((lead * channels).min(data.len()));
    silence.fill(T::default());
    for frame in output.chunks_mut(channels) {
        let sample = queue.samples.pop_front().unwrap_or(0);
        queue.peak = queue.peak.max(sample.unsigned_abs());
        let converted = convert(sample);
        for channel in frame {
            *channel = converted;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn null_sink_counts_valid_frames_and_rejects_odd_payloads() {
        let sink = NullSink::default();
        sink.start().unwrap();
        sink.feed(&[0, 0, 1, 0]).unwrap();
        assert_eq!(sink.stats().frames, 1);
        assert!(matches!(sink.feed(&[1]), Err(AudioError::InvalidFrame)));
    }
}

#[cfg(test)]
pub(crate) mod baseline;

#[cfg(test)]
pub(crate) mod loopback;
