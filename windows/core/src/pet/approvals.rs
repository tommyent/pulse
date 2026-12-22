//! What Codex asks Pulse to allow: which requests can be shown, what each answer grants, and what is remembered.
//! Ported from `PetApprovals.swift`. A request Pulse can't show in full is never granted.

use super::{paths, sha256, wire};
use crate::json::{Json, obj};
use std::collections::{BTreeSet, HashMap, VecDeque};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Deny,
    Allow,
    Always,
    /// Decides nothing. For a tool's consent request `Deny` is a decision the server remembers.
    Dismiss,
    /// Codex remembers it for this conversation.
    Session,
}

/// A multiple-choice question from Codex (`item/tool/requestUserInput`).
#[derive(Clone, Debug, PartialEq)]
pub struct Question {
    pub id: String,
    pub header: String,
    pub text: String,
    /// Each choice's label and its description, which may be empty.
    pub options: Vec<(String, String)>,
}

#[derive(Clone, Debug)]
pub struct Approval {
    /// The server's own request ID, a number or a string, sent back exactly.
    pub id: Json,
    /// Pulse's number for this request: an answer names it, so a late one can't reach a request that reused the ID.
    pub serial: u64,
    pub thread: String,
    pub title: String,
    pub detail: String,
    allowed: Json,
    denied: Json,
    /// Stop, New conversation, Esc on a consent request.
    cancelled: Json,
    task_scope: bool,
    /// A tool's yes/no consent request, such as site access.
    pub consent: bool,
    remember_key: Option<String>,
    pub questions: Vec<Question>,
    /// The helper that is asking: it can use remembered approvals, never create one.
    pub helper: Option<String>,
    /// A consent request Codex can remember for this conversation (`_meta.persist`).
    offers_session: bool,
}

/// What the approvals want done. The caller sends the replies and saves what's remembered.
#[derive(Clone, Debug, PartialEq)]
pub enum Out {
    Reply {
        id: Json,
        result: Json,
    },
    Refuse {
        id: Json,
        message: String,
    },
    /// A line for the chat.
    Note(String),
    /// `remembered()` changed.
    Save,
}

const REFUSAL: &str = "Pulse cannot review this request; no permission was granted.";

/// A flag that must be plainly off: anything but absent, null or false counts as on.
fn flagged(value: &Json) -> bool {
    !matches!(value, Json::Null | Json::Bool(false))
}

fn first_str(values: [&Json; 2]) -> Option<&str> {
    values.into_iter().find(|v| !v.is_null()).and_then(Json::as_str)
}

fn source(p: &Json) -> &str {
    first_str([p.get("_meta").get("connector_name"), p.get("serverName")]).unwrap_or("A Codex tool")
}

impl Approval {
    /// `None` when Pulse can't show all of what the request asks for. `item` is what Codex said earlier about the item
    /// the request belongs to.
    pub fn new(id: Json, method: &str, p: &Json, item: &Json) -> Option<Approval> {
        let mut a = Approval {
            id,
            serial: 0,
            thread: p.get("threadId").as_str()?.to_owned(), // consent may arrive outside a turn
            title: String::new(),
            detail: String::new(),
            allowed: obj([("decision", "accept".into())]),
            denied: obj([("decision", "decline".into())]),
            cancelled: obj([("decision", "cancel".into())]),
            task_scope: false,
            consent: false,
            remember_key: None,
            questions: Vec::new(),
            helper: None,
            offers_session: false,
        };
        let mut details: Vec<String> = Vec::new();
        // Identity and display-only fields don't broaden the operation being remembered.
        let display_only =
            ["threadId", "turnId", "itemId", "startedAtMs", "approvalId", "reason", "availableDecisions"];
        let mut rule =
            Json::Object(p.members()?.iter().filter(|(k, _)| !display_only.contains(&k.as_str())).cloned().collect());
        rule.set("method", method.into());
        let cwd = p.get("cwd").as_str().or(item.get("cwd").as_str());
        let steady_cwd = cwd.and_then(paths::steady);
        rule.set("cwd", steady_cwd.clone().into());
        // Codex may send `command: null` or "" with the command on the item.
        let command = [p, item].into_iter().filter_map(|j| j.get("command").as_str()).find(|c| !c.is_empty());
        if let Some(reason) = p.get("reason").as_str() {
            details.push(reason.to_owned());
        }
        if let Some(cwd) = cwd {
            details.push(format!("Working folder: {cwd}"));
        }
        // Whether every path in what's asked can mean only one place.
        let mut certain = cwd.is_none() || steady_cwd.is_some();
        let mut settle = |rule: &mut Json, field: &str| {
            match paths::steady_all(rule.get(field), steady_cwd.is_some(), field) {
                Some(value) if !value.is_null() => rule.set(field, value),
                Some(_) => {}
                None => certain = false,
            }
        };
        match method {
            "item/commandExecution/requestApproval" => {
                if let Json::Array(options) = p.get("availableDecisions")
                    && !options.iter().any(|o| o.as_str() == Some("accept"))
                {
                    return None;
                }
                let network = p.get("networkApprovalContext");
                if network.members().is_some() {
                    a.title = "Allow network access?".into();
                    details.push(format!("Network destination:\n{}", network.to_pretty()));
                    if let Some(command) = command {
                        details.push(format!("For this command:\n{command}"));
                    }
                } else {
                    details.push(command?.to_owned());
                    let input = p.get("kind").as_str() == Some("writeStdin");
                    a.title = if input { "Allow terminal input?" } else { "Allow this command?" }.into();
                }
                if let Some(command) = command {
                    rule.set("command", command.into());
                }
                let access = p.get("additionalPermissions");
                if access.members().is_some() {
                    details.push(format!("Requested access:\n{}", access.to_pretty()));
                }
                settle(&mut rule, "additionalPermissions");
                for (field, label) in [
                    ("commandActions", "Command actions"),
                    ("proposedExecpolicyAmendment", "Proposed execution policy change"),
                    ("proposedNetworkPolicyAmendments", "Proposed network policy changes"),
                ] {
                    if !p.get(field).is_null() {
                        details.push(format!("{label}:\n{}", p.get(field).to_pretty()));
                    }
                }
                details.push("Allow once approves this request. Always allow remembers this exact command or network destination, working folder, requested access, actions and proposed policy changes.".into());
            }
            "item/fileChange/requestApproval" => {
                let changes = item.get("changes").items();
                if changes.is_empty() || changes.iter().any(|c| c.members().is_none()) {
                    return None;
                }
                a.title = "Allow these file changes?".into();
                // Paths, kinds of change, moves and complete diffs.
                details.push(item.get("changes").to_pretty());
                let without_diffs = changes.iter().map(|c| {
                    Json::Object(c.members().unwrap_or_default().iter().filter(|(k, _)| k != "diff").cloned().collect())
                });
                rule.set("changes", Json::Array(without_diffs.collect()));
                settle(&mut rule, "changes");
                settle(&mut rule, "grantRoot");
                details.push("Allow once approves these changes. Always allow remembers these exact paths and operation types, including future edits with different content.".into());
            }
            "item/permissions/requestApproval" => {
                let access = p.get("permissions").members().filter(|m| !m.is_empty())?;
                a.title = "Allow access for this task?".into();
                details.push(format!("Requested access:\n{}", p.get("permissions").to_pretty()));
                details.push("Allow for this task expires when the current Codex turn ends. Always allow also approves future requests for this same access, including the listed folders.".into());
                let granted = access.iter().filter(|(_, v)| !v.is_null()).cloned().collect();
                a.allowed = obj([("permissions", Json::Object(granted)), ("scope", "turn".into())]);
                a.denied = obj([("permissions", Json::Object(vec![])), ("scope", "turn".into())]);
                a.cancelled = a.denied.clone(); // there is no separate cancel reply
                a.task_scope = true;
                settle(&mut rule, "permissions");
            }
            "mcpServer/elicitation/request" => {
                // Only plain yes/no consent. Forms, links, sign-ins, verification codes, device checks and auto-review
                // prechecks need the Codex app, so they are cancelled, never answered here. The schema must be well
                // formed and ask for nothing: accepting sends no content.
                let meta = p.get("_meta");
                let schema = p.get("requestedSchema");
                let asks_nothing = schema.get("type").as_str() == Some("object")
                    && schema.get("properties").members().is_some_and(<[_]>::is_empty)
                    && match schema.get("required") {
                        Json::Null => true,
                        Json::Array(required) => required.is_empty(),
                        _ => false,
                    };
                let message = p.get("message").as_str().filter(|m| !m.is_empty())?;
                if !matches!(p.get("mode").as_str(), Some("form" | "openai/form" | "openaiForm"))
                    || !asks_nothing
                    || meta.get("codex_approval_kind").as_str() != Some("mcp_tool_call")
                    || flagged(meta.get("codex_requires_user_input"))
                    || flagged(meta.get("codex_strict_auto_review"))
                {
                    return None;
                }
                a.title = message.to_owned();
                let tool = first_str([meta.get("tool_title"), meta.get("tool_name")]).unwrap_or("tool request");
                details.push(format!("{}: {tool}", source(p)));
                if !meta.get("tool_params").is_null() {
                    details.push(format!("Request:\n{}", meta.get("tool_params").to_pretty()));
                }
                if meta.get("tool_name").as_str() == Some("access_browser_origin") {
                    details.push("Allow or Deny applies to this site for the rest of this conversation. Not now decides nothing.".into());
                }
                a.allowed = obj([("action", "accept".into())]);
                a.denied = obj([("action", "decline".into())]);
                a.cancelled = obj([("action", "cancel".into())]);
                a.consent = true;
                a.offers_session = match meta.get("persist") {
                    Json::String(s) => s == "session",
                    Json::Array(all) => {
                        all.iter().all(|v| v.as_str().is_some()) && all.iter().any(|v| v.as_str() == Some("session"))
                    }
                    _ => false,
                };
            }
            "item/tool/requestUserInput" => {
                // Multiple choice only, all questions or none: a partial answer would silently drop some.
                let asked = p.get("questions").items();
                a.questions = asked.iter().map(question).collect::<Option<_>>()?;
                let distinct: BTreeSet<&str> = a.questions.iter().map(|q| q.id.as_str()).collect();
                if a.questions.is_empty() || distinct.len() != a.questions.len() {
                    return None;
                }
                a.title = "Codex has a question".into();
                details.extend(a.questions.iter().map(|q| q.text.clone()));
                a.denied = obj([("answers", Json::Object(vec![]))]);
                a.cancelled = a.denied.clone();
                a.allowed = a.denied.clone(); // the answers come from `answers`
            }
            _ => return None,
        }
        // Consent and answers are never remembered by Pulse: the tool keeps its own decisions. A command without its
        // working folder could match the same command run anywhere: Allow once only.
        let one_off = a.consent
            || !a.questions.is_empty()
            || p.get("kind").as_str() == Some("writeStdin")
            || (method == "item/commandExecution/requestApproval" && cwd.is_none());
        if !one_off && certain {
            a.remember_key = Some(sha256::hex(wire(&rule).as_bytes()));
            details.push("Remembered approvals persist across restarts. Reset them in Settings → Codex pet.".into());
        }
        a.detail = details.join("\n\n");
        Some(a)
    }

    pub fn can_remember(&self) -> bool {
        self.remember_key.is_some() && self.helper.is_none()
    }

    /// The buttons, safest first: Esc picks the first, and Enter picks none.
    pub fn choices(&self) -> Vec<(&'static str, Decision)> {
        let mut all;
        if self.consent {
            all = vec![("Not now", Decision::Dismiss), ("Deny", Decision::Deny), ("Allow", Decision::Allow)];
            if self.offers_session {
                all.push(("Allow for this conversation", Decision::Session));
            }
        } else {
            let allow = if self.task_scope { "Allow for this task" } else { "Allow once" };
            all = vec![("Deny", Decision::Deny), (allow, Decision::Allow)];
            if self.can_remember() {
                all.push(("Always allow", Decision::Always));
            }
        }
        all
    }

    /// The line under the title: who is asking.
    pub fn asker(&self) -> String {
        match &self.helper {
            Some(name) => format!(
                "A helper Codex started ({name}) is asking for your permission. Helpers can't create remembered approvals."
            ),
            None => "Codex in Pulse is asking for your permission.".into(),
        }
    }

    fn reply(&self, decision: Decision) -> Json {
        match decision {
            Decision::Deny => self.denied.clone(),
            Decision::Dismiss => self.cancelled.clone(),
            Decision::Session if self.offers_session => {
                let mut result = self.allowed.clone();
                result.set("_meta", obj([("persist", "session".into())]));
                result
            }
            Decision::Allow | Decision::Always | Decision::Session => self.allowed.clone(),
        }
    }

    /// The reply to a question request: only the answered questions, and only with a choice that was offered.
    fn answers(&self, picks: &[(String, String)]) -> Json {
        let offered = picks.iter().filter(|(id, label)| {
            self.questions.iter().any(|q| q.id == *id && q.options.iter().any(|(l, _)| l == label))
        });
        let mut answers = Json::Object(vec![]);
        for (id, label) in offered {
            answers.set(id, obj([("answers", Json::Array(vec![label.as_str().into()]))]));
        }
        obj([("answers", answers)])
    }
}

/// A question Pulse can answer faithfully: not secret, no free-text "Other" (the chat note covers free text), with
/// distinct, non-empty choices.
fn question(q: &Json) -> Option<Question> {
    let text = |j: &Json| j.as_str().filter(|s| !s.is_empty()).map(str::to_owned);
    if flagged(q.get("isSecret")) || flagged(q.get("isOther")) {
        return None;
    }
    let options: Vec<(String, String)> = q
        .get("options")
        .items()
        .iter()
        .map(|o| Some((text(o.get("label"))?, o.get("description").as_str().unwrap_or_default().to_owned())))
        .collect::<Option<_>>()?;
    let distinct: BTreeSet<&str> = options.iter().map(|(label, _)| label.as_str()).collect();
    if options.is_empty() || distinct.len() != options.len() {
        return None;
    }
    Some(Question {
        id: text(q.get("id"))?,
        header: q.get("header").as_str().unwrap_or_default().to_owned(),
        text: text(q.get("question"))?,
        options,
    })
}

/// The chat line for a request Pulse can't show, so one that was cancelled or left unanswered never looks like a hang.
fn unshowable_note(method: &str, p: &Json) -> Option<String> {
    match method {
        "mcpServer/elicitation/request" => {
            let ask = first_str([p.get("message"), p.get("title")]).unwrap_or("a request");
            Some(format!(
                "{} asked for something Pulse can't show (“{ask}”), so Pulse cancelled it without denying anything. To finish it, run the task in Codex CLI or the ChatGPT desktop app.",
                source(p)
            ))
        }
        "item/tool/requestUserInput" => {
            let asked = p.get("questions").items();
            if asked.iter().any(|q| flagged(q.get("isSecret"))) {
                return Some("Codex asked for something secret, which Pulse never takes in chat or voice, so Codex continues without it. Don't type it here; run the task in a Codex client that supports secret entry.".into());
            }
            let first = asked.first().and_then(|q| q.get("question").as_str()).unwrap_or("a question");
            let more = if asked.len() > 1 { format!(" and {} more", asked.len() - 1) } else { String::new() };
            Some(format!(
                "Codex asked “{first}”{more}, which Pulse can't show as choices, so Codex continues without an answer. Reply in this chat to answer."
            ))
        }
        _ => None,
    }
}

/// One prompt at a time, shared by text, voice and the helpers.
#[derive(Default)]
pub struct Approvals {
    queue: VecDeque<Approval>,
    active: Option<Approval>,
    /// (thread, item) → what Codex said about the item, for the requests that leave it out.
    items: HashMap<(String, String), Json>,
    remembered: BTreeSet<String>,
    serial: u64,
}

fn item_key(p: &Json, id: &Json) -> (String, String) {
    (p.get("threadId").as_str().unwrap_or_default().to_owned(), id.as_str().unwrap_or_default().to_owned())
}

impl Approvals {
    pub fn new(remembered: impl IntoIterator<Item = String>) -> Approvals {
        Approvals { remembered: remembered.into_iter().collect(), ..Default::default() }
    }

    /// The digests to save. Never a command: it could hold a secret.
    pub fn remembered(&self) -> &BTreeSet<String> {
        &self.remembered
    }

    pub fn reset_remembered(&mut self) -> Vec<Out> {
        self.remembered.clear();
        vec![Out::Save]
    }

    /// A request from the server. `helper_of` gives the asking thread's helper name, `None` for the pet itself.
    pub fn receive(
        &mut self,
        id: Json,
        method: &str,
        params: &Json,
        helper_of: impl Fn(&str) -> Option<String>,
    ) -> Vec<Out> {
        let item = self.items.get(&item_key(params, params.get("itemId"))).unwrap_or(&Json::Null);
        let Some(mut approval) = Approval::new(id.clone(), method, params, item) else {
            let answer = match method {
                // The server records an error reply as the user's decline; cancel decides nothing.
                "mcpServer/elicitation/request" => Out::Reply { id, result: obj([("action", "cancel".into())]) },
                "item/tool/requestUserInput" => Out::Reply { id, result: obj([("answers", Json::Object(vec![]))]) },
                _ => Out::Refuse { id, message: REFUSAL.into() },
            };
            return std::iter::once(answer).chain(unshowable_note(method, params).map(Out::Note)).collect();
        };
        self.serial += 1;
        approval.serial = self.serial;
        approval.helper = helper_of(&approval.thread);
        self.queue.push_back(approval);
        self.advance()
    }

    /// The request on screen, or that should be. When it changes or goes away, the open prompt closes.
    pub fn active(&self) -> Option<&Approval> {
        self.active.as_ref()
    }

    /// Requests still waiting for an answer, the open one included.
    pub fn waiting(&self) -> usize {
        self.queue.len() + usize::from(self.active.is_some())
    }

    /// Answers what's remembered and opens the next request that isn't.
    fn advance(&mut self) -> Vec<Out> {
        let mut out = Vec::new();
        while self.active.is_none()
            && let Some(request) = self.queue.pop_front()
        {
            if self.is_remembered(&request) {
                out.push(Out::Reply { id: request.id.clone(), result: request.reply(Decision::Allow) });
            } else {
                self.active = Some(request);
            }
        }
        out
    }

    /// The person's answer to the open request. An answer to one that was withdrawn meanwhile does nothing.
    pub fn decide(&mut self, serial: u64, decision: Decision) -> Vec<Out> {
        let Some(request) = self.active.take_if(|a| a.serial == serial) else { return Vec::new() };
        let mut out = Vec::new();
        // A helper's Always is only Allow once.
        if decision == Decision::Always
            && request.can_remember()
            && let Some(key) = &request.remember_key
        {
            self.remembered.insert(key.clone());
            out.push(Out::Save);
        }
        out.push(Out::Reply { id: request.id.clone(), result: request.reply(decision) });
        out.extend(self.advance());
        out
    }

    /// The picks for the open question request, as (question, chosen label); skipped questions are left out.
    pub fn answer(&mut self, serial: u64, picks: &[(String, String)]) -> Vec<Out> {
        let Some(request) = self.active.take_if(|a| a.serial == serial && !a.questions.is_empty()) else {
            return Vec::new();
        };
        let mut out = vec![Out::Reply { id: request.id.clone(), result: request.answers(picks) }];
        out.extend(self.advance());
        out
    }

    fn is_remembered(&self, request: &Approval) -> bool {
        request.remember_key.as_ref().is_some_and(|key| self.remembered.contains(key))
    }

    /// The server's notifications: items to remember, and requests that no longer want an answer.
    pub fn observe(&mut self, method: &str, p: &Json) -> Vec<Out> {
        let id = p.get("item").get("id");
        match method {
            "item/started" if id.as_str().is_some() => {
                self.items.insert(item_key(p, id), p.get("item").clone());
            }
            "item/completed" if id.as_str().is_some() => {
                self.items.remove(&item_key(p, id));
            }
            "serverRequest/resolved" if !p.get("requestId").is_null() => {
                self.withdraw(|a| a.id == *p.get("requestId"));
            }
            "turn/completed" => {
                if let Some(thread) = p.get("threadId").as_str() {
                    self.withdraw(|a| a.thread == thread);
                }
            }
            _ => {}
        }
        self.advance()
    }

    /// Stop or New conversation: nobody decided, so nothing may be remembered as a denial.
    pub fn cancel_all(&mut self) -> Vec<Out> {
        self.items.clear();
        self.withdraw(|_| true)
            .into_iter()
            .map(|request| Out::Reply { result: request.cancelled, id: request.id })
            .collect()
    }

    /// The server is gone: there is nobody to answer.
    pub fn drop_all(&mut self) {
        self.items.clear();
        self.withdraw(|_| true);
    }

    fn withdraw(&mut self, matches: impl Fn(&Approval) -> bool) -> Vec<Approval> {
        let mut removed: Vec<Approval> = Vec::new();
        for request in std::mem::take(&mut self.queue) {
            if matches(&request) { removed.push(request) } else { self.queue.push_back(request) }
        }
        removed.extend(self.active.take_if(|a| matches(a)));
        removed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const COMMAND: &str = "item/commandExecution/requestApproval";
    const FILES: &str = "item/fileChange/requestApproval";
    const ACCESS: &str = "item/permissions/requestApproval";
    const CONSENT: &str = "mcpServer/elicitation/request";
    const QUESTION: &str = "item/tool/requestUserInput";

    fn read(text: &str) -> Json {
        Json::parse(text).unwrap_or_else(|e| panic!("{e}: {text}"))
    }

    /// `base` with `more`'s members set over it.
    fn with(base: &Json, more: &str) -> Json {
        let mut all = base.clone();
        for (k, v) in read(more).members().unwrap() {
            all.set(k, v.clone());
        }
        all
    }

    fn ids() -> Json {
        read(r#"{"threadId": "t", "turnId": "u", "itemId": "i"}"#)
    }

    fn make(method: &str, more: &str, item: &str) -> Option<Approval> {
        Approval::new(1.0.into(), method, &with(&ids(), more), &read(item))
    }

    fn pet(_: &str) -> Option<String> {
        None
    }

    fn receive(a: &mut Approvals, id: &str, method: &str, params: &Json) -> Vec<Out> {
        a.receive(id.into(), method, params, pet)
    }

    fn reply(id: &str, result: &str) -> Out {
        Out::Reply { id: id.into(), result: read(result) }
    }

    fn open(a: &Approvals) -> u64 {
        a.active().expect("a prompt is open").serial
    }

    fn command(text: &str) -> Json {
        let mut p = with(&ids(), r#"{"cwd": "C:\\tmp"}"#);
        p.set("command", text.into());
        p
    }

    #[test]
    fn once_task_always_and_deny_send_their_own_reply() {
        let mut a = Approvals::default();
        // A server's ID may be a number, and goes back as one.
        assert!(a.receive(900.0.into(), COMMAND, &command("touch note.txt"), pet).is_empty());
        let started = r#"{"item": {"id": "i", "type": "fileChange", "changes": [{"path": "C:\\Users\\example\\Downloads\\note.txt", "kind": {"type": "add"}, "diff": "+test"}]}}"#;
        a.observe("item/started", &with(&ids(), started));
        receive(&mut a, "file", FILES, &ids());
        receive(
            &mut a,
            "access",
            ACCESS,
            &with(&ids(), r#"{"cwd": "C:\\tmp", "permissions": {"network": {"enabled": true}, "fileSystem": null}}"#),
        );
        assert_eq!((a.active().unwrap().id.clone(), a.waiting()), (900.0.into(), 3), "one prompt at a time, in order");

        let serial = open(&a);
        assert_eq!(
            a.decide(serial, Decision::Always),
            [Out::Save, Out::Reply { id: 900.0.into(), result: read(r#"{"decision": "accept"}"#) }]
        );
        let file = a.active().unwrap();
        assert!(file.detail.contains(r"Downloads\\note.txt") && file.detail.contains("+test"), "{}", file.detail);
        assert_eq!(a.decide(open(&a), Decision::Deny), [reply("file", r#"{"decision": "decline"}"#)]);
        assert_eq!(a.active().unwrap().choices()[1], ("Allow for this task", Decision::Allow));
        assert_eq!(
            a.decide(open(&a), Decision::Allow),
            [reply("access", r#"{"permissions": {"network": {"enabled": true}}, "scope": "turn"}"#)],
            "null access isn't granted, and the grant ends with the turn"
        );
        assert!(a.active().is_none());

        // The same command from another conversation, turn and item needs no second prompt; another command does.
        let elsewhere = with(
            &command("touch note.txt"),
            r#"{"threadId": "t2", "turnId": "u2", "itemId": "i2", "reason": "other words"}"#,
        );
        assert_eq!(receive(&mut a, "again", COMMAND, &elsewhere), [reply("again", r#"{"decision": "accept"}"#)]);
        assert!(receive(&mut a, "changed", COMMAND, &command("touch other.txt")).is_empty());
        assert_eq!(a.active().unwrap().id, "changed".into());
    }

    #[test]
    fn a_withdrawn_prompt_grants_and_remembers_nothing() {
        let mut a = Approvals::default();
        receive(&mut a, "stale", COMMAND, &command("should never run"));
        receive(&mut a, "next", COMMAND, &command("dir"));
        let stale = open(&a);
        assert!(a.observe("serverRequest/resolved", &read(r#"{"requestId": "stale"}"#)).is_empty());
        assert_eq!(a.active().unwrap().id, "next".into(), "the next one opens");
        assert!(a.decide(stale, Decision::Always).is_empty(), "a late answer reaches nobody");
        assert!(a.remembered().is_empty());
        // The turn that asked ended, on this conversation only.
        a.observe("turn/completed", &read(r#"{"threadId": "other"}"#));
        assert_eq!(a.waiting(), 1);
        assert!(a.observe("turn/completed", &read(r#"{"threadId": "t"}"#)).is_empty());
        assert_eq!(a.waiting(), 0);
    }

    #[test]
    fn stop_cancels_each_request_once_and_denies_none() {
        let mut a = Approvals::default();
        receive(&mut a, "one", COMMAND, &command("dir"));
        receive(&mut a, "site", CONSENT, &consent(""));
        let first = open(&a);
        let mut out = a.cancel_all();
        out.sort_by_key(|o| format!("{o:?}"));
        assert_eq!(out, [reply("one", r#"{"decision": "cancel"}"#), reply("site", r#"{"action": "cancel"}"#)]);
        assert!(a.decide(first, Decision::Allow).is_empty() && a.cancel_all().is_empty());
        receive(&mut a, "gone", COMMAND, &command("dir"));
        a.drop_all();
        assert_eq!(a.waiting(), 0);
    }

    #[test]
    fn what_cant_be_shown_is_never_granted() {
        assert!(make(FILES, "{}", "null").is_none(), "file edits without a preview");
        assert!(make(FILES, "{}", r#"{"changes": []}"#).is_none());
        assert!(make(FILES, "{}", r#"{"changes": [{"path": "C:\\a"}, "?"]}"#).is_none(), "an unreadable change");
        assert!(make(COMMAND, r#"{"command": "test", "availableDecisions": ["decline"]}"#, "null").is_none());
        assert!(make(COMMAND, r#"{"command": null, "cwd": "C:\\tmp"}"#, "null").is_none(), "no command anywhere");
        assert!(make(ACCESS, r#"{"permissions": {}}"#, "null").is_none());
        assert!(make("item/somethingNew/requestApproval", r#"{"command": "test"}"#, "null").is_none());
        let mut a = Approvals::default();
        assert_eq!(
            receive(&mut a, "new", "item/somethingNew/requestApproval", &ids()),
            [Out::Refuse { id: "new".into(), message: REFUSAL.into() }]
        );
        assert!(a.active().is_none());
    }

    #[test]
    fn always_allow_covers_exactly_what_the_prompt_showed() {
        let key = |more: &str, item: &str| make(COMMAND, more, item).unwrap().remember_key;
        let host = r#""networkApprovalContext": {"host": "example.com", "protocol": "https"}"#;
        let network =
            make(COMMAND, &format!(r#"{{"cwd": "C:\\tmp", "command": "curl https://example.com", {host}}}"#), "null")
                .unwrap();
        assert_eq!(network.title, "Allow network access?");
        assert!(network.detail.contains("For this command:\ncurl https://example.com"));
        // The command counts wherever Codex put it, and "" or null on the request can't hide the item's.
        for on_request in ["", r#""command": null,"#, r#""command": "","#] {
            let asked = format!(r#"{{"cwd": "C:\\tmp", {on_request} {host}}}"#);
            let shown = make(COMMAND, &asked, r#"{"command": "curl https://example.com"}"#).unwrap();
            assert!(shown.detail.contains("For this command:\ncurl https://example.com"));
            assert_eq!(shown.remember_key, network.remember_key);
            assert_ne!(key(&asked, r#"{"command": "curl https://example.com/upload"}"#), network.remember_key);
        }
        let plain = key(r#"{"command": "ls", "cwd": "C:\\tmp"}"#, "null");
        assert!(plain.is_some());
        for on_request in ["", r#""command": null,"#, r#""command": "","#] {
            assert_eq!(key(&format!(r#"{{{on_request} "cwd": "C:\\tmp"}}"#), r#"{"command": "ls"}"#), plain);
        }
        assert_ne!(key(r#"{"command": "ls", "cwd": "C:\\other"}"#, "null"), plain);
        // Without the working folder it could match the same command run anywhere.
        let nowhere = make(COMMAND, r#"{"command": "ls"}"#, "null").unwrap();
        assert!(!nowhere.can_remember() && nowhere.choices().iter().all(|c| c.1 != Decision::Always));
        let from_item = make(COMMAND, r#"{"command": "ls", "cwd": null}"#, r#"{"cwd": "C:\\tmp"}"#).unwrap();
        assert!(from_item.can_remember() && from_item.detail.contains(r"Working folder: C:\tmp"));
        assert!(
            !make(COMMAND, r#"{"command": "y", "cwd": "C:\\tmp", "kind": "writeStdin"}"#, "null")
                .unwrap()
                .can_remember()
        );
    }

    #[test]
    fn a_changed_request_asks_again_after_a_restart_too() {
        let base = r#""command": "touch a.txt", "cwd": "C:\\Users\\example\\Documents\\codex-pet""#;
        for (field, label, first, second) in [
            (
                "commandActions",
                "Command actions",
                r#"[{"type": "read", "path": "first.txt"}]"#,
                r#"[{"type": "read", "path": "second.txt"}]"#,
            ),
            (
                "proposedExecpolicyAmendment",
                "Proposed execution policy change",
                r#"["git", "first"]"#,
                r#"["git", "push"]"#,
            ),
            (
                "proposedNetworkPolicyAmendments",
                "Proposed network policy changes",
                r#"[{"host": "first.example"}]"#,
                r#"[{"host": "second.example"}]"#,
            ),
            (
                "additionalPermissions",
                "Requested access",
                r#"{"write": ["C:\\first"]}"#,
                r#"{"write": ["C:\\second"]}"#,
            ),
            ("somethingNew", "", r#""first""#, r#""second""#),
        ] {
            let request = |value: &str| with(&ids(), &format!(r#"{{{base}, "{field}": {value}}}"#));
            let mut a = Approvals::default();
            receive(&mut a, "added", COMMAND, &request(first));
            let detail = &a.active().unwrap().detail;
            assert!(
                label.is_empty() || (detail.contains(&format!("{label}:\n")) && detail.contains("first")),
                "{detail}"
            );
            a.decide(open(&a), Decision::Always);
            let mut reopened = Approvals::new(a.remembered().iter().cloned());
            assert_eq!(receive(&mut reopened, "same", COMMAND, &request(first)).len(), 1, "{field}: remembered");
            assert!(receive(&mut reopened, "changed", COMMAND, &request(second)).is_empty(), "{field}: asks again");
            reopened.cancel_all();
            assert!(receive(&mut reopened, "without", COMMAND, &with(&ids(), &format!("{{{base}}}"))).is_empty());
            reopened.cancel_all();
            assert_eq!(reopened.reset_remembered(), [Out::Save]);
            assert!(receive(&mut reopened, "reset", COMMAND, &request(first)).is_empty(), "{field}: reset revokes it");
        }
    }

    #[test]
    fn an_uncertain_windows_path_is_allowed_once_only() {
        let can = |more: &str, item: &str, method: &str| make(method, more, item).unwrap().can_remember();
        for cwd in ["tmp", r"C:\\tmp\\..\\Windows", r"C:\\PROGRA~1", r"\\\\?\\GLOBALROOT\\x", r"C:tmp", ""] {
            assert!(!can(&format!(r#"{{"command": "ls", "cwd": "{cwd}"}}"#), "null", COMMAND), "{cwd}");
        }
        let key =
            |cwd: &str| make(COMMAND, &format!(r#"{{"command": "ls", "cwd": "{cwd}"}}"#), "null").unwrap().remember_key;
        assert_eq!(key(r"c:/tmp"), key(r"\\\\?\\C:\\tmp\\"), "spellings of one folder");
        assert_ne!(key(r"C:\\tmp"), key(r"C:\\TMP"), "a folder can be case-sensitive");
        let change =
            |path: &str| format!(r#"{{"changes": [{{"path": "{path}", "kind": {{"type": "update"}}, "diff": "x"}}]}}"#);
        assert!(can("{}", &change(r"C:\\work\\a.txt"), FILES));
        assert!(!can("{}", &change("a.txt"), FILES), "a bare name also needs its working folder");
        assert!(can(r#"{"cwd": "C:\\work"}"#, &change("a.txt"), FILES));
        for name in ["", ".", "a.", "a ", "a.txt:stream", "~"] {
            assert!(!can(r#"{"cwd": "C:\\work"}"#, &change(name), FILES), "{name}");
        }
        let moved = r#"{"changes": [{"path": "C:\\work\\a", "kind": {"type": "update", "move_path": "b"}}]}"#;
        assert!(!can("{}", moved, FILES));
        assert!(!can(r#"{"grantRoot": "work"}"#, &change(r"C:\\work\\a.txt"), FILES));
        assert!(!can(r#"{"permissions": {"fileSystem": {"write": ["work"]}}}"#, "null", ACCESS));
        assert!(!can("{}", &change(r"a\\b.txt"), FILES), "relative to an unknown folder");
        assert!(can(r#"{"cwd": "C:\\work"}"#, &change(r"a\\b.txt"), FILES));
        assert!(!can(r#"{"cwd": "C:\\work"}"#, &change(r"..\\b.txt"), FILES));
        assert!(!can(r#"{"permissions": {"write": ["C:\\work\\..\\Windows"]}}"#, "null", ACCESS));
        assert!(can(r#"{"permissions": {"write": ["C:\\work"]}}"#, "null", ACCESS));
    }

    #[test]
    fn a_remembered_file_change_covers_later_edits_of_the_same_paths_and_kinds() {
        let key = |item: &str| make(FILES, "{}", item).unwrap().remember_key.unwrap();
        let first = key(r#"{"changes": [{"path": "C:\\a.txt", "kind": {"type": "update"}, "diff": "one"}]}"#);
        assert_eq!(first, key(r#"{"changes": [{"path": "C:\\a.txt", "kind": {"type": "update"}, "diff": "two"}]}"#));
        for other in [
            r#"{"changes": [{"path": "C:\\a.txt", "kind": {"type": "delete"}, "diff": "one"}]}"#,
            r#"{"changes": [{"path": "C:\\b.txt", "kind": {"type": "update"}, "diff": "one"}]}"#,
            r#"{"changes": [{"path": "C:\\a.txt", "kind": {"type": "update", "move_path": "C:\\b.txt"}, "diff": "one"}]}"#,
        ] {
            assert_ne!(first, key(other), "{other}");
        }
    }

    #[test]
    fn a_helper_uses_remembered_approvals_and_creates_none() {
        let helper = |thread: &str| (thread == "h").then(|| "lookup".to_owned());
        let asked = with(&command("dir"), r#"{"threadId": "h"}"#);
        let mut a = Approvals::default();
        a.receive("first".into(), COMMAND, &asked, helper);
        let prompt = a.active().unwrap();
        assert!(prompt.asker().contains("(lookup)") && prompt.choices().iter().all(|c| c.1 != Decision::Always));
        assert_eq!(a.decide(open(&a), Decision::Always), [reply("first", r#"{"decision": "accept"}"#)]);
        assert!(a.remembered().is_empty(), "a helper's Always is only once");
        a.receive("pet".into(), COMMAND, &command("dir"), helper);
        a.decide(open(&a), Decision::Always);
        assert_eq!(a.receive("second".into(), COMMAND, &asked, helper), [reply("second", r#"{"decision": "accept"}"#)]);
    }

    /// A tool's plain yes/no request, with `meta` added to its `_meta`.
    fn consent(meta: &str) -> Json {
        read(&format!(
            r#"{{"threadId": "t", "turnId": null, "serverName": "fixture-tools", "mode": "form", "message": "Allow lookup?",
                "requestedSchema": {{"type": "object", "properties": {{}}}},
                "_meta": {{"codex_approval_kind": "mcp_tool_call", "tool_name": "lookup"{meta}}}}}"#
        ))
    }

    #[test]
    fn consent_decides_nothing_unless_the_person_did() {
        let p = consent(
            r#", "tool_name": "access_browser_origin", "connector_name": "Chrome", "tool_params": {"origin": "https://example.com"}"#,
        );
        let site = Approval::new("site".into(), CONSENT, &p, &Json::Null).unwrap();
        assert!(
            site.consent
                && site.detail.contains("https://example.com")
                && site.detail.contains("rest of this conversation")
        );
        assert_eq!(site.choices()[0], ("Not now", Decision::Dismiss), "Esc must decide nothing");
        for (decision, action) in
            [(Decision::Dismiss, "cancel"), (Decision::Deny, "decline"), (Decision::Allow, "accept")]
        {
            assert_eq!(site.reply(decision), obj([("action", action.into())]));
        }
    }

    #[test]
    fn only_plain_consent_is_shown() {
        let refused = [
            with(&consent(""), r#"{"mode": "url"}"#),
            with(&consent(""), r#"{"message": ""}"#),
            with(
                &consent(""),
                r#"{"requestedSchema": {"type": "object", "properties": {"note": {"type": "string"}}}}"#,
            ),
            with(&consent(""), r#"{"requestedSchema": {"type": "object", "properties": {}, "required": ["code"]}}"#),
            with(&consent(""), r#"{"requestedSchema": {"type": "object"}}"#),
            with(&consent(""), r#"{"requestedSchema": {"properties": {}}}"#),
            with(&consent(""), r#"{"_meta": {}}"#),
            consent(r#", "codex_requires_user_input": true"#),
            consent(r#", "codex_requires_user_input": 1"#),
            consent(r#", "codex_strict_auto_review": true"#),
        ];
        for p in refused {
            let mut a = Approvals::default();
            let out = receive(&mut a, "x", CONSENT, &p);
            assert_eq!(out[0], reply("x", r#"{"action": "cancel"}"#), "never the person's decline: {p:?}");
            assert!(matches!(&out[1..], [Out::Note(note)] if note.contains("without denying anything")));
            assert!(a.active().is_none());
        }
        assert!(
            Approval::new(
                "x".into(),
                CONSENT,
                &with(&consent(""), r#"{"requestedSchema": {"type": "object", "properties": {}, "required": null}}"#),
                &Json::Null
            )
            .is_some()
        );
    }

    #[test]
    fn a_conversation_wide_yes_is_offered_only_when_codex_can_keep_it() {
        for (persist, offered) in [
            ("", false),
            (r#", "persist": null"#, false),
            (r#", "persist": "always""#, false),
            (r#", "persist": "forever""#, false),
            (r#", "persist": {"session": true}"#, false),
            (r#", "persist": 1"#, false),
            (r#", "persist": []"#, false),
            (r#", "persist": ["always"]"#, false),
            (r#", "persist": ["session", 1]"#, false),
            (r#", "persist": ["session", null]"#, false),
            (r#", "persist": "session""#, true),
            (r#", "persist": ["session", "always"]"#, true),
            (r#", "persist": ["always", "session"]"#, true),
            (r#", "persist": ["session"]"#, true),
        ] {
            for helper in [None, Some("lookup".to_owned())] {
                let mut request = Approval::new("x".into(), CONSENT, &consent(persist), &Json::Null).unwrap();
                request.helper = helper;
                let sessions: Vec<_> = request.choices().into_iter().filter(|c| c.1 == Decision::Session).collect();
                assert_eq!(
                    sessions,
                    if offered { vec![("Allow for this conversation", Decision::Session)] } else { vec![] },
                    "{persist}"
                );
                assert!(!request.can_remember() && request.choices().iter().all(|c| c.1 != Decision::Always));
                assert_eq!(request.reply(Decision::Always), read(r#"{"action": "accept"}"#), "Always can't be forced");
                let kept = if offered {
                    r#"{"action": "accept", "_meta": {"persist": "session"}}"#
                } else {
                    r#"{"action": "accept"}"#
                };
                assert_eq!(request.reply(Decision::Session), read(kept));
            }
        }
        let mut a = Approvals::new(["existing-rule".to_owned()]);
        receive(&mut a, "s", CONSENT, &consent(r#", "persist": "session""#));
        a.decide(open(&a), Decision::Session);
        assert_eq!(a.remembered().iter().collect::<Vec<_>>(), ["existing-rule"], "Pulse itself remembers no consent");
    }

    #[test]
    fn questions_are_all_choices_or_not_shown() {
        let ask = |questions: &str| with(&ids(), &format!(r#"{{"questions": [{questions}]}}"#));
        let q = |id: &str, more: &str| {
            format!(
                r#"{{"id": "{id}", "header": "", "question": "Which {id}?", "options": [{{"label": "Yes", "description": "Go"}}, {{"label": "No"}}]{more}}}"#
            )
        };
        let mut a = Approvals::default();
        receive(&mut a, "q", QUESTION, &ask(&format!("{}, {}", q("q1", ""), q("q4", ""))));
        assert!(!a.active().unwrap().can_remember());
        let picks = [("q1".into(), "Yes".into()), ("q4".into(), "Maybe".into())];
        assert_eq!(
            a.answer(open(&a), &picks),
            [reply("q", r#"{"answers": {"q1": {"answers": ["Yes"]}}}"#)],
            "only the answered questions are sent, and only with a choice that was offered"
        );
        receive(&mut a, "skip", QUESTION, &ask(&q("q1", "")));
        assert_eq!(a.answer(open(&a), &[]), [reply("skip", r#"{"answers": {}}"#)]);

        for unshowable in [
            String::new(),
            format!("{}, {}", q("q1", ""), q("q1", "")),
            format!("{}, {}", q("q1", ""), q("q2", r#", "isOther": true"#)),
            r#"{"id": "free", "question": "What should the file be called?", "options": null}"#.to_owned(),
            r#"{"id": "same", "question": "Which?", "options": [{"label": "A"}, {"label": "A"}]}"#.to_owned(),
            r#"{"id": "empty", "question": "Which?", "options": [{"label": "A"}, {"label": ""}]}"#.to_owned(),
        ] {
            let out = receive(&mut a, "x", QUESTION, &ask(&unshowable));
            assert_eq!(out[0], reply("x", r#"{"answers": {}}"#), "{unshowable}");
            assert!(matches!(&out[1..], [Out::Note(note)] if note.contains("Reply in this chat")), "{out:?}");
        }
        let secret = receive(&mut a, "x", QUESTION, &ask(&q("q1", r#", "isSecret": true"#)));
        assert!(
            matches!(&secret[1..], [Out::Note(note)] if note.contains("secret") && !note.contains("Reply in this chat"))
        );
    }
}
