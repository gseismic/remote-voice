//! 用同步消费的假设备复用真实入队、回调和停止路径，不依赖系统声卡。
use super::*;
use std::sync::atomic::{AtomicBool, Ordering};

pub(crate) struct TestSink {
    inner: CpalSink,
    pub(crate) active: AtomicBool,
    /// 保留回调已经消费的样本，以便逐样本核对顺序和声道。
    pub(crate) output: Mutex<Vec<i16>>,
}

impl Default for TestSink {
    fn default() -> Self {
        Self {
            inner: CpalSink::new("无声卡测试"),
            active: AtomicBool::new(false),
            output: Mutex::new(Vec::new()),
        }
    }
}

impl AudioSink for TestSink {
    fn start(&self) -> Result<(), AudioError> {
        self.active.store(true, Ordering::SeqCst);
        Ok(())
    }

    fn stop(&self) {
        self.active.store(false, Ordering::SeqCst);
        self.inner.stop();
    }

    fn feed(&self, payload: &[u8]) -> Result<(), AudioError> {
        assert!(self.active.load(Ordering::SeqCst), "离桥后仍有音频");
        validate_pcm(payload)?;
        self.inner.queue.lock().unwrap().enqueue(payload);
        let mut output = vec![0; payload.len() / 2];
        fill_i16(&mut output, 1, &self.inner.queue);
        self.output.lock().unwrap().extend(output);
        Ok(())
    }

    fn stats(&self) -> SinkStats {
        self.inner.stats()
    }
}

#[test]
fn queue_limits_and_stop_keep_old_samples_out_of_the_next_bridge() {
    // 先写恰好 1 秒，再多写一个样本，按当前上限淘汰最早样本。重复停止后应全静音。
    let sink = CpalSink::new("无声卡测试");
    for payload in [&[][..], &[1], &vec![0; 2 * (MAX_QUEUE_SAMPLES + 1)]] {
        assert!(matches!(sink.feed(payload), Err(AudioError::InvalidFrame)));
    }
    assert_eq!(sink.stats().frames, 0);
    for n in 0..50_i16 {
        let frame = n.to_le_bytes().repeat(960);
        validate_pcm(&frame).unwrap();
        sink.queue.lock().unwrap().enqueue(&frame);
    }
    assert_eq!(sink.stats().dropped_frames, 0);
    assert_eq!(sink.queue.lock().unwrap().samples.len(), MAX_QUEUE_SAMPLES);
    sink.queue.lock().unwrap().enqueue(&[0xff, 0xff]);
    let stats = sink.stats();
    assert_eq!(
        (stats.frames, stats.bytes, stats.dropped_frames),
        (51, 96_002, 1)
    );
    let mut out = [0; 960];
    fill_i16(&mut out, 1, &sink.queue);
    assert_eq!(&out[..959], &[0; 959]);
    assert_eq!(out[959], 1);
    assert_eq!(sink.queue.lock().unwrap().samples.back(), Some(&-1));
    sink.stop();
    sink.stop();
    fill_i16(&mut out, 1, &sink.queue);
    assert_eq!(out, [0; 960]);
}

#[test]
fn callback_converts_signed_pcm_and_zero_fills_both_channels() {
    // 小端边界值必须同相复制到左右声道，欠载时要覆盖原缓冲中的非零数据。
    let samples = || {
        let mut queue = QueueState::default();
        queue.enqueue(&[0, 128, 255, 127]);
        Arc::new(Mutex::new(queue))
    };
    let mut i16s = [1; 6];
    fill_i16(&mut i16s, 2, &samples());
    assert_eq!(i16s, [i16::MIN, i16::MIN, i16::MAX, i16::MAX, 0, 0]);
    let mut i32s = [1; 6];
    fill_i32(&mut i32s, 2, &samples());
    assert_eq!(i32s, [i32::MIN, i32::MIN, 32767 << 16, 32767 << 16, 0, 0]);
    let mut floats = [1.0; 6];
    fill_f32(&mut floats, 2, &samples());
    let peak = 32767.0 / 32768.0;
    assert_eq!(floats, [-1.0, -1.0, peak, peak, 0.0, 0.0]);
}

#[test]
fn one_frame_preroll_covers_a_late_packet_without_holding_short_taps() {
    // 复现首帧后再多取 64 个样本的回调。第二帧还没到时不能在第一帧中间补零。
    let sink = CpalSink::new("无声卡测试");
    let begin = || {
        let mut queue = sink.queue.lock().unwrap();
        queue.startup_remaining = 960;
        queue.enqueue(&1_i16.to_le_bytes().repeat(960));
    };
    begin();
    let mut first = [9; 1024];
    fill_i16(&mut first, 1, &sink.queue);
    assert_eq!(&first[..960], &[0; 960]);
    assert_eq!(&first[960..], &[1; 64]);
    sink.queue
        .lock()
        .unwrap()
        .enqueue(&2_i16.to_le_bytes().repeat(960));
    let mut next = [0; 1856];
    fill_i16(&mut next, 1, &sink.queue);
    assert_eq!(&next[..896], &[1; 896]);
    assert_eq!(&next[896..], &[2; 960]);
    assert_eq!(sink.queue.lock().unwrap().gap_samples, 0);

    // 单帧之后没有新数据，倒计时仍然按输出时钟结束。提前断桥则清空旧帧。
    begin();
    let mut short = [9; 1921];
    fill_i16(&mut short, 1, &sink.queue);
    assert_eq!(&short[960..1920], &[1; 960]);
    assert_eq!(short[1920], 0);
    begin();
    sink.stop();
    fill_i16(&mut short, 1, &sink.queue);
    assert_eq!(short, [0; 1921]);
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn two_blackhole_callbacks_before_second_frame_keep_pcm_contiguous() {
    // 在第一轮回调之前刚收到第一帧，接着连续两次取 512，第二帧到达时已请求 1024。
    let queue = Arc::new(Mutex::new(QueueState::default()));
    let mut buffer = [7; 512];
    for _ in 0..2 {
        for _ in 0..2 {
            fill_i16(&mut buffer, 1, &queue);
            assert_eq!(buffer, [0; 512]);
        }
        queue
            .lock()
            .unwrap()
            .enqueue(&1_i16.to_le_bytes().repeat(960));
        let mut out = Vec::new();
        for callback in 0..8 {
            if callback == 2 {
                queue
                    .lock()
                    .unwrap()
                    .enqueue(&2_i16.to_le_bytes().repeat(960));
            }
            fill_i16(&mut buffer, 1, &queue);
            out.extend(buffer);
        }
        let start = STARTUP_SAMPLES;
        assert!(start >= FRAME_SAMPLES);
        assert!(out[..start].iter().all(|&n| n == 0));
        assert_eq!(out[start..start + 960], [1; 960]);
        assert_eq!(out[start + 960..start + 1920], [2; 960]);
        assert!(out[start + 1920..].iter().all(|&n| n == 0));
    }
}

#[test]
fn a_small_underrun_is_not_a_new_utterance() {
    // 第 337 帧的复现：缺 64 个样本时只补 64 个零，不额外等待新一轮预留。
    let queue = Arc::new(Mutex::new(QueueState::default()));
    queue
        .lock()
        .unwrap()
        .enqueue(&1_i16.to_le_bytes().repeat(448));
    let mut out = [0; 512];
    fill_i16(&mut out, 1, &queue);
    assert_eq!(out[..448], [1; 448]);
    assert_eq!(out[448..], [0; 64]);
    queue
        .lock()
        .unwrap()
        .enqueue(&2_i16.to_le_bytes().repeat(960));
    fill_i16(&mut out, 1, &queue);
    assert_eq!(out, [2; 512]);
}

#[test]
fn legacy_route_never_uses_a_substring_or_first_duplicate() {
    // 旧值为空、名称相似或重名都不能选到碰巧排第一的扬声器。
    let devices = || [("BlackHole 16ch".into(), 1), ("BlackHole 2ch".into(), 2)].into_iter();
    assert_eq!(legacy_output(devices(), "BlackHole", true).unwrap(), 2);
    assert!(legacy_output(devices(), "BlackHole", false).is_err());
    assert!(legacy_output(devices(), "", true).is_err());
    assert!(legacy_output(devices(), "Hole", true).is_err());
    assert!(legacy_output(devices().chain(devices()), "BlackHole 2ch", true).is_err());
}
