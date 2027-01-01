//! Linux 的模块授权独立于手机连接。模块会话由后台线程独占，播放会话归音频线程。
use super::*;
use std::ffi::{c_char, c_int, c_void, CString};
use std::fs::{self, OpenOptions};
use std::os::unix::{
    fs::{DirBuilderExt, OpenOptionsExt},
    io::AsRawFd,
};
use std::path::Path;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::thread::{self, JoinHandle};
use std::time::Duration;

extern "C" {
    fn flock(fd: c_int, operation: c_int) -> c_int;
    fn rv_mic_create(
        socket: *const c_char,
        id: *const c_char,
        marker: *const c_char,
        proof: *mut u32,
    ) -> *mut c_void;
    fn rv_mic_poll(mic: *mut c_void) -> c_int;
    fn rv_mic_release(mic: *mut c_void);
    fn rv_output_open(
        socket: *const c_char,
        id: *const c_char,
        marker: *const c_char,
        proof: *const u32,
        queue: *const c_void,
    ) -> *mut c_void;
    fn rv_output_pump(stream: *mut c_void) -> c_int;
    fn rv_output_close(stream: *mut c_void);
}

fn unavailable() -> AudioError {
    AudioError::Device("请检查本机 PulseAudio 服务、同名设备冲突及虚拟麦克风模块".into())
}

struct Lease {
    directory: std::path::PathBuf,
    socket: CString,
    id: CString,
    marker: CString,
    /// 仅本次服务连接使用，依次为服务标识、两个模块和输出索引。
    proof: [u32; 4],
    active: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl Drop for Lease {
    fn drop(&mut self) {
        self.active.store(false, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            worker.thread().unpark();
            let _ = worker.join();
        }
    }
}

fn socket_name() -> Result<CString, AudioError> {
    let addr = match std::env::var("PULSE_SERVER") {
        Ok(server) => server,
        Err(_) => format!(
            "unix:{}/pulse/native",
            std::env::var("XDG_RUNTIME_DIR").map_err(|_| unavailable())?
        ),
    };
    if !addr.starts_with("unix:/") || addr.contains(char::is_whitespace) || addr.contains(';') {
        return Err(AudioError::Route(
            "只支持当前用户的本地 PulseAudio 套接字".into(),
        ));
    }
    CString::new(addr).map_err(|_| unavailable())
}

fn valid_id(value: &str) -> bool {
    value.len() == 32
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn write_private(path: &Path, data: &str) -> Result<(), AudioError> {
    use std::io::Write;
    let tmp = path.with_extension(hex::encode(rand::random::<[u8; 8]>()));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp)
        .map_err(|_| unavailable())?;
    file.write_all(data.as_bytes())
        .and_then(|_| file.sync_all())
        .and_then(|_| fs::rename(&tmp, path))
        .map_err(|_| unavailable())
}

impl Lease {
    fn create(dir: &Path) -> Result<Arc<Self>, AudioError> {
        let socket = socket_name()?;
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)
            .map_err(|_| unavailable())?;
        let lock = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(dir.join("microphone.lock"))
            .map_err(|_| unavailable())?;
        // LOCK_EX | LOCK_NB。文件句柄由模块线程持有至逆序清理完毕。
        if unsafe { flock(lock.as_raw_fd(), 2 | 4) } != 0 {
            return Err(AudioError::Route("另一个接收端正在管理虚拟麦克风".into()));
        }
        let identity = dir.join("microphone.id");
        let id = match fs::read_to_string(&identity) {
            Ok(id) if valid_id(&id) => id,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let id = hex::encode(rand::random::<[u8; 16]>());
                write_private(&identity, &id)?;
                id
            }
            _ => {
                return Err(AudioError::Route(
                    "本机麦克风标识不可用，请核对配置目录".into(),
                ))
            }
        };
        let marker = hex::encode(rand::random::<[u8; 16]>());
        let record = dir.join("microphone.json");
        let mut metadata = serde_json::json!({"sink":format!("rv_{id}"),"source":format!("rv_{id}_mic"),"owner":marker,"state":"creating"});
        write_private(&record, &metadata.to_string())?;
        let id = CString::new(id).map_err(|_| unavailable())?;
        let marker = CString::new(marker).map_err(|_| unavailable())?;
        let active = Arc::new(AtomicBool::new(false));
        let (send, receive) = mpsc::sync_channel(1);
        let worker = {
            let (socket, id, marker, active) =
                (socket.clone(), id.clone(), marker.clone(), active.clone());
            thread::Builder::new()
                .name("pulse-microphone".into())
                .spawn(move || {
                    let _lock = lock;
                    let mut proof = [0; 4];
                    // 字符串和 proof 在创建期间有效，后续 C 句柄只在本线程访问。
                    let raw = unsafe {
                        rv_mic_create(
                            socket.as_ptr(),
                            id.as_ptr(),
                            marker.as_ptr(),
                            proof.as_mut_ptr(),
                        )
                    };
                    if raw.is_null() {
                        return;
                    }
                    metadata["state"] = "active".into();
                    metadata["indexes"] = serde_json::json!(&proof[1..]);
                    if write_private(&record, &metadata.to_string()).is_ok() {
                        active.store(true, Ordering::Release);
                        if send.send(proof).is_ok() {
                            while active.load(Ordering::Acquire) && unsafe { rv_mic_poll(raw) } != 0
                            {
                                thread::park_timeout(Duration::from_millis(25));
                            }
                        }
                    }
                    active.store(false, Ordering::Release);
                    unsafe { rv_mic_release(raw) };
                    metadata["state"] = "closed".into();
                    let _ = write_private(&record, &metadata.to_string());
                })
                .map_err(|_| unavailable())?
        };
        let proof = receive.recv().map_err(|_| unavailable())?;
        Ok(Arc::new(Self {
            directory: dir.to_owned(),
            socket,
            id,
            marker,
            proof,
            active,
            worker: Some(worker),
        }))
    }
}

static MICROPHONE: Mutex<Option<Arc<Lease>>> = Mutex::new(None);

/// 调用方必须已取得本地模块创建授权。连接断开不释放，切走或退出才释放。
pub fn enable(dir: &Path) -> Result<(), AudioError> {
    let mut slot = MICROPHONE.lock().map_err(|_| unavailable())?;
    if slot
        .as_ref()
        .is_some_and(|s| s.active.load(Ordering::Acquire))
    {
        return Ok(());
    }
    *slot = None;
    *slot = Some(Lease::create(dir)?);
    Ok(())
}

pub fn disable() {
    let old = MICROPHONE.lock().ok().and_then(|mut slot| slot.take());
    drop(old);
}

pub struct Stream {
    handle: *mut c_void,
    /// 释放播放句柄之前，队列指针和虚拟设备都必须继续有效。
    _queue: Arc<Mutex<QueueState>>,
    lease: Arc<Lease>,
}

impl Stream {
    pub(super) fn open(queue: Arc<Mutex<QueueState>>) -> Result<Self, AudioError> {
        let lease = {
            let mut slot = MICROPHONE.lock().map_err(|_| unavailable())?;
            let lease = slot.as_ref().ok_or_else(unavailable)?;
            if !lease.active.load(Ordering::Acquire) {
                let directory = lease.directory.clone();
                // 保留无效租约作为已授权的标志。撤销先取走整个槽位，旧请求无法重建。
                *slot = Some(Lease::create(&directory)?);
            }
            slot.as_ref().cloned().ok_or_else(unavailable)?
        };
        Self::from_lease(lease, queue)
    }
    fn from_lease(lease: Arc<Lease>, queue: Arc<Mutex<QueueState>>) -> Result<Self, AudioError> {
        if !lease.active.load(Ordering::Acquire) {
            return Err(unavailable());
        }
        // 此句柄不跨线程，C 的写回调只在 open 和 pump 内同步执行。
        let handle = unsafe {
            rv_output_open(
                lease.socket.as_ptr(),
                lease.id.as_ptr(),
                lease.marker.as_ptr(),
                lease.proof.as_ptr(),
                Arc::as_ptr(&queue).cast(),
            )
        };
        if handle.is_null() {
            return Err(unavailable());
        }
        Ok(Self {
            handle,
            _queue: queue,
            lease,
        })
    }
    pub fn pump(&self) -> Result<(), AudioError> {
        if !self.lease.active.load(Ordering::Acquire) || unsafe { rv_output_pump(self.handle) } == 0
        {
            return Err(unavailable());
        }
        Ok(())
    }
}
impl Drop for Stream {
    fn drop(&mut self) {
        unsafe { rv_output_close(self.handle) }
    }
}

/// C 提供至多 960 个 i16 的栈缓冲，调用结束即写入指定的 Pulse 流。
#[no_mangle]
unsafe extern "C" fn rv_pulse_fill(ptr: *const c_void, pcm: *mut i16, len: usize) {
    let queue = &*ptr.cast::<Mutex<QueueState>>();
    let samples = std::slice::from_raw_parts_mut(pcm, len);
    fill_i16(samples, 1, queue);
}
