mod dialog;
mod ntfy;
mod render;
mod store;

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use openaction::*;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use ntfy::{ChannelConfig, ChannelStatus, Event, Notification};

const ACTION_UUID: &str = "com.bijun.opennotifier.notifications";
const LONG_PRESS: Duration = Duration::from_millis(600);
const MAX_UNREAD: usize = 100;
const MAX_HISTORY: usize = 20;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Settings {
	channels: Vec<ChannelConfig>,
	/// "dialog": press shows the messages and clears them. "clear": press only clears.
	press: String,
	/// Show title/message on the key (otherwise just a bell with a count).
	show_text: bool,
}

impl Default for Settings {
	fn default() -> Self {
		Self { channels: Vec::new(), press: "dialog".into(), show_text: true }
	}
}

struct Key {
	settings: Settings,
	generation: u64,
	tasks: Vec<JoinHandle<()>>,
	statuses: Vec<ChannelStatus>,
	pressed_at: Option<Instant>,
	last_image: String,
}

impl Drop for Key {
	fn drop(&mut self) {
		for t in &self.tasks {
			t.abort();
		}
	}
}

#[derive(Default)]
struct State {
	keys: HashMap<String, Key>,
	store: store::Store,
	generation: u64,
}

static STATE: LazyLock<Mutex<State>> = LazyLock::new(Default::default);
type EventBus = (mpsc::UnboundedSender<Event>, Mutex<Option<mpsc::UnboundedReceiver<Event>>>);
static EVENTS: LazyLock<EventBus> =
	LazyLock::new(|| {
		let (tx, rx) = mpsc::unbounded_channel();
		(tx, Mutex::new(Some(rx)))
	});
static CLIENT: LazyLock<reqwest::Client> = LazyLock::new(ntfy::client);

fn now() -> i64 {
	SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

fn lock() -> std::sync::MutexGuard<'static, State> {
	STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// (Re)start subscriptions for a key.
fn start(ctx: &str, settings: &Settings) {
	let mut st = lock();
	st.generation += 1;
	let generation = st.generation;
	let mut tasks = Vec::new();
	for (idx, ch) in settings.channels.iter().enumerate() {
		let since_key = store::since_key(ctx, &ch.key());
		let route = format!("{generation} {ctx}");
		let since = move || lock().store.since.get(&since_key).cloned();
		tasks.push(tokio::spawn(ntfy::subscribe(CLIENT.clone(), ch.clone(), idx, route, since, EVENTS.0.clone())));
	}
	let key = Key {
		settings: settings.clone(),
		generation,
		tasks,
		statuses: vec![ChannelStatus::Connecting; settings.channels.len()],
		pressed_at: None,
		last_image: String::new(),
	};
	st.keys.insert(ctx.to_string(), key);
}

/// Redraw a key if its face changed.
async fn render(ctx: &str) {
	let image = {
		let mut st = lock();
		let State { keys, store, .. } = &mut *st;
		let Some(key) = keys.get_mut(ctx) else { return };
		let unread = store.unread.get(ctx).map(Vec::as_slice).unwrap_or(&[]);
		let svg = render::svg(&render::Face {
			unread,
			statuses: &key.statuses,
			channel_count: key.settings.channels.len(),
			show_text: key.settings.show_text,
			now: now(),
		});
		if svg == key.last_image {
			return;
		}
		key.last_image = svg.clone();
		svg
	};
	if let Some(inst) = get_instance(ctx.to_string()).await {
		let _ = inst.set_image(Some(render::data_url(&image)), None).await;
	}
}

fn status_payload(ctx: &str) -> serde_json::Value {
	let st = lock();
	let Some(key) = st.keys.get(ctx) else { return json!({"type": "status", "channels": []}) };
	let unread = st.store.unread.get(ctx).map(Vec::len).unwrap_or(0);
	let channels: Vec<_> = key
		.settings
		.channels
		.iter()
		.zip(&key.statuses)
		.map(|(c, s)| json!({"label": c.label(), "status": s}))
		.collect();
	json!({"type": "status", "channels": channels, "unread": unread})
}

async fn push_status(ctx: &str) {
	if let Some(inst) = get_instance(ctx.to_string()).await {
		let _ = inst.send_to_property_inspector(status_payload(ctx)).await;
	}
}

async fn event_loop(mut rx: mpsc::UnboundedReceiver<Event>) {
	while let Some(ev) = rx.recv().await {
		let (route, idx) = match &ev {
			Event::Status { ctx, idx, .. } | Event::Message { ctx, idx, .. } => (ctx.clone(), *idx),
		};
		let Some((generation, ctx)) = route.split_once(' ') else { continue };
		let changed_status = {
			let mut st = lock();
			let State { keys, store, .. } = &mut *st;
			let Some(key) = keys.get_mut(ctx) else { continue };
			if key.generation.to_string() != generation || idx >= key.statuses.len() {
				continue; // event from a subscription that has since been replaced
			}
			match ev {
				Event::Status { status, .. } => {
					let changed = key.statuses[idx] != status;
					key.statuses[idx] = status;
					changed
				}
				Event::Message { channel_key, msg, .. } => {
					log::info!("{ctx}: message {} on {}", msg.id, msg.topic);
					store.since.insert(store::since_key(ctx, &channel_key), msg.id.clone());
					let unread = store.unread.entry(ctx.to_string()).or_default();
					if !unread.iter().any(|m| m.id == msg.id) {
						unread.insert(0, msg);
						unread.sort_by_key(|m| std::cmp::Reverse(m.time));
						unread.truncate(MAX_UNREAD);
					}
					store.save();
					true
				}
			}
		};
		render(ctx).await;
		if changed_status {
			push_status(ctx).await;
		}
	}
}

/// Move unread messages into history. Returns what was unread.
fn clear(ctx: &str) -> Vec<Notification> {
	let mut st = lock();
	let unread = st.store.unread.remove(ctx).unwrap_or_default();
	if !unread.is_empty() {
		let hist = st.store.history.entry(ctx.to_string()).or_default();
		let mut merged = unread.clone();
		merged.append(hist);
		merged.truncate(MAX_HISTORY);
		*hist = merged;
		st.store.save();
	}
	unread
}

fn open_dialog(ctx: &str, unread: Vec<Notification>) {
	let (msgs, heading, title) = if unread.is_empty() {
		let st = lock();
		let hist = st.store.history.get(ctx).cloned().unwrap_or_default();
		let statuses: Vec<String> = st
			.keys
			.get(ctx)
			.map(|k| {
				k.settings
					.channels
					.iter()
					.zip(&k.statuses)
					.map(|(c, s)| match s {
						ChannelStatus::Connected => format!("✔ {}", c.label()),
						ChannelStatus::Connecting => format!("… {} (connecting)", c.label()),
						ChannelStatus::Error(e) => format!("✖ {}: {e}", c.label()),
					})
					.collect()
			})
			.unwrap_or_default();
		let heading = if statuses.is_empty() {
			"No channels configured. Open this key's settings in OpenDeck to add one.".to_string()
		} else {
			let mut h = format!("No new notifications.\n\n{}", statuses.join("\n"));
			if !hist.is_empty() {
				h.push_str("\n\nRecent:");
			}
			h
		};
		(hist, heading, "OpenNotifier".to_string())
	} else {
		let n = unread.len();
		(unread, String::new(), format!("OpenNotifier: {n} new notification{}", if n == 1 { "" } else { "s" }))
	};
	let text = dialog::body(&msgs, now(), &heading);
	let link = msgs.first().and_then(|m| m.link()).map(str::to_string).filter(|_| !heading.starts_with("No "));
	tokio::spawn(dialog::show(title, text, link));
}

struct NotifierAction;

#[async_trait]
impl Action for NotifierAction {
	const UUID: ActionUuid = ACTION_UUID;
	type Settings = Settings;

	async fn will_appear(&self, instance: &Instance, settings: &Self::Settings) -> OpenActionResult<()> {
		start(&instance.instance_id, settings);
		render(&instance.instance_id).await;
		Ok(())
	}

	async fn will_disappear(&self, instance: &Instance, _: &Self::Settings) -> OpenActionResult<()> {
		lock().keys.remove(&instance.instance_id);
		Ok(())
	}

	async fn did_receive_settings(&self, instance: &Instance, settings: &Self::Settings) -> OpenActionResult<()> {
		let ctx = &instance.instance_id;
		let restart = {
			let mut st = lock();
			match st.keys.get_mut(ctx) {
				Some(k) if k.settings.channels == settings.channels => {
					k.settings = settings.clone();
					k.last_image.clear();
					false
				}
				_ => true,
			}
		};
		if restart {
			start(ctx, settings);
		}
		render(ctx).await;
		push_status(ctx).await;
		Ok(())
	}

	async fn key_down(&self, instance: &Instance, _: &Self::Settings) -> OpenActionResult<()> {
		if let Some(k) = lock().keys.get_mut(&instance.instance_id) {
			k.pressed_at = Some(Instant::now());
		}
		Ok(())
	}

	async fn key_up(&self, instance: &Instance, settings: &Self::Settings) -> OpenActionResult<()> {
		let ctx = &instance.instance_id;
		let held = lock()
			.keys
			.get_mut(ctx)
			.and_then(|k| k.pressed_at.take())
			.is_some_and(|t| t.elapsed() >= LONG_PRESS);
		let unread = clear(ctx);
		if held || settings.press == "clear" {
			if !unread.is_empty() {
				instance.show_ok().await?;
			}
		} else {
			open_dialog(ctx, unread);
		}
		render(ctx).await;
		push_status(ctx).await;
		Ok(())
	}

	async fn property_inspector_did_appear(&self, instance: &Instance, _: &Self::Settings) -> OpenActionResult<()> {
		push_status(&instance.instance_id).await;
		Ok(())
	}

	async fn send_to_plugin(
		&self,
		instance: &Instance,
		_: &Self::Settings,
		payload: &serde_json::Value,
	) -> OpenActionResult<()> {
		let kind = payload["type"].as_str().unwrap_or_default();
		let index = payload["index"].clone();
		let channel: Option<ChannelConfig> = serde_json::from_value(payload["channel"].clone()).ok();
		let result = match (kind, channel) {
			("check", Some(ch)) => Some(ntfy::check_access(&CLIENT, &ch).await.map(|_| "Connected OK".to_string())),
			("publish", Some(ch)) => Some(ntfy::publish_test(&CLIENT, &ch).await.map(|_| "Test message sent".to_string())),
			("clear", _) => {
				clear(&instance.instance_id);
				render(&instance.instance_id).await;
				push_status(&instance.instance_id).await;
				None
			}
			_ => None,
		};
		if let Some(r) = result {
			let (ok, detail) = match r {
				Ok(d) => (true, d),
				Err(e) => (false, e),
			};
			instance
				.send_to_property_inspector(json!({"type": "result", "index": index, "ok": ok, "detail": detail}))
				.await?;
		}
		Ok(())
	}
}

#[tokio::main]
async fn main() -> OpenActionResult<()> {
	env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
	lock().store = store::Store::load();
	if let Some(rx) = EVENTS.1.lock().unwrap().take() {
		tokio::spawn(event_loop(rx));
	}
	// Keep the "5m ago" text fresh.
	tokio::spawn(async {
		let mut tick = tokio::time::interval(Duration::from_secs(60));
		loop {
			tick.tick().await;
			let ctxs: Vec<String> = lock().keys.keys().cloned().collect();
			for ctx in ctxs {
				render(&ctx).await;
			}
		}
	});
	register_action(NotifierAction).await;
	run(std::env::args().collect()).await
}
