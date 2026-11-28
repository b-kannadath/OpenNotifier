//! Small JSON state file: unread/history per key and how far each channel has been read,
//! so unread messages survive restarts and missed messages are fetched on reconnect.

use std::collections::HashMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::ntfy::Notification;

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Store {
	/// "<key context>|<server>/<topic>" -> last message id
	pub since: HashMap<String, String>,
	pub unread: HashMap<String, Vec<Notification>>,
	pub history: HashMap<String, Vec<Notification>>,
}

pub fn since_key(ctx: &str, channel_key: &str) -> String {
	format!("{ctx}|{channel_key}")
}

fn path() -> Option<PathBuf> {
	let base = std::env::var_os("XDG_DATA_HOME")
		.map(PathBuf::from)
		.or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))?;
	Some(base.join("com.bijun.opennotifier").join("state.json"))
}

impl Store {
	pub fn load() -> Self {
		path()
			.and_then(|p| std::fs::read(p).ok())
			.and_then(|b| serde_json::from_slice(&b).ok())
			.unwrap_or_default()
	}

	pub fn save(&self) {
		let Some(p) = path() else { return };
		let result = (|| -> std::io::Result<()> {
			std::fs::create_dir_all(p.parent().unwrap())?;
			let tmp = p.with_extension("json.tmp");
			std::fs::write(&tmp, serde_json::to_vec(self)?)?;
			std::fs::rename(tmp, &p)
		})();
		if let Err(e) = result {
			log::warn!("could not save state to {}: {e}", p.display());
		}
	}
}
