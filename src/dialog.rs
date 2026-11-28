//! Desktop dialog showing notifications (kdialog, then zenity, then notify-send).

use tokio::process::Command;

use crate::ntfy::Notification;
use crate::render::ago;

pub const MAX_IN_DIALOG: usize = 10;

/// Plain-text body for the dialog, newest first.
pub fn body(msgs: &[Notification], now: i64, heading: &str) -> String {
	let mut out = String::new();
	if !heading.is_empty() {
		out.push_str(heading);
		out.push_str("\n\n");
	}
	for (i, m) in msgs.iter().take(MAX_IN_DIALOG).enumerate() {
		if i > 0 {
			out.push_str("\n──────────\n\n");
		}
		let prio = match m.priority() {
			5 => " · URGENT",
			4 => " · high",
			_ => "",
		};
		out.push_str(&format!("[{}] {}{}\n", m.topic, ago(now, m.time), prio));
		if !m.title.is_empty() {
			out.push_str(&m.title);
			out.push('\n');
		}
		out.push_str(m.message.trim());
		out.push('\n');
		if !m.tags.is_empty() {
			out.push_str(&format!("tags: {}\n", m.tags.join(", ")));
		}
		if let Some(link) = m.link() {
			out.push_str(link);
			out.push('\n');
		}
	}
	if msgs.len() > MAX_IN_DIALOG {
		out.push_str(&format!("\n…and {} older\n", msgs.len() - MAX_IN_DIALOG));
	}
	out
}

async fn has(cmd: &str) -> bool {
	Command::new("sh")
		.args(["-c", &format!("command -v {cmd}")])
		.output()
		.await
		.map(|o| o.status.success())
		.unwrap_or(false)
}

/// No alert sound. The message box otherwise plays one through libcanberra, and when the
/// audio stream can't start, canberra blocks for 30 s ("IO error"), keeping the
/// window on screen long after Close/OK. An unknown driver makes canberra fail at once.
fn silent(c: &mut Command) {
	c.env("CANBERRA_DRIVER", "none");
}

/// Show the dialog (non-blocking for the caller: run inside a spawned task).
/// If the newest message carries a link, the dialog offers to open it.
pub async fn show(title: String, text: String, link: Option<String>) {
	let ok = if has("kdialog").await {
		let mut c = Command::new("kdialog");
		silent(&mut c);
		c.args(["--title", &title]);
		match &link {
			Some(_) => c.args(["--yes-label", "Open link", "--no-label", "Close", "--yesno", &text]),
			None => c.args(["--msgbox", &text]),
		};
		c.status().await
	} else if has("zenity").await {
		let mut c = Command::new("zenity");
		silent(&mut c);
		c.args(["--no-markup", "--width=480", "--title", &title, "--text", &text]);
		match &link {
			Some(_) => c.args(["--question", "--ok-label=Open link", "--cancel-label=Close"]),
			None => c.arg("--info"),
		};
		c.status().await
	} else {
		let r = Command::new("notify-send").args(["-a", "OpenNotifier", &title, &text]).status().await;
		if let Err(e) = &r {
			log::error!("no kdialog, zenity or notify-send available: {e}");
		}
		return;
	};
	match ok {
		Ok(status) if status.success() => {
			if let Some(url) = link {
				let _ = Command::new("xdg-open").arg(url).status().await;
			}
		}
		Ok(_) => {}
		Err(e) => log::error!("dialog failed: {e}"),
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn body_lists_newest_first_with_links() {
		let a = Notification {
			topic: "home".into(),
			time: 0,
			title: "Door".into(),
			message: "Front door opened".into(),
			priority: 5,
			click: "https://cam".into(),
			..Default::default()
		};
		let b = Notification { topic: "ci".into(), time: 0, message: "build ok".into(), ..Default::default() };
		let t = body(&[a, b], 120, "");
		assert!(t.starts_with("[home] 2m ago · URGENT\nDoor\nFront door opened\nhttps://cam\n"), "{t}");
		assert!(t.contains("[ci] 2m ago\nbuild ok\n"));
	}

	#[test]
	fn body_caps_count() {
		let msgs: Vec<_> = (0..13).map(|i| Notification { message: i.to_string(), ..Default::default() }).collect();
		assert!(body(&msgs, 0, "").ends_with("…and 3 older\n"));
	}
}
