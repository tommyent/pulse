//! Pushover's message API, with the keys from `%USERPROFILE%\.config\pushover.env` (PUSHOVER_USER, PUSHOVER_TOKEN,
//! optional PUSHOVER_DEVICE). The keys are read when needed and never stored, logged or put in a message.

use crate::http::{HttpClient, Request};
use crate::json::Json;
use crate::providers::form_encode;
use std::path::PathBuf;

const URL: &str = "https://api.pushover.net/1/messages.json";
/// The file as Settings names it.
pub const FILE: &str = r"%USERPROFILE%\.config\pushover.env";

/// What `pushover.env` says. Development builds on other systems never read the owner's file.
pub fn read_env() -> Option<String> {
    if !cfg!(windows) {
        return None;
    }
    let file: PathBuf = std::env::home_dir()?.join(".config").join("pushover.env");
    std::fs::read_to_string(file).ok()
}

pub struct Keys {
    token: String,
    user: String,
    device: Option<String>,
}

impl Keys {
    /// KEY=value lines as a shell sources them: `export`, quotes and comments allowed. `None` without both keys.
    pub fn parse(text: &str) -> Option<Keys> {
        let (mut token, mut user, mut device) = (None, None, None);
        // Notepad can save a byte order mark in front.
        for line in text.trim_start_matches('\u{feff}').lines() {
            let line = line.trim();
            let line = line.strip_prefix("export ").unwrap_or(line);
            let Some((key, value)) = line.split_once('=').filter(|_| !line.starts_with('#')) else { continue };
            let value = value.trim();
            let unquoted =
                ['"', '\''].iter().find_map(|q| value.strip_prefix(*q)?.strip_suffix(*q)).unwrap_or(value).to_owned();
            match key.trim() {
                "PUSHOVER_TOKEN" => token = Some(unquoted),
                "PUSHOVER_USER" => user = Some(unquoted),
                "PUSHOVER_DEVICE" => device = Some(unquoted),
                _ => {}
            }
        }
        let set = |v: Option<String>| v.filter(|v| !v.is_empty());
        Some(Keys { token: set(token)?, user: set(user)?, device: set(device) })
    }

    fn request(&self, title: &str, message: &str) -> Request {
        let mut fields =
            vec![("token", self.token.as_str()), ("user", &self.user), ("title", title), ("message", message)];
        if let Some(device) = &self.device {
            fields.push(("device", device));
        }
        Request::post(URL, "application/x-www-form-urlencoded", form_encode(&fields).into_bytes())
    }
}

/// `Err` says why Pushover didn't take it, in words for Settings. `env` is `read_env()`.
pub fn push(http: &dyn HttpClient, env: Option<&str>, title: &str, message: &str) -> Result<(), String> {
    let keys = env.and_then(Keys::parse).ok_or_else(|| format!("No PUSHOVER_USER and PUSHOVER_TOKEN in {FILE}"))?;
    let reply = http.send(&keys.request(title, message)).map_err(|_| "Couldn't reach Pushover".to_owned())?;
    if reply.status == 200 {
        return Ok(());
    }
    let json = Json::parse_bytes(&reply.body).unwrap_or(Json::Null);
    let errors: Vec<&str> = json.get("errors").items().iter().filter_map(Json::as_str).collect();
    let why = if errors.is_empty() { format!("HTTP {}", reply.status) } else { errors.join("; ") };
    Err(format!("Pushover said {why}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http::fake::{FakeHttp, reply};

    const ENV: &str =
        "\u{feff}# comment\r\nPUSHOVER_USER=u123\r\nexport PUSHOVER_TOKEN=\"t 456\"\r\nPUSHOVER_DEVICE='phone'\r\n";

    #[test]
    fn the_message_goes_out_with_the_keys_form_encoded() {
        let http = FakeHttp::new(|_| reply(200, r#"{"status":1}"#));
        assert_eq!(push(&http, Some(ENV), "Battery critical: 8%", "a+b & c=d"), Ok(()));
        let seen = http.seen.lock().unwrap();
        assert_eq!((seen[0].method, seen[0].url.as_str()), ("POST", URL));
        assert_eq!(
            String::from_utf8(seen[0].body.clone().unwrap()).unwrap(),
            "token=t%20456&user=u123&title=Battery%20critical%3A%208%25&message=a%2Bb%20%26%20c%3Dd&device=phone"
        );
    }

    #[test]
    fn without_both_keys_nothing_is_sent() {
        let http = FakeHttp::new(|_| panic!("nothing to send"));
        for env in
            [None, Some(""), Some("PUSHOVER_USER=u"), Some("PUSHOVER_USER=u\nPUSHOVER_TOKEN=\n#PUSHOVER_TOKEN=t")]
        {
            assert_eq!(
                push(&http, env, "", ""),
                Err(r"No PUSHOVER_USER and PUSHOVER_TOKEN in %USERPROFILE%\.config\pushover.env".into())
            );
        }
    }

    #[test]
    fn a_failure_says_why_without_the_keys() {
        for (answer, words) in [
            (
                reply(400, r#"{"errors":["user identifier is invalid","no"]}"#),
                "Pushover said user identifier is invalid; no",
            ),
            (reply(500, "<html>"), "Pushover said HTTP 500"),
            (Err("t 456 u123".into()), "Couldn't reach Pushover"),
        ] {
            let http = FakeHttp::new(move |_| answer.clone());
            assert_eq!(push(&http, Some(ENV), "", ""), Err(words.into()));
        }
    }
}
