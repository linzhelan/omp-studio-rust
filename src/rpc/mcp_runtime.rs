//! Optional, read-only projection from Studio's reviewed Runtime extension.
//! Unknown/malformed schemas are unavailable; never infer a connection from config
//! or tools, retain raw server data, or act on a reported PID.
use serde_json::Value;
use std::{collections::HashSet, time::Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Action {
    Disconnect,
    Connect,
    Restart,
}

impl Action {
    pub(crate) fn wire(self) -> &'static str {
        match self {
            Self::Disconnect => "disconnect",
            Self::Connect => "connect",
            Self::Restart => "restart",
        }
    }
    pub(crate) fn maintenance(value: &str) -> Option<Self> {
        match value {
            "connect" => Some(Self::Connect),
            "restart" => Some(Self::Restart),
            _ => None,
        }
    }
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Disconnect => "断开",
            Self::Connect => "连接",
            Self::Restart => "重启连接",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Server {
    pub name: String,
    pub origin: &'static str,
    pub transport: &'static str,
    pub status: &'static str,
    pub tool_count: u32,
    pub maintenance: Option<Action>,
    pub upstream: Option<Upstream>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Upstream {
    pub state: &'static str,
    pub links: u32,
    pub pid: Option<u32>,
}

#[derive(Debug)]
pub(crate) struct Observation {
    pub available: bool,
    pub disconnect_review: bool,
    pub omitted: u32,
    pub servers: Vec<Server>,
    pub received: Instant,
}

fn enum_value(value: &Value, choices: &[&'static str]) -> Option<&'static str> {
    let value = value.as_str()?;
    choices.iter().copied().find(|choice| *choice == value)
}

fn number(value: &Value) -> Option<u32> {
    u32::try_from(value.as_u64()?).ok()
}

fn safe_name(value: &Value) -> Option<String> {
    let value = value.as_str()?;
    (!value.is_empty()
        && value.len() <= 160
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.:".contains(&b)))
    .then(|| value.to_owned())
}

impl Observation {
    pub(crate) fn may_review(&self, name: &str) -> bool {
        self.available
            && self.disconnect_review
            && self.received.elapsed().as_secs() < 30
            && self.servers.iter().any(|row| {
                row.name == name
                    && row.origin == "config"
                    && row.transport == "stdio"
                    && row.status == "connected"
                    && row
                        .upstream
                        .as_ref()
                        .is_some_and(|u| u.state == "running" && u.links == 1 && u.pid.is_some())
            })
    }

    pub(crate) fn may_action(&self, name: &str, action: Action) -> bool {
        if action == Action::Disconnect {
            return self.may_review(name);
        }
        self.available
            && self.disconnect_review
            && self.received.elapsed().as_secs() < 30
            && self.servers.iter().any(|row| {
                row.name == name
                    && row.origin == "config"
                    && row.transport == "stdio"
                    && row.maintenance == Some(action)
                    && match action {
                        Action::Connect => row.status == "disconnected" && row.upstream.is_none(),
                        Action::Restart => {
                            row.status == "connected"
                                && row.upstream.as_ref().is_some_and(|u| {
                                    u.state == "running" && u.links == 1 && u.pid.is_some()
                                })
                        }
                        Action::Disconnect => false,
                    }
            })
    }

    pub(crate) fn parse(value: &Value) -> Option<Self> {
        if value["schema"].as_u64()? != 1 {
            return None;
        }
        let available = value["available"].as_bool()?;
        let disconnect_review = value["disconnectReview"].as_bool().unwrap_or(false) && available;
        let omitted = number(&value["omitted"])?;
        let rows = value["servers"].as_array()?;
        if rows.len() > 200 || (!available && (!rows.is_empty() || omitted != 0)) {
            return None;
        }
        let mut seen = HashSet::new();
        let mut servers = Vec::with_capacity(rows.len());
        for row in rows {
            let name = safe_name(&row["name"])?;
            if !seen.insert(name.clone()) {
                return None;
            }
            let upstream = match row.get("upstream") {
                None => None,
                Some(u) => {
                    let state =
                        enum_value(&u["state"], &["idle", "starting", "running", "failed"])?;
                    let links = number(&u["links"])?;
                    let pid = match u.get("pid") {
                        None => None,
                        Some(value) => {
                            let pid = number(value)?;
                            if pid == 0 || state != "running" {
                                return None;
                            }
                            Some(pid)
                        }
                    };
                    Some(Upstream { state, links, pid })
                }
            };
            servers.push(Server {
                name,
                origin: enum_value(&row["origin"], &["config", "mounted"])?,
                transport: enum_value(&row["transport"], &["stdio", "http", "sse"])?,
                status: enum_value(&row["status"], &["connected", "connecting", "disconnected"])?,
                tool_count: number(&row["toolCount"])?,
                maintenance: row["maintenance"].as_str().and_then(Action::maintenance),
                upstream,
            });
        }
        Some(Self {
            available,
            disconnect_review,
            omitted,
            servers,
            received: Instant::now(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn state() -> Value {
        json!({"schema":1,"available":true,"omitted":0,"servers":[
            {"name":"fixture","origin":"config","transport":"stdio","status":"connected",
             "toolCount":2,"upstream":{"state":"running","links":1,"pid":23,"stderr":"secret"},
             "error":"private","url":"private"}
        ]})
    }

    #[test]
    fn project_enums_only_never_raw_data() {
        let observation = Observation::parse(&state()).unwrap();
        assert!(observation.available);
        assert_eq!(
            observation.servers[0].upstream.as_ref().unwrap().pid,
            Some(23)
        );
        assert!(!format!("{observation:?}").contains("private"));
        assert!(!format!("{observation:?}").contains("secret"));
    }

    #[test]
    fn unavailable_differs_from_empty_and_unsupported() {
        assert!(Observation::parse(&Value::Null).is_none());
        let unavailable =
            Observation::parse(&json!({"schema":1,"available":false,"omitted":0,"servers":[]}))
                .unwrap();
        assert!(!unavailable.available);
        assert!(
            Observation::parse(&json!({"schema":1,"available":true,"omitted":0,"servers":[]}))
                .unwrap()
                .available
        );
    }

    #[test]
    fn maintenance_only_after_native_eligible_action_and_isolated_state() {
        let mut v = state();
        v["disconnectReview"] = json!(true);
        assert!(
            !Observation::parse(&v)
                .unwrap()
                .may_action("fixture", Action::Restart)
        );
        v["servers"][0]["maintenance"] = json!("restart");
        assert!(
            Observation::parse(&v)
                .unwrap()
                .may_action("fixture", Action::Restart)
        );
        assert!(
            !Observation::parse(&v)
                .unwrap()
                .may_action("fixture", Action::Connect)
        );
        v["servers"][0]["upstream"]["links"] = json!(2);
        assert!(
            !Observation::parse(&v)
                .unwrap()
                .may_action("fixture", Action::Restart)
        );
        v["servers"][0]["status"] = json!("disconnected");
        v["servers"][0]["maintenance"] = json!("connect");
        assert!(
            !Observation::parse(&v)
                .unwrap()
                .may_action("fixture", Action::Connect)
        );
        v["servers"][0].as_object_mut().unwrap().remove("upstream");
        assert!(
            Observation::parse(&v)
                .unwrap()
                .may_action("fixture", Action::Connect)
        );
        v["servers"][0]["maintenance"] = json!("unknown");
        assert!(
            !Observation::parse(&v)
                .unwrap()
                .may_action("fixture", Action::Connect)
        );
    }

    #[test]
    fn malformed_duplicate_or_inconsistent_observation_fails_closed() {
        for value in [
            json!({"schema":2,"available":true,"omitted":0,"servers":[]}),
            json!({"schema":1,"available":false,"omitted":1,"servers":[]}),
            json!({"schema":1,"available":true,"omitted":0,"servers":vec![state()["servers"][0].clone();201]}),
            json!({"schema":1,"available":true,"omitted":0,"servers":vec![state()["servers"][0].clone();2]}),
        ] {
            assert!(Observation::parse(&value).is_none());
        }
        let mut invalid = state();
        invalid["servers"][0]["name"] = json!("bad\nlabel");
        assert!(Observation::parse(&invalid).is_none());
        let mut invalid = state();
        invalid["servers"][0]["upstream"]["state"] = json!("failed");
        assert!(Observation::parse(&invalid).is_none());
    }
}
