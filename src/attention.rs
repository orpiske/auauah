//! What waits for a person, over all the bots.

use crate::{
    client::{Reading, Request, Ticket},
    fleet::sign_in,
};
use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::Value;

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// The bot does not answer.
    Offline,
    // These keep a whole bot from working, so they sort first.
    Setup,
    SignIn,
    Question,
    Approval,
    Input,
    Blocked,
    Review,
}

/// One thing to do, and the page where to do it.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct Item {
    pub kind: Kind,
    pub bot: String,
    /// The ticket, such as `owner/name#42`.
    pub reference: Option<String>,
    /// The ticket's title.
    pub title: Option<String>,
    /// The question, the reason, or the agents to sign in.
    pub detail: String,
    pub url: String,
    pub since: Option<DateTime<Utc>>,
}

/// The bot at `url` that has not answered since `since`.
pub fn offline(bot: &str, url: Option<&str>, since: DateTime<Utc>, why: &str) -> Item {
    Item {
        kind: Kind::Offline,
        bot: bot.to_owned(),
        reference: None,
        title: None,
        detail: why.to_owned(),
        url: url.unwrap_or_default().to_owned(),
        since: Some(since),
    }
}

/// What each `(name, url, reading)` waits for: first what stops a whole
/// bot, then the oldest.
pub fn list<'a>(bots: impl Iterator<Item = (&'a str, &'a str, &'a Reading)>) -> Vec<Item> {
    let mut items: Vec<Item> = bots
        .flat_map(|(name, url, reading)| of_bot(name, url.trim_end_matches('/'), reading))
        .collect();
    items.sort_by_key(|i| (i.kind > Kind::SignIn, i.since));
    items
}

fn of_bot(bot: &str, url: &str, reading: &Reading) -> Vec<Item> {
    let mut items = Vec::new();
    let whole = |kind, detail: String, page: &str| Item {
        kind,
        bot: bot.to_owned(),
        reference: None,
        title: None,
        detail,
        url: format!("{url}/#{page}"),
        since: None,
    };
    if reading.info.setup_needed {
        items.push(whole(Kind::Setup, String::new(), "/setup"));
    }
    let agents = sign_in(reading);
    if !agents.is_empty() {
        items.push(whole(Kind::SignIn, agents.join(", "), "/agents/accounts"));
    }
    let requests = reading.requests.iter();
    items.extend(requests.map(|r| asked(bot, url, reading, r)));
    let tickets = reading.tickets.iter();
    items.extend(tickets.filter_map(|t| stopped(bot, url, reading, t)));
    items
}

/// An open request of a workflow.
fn asked(bot: &str, url: &str, reading: &Reading, request: &Request) -> Item {
    let ticket = reading.tickets.iter().find(|t| t.id == request.ticket_id);
    Item {
        kind: match request.kind.as_str() {
            "approval" => Kind::Approval,
            "input" => Kind::Input,
            "question" => Kind::Question,
            _ => Kind::Blocked,
        },
        bot: bot.to_owned(),
        reference: Some(ticket.map_or_else(
            || format!("{}#{}", request.repo, request.number),
            |t| t.reference.clone(),
        )),
        title: ticket.map(|t| t.title.clone()),
        detail: text(&request.request),
        url: format!("{url}/#/tickets/{}", request.ticket_id),
        since: request.created_at,
    }
}

/// What a request says: its questions, its prompt or its reason.
fn text(request: &Value) -> String {
    let questions = request["questions"].as_array().into_iter().flatten();
    let questions: Vec<&str> = questions.filter_map(Value::as_str).collect();
    if !questions.is_empty() {
        return questions.join(" ");
    }
    let mut said = ["prompt", "reason", "summary"]
        .into_iter()
        .filter_map(|key| request[key].as_str())
        .map(str::trim);
    said.find(|t| !t.is_empty()).unwrap_or_default().to_owned()
}

/// A ticket in review, or blocked with no request that says so already.
fn stopped(bot: &str, url: &str, reading: &Reading, ticket: &Ticket) -> Option<Item> {
    let (kind, url) = match (ticket.state.as_str(), &ticket.pr_url) {
        ("AWAITING_REVIEW", Some(pr)) => (Kind::Review, pr.clone()),
        ("BLOCKED", _) if !reading.requests.iter().any(|r| r.ticket_id == ticket.id) => {
            (Kind::Blocked, format!("{url}/#/tickets/{}", ticket.id))
        }
        _ => return None,
    };
    Some(Item {
        kind,
        bot: bot.to_owned(),
        reference: Some(ticket.reference.clone()),
        title: Some(ticket.title.clone()),
        detail: match kind {
            Kind::Blocked => ticket.reason.clone().unwrap_or_default(),
            _ => String::new(),
        },
        url,
        since: ticket.updated_at,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn reading(info: Value, tickets: Value, requests: Value) -> Reading {
        Reading {
            info: serde_json::from_value(info).unwrap(),
            tickets: serde_json::from_value(tickets).unwrap(),
            requests: serde_json::from_value(requests).unwrap(),
            reviews: Vec::new(),
        }
    }

    #[test]
    fn what_stops_a_bot_comes_first_then_the_oldest() {
        let a = reading(
            json!({}),
            json!([
                { "id": 1, "reference": "o/a#1", "state": "BLOCKED", "reason": "checks failed",
                  "updated_at": "2026-12-25T10:00:00Z" },
                { "id": 2, "reference": "o/a#2", "state": "AWAITING_REVIEW",
                  "pr_url": "https://github.com/o/a/pull/9", "updated_at": "2026-12-25T09:00:00Z" },
                { "id": 3, "reference": "o/a#3", "state": "IMPLEMENTING" },
            ]),
            json!([]),
        );
        let b = reading(
            json!({ "projects": [{ "repo": "o/b", "waiting_for_sign_in": ["codex"] }] }),
            json!([]),
            json!([]),
        );
        let bots = [("a", "http://a/", &a), ("b", "http://b", &b)];
        let items = list(bots.into_iter());
        let short: Vec<_> = items.iter().map(|i| (i.kind, i.url.as_str())).collect();
        assert_eq!(
            short,
            [
                (Kind::SignIn, "http://b/#/agents/accounts"),
                (Kind::Review, "https://github.com/o/a/pull/9"),
                (Kind::Blocked, "http://a/#/tickets/1"),
            ]
        );
        assert_eq!(items.last().unwrap().detail, "checks failed");
    }

    #[test]
    fn a_request_stands_for_its_blocked_ticket() {
        let a = reading(
            json!({}),
            json!([{ "id": 1, "reference": "KEY-1", "title": "T", "state": "BLOCKED" }]),
            json!([
                { "ticket_id": 1, "kind": "question", "repo": "o/a", "number": 1,
                  "request": { "summary": "s", "questions": ["Which one?", "Why?"] } },
                { "ticket_id": 8, "kind": "approval", "repo": "o/a", "number": 8,
                  "request": { "prompt": "Ship it?" } },
            ]),
        );
        let items = list([("a", "http://a", &a)].into_iter());
        let short: Vec<_> = items
            .iter()
            .map(|i| (i.kind, i.reference.as_deref().unwrap(), i.detail.as_str()))
            .collect();
        assert_eq!(
            short,
            [
                (Kind::Question, "KEY-1", "Which one? Why?"),
                (Kind::Approval, "o/a#8", "Ship it?"),
            ]
        );
    }
}
