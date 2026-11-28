//! Key face, drawn as a 144x144 SVG data URL.

use base64::Engine;

use crate::ntfy::{ChannelStatus, Notification};

pub struct Face<'a> {
	pub unread: &'a [Notification],
	pub statuses: &'a [ChannelStatus],
	pub channel_count: usize,
	pub show_text: bool,
	pub now: i64,
}

pub fn escape(s: &str) -> String {
	let mut out = String::with_capacity(s.len());
	for c in s.chars() {
		match c {
			'&' => out.push_str("&amp;"),
			'<' => out.push_str("&lt;"),
			'>' => out.push_str("&gt;"),
			'"' => out.push_str("&quot;"),
			'\'' => out.push_str("&apos;"),
			c if c.is_control() => out.push(' '),
			c => out.push(c),
		}
	}
	out
}

/// Greedy word wrap into at most `max_lines` lines of `width` chars; ellipsis if cut.
pub fn wrap(text: &str, width: usize, max_lines: usize) -> Vec<String> {
	let mut lines: Vec<String> = Vec::new();
	let mut cur = String::new();
	let mut truncated = false;
	'words: for word in text.split_whitespace() {
		let mut word: Vec<char> = word.chars().collect();
		loop {
			let cur_len = cur.chars().count();
			let need = if cur.is_empty() { word.len() } else { cur_len + 1 + word.len() };
			if need <= width {
				if !cur.is_empty() {
					cur.push(' ');
				}
				cur.extend(word.iter());
				continue 'words;
			}
			if !cur.is_empty() {
				lines.push(std::mem::take(&mut cur));
			} else {
				// Word longer than a whole line: hard-break it.
				let rest = word.split_off(width);
				lines.push(word.iter().collect());
				word = rest;
			}
			if lines.len() == max_lines {
				truncated = true;
				break 'words;
			}
		}
	}
	if !cur.is_empty() {
		if lines.len() < max_lines {
			lines.push(cur);
		} else {
			truncated = true;
		}
	}
	if truncated && let Some(last) = lines.last_mut() {
		let mut chars: Vec<char> = last.chars().collect();
		chars.truncate(width.saturating_sub(1));
		*last = chars.into_iter().collect::<String>().trim_end().to_string() + "…";
	}
	lines
}

pub fn ago(now: i64, then: i64) -> String {
	let d = (now - then).max(0);
	match d {
		0..60 => "now".into(),
		60..3600 => format!("{}m ago", d / 60),
		3600..86400 => format!("{}h ago", d / 3600),
		_ => format!("{}d ago", d / 86400),
	}
}

fn priority_color(p: u8) -> &'static str {
	match p {
		5 => "#e5484d",
		4 => "#f5a623",
		1 | 2 => "#6b7a90",
		_ => "#3fb68b",
	}
}

fn status_color(statuses: &[ChannelStatus]) -> Option<&'static str> {
	if statuses.iter().any(|s| matches!(s, ChannelStatus::Error(_))) {
		Some("#e5484d")
	} else if statuses.iter().any(|s| matches!(s, ChannelStatus::Connecting)) {
		Some("#f5a623")
	} else {
		None
	}
}

const BELL: &str = r#"<path d="M72 30c-15 0-26 11-26 27v17l-8 13v4h68v-4l-8-13V57c0-16-11-27-26-27z" fill="none" stroke="COLOR" stroke-width="6" stroke-linejoin="round"/><path d="M62 98a10 10 0 0 0 20 0" fill="none" stroke="COLOR" stroke-width="6" stroke-linecap="round"/>"#;

pub fn svg(face: &Face) -> String {
	let mut s = String::from(
		r##"<svg xmlns="http://www.w3.org/2000/svg" width="144" height="144" viewBox="0 0 144 144"><rect width="144" height="144" fill="#14171c"/>"##,
	);
	let font = r#"font-family="Noto Sans, DejaVu Sans, sans-serif""#;
	match face.unread.first() {
		None => {
			let color = if face.channel_count == 0 { "#4a5260" } else { "#8b95a5" };
			s.push_str(&BELL.replace("COLOR", color));
			let caption = if face.channel_count == 0 { "set up" } else { "no new" };
			s.push_str(&format!(
				r##"<text x="72" y="130" {font} font-size="18" fill="#8b95a5" text-anchor="middle">{caption}</text>"##
			));
		}
		Some(latest) => {
			let n = face.unread.len();
			let top = face.unread.iter().map(|m| m.priority()).max().unwrap_or(3);
			s.push_str(&format!(r##"<rect width="144" height="8" fill="{}"/>"##, priority_color(top)));
			if face.show_text {
				let head = if latest.title.is_empty() { &latest.topic } else { &latest.title };
				let head = wrap(head, 12, 1).pop().unwrap_or_default();
				s.push_str(&format!(
					r##"<text x="8" y="34" {font} font-size="19" font-weight="700" fill="#ffffff">{}</text>"##,
					escape(&head)
				));
				for (i, line) in wrap(&latest.message, 14, 3).iter().enumerate() {
					s.push_str(&format!(
						r##"<text x="8" y="{}" {font} font-size="17" fill="#d0d6e0">{}</text>"##,
						60 + i as i32 * 22,
						escape(line)
					));
				}
				s.push_str(&format!(
					r##"<text x="8" y="134" {font} font-size="15" fill="#8b95a5">{}</text>"##,
					ago(face.now, latest.time)
				));
				let badge = if n > 99 { "99+".to_string() } else { n.to_string() };
				s.push_str(&format!(
					r##"<circle cx="120" cy="128" r="15" fill="#e5484d"/><text x="120" y="134" {font} font-size="16" font-weight="700" fill="#fff" text-anchor="middle">{badge}</text>"##
				));
			} else {
				s.push_str(&BELL.replace("COLOR", "#ffffff"));
				s.push_str(&format!(
					r##"<circle cx="106" cy="40" r="22" fill="#e5484d"/><text x="106" y="48" {font} font-size="22" font-weight="700" fill="#fff" text-anchor="middle">{}</text>"##,
					if n > 99 { "99+".to_string() } else { n.to_string() }
				));
			}
		}
	}
	if let Some(c) = status_color(face.statuses) {
		s.push_str(&format!(r##"<circle cx="134" cy="18" r="6" fill="{c}"/>"##));
	}
	s.push_str("</svg>");
	s
}

pub fn data_url(svg: &str) -> String {
	format!("data:image/svg+xml;base64,{}", base64::engine::general_purpose::STANDARD.encode(svg))
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn wrap_basic() {
		assert_eq!(wrap("hello world foo", 11, 3), vec!["hello world", "foo"]);
		assert_eq!(wrap("", 10, 3), Vec::<String>::new());
	}

	#[test]
	fn wrap_truncates_with_ellipsis() {
		let w = wrap("one two three four five six seven", 9, 2);
		assert_eq!(w.len(), 2);
		assert!(w[1].ends_with('…'), "{w:?}");
		assert!(w.iter().all(|l| l.chars().count() <= 9));
	}

	#[test]
	fn wrap_hard_breaks_long_words() {
		assert_eq!(wrap("abcdefghij", 4, 5), vec!["abcd", "efgh", "ij"]);
	}

	#[test]
	fn escape_xml() {
		assert_eq!(escape("<a & 'b'>\n"), "&lt;a &amp; &apos;b&apos;&gt; ");
	}

	#[test]
	fn ago_formats() {
		assert_eq!(ago(100, 90), "now");
		assert_eq!(ago(1000, 400), "10m ago");
		assert_eq!(ago(10_000, 0), "2h ago");
		assert_eq!(ago(200_000, 0), "2d ago");
	}

	#[test]
	fn svg_is_wellformed_ish() {
		let msg = Notification { title: "Door <open>".into(), message: "x & y".into(), priority: 5, ..Default::default() };
		let unread = [msg];
		let out = svg(&Face { unread: &unread, statuses: &[ChannelStatus::Connected], channel_count: 1, show_text: true, now: 0 });
		assert!(out.contains("Door &lt;open&gt;"));
		assert!(out.contains("#e5484d"));
		assert!(!out.contains("<open>"));
		let empty = svg(&Face { unread: &[], statuses: &[ChannelStatus::Error("x".into())], channel_count: 1, show_text: true, now: 0 });
		assert!(empty.contains("no new"));
	}
}

#[cfg(test)]
mod preview {
	use super::*;

	/// Writes sample key faces: `RENDER_PREVIEW_DIR=dir cargo test render_preview -- --ignored`
	#[test]
	#[ignore]
	fn render_preview() {
		let dir = std::env::var("RENDER_PREVIEW_DIR").expect("RENDER_PREVIEW_DIR");
		let m = |title: &str, msg: &str, p| Notification { topic: "home".into(), title: title.into(), message: msg.into(), priority: p, time: 0, ..Default::default() };
		let one = [m("Backup finished", "Nightly backup of /home completed in 4m 12s", 3)];
		let urgent = [m("Front door", "Motion detected at the front door camera, check now", 5), m("", "x", 3), m("", "y", 3)];
		let notitle = [m("", "Disk usage on server is above 90 percent", 4)];
		let ok = [ChannelStatus::Connected];
		let faces = [
			("empty", svg(&Face { unread: &[], statuses: &ok, channel_count: 1, show_text: true, now: 0 })),
			("setup", svg(&Face { unread: &[], statuses: &[], channel_count: 0, show_text: true, now: 0 })),
			("error", svg(&Face { unread: &[], statuses: &[ChannelStatus::Error("401".into())], channel_count: 1, show_text: true, now: 0 })),
			("one", svg(&Face { unread: &one, statuses: &ok, channel_count: 1, show_text: true, now: 300 })),
			("urgent", svg(&Face { unread: &urgent, statuses: &ok, channel_count: 1, show_text: true, now: 30 })),
			("notitle", svg(&Face { unread: &notitle, statuses: &ok, channel_count: 1, show_text: true, now: 7200 })),
			("bell", svg(&Face { unread: &urgent, statuses: &ok, channel_count: 1, show_text: false, now: 0 })),
		];
		for (name, s) in faces {
			std::fs::write(format!("{dir}/{name}.svg"), s).unwrap();
		}
	}
}
