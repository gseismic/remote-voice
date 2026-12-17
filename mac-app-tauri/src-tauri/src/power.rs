//! 中继服务运行期间阻止系统空闲休眠（允许显示器休眠）。
//!
//! macOS 通过 IOKit 电源断言 `PreventUserIdleSystemSleep` 实现：只阻止系统因空闲
//! 进入睡眠，不申请 `PreventUserIdleDisplaySleep`，屏幕仍可自动熄灭；用户主动断开、
//! 连接终止或退出应用时释放。合盖与手动选择睡眠仍由系统决定。
//! 非 macOS 平台为空实现，保证跨平台构建与测试可运行。

/// 中继连接生命周期中需要保持系统唤醒的状态。
/// 与 controller 中判断“连接是否活跃”的状态集合一致。
pub fn status_keeps_awake(status: &str) -> bool {
    matches!(
        status,
        "connecting" | "registered" | "bridged" | "reconnecting"
    )
}

/// 空闲系统睡眠断言守卫；Drop 时自动释放。
#[derive(Debug)]
pub struct IdleSleepGuard {
    #[cfg(target_os = "macos")]
    id: u32,
}

impl IdleSleepGuard {
    /// 获取 `PreventUserIdleSystemSleep` 断言；失败返回错误信息，由调用方降级处理。
    pub fn acquire() -> Result<Self, String> {
        #[cfg(target_os = "macos")]
        {
            ffi::acquire()
        }
        #[cfg(not(target_os = "macos"))]
        {
            Ok(Self {})
        }
    }
}

#[cfg(target_os = "macos")]
impl Drop for IdleSleepGuard {
    fn drop(&mut self) {
        ffi::release(self.id);
    }
}

#[cfg(target_os = "macos")]
mod ffi {
    use super::IdleSleepGuard;
    use core_foundation::base::TCFType;
    use core_foundation::string::{CFString, CFStringRef};

    type IOReturn = i32;
    type IOPMAssertionID = u32;

    const K_IORETURN_SUCCESS: IOReturn = 0;
    /// kIOPMAssertionLevelOn
    const K_IOPM_ASSERTION_LEVEL_ON: u32 = 255;
    /// 阻止系统因空闲进入睡眠；不阻止显示器休眠。
    const ASSERTION_TYPE: &str = "PreventUserIdleSystemSleep";
    const ASSERTION_NAME: &str = "Remote Voice relay active";

    #[link(name = "IOKit", kind = "framework")]
    extern "C" {
        fn IOPMAssertionCreateWithName(
            assertion_type: CFStringRef,
            assertion_level: u32,
            assertion_name: CFStringRef,
            assertion_id: *mut IOPMAssertionID,
        ) -> IOReturn;
        fn IOPMAssertionRelease(assertion_id: IOPMAssertionID) -> IOReturn;
    }

    pub(super) fn acquire() -> Result<IdleSleepGuard, String> {
        let assertion_type = CFString::new(ASSERTION_TYPE);
        let assertion_name = CFString::new(ASSERTION_NAME);
        let mut id: IOPMAssertionID = 0;
        let result = unsafe {
            IOPMAssertionCreateWithName(
                assertion_type.as_concrete_TypeRef(),
                K_IOPM_ASSERTION_LEVEL_ON,
                assertion_name.as_concrete_TypeRef(),
                &mut id,
            )
        };
        if result == K_IORETURN_SUCCESS {
            Ok(IdleSleepGuard { id })
        } else {
            Err(format!(
                "IOPMAssertionCreateWithName 失败（IOReturn={result}）"
            ))
        }
    }

    pub(super) fn release(id: IOPMAssertionID) {
        let _ = unsafe { IOPMAssertionRelease(id) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_relay_states_keep_system_awake() {
        for status in ["connecting", "registered", "bridged", "reconnecting"] {
            assert!(status_keeps_awake(status), "{status} 应阻止空闲休眠");
        }
        for status in ["stopped", "fatal", "idle", ""] {
            assert!(!status_keeps_awake(status), "{status} 不应阻止空闲休眠");
        }
    }

    #[test]
    fn assertion_can_be_acquired_and_released() {
        // 真实调用 IOKit 断言，验证当前运行环境可以创建并在 Drop 时释放。
        let guard = IdleSleepGuard::acquire().expect("应能创建空闲睡眠断言");
        drop(guard);
    }
}
