//! 用独立目录重放 0.4.1 的设置和控制器事件，不创建身份或发送系统按键。
use super::*;
use serde_json::json;
use tempfile::tempdir;

// 合成的旧配置刻意保留与本次连接无关的偏好，检测设置保存时的误覆盖。
const MAC_CONFIG: &str = r#"{
    "server": "https://voice-lz.github.ren",
    "name": "书房",
    "audio_device": "BlackHole 2ch",
    "auto_reconnect": false,
    "remote_allowed": false,
    "dictation_enabled": false,
    "dictation_mode": "double",
    "perm_in_keychain": true,
    "fingerprints": {"relay.example:9432": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}
}"#;

#[test]
fn mac_snapshot_and_consent_survive_restart_and_settings_changes() {
    // 验证旧页面依赖的字段与类型。允许后续增加字段，系统权限值由运行环境决定。
    let dir = tempdir().unwrap();
    let file = dir.path().join("config.json");
    std::fs::write(&file, MAC_CONFIG).unwrap();
    let restart = || {
        Arc::new(AppController::from_config(
            dir.path().into(),
            config::load_from(&file).unwrap(),
            Some("test-only-password".into()),
        ))
    };
    let ctl = restart();
    let state = ctl.snapshot().unwrap();
    assert!(!state.should_connect_on_startup());
    let actual = serde_json::to_value(&state).unwrap();
    let expected = json!({
        "status": "stopped", "detail": "", "fatal_code": "",
        "server": "https://voice-lz.github.ren", "personal": true, "remote_allowed": false,
        "name": "书房", "audio_device": "BlackHole 2ch", "password_set": true,
        "auto_reconnect": false, "peer_name": "", "talking": false, "fn_held": false,
        "dictation_enabled": false, "dictation_mode": "double",
        "audio_frames": 0, "audio_bytes": 0, "dropped_audio_frames": 0,
        "audio_error": "", "events": []
    });
    for (field, value) in expected.as_object().unwrap() {
        assert_eq!(&actual[field], value, "{field}");
    }
    assert!(actual["fn_accessibility_granted"].is_boolean());
    assert!(!actual.to_string().contains("test-only-password"));
    assert!(!actual
        .to_string()
        .contains(&secrets::hash_of("test-only-password")));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), MAC_CONFIG);

    let save = |server: &str| {
        ctl.save_settings(
            server.into(),
            state.name.clone(),
            "BlackHole".into(),
            false,
            "double".into(),
            false,
            None,
        )
        .unwrap()
    };
    save(&state.server);
    let mut expected_config: serde_json::Value = serde_json::from_str(MAC_CONFIG).unwrap();
    expected_config["audio_device"] = json!("BlackHole");
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    for (field, value) in expected_config.as_object().unwrap() {
        assert_eq!(&saved[field], value, "{field}");
    }
    assert!(!restart().snapshot().unwrap().should_connect_on_startup());
    ctl.persist_permission(true).unwrap();
    assert!(restart().snapshot().unwrap().should_connect_on_startup());
    ctl.disconnect().unwrap();
    let closed = restart();
    assert!(!closed.snapshot().unwrap().should_connect_on_startup());
    assert_eq!(closed.get_pairing_payload().unwrap_err().code, "disabled");

    // 个人授权不能带到另一模式。共享目录沿用原本的启动行为。
    ctl.persist_permission(true).unwrap();
    let shared = save("relay.example:9432");
    assert!(!shared.personal && !shared.remote_allowed);
    assert!(restart().snapshot().unwrap().should_connect_on_startup());
    save(&state.server);
    assert!(!restart().snapshot().unwrap().should_connect_on_startup());
}

#[test]
fn failed_settings_write_keeps_controller_and_snapshot_consistent() {
    // 让目标路径是目录，可靠触发原子替换失败，不依赖当前用户权限。
    let dir = tempdir().unwrap();
    std::fs::create_dir(dir.path().join("config.json")).unwrap();
    let mut cfg: AppConfig = serde_json::from_str(MAC_CONFIG).unwrap();
    cfg.remote_allowed = true;
    let ctl = Arc::new(AppController::from_config(
        dir.path().into(),
        cfg.clone(),
        None,
    ));
    let before = ctl.snapshot().unwrap();
    let error = ctl
        .save_settings(
            "relay.example".into(),
            "更名".into(),
            "测试设备".into(),
            true,
            "hold".into(),
            true,
            None,
        )
        .unwrap_err();
    assert_eq!(error.code, "config-write");
    assert_eq!(ctl.snapshot().unwrap(), before);
    assert_eq!(
        serde_json::to_value(&*ctl.config.lock().unwrap()).unwrap(),
        serde_json::to_value(cfg).unwrap()
    );
}

#[test]
fn bridge_talk_and_audio_have_independent_state() {
    // 输出缺失时依然能建桥。重复 TALK、恢复、离桥和断线不能混淆手机与按键状态。
    let dir = tempdir().unwrap();
    let cfg = serde_json::from_str(MAC_CONFIG).unwrap();
    let ctl = AppController::from_config(dir.path().into(), cfg, None);
    let snapshot = || ctl.snapshot().unwrap();
    ctl.handle_relay_event(RelayEvent::Registered);
    ctl.handle_relay_event(RelayEvent::AudioError {
        message: "无虚拟声卡".into(),
    });
    ctl.handle_relay_event(RelayEvent::PeerOnline);
    for _ in 0..2 {
        ctl.handle_relay_event(RelayEvent::PeerTalking { on: true });
    }
    let state = snapshot();
    assert_eq!(state.status, "bridged");
    assert_eq!(state.audio_error, "无虚拟声卡");
    assert!(state.talking && !state.fn_held);
    ctl.handle_relay_event(RelayEvent::AudioReady);
    assert!(snapshot().audio_error.is_empty());
    assert!(snapshot().talking);
    ctl.handle_relay_event(RelayEvent::PeerOffline);
    assert_eq!(snapshot().status, "registered");
    assert!(!snapshot().talking);
    ctl.handle_relay_event(RelayEvent::PeerOnline);
    ctl.handle_relay_event(RelayEvent::PeerTalking { on: true });
    ctl.handle_relay_event(RelayEvent::Reconnecting {
        detail: "断线".into(),
    });
    assert!(!snapshot().talking);
    ctl.handle_relay_event(RelayEvent::Stopped);
    assert_eq!(snapshot().status, "stopped");
    assert!(ctl.idle_sleep_guard.lock().unwrap().is_none());
}

#[test]
fn snapshot_versions_only_change_with_state_and_capabilities_are_real() {
    // 初始拉取、重复通知和命令返回可并发，版本只随真实更新推进。
    let dir = tempdir().unwrap();
    let config = AppConfig {
        dictation_enabled: true,
        ..AppConfig::default()
    };
    let ctl = AppController::from_config(dir.path().into(), config, None);
    let first = ctl.snapshot().unwrap();
    ctl.update_state(|_| {});
    assert_eq!(ctl.snapshot().unwrap(), first);
    ctl.handle_relay_event(RelayEvent::PeerOnline);
    let next = ctl.snapshot().unwrap();
    assert!(next.revision > first.revision);
    ctl.handle_relay_event(RelayEvent::PeerOnline);
    assert_eq!(ctl.snapshot().unwrap(), next);
    #[cfg(target_os = "macos")]
    {
        assert_eq!(next.capabilities.dictation_modes, ["hold", "double"]);
        assert!(require_fn().is_ok());
    }
    #[cfg(not(target_os = "macos"))]
    {
        assert_eq!(require_fn().unwrap_err().code, "unsupported");
        assert!(matches!(
            next.capabilities.keep_awake,
            "active" | "unavailable"
        ));
        #[cfg(target_os = "linux")]
        assert_eq!(next.capabilities.tray, "unsupported");
        assert!(next.capabilities.dictation_modes.is_empty());
        ctl.handle_relay_event(RelayEvent::PeerTalking { on: true });
        let on = ctl.snapshot().unwrap();
        assert!(on.talking && !on.fn_held && on.dictation_enabled);
        assert_eq!(on.events, first.events);
    }
}
