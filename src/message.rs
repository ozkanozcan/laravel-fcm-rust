//! `FcmMessage` and `FcmNotification`, the Rust counterparts of the PHP `FcmMessage` and
//! `Resources\Notification`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// The display part of a message (`Resources\Notification`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FcmNotification {
    /// The notification title.
    pub title: Option<String>,
    /// The notification body text.
    pub body: Option<String>,
    /// URL of an image to display.
    pub image: Option<String>,
}

impl FcmNotification {
    /// An empty notification.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// A notification with a title and a body.
    #[must_use]
    pub fn create(title: impl Into<String>, body: impl Into<String>) -> Self {
        Self::new().title(title).body(body)
    }

    /// Set the title.
    #[must_use]
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// Set the body.
    #[must_use]
    pub fn body(mut self, body: impl Into<String>) -> Self {
        self.body = Some(body.into());
        self
    }

    /// Set the image URL.
    #[must_use]
    pub fn image(mut self, image: impl Into<String>) -> Self {
        self.image = Some(image.into());
        self
    }

    /// Whether title, body and image are all unset or empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        [&self.title, &self.body, &self.image]
            .iter()
            .all(|field| field.as_deref().is_none_or(str::is_empty))
    }

    /// The `notification` object of the request (`toArray`). Empty fields are left out.
    #[must_use]
    pub fn payload(&self) -> Value {
        let mut object = Map::new();

        for (key, value) in [("title", &self.title), ("body", &self.body), ("image", &self.image)] {
            if let Some(value) = value.as_deref().filter(|value| !value.is_empty()) {
                object.insert(key.to_owned(), Value::String(value.to_owned()));
            }
        }

        Value::Object(object)
    }
}

/// Where an FCM message goes.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Target {
    /// A device registration token.
    Token(String),
    /// A topic name, without the `/topics/` prefix.
    Topic(String),
    /// A condition expression over topics, such as `'a' in topics && 'b' in topics`.
    Condition(String),
}

impl Target {
    /// The token, topic or condition string (`Target::value()` in the PHP SDK).
    #[must_use]
    pub fn value(&self) -> &str {
        match self {
            Self::Token(value) | Self::Topic(value) | Self::Condition(value) => value,
        }
    }

    /// `token`, `topic` or `condition`.
    #[must_use]
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Token(_) => "token",
            Self::Topic(_) => "topic",
            Self::Condition(_) => "condition",
        }
    }
}

/// One FCM message (`FcmMessage`).
///
/// The platform sections `android`, `apns`, `webpush` and `fcm_options` are free-form JSON, as in
/// the PHP package's `custom` array, so every field the HTTP v1 API knows can be used. Messages
/// are `Serialize + Deserialize`, so queued notifications carry them.
///
/// ```
/// use laravel_fcm::{FcmMessage, FcmNotification};
/// use serde_json::json;
///
/// let message = FcmMessage::create()
///     .notification(FcmNotification::create("Account Activated", "Your account has been activated."))
///     .data([("order_id", "42")])
///     .android(json!({ "notification": { "sound": "default" } }));
///
/// assert_eq!(message.payload()["data"]["order_id"], "42");
/// ```
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct FcmMessage {
    name: Option<String>,
    token: Option<String>,
    topic: Option<String>,
    condition: Option<String>,
    data: BTreeMap<String, String>,
    notification: Option<FcmNotification>,
    custom: Map<String, Value>,
    project: Option<String>,
}

impl FcmMessage {
    /// An empty message.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// An empty message (`FcmMessage::create()`).
    #[must_use]
    pub fn create() -> Self {
        Self::new()
    }

    /// Set the message name.
    #[must_use]
    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// Set the target device token.
    #[must_use]
    pub fn token(mut self, token: impl Into<String>) -> Self {
        self.token = Some(token.into());
        self
    }

    /// Set the target topic.
    #[must_use]
    pub fn topic(mut self, topic: impl Into<String>) -> Self {
        self.topic = Some(topic.into());
        self
    }

    /// Set the target condition.
    #[must_use]
    pub fn condition(mut self, condition: impl Into<String>) -> Self {
        self.condition = Some(condition.into());
        self
    }

    /// Replace the data payload. FCM data values are strings.
    #[must_use]
    pub fn data<K: Into<String>, V: Into<String>>(mut self, data: impl IntoIterator<Item = (K, V)>) -> Self {
        self.data = data
            .into_iter()
            .map(|(key, value)| (key.into(), value.into()))
            .collect();
        self
    }

    /// Add one data entry.
    #[must_use]
    pub fn data_item(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.data.insert(key.into(), value.into());
        self
    }

    /// Replace the custom top-level sections (`custom`), such as `android`, `apns`, `webpush`
    /// and `fcm_options`. They are merged into the message last and win over the typed fields.
    #[must_use]
    pub fn custom<K: Into<String>>(mut self, sections: impl IntoIterator<Item = (K, Value)>) -> Self {
        self.custom = sections.into_iter().map(|(key, value)| (key.into(), value)).collect();
        self
    }

    /// Set the `android` section.
    #[must_use]
    pub fn android(self, options: Value) -> Self {
        self.section("android", options)
    }

    /// Set the `apns` section (`ios()` in the PHP package).
    #[must_use]
    pub fn apns(self, options: Value) -> Self {
        self.section("apns", options)
    }

    /// Alias of [`apns`](Self::apns), named like the PHP `ios()` method.
    #[must_use]
    pub fn ios(self, options: Value) -> Self {
        self.apns(options)
    }

    /// Set the `webpush` section.
    #[must_use]
    pub fn webpush(self, options: Value) -> Self {
        self.section("webpush", options)
    }

    /// Set the `fcm_options` section.
    #[must_use]
    pub fn fcm_options(self, options: Value) -> Self {
        self.section("fcm_options", options)
    }

    fn section(mut self, key: &str, options: Value) -> Self {
        self.custom.insert(key.to_owned(), options);
        self
    }

    /// Set the display notification.
    #[must_use]
    pub fn notification(mut self, notification: FcmNotification) -> Self {
        self.notification = Some(notification);
        self
    }

    /// Send this message through a named project instead of the default one. The PHP package's
    /// `usingClient()` takes a client object; here the name stays serializable for queued jobs.
    #[must_use]
    pub fn using_project(mut self, project: impl Into<String>) -> Self {
        self.project = Some(project.into());
        self
    }

    /// The configured target, token first, then topic, then condition.
    #[must_use]
    pub fn target(&self) -> Option<Target> {
        let non_empty = |value: &Option<String>| value.clone().filter(|value| !value.is_empty());

        non_empty(&self.token)
            .map(Target::Token)
            .or_else(|| non_empty(&self.topic).map(Target::Topic))
            .or_else(|| non_empty(&self.condition).map(Target::Condition))
    }

    /// The message's own device token.
    #[must_use]
    pub fn get_token(&self) -> Option<&str> {
        self.token.as_deref()
    }

    /// The message's own topic.
    #[must_use]
    pub fn get_topic(&self) -> Option<&str> {
        self.topic.as_deref()
    }

    /// The message's own condition.
    #[must_use]
    pub fn get_condition(&self) -> Option<&str> {
        self.condition.as_deref()
    }

    /// The data payload.
    #[must_use]
    pub fn get_data(&self) -> &BTreeMap<String, String> {
        &self.data
    }

    /// The display notification.
    #[must_use]
    pub fn get_notification(&self) -> Option<&FcmNotification> {
        self.notification.as_ref()
    }

    /// The name of the project this message is sent through, `None` for the default one.
    #[must_use]
    pub fn get_project(&self) -> Option<&str> {
        self.project.as_deref()
    }

    /// Whether the message carries something to deliver: a notification, data or custom sections.
    #[must_use]
    pub fn has_content(&self) -> bool {
        self.notification
            .as_ref()
            .is_some_and(|notification| !notification.is_empty())
            || !self.data.is_empty()
            || self.custom.values().any(|value| !is_blank(value))
    }

    /// A copy aimed at exactly one target, clearing the other two.
    #[must_use]
    pub fn aimed_at(&self, target: &Target) -> Self {
        let mut message = self.clone();

        message.token = None;
        message.topic = None;
        message.condition = None;

        match target {
            Target::Token(value) => message.token = Some(value.clone()),
            Target::Topic(value) => message.topic = Some(value.clone()),
            Target::Condition(value) => message.condition = Some(value.clone()),
        }

        message
    }

    /// The `message` object of the request (`toArray`). Unset and empty fields are left out and
    /// the custom sections are merged last.
    #[must_use]
    pub fn payload(&self) -> Value {
        let mut object = Map::new();

        for (key, value) in [
            ("name", &self.name),
            ("token", &self.token),
            ("topic", &self.topic),
            ("condition", &self.condition),
        ] {
            if let Some(value) = value.as_deref().filter(|value| !value.is_empty()) {
                object.insert(key.to_owned(), Value::String(value.to_owned()));
            }
        }

        if !self.data.is_empty() {
            object.insert(
                "data".to_owned(),
                Value::Object(
                    self.data
                        .iter()
                        .map(|(key, value)| (key.clone(), Value::String(value.clone())))
                        .collect(),
                ),
            );
        }

        if let Some(notification) = self
            .notification
            .as_ref()
            .filter(|notification| !notification.is_empty())
        {
            object.insert("notification".to_owned(), notification.payload());
        }

        for (key, value) in &self.custom {
            if !is_blank(value) {
                object.insert(key.clone(), value.clone());
            }
        }

        Value::Object(object)
    }
}

/// What PHP's `array_filter` would drop from a custom section: null and empty values.
fn is_blank(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(text) => text.is_empty(),
        Value::Array(items) => items.is_empty(),
        Value::Object(map) => map.is_empty(),
        Value::Bool(_) | Value::Number(_) => false,
    }
}
