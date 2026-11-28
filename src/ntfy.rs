//! ntfy protocol: channel config, message parsing and the streaming subscription.

use std::time::Duration;

use base64::Engine;
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc::UnboundedSender;

pub const DEFAULT_SERVER: &str = "https://ntfy.sh";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AuthKind {
	#[default]
	None,
	Basic,
	Token,
}

/// One subscribed topic, as stored in the key's settings.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChannelConfig {
	pub server: String,
	pub topic: String,
	pub auth: AuthKind,
	pub username: String,
	pub password: String,
	pub token: String,
}

impl ChannelConfig {
	/// Server base URL and topic name, accepting a full topic URL pasted into the topic field.
	pub fn endpoint(&self) -> Option<(String, String)> {
		let topic = self.topic.trim();
		let (server, topic) = if topic.starts_with("http://") || topic.starts_with("https://") {
			let t = topic.trim_end_matches('/');
			let (s, name) = t.rsplit_once('/')?;
			(s.to_string(), name.to_string())
		} else {
			let s = self.server.trim();
			(if s.is_empty() { DEFAULT_SERVER.to_string() } else { s.to_string() }, topic.to_string())
		};
		let server = if server.starts_with("http://") || server.starts_with("https://") {
			server
		} else {
			format!("https://{server}")
		};
		let server = server.trim_end_matches('/').to_string();
		let valid = !topic.is_empty()
			&& topic.len() <= 64
			&& topic.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
		valid.then_some((server, topic))
	}

	/// Short human label, e.g. `alerts` or `alerts @ ntfy.example.com`.
	pub fn label(&self) -> String {
		match self.endpoint() {
			Some((server, topic)) if server == DEFAULT_SERVER => topic,
			Some((server, topic)) => {
				let host = server.split("://").nth(1).unwrap_or(&server).to_string();
				format!("{topic} @ {host}")
			}
			None => format!("(invalid) {}", self.topic),
		}
	}

	/// Stable identity for remembering how far we have read.
	pub fn key(&self) -> String {
		match self.endpoint() {
			Some((s, t)) => format!("{s}/{t}"),
			None => self.topic.clone(),
		}
	}

	pub fn auth_header(&self) -> Option<String> {
		match self.auth {
			AuthKind::None => None,
			AuthKind::Basic if self.username.is_empty() => None,
			AuthKind::Basic => {
				let raw = format!("{}:{}", self.username, self.password);
				Some(format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(raw)))
			}
			AuthKind::Token if self.token.trim().is_empty() => None,
			AuthKind::Token => Some(format!("Bearer {}", self.token.trim())),
		}
	}

	pub fn stream_url(&self, since: Option<&str>) -> Option<String> {
		let (server, topic) = self.endpoint()?;
		Some(match since {
			Some(id) => format!("{server}/{topic}/json?since={id}"),
			None => format!("{server}/{topic}/json"),
		})
	}
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Attachment {
	pub name: String,
	pub url: String,
}

/// A received notification (subset of ntfy's JSON message format).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Notification {
	pub id: String,
	pub time: i64,
	pub event: String,
	pub topic: String,
	pub title: String,
	pub message: String,
	pub priority: u8,
	pub tags: Vec<String>,
	pub click: String,
	pub attachment: Option<Attachment>,
}

impl Notification {
	pub fn priority(&self) -> u8 {
		if self.priority == 0 { 3 } else { self.priority }
	}

	/// URL worth offering an "Open" button for.
	pub fn link(&self) -> Option<&str> {
		if !self.click.is_empty() {
			return Some(&self.click);
		}
		self.attachment.as_ref().map(|a| a.url.as_str()).filter(|u| !u.is_empty())
	}
}

/// Parse one line of the `/json` stream; only real messages are returned.
pub fn parse_line(line: &str) -> Option<Notification> {
	let n: Notification = serde_json::from_str(line.trim()).ok()?;
	(n.event == "message").then_some(n)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", content = "detail", rename_all = "lowercase")]
pub enum ChannelStatus {
	Connecting,
	Connected,
	Error(String),
}

#[allow(clippy::large_enum_variant)]
pub enum Event {
	Status { ctx: String, idx: usize, status: ChannelStatus },
	Message { ctx: String, idx: usize, channel_key: String, msg: Notification },
}

pub fn client() -> reqwest::Client {
	reqwest::Client::builder()
		.user_agent(concat!("opendeck-ntfy/", env!("CARGO_PKG_VERSION")))
		.connect_timeout(Duration::from_secs(15))
		// ntfy sends a keepalive every ~45 s, so silence this long means a dead link.
		.read_timeout(Duration::from_secs(120))
		.build()
		.expect("http client")
}

fn request(client: &reqwest::Client, ch: &ChannelConfig, method: reqwest::Method, url: &str) -> reqwest::RequestBuilder {
	let mut req = client.request(method, url);
	if let Some(h) = ch.auth_header() {
		req = req.header(reqwest::header::AUTHORIZATION, h);
	}
	req
}

fn http_error(status: reqwest::StatusCode) -> String {
	match status.as_u16() {
		401 => "login required or wrong credentials".into(),
		403 => "access denied for this user".into(),
		404 => "topic not found".into(),
		429 => "rate limited by server".into(),
		_ => format!("server answered {status}"),
	}
}

/// Keep a live subscription to one channel, reconnecting forever. `since` returns the
/// last message id seen so that a reconnect catches up on anything missed.
pub async fn subscribe(
	client: reqwest::Client,
	ch: ChannelConfig,
	idx: usize,
	ctx: String,
	since: impl Fn() -> Option<String> + Send,
	tx: UnboundedSender<Event>,
) {
	let status = |status| {
		let _ = tx.send(Event::Status { ctx: ctx.clone(), idx, status });
	};
	let key = ch.key();
	let mut backoff = 2u64;
	loop {
		let Some(url) = ch.stream_url(since().as_deref()) else {
			status(ChannelStatus::Error("invalid topic name".into()));
			return;
		};
		status(ChannelStatus::Connecting);
		match request(&client, &ch, reqwest::Method::GET, &url).send().await {
			Ok(resp) if resp.status().is_success() => {
				status(ChannelStatus::Connected);
				backoff = 2;
				let mut stream = resp.bytes_stream();
				let mut buf: Vec<u8> = Vec::new();
				let mut why = "connection closed".to_string();
				while let Some(chunk) = stream.next().await {
					match chunk {
						Ok(bytes) => {
							buf.extend_from_slice(&bytes);
							while let Some(pos) = buf.iter().position(|&b| b == b'\n') {
								let line: Vec<u8> = buf.drain(..=pos).collect();
								if let Some(msg) = parse_line(&String::from_utf8_lossy(&line)) {
									let _ = tx.send(Event::Message { ctx: ctx.clone(), idx, channel_key: key.clone(), msg });
								}
							}
						}
						Err(e) => {
							why = format!("connection lost: {e}");
							break;
						}
					}
				}
				log::info!("{}: {why}", ch.label());
				status(ChannelStatus::Error(why));
			}
			Ok(resp) => {
				let s = resp.status();
				log::warn!("{}: {s}", ch.label());
				status(ChannelStatus::Error(http_error(s)));
				if matches!(s.as_u16(), 401 | 403) {
					backoff = 60;
				}
			}
			Err(e) => {
				log::warn!("{}: {e}", ch.label());
				status(ChannelStatus::Error(format!("cannot reach server: {e}")));
			}
		}
		tokio::time::sleep(Duration::from_secs(backoff)).await;
		backoff = (backoff * 2).min(60);
	}
}

/// Check that the topic is reachable with the given credentials.
pub async fn check_access(client: &reqwest::Client, ch: &ChannelConfig) -> Result<(), String> {
	let (server, topic) = ch.endpoint().ok_or("invalid topic name")?;
	let url = format!("{server}/{topic}/json?poll=1&since=1s");
	let resp = request(client, ch, reqwest::Method::GET, &url)
		.send()
		.await
		.map_err(|e| format!("cannot reach server: {e}"))?;
	if resp.status().is_success() { Ok(()) } else { Err(http_error(resp.status())) }
}

/// Publish a test message to the topic.
pub async fn publish_test(client: &reqwest::Client, ch: &ChannelConfig) -> Result<(), String> {
	let (server, topic) = ch.endpoint().ok_or("invalid topic name")?;
	let resp = request(client, ch, reqwest::Method::POST, &format!("{server}/{topic}"))
		.header("Title", "OpenDeck test")
		.header("Tags", "bell")
		.body("Test notification from the OpenDeck ntfy plugin")
		.send()
		.await
		.map_err(|e| format!("cannot reach server: {e}"))?;
	if resp.status().is_success() { Ok(()) } else { Err(http_error(resp.status())) }
}

#[cfg(test)]
mod tests {
	use super::*;

	fn ch(server: &str, topic: &str) -> ChannelConfig {
		ChannelConfig { server: server.into(), topic: topic.into(), ..Default::default() }
	}

	#[test]
	fn endpoint_defaults_to_ntfy_sh() {
		assert_eq!(ch("", "alerts").endpoint(), Some(("https://ntfy.sh".into(), "alerts".into())));
		assert_eq!(ch("ntfy.example.com/", "a_b-1").endpoint(), Some(("https://ntfy.example.com".into(), "a_b-1".into())));
		assert_eq!(ch("http://10.0.0.2:8080", "x").endpoint(), Some(("http://10.0.0.2:8080".into(), "x".into())));
	}

	#[test]
	fn endpoint_accepts_pasted_url() {
		assert_eq!(ch("", "https://ntfy.sh/mytopic/").endpoint(), Some(("https://ntfy.sh".into(), "mytopic".into())));
		assert_eq!(ch("ignored", "https://n.example.com/sub/t1").endpoint(), Some(("https://n.example.com/sub".into(), "t1".into())));
	}

	#[test]
	fn endpoint_rejects_bad_topics() {
		assert_eq!(ch("", "").endpoint(), None);
		assert_eq!(ch("", "has space").endpoint(), None);
		assert_eq!(ch("", "a/b").endpoint(), None);
	}

	#[test]
	fn labels() {
		assert_eq!(ch("", "alerts").label(), "alerts");
		assert_eq!(ch("https://n.example.com", "alerts").label(), "alerts @ n.example.com");
	}

	#[test]
	fn auth_headers() {
		let mut c = ch("", "t");
		assert_eq!(c.auth_header(), None);
		c.auth = AuthKind::Basic;
		c.username = "phil".into();
		c.password = "mypass".into();
		assert_eq!(c.auth_header().as_deref(), Some("Basic cGhpbDpteXBhc3M="));
		c.auth = AuthKind::Token;
		c.token = " tk_abc ".into();
		assert_eq!(c.auth_header().as_deref(), Some("Bearer tk_abc"));
		c.token.clear();
		assert_eq!(c.auth_header(), None);
	}

	#[test]
	fn stream_url_with_since() {
		let c = ch("", "t");
		assert_eq!(c.stream_url(None).unwrap(), "https://ntfy.sh/t/json");
		assert_eq!(c.stream_url(Some("abc")).unwrap(), "https://ntfy.sh/t/json?since=abc");
	}

	#[test]
	fn parse_stream_lines() {
		assert_eq!(parse_line(r#"{"id":"k","time":1,"event":"keepalive","topic":"t"}"#), None);
		assert_eq!(parse_line(r#"{"id":"o","time":1,"event":"open","topic":"t"}"#), None);
		assert_eq!(parse_line("garbage"), None);
		let n = parse_line(
			r#"{"id":"sPs71M8A2T","time":1643935928,"expires":1643979128,"event":"message","topic":"mytopic","priority":5,"tags":["warning","skull"],"click":"https://homecam.mynet.lan/incident/1234","attachment":{"name":"camera.jpg","type":"image/png","size":33848,"expires":1643946728,"url":"https://ntfy.sh/file/sPs71M8A2T.png"},"title":"Unauthorized access detected","message":"Movement detected in the yard. You better go look"}"#,
		)
		.unwrap();
		assert_eq!(n.title, "Unauthorized access detected");
		assert_eq!(n.priority(), 5);
		assert_eq!(n.link(), Some("https://homecam.mynet.lan/incident/1234"));
		let plain = parse_line(r#"{"id":"a","time":2,"event":"message","topic":"t","message":"hi"}"#).unwrap();
		assert_eq!(plain.priority(), 3);
		assert_eq!(plain.link(), None);
	}
}

#[cfg(test)]
mod live {
	use super::*;

	/// Talks to the real ntfy.sh with a random topic: `cargo test live -- --ignored`
	#[tokio::test]
	#[ignore]
	async fn subscribe_receives_published_message() {
		let topic = format!("opendeck-test-{}", std::process::id() as u64 * 7919 + 12345);
		let ch = ChannelConfig { topic, ..Default::default() };
		let client = client();
		let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
		let task = tokio::spawn(subscribe(client.clone(), ch.clone(), 0, "ctx".into(), || None, tx));
		loop {
			if let Some(Event::Status { status: ChannelStatus::Connected, .. }) = rx.recv().await { break }
		}
		check_access(&client, &ch).await.unwrap();
		publish_test(&client, &ch).await.unwrap();
		let got = tokio::time::timeout(Duration::from_secs(15), async {
			loop {
				if let Some(Event::Message { msg, .. }) = rx.recv().await { return msg }
			}
		})
		.await
		.expect("message within 15s");
		assert_eq!(got.title, "OpenDeck test");
		task.abort();
	}
}
