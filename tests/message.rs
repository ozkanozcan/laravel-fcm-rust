//! The message builder: payload shape and the PHP `array_filter` semantics.

use laravel_fcm::{FcmMessage, FcmNotification, Target};
use serde_json::json;

#[test]
fn an_empty_message_has_an_empty_payload() {
    assert_eq!(FcmMessage::create().payload(), json!({}));
    assert!(!FcmMessage::create().has_content());
}

#[test]
fn empty_values_are_filtered_out_like_array_filter() {
    let message = FcmMessage::create()
        .token("")
        .name("")
        .notification(FcmNotification::new())
        .custom([
            ("android", json!({})),
            ("apns", json!(null)),
            ("webpush", json!({ "k": 1 })),
        ]);

    assert_eq!(message.payload(), json!({ "webpush": { "k": 1 } }));
}

#[test]
fn notification_fields_are_independent() {
    assert_eq!(FcmNotification::new().title("T").payload(), json!({ "title": "T" }));
    assert_eq!(
        FcmNotification::create("T", "B").image("https://x/i.png").payload(),
        json!({ "title": "T", "body": "B", "image": "https://x/i.png" })
    );
}

#[test]
fn custom_sections_are_merged_last_and_win() {
    let message = FcmMessage::create()
        .token("typed")
        .data_item("a", "b")
        .custom([("token", json!("custom")), ("android", json!({ "priority": "high" }))]);

    assert_eq!(
        message.payload(),
        json!({ "token": "custom", "data": { "a": "b" }, "android": { "priority": "high" } })
    );
}

#[test]
fn platform_setters_fill_the_custom_sections_and_ios_is_apns() {
    let message = FcmMessage::create()
        .android(json!({ "a": 1 }))
        .ios(json!({ "b": 2 }))
        .webpush(json!({ "c": 3 }))
        .fcm_options(json!({ "d": 4 }));

    assert_eq!(
        message.payload(),
        json!({ "android": { "a": 1 }, "apns": { "b": 2 }, "webpush": { "c": 3 }, "fcm_options": { "d": 4 } })
    );
}

#[test]
fn data_replaces_and_data_item_adds() {
    let message = FcmMessage::create()
        .data_item("x", "1")
        .data([("y", "2")])
        .data_item("z", "3");

    assert_eq!(message.get_data().len(), 2);
    assert_eq!(message.payload()["data"], json!({ "y": "2", "z": "3" }));
}

#[test]
fn the_target_prefers_token_then_topic_then_condition() {
    let message = FcmMessage::create().condition("c").topic("t");

    assert_eq!(message.target(), Some(Target::Topic("t".to_owned())));
    assert_eq!(message.clone().token("k").target(), Some(Target::Token("k".to_owned())));
    assert_eq!(
        FcmMessage::create().condition("c").target(),
        Some(Target::Condition("c".to_owned()))
    );
    assert_eq!(FcmMessage::create().target(), None);
}

#[test]
fn aiming_a_message_clears_the_other_targets() {
    let message = FcmMessage::create().token("a").topic("b").condition("c");
    let aimed = message.aimed_at(&Target::Topic("only".to_owned()));

    assert_eq!(aimed.payload(), json!({ "topic": "only" }));
    assert_eq!(
        message.payload(),
        json!({ "token": "a", "topic": "b", "condition": "c" })
    );
}

#[test]
fn messages_survive_a_queue_round_trip() {
    let message = FcmMessage::create()
        .notification(FcmNotification::create("T", "B"))
        .data_item("k", "v")
        .android(json!({ "priority": "high" }))
        .using_project("admin");
    let restored: FcmMessage = serde_json::from_str(&serde_json::to_string(&message).unwrap()).unwrap();

    assert_eq!(restored, message);
    assert_eq!(restored.get_project(), Some("admin"));
}
