use super::*;

#[test]
fn missing_optional_values_use_safe_defaults() {
    let value = Preferences::decode(br#"{"version":1}"#).unwrap();
    assert!(value == Preferences::default());
    assert!(!value.message_alerts);
    assert!(value.theme == Theme::Light);
    let bytes = value.encode().unwrap();
    assert!(Preferences::decode(&bytes).unwrap() == value);
}

#[test]
fn reject_malformed_duplicate_and_privileged_keys() {
    for invalid in [
        "{}",
        "null",
        "[]",
        r#"[1,"","","","dark",null,true,null,null]"#,
        r#"{"version":1,"version":1}"#,
        r#"{"version":1,"message_alerts":1}"#,
        r#"{"version":1,"message_alerts":true,"subscribe":true}"#,
        r#"{"version":1,"interface_index":42}"#,
        r#"{"version":1,"body":"private"}"#,
        r#"{"version":1,"theme":"other"}"#,
        r#"{"version":1,"log_level":"other"}"#,
        r#"{"version":1,"font_size":11}"#,
        r#"{"version":1,"font_size":25}"#,
        r#"{"version":1,"nickname":"a\u0000b"}"#,
        r#"{"version":1,"device_alias":" space"}"#,
        r#"{"version":1,"interface_hint":"\u202e"}"#,
        r#"{"version":1,"log_directory":"relative"}"#,
        r#"{"version":1} trailing"#,
    ] {
        assert!(Preferences::decode(invalid.as_bytes()).is_err());
    }
    assert!(matches!(
        Preferences::decode(br#"{"version":2}"#),
        Err(Failure::Version)
    ));
    assert!(Preferences::decode(&[0xff]).is_err());
    let mut bytes = br#"{"version":1}"#.to_vec();
    bytes.resize(LIMIT, b' ');
    assert!(Preferences::decode(&bytes).is_ok());
    bytes.push(b' ');
    assert!(Preferences::decode(&bytes).is_err());
}

#[test]
fn unicode_limits_and_platform_paths_round_trip() {
    let mut value = Preferences {
        nickname: "字".repeat(64),
        device_alias: "测试设备".into(),
        interface_hint: "有线".repeat(64),
        theme: Theme::System,
        font_size: Some(24),
        log_level: Some(LogLevel::Warn),
        log_directory: Some(std::env::temp_dir().to_str().unwrap().to_owned()),
        message_alerts: true,
        ..Default::default()
    };
    let bytes = value.encode().unwrap();
    assert!(Preferences::decode(&bytes).unwrap() == value);
    value.nickname.push('a');
    assert_eq!(value.encode(), Err(Failure::Invalid));
    value.nickname.clear();
    let bad = std::env::temp_dir().join("../other");
    value.log_directory = Some(bad.to_str().unwrap().to_owned());
    assert_eq!(value.encode(), Err(Failure::Invalid));
}

#[test]
fn styles_apply_without_accumulating_scale_and_restore_defaults() {
    let ctx = egui::Context::default();
    let value = Preferences {
        theme: Theme::Dark,
        font_size: Some(24),
        ..Default::default()
    };
    let body = || ctx.style().text_styles[&egui::TextStyle::Body].size;
    let original = body();
    value.apply(&ctx);
    value.apply(&ctx);
    assert!((body() - 24.0).abs() < 0.001);
    assert!(ctx.style().visuals.dark_mode);
    Preferences::default().apply(&ctx);
    assert_eq!(body(), original);
    assert!(!ctx.style().visuals.dark_mode);
}

#[test]
fn future_schema_is_not_reported_as_a_damaged_v1_file() {
    for bytes in [
        r#"{"version":2,"extra":{"nested":[true]}}"#,
        r#"{"theme":{"mode":"auto"},"version":9}"#,
        r#"{"message_alerts":"enabled","version":3}"#,
    ] {
        assert!(matches!(
            Preferences::decode(bytes.as_bytes()),
            Err(Failure::Version)
        ));
    }
}

#[test]
fn version_diagnostics_never_accept_invalid_input() {
    for bytes in [
        r#"{"version":1,"extra":true}"#,
        r#"{"version":1,"theme":{}}"#,
        r#"{"version":2,"version":1}"#,
        r#"{"version":2,"version":2}"#,
        r#"{"version":"2","extra":true}"#,
        r#"{"version":2.5}"#,
        r#"{"version":2,"extra":"#,
        r#"{"version":2} trailing"#,
        r#"[2]"#,
    ] {
        assert!(matches!(
            Preferences::decode(bytes.as_bytes()),
            Err(Failure::Invalid)
        ));
    }
    let mut bad = br#"{"version":2,"extra":"x"}"#.to_vec();
    let index = bad.iter().rposition(|b| *b == b'x').unwrap();
    bad[index] = 0xff;
    assert!(matches!(Preferences::decode(&bad), Err(Failure::Invalid)));
    let mut large = br#"{"version":2}"#.to_vec();
    large.resize(LIMIT + 1, b' ');
    assert!(matches!(Preferences::decode(&large), Err(Failure::Invalid)));
}
