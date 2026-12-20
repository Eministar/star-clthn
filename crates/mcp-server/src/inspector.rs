//! Single-use local Inspector jobs. Only the desktop can open a session.
//! The token never enters MCP, project data, or command line arguments.
use base64::{engine::general_purpose::STANDARD, Engine as _};
use clothing_core::{outfits, Engine};
use serde::Deserialize;
use serde_json::{json, Value};
use std::io::Read;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use uuid::Uuid;

const LIMIT: usize = 6 * 1024 * 1024;
const ADDRESS: &str = "127.0.0.1:47946";
static SESSION: Mutex<Option<Session>> = Mutex::new(None);
type Reply = Result<Value, String>;

struct Session {
    token: String,
    id: String,
    pending: Option<Job>,
    report: Option<Value>,
    image: Option<String>,
}
struct Job {
    created: Instant,
    sent: bool,
    data: Value,
}

fn uuid() -> String {
    Uuid::new_v4().simple().to_string()
}

fn active<T>(f: impl FnOnce(&mut Session) -> Result<T, String>) -> Result<T, String> {
    let mut lock = SESSION.lock().map_err(|_| "Inspector unavailable")?;
    let session = lock.as_mut().ok_or("Inspector offline")?;
    if session
        .pending
        .as_ref()
        .is_some_and(|job| job.created.elapsed() > Duration::from_secs(90))
    {
        let job = session.pending.take().unwrap();
        session.report = Some(json!({"id": job.data["id"], "status": "expired"}));
    }
    f(session)
}

pub fn status() -> Value {
    active(|s| {
        Ok(json!({
            "running": true, "pending":s.pending.as_ref().map(|j| &j.data),
            "sent": s.pending.as_ref().is_some_and(|j|j.sent),
            "report":s.report,"hasImage":s.image.is_some()
        }))
    })
    .unwrap_or_else(|_| json!({"running":false}))
}
pub fn image(id: &str) -> Result<String, String> {
    active(|s| {
        if s.report.as_ref().is_some_and(|v| v["id"] == id) {
            if let Some(img) = &s.image {
                return Ok(img.clone());
            }
        }
        Err("Screenshot unavailable".into())
    })
}

pub fn stop() -> Reply {
    SESSION.lock().map_err(|_| "Inspector unavailable")?.take();
    Ok(status())
}
pub fn start() -> Reply {
    let mut lock = SESSION.lock().map_err(|_| "Inspector unavailable")?;
    if lock.is_some() {
        return Err("Inspector already started".into());
    }
    let server = tiny_http::Server::http(ADDRESS).map_err(|e| e.to_string())?;
    let token = uuid() + &uuid();
    let id = uuid();
    *lock = Some(Session {
        token: token.clone(),
        id: id.clone(),
        pending: None,
        report: None,
        image: None,
    });
    std::thread::spawn(move || {
        while active(|s| Ok(s.id == id)).unwrap_or(false) {
            match server.recv_timeout(Duration::from_millis(150)) {
                Ok(Some(mut req)) => {
                    let answer = handle(&mut req, &id);
                    let (code, data) = match answer {
                        Ok(v) => (200, v.to_string()),
                        Err(code) => (code, "{}".into()),
                    };
                    let _ =
                        req.respond(tiny_http::Response::from_string(data).with_status_code(code));
                }
                Ok(None) => (),
                Err(_) => break,
            }
        }
        if let Ok(mut lock) = SESSION.lock() {
            if lock.as_ref().is_some_and(|s| s.id == id) {
                lock.take();
            }
        }
    });
    Ok(json!({"token":token}))
}

pub fn plan(engine: &Engine, input: Value) -> Reply {
    let session = active(|s| Ok(s.id.clone()))?;
    let action = input["action"].as_str().ok_or("action")?;
    let photo = input["photo"].as_bool().unwrap_or(false);
    let mut payload = json!({"action":action,"photo":photo});
    let mut snapshot = Value::Null;
    if action == "apply" || action == "check" {
        let project = engine.current().map_err(|e| e.to_string())?;
        if input["projectId"] != project.manifest().id {
            return Err("Project changed".into());
        }
        let picks: Vec<outfits::Pick> =
            serde_json::from_value(input["picks"].clone()).map_err(|e| e.to_string())?;
        let outfit = outfits::preview(&project, "Inspector", &picks).map_err(|e| e.to_string())?;
        snapshot = json!(outfit);
        let mut rows = vec![];
        for p in snapshot["parts"].as_array().ok_or("parts")? {
            let name = p["collection"].as_str().ok_or("collection")?;
            let slot = p["slotIndex"].as_u64().ok_or("slot")?;
            if !valid_name(name)
                || !matches!(p["kind"].as_str(), Some("prop" | "component"))
                || slot > if p["kind"] == "prop" { 12 } else { 11 }
                || p["drawable"].as_u64().is_none_or(|v| v > 65535)
                || !matches!(p["gender"].as_str(), Some("male" | "female"))
            {
                return Err("Invalid collection, gender, slot or drawable".into());
            }
            rows.push(
                json!({"prop":p["kind"]=="prop","slot":slot,"collection":name,
                "drawable":p["drawable"],"texture":p["textureIndex"].as_u64().unwrap_or(0)}),
            );
        }
        payload["gender"] = snapshot["parts"][0]["gender"].clone();
        payload["parts"] = json!(rows);
    } else if action != "inspect" {
        return Err("Unsupported inspector action".into());
    }
    Ok(json!({"session":session,"input": input,"payload":payload,"snapshot":snapshot}))
}

fn valid_name(s: &str) -> bool {
    s.len() <= 128
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_-.".contains(&c))
}

pub fn submit(engine: &Engine, planned: Value) -> Reply {
    if plan(engine, planned["input"].clone())? != planned {
        return Err("Session or outfit changed".into());
    }
    active(|s| {
        if planned["session"] != s.id {
            return Err("Session changed".into());
        }
        if s.pending.is_some() {
            return Err("One job already pending".into());
        }
        let mut data = planned["payload"].clone();
        data["id"] = json!(uuid());
        s.image = None;
        s.report = None;
        s.pending = Some(Job {
            created: Instant::now(),
            sent: false,
            data: data.clone(),
        });
        Ok(data)
    })
}

fn handle(req: &mut tiny_http::Request, id: &str) -> Result<Value, u16> {
    let auth = req
        .headers()
        .iter()
        .find(|h| h.field.equiv("Authorization"))
        .map(|h| h.value.as_str());
    if req.method() != &tiny_http::Method::Post
        || req.headers().iter().any(|h| h.field.equiv("Origin"))
        || !active(|s| Ok(id == s.id && auth == Some(format!("Bearer {}", s.token).as_str())))
            .unwrap_or(false)
    {
        return Err(403);
    }
    let result = matches!(req.url(), "/result");
    if !result && req.url() != "/next" {
        return Err(404);
    }
    let mut body = Vec::new();
    req.as_reader()
        .take(if result { LIMIT + 1 } else { 128 } as u64)
        .read_to_end(&mut body)
        .map_err(|_| 400u16)?;
    if body.len() > LIMIT {
        return Err(413);
    }
    let data: Value = serde_json::from_slice(&body).map_err(|_| 400u16)?;
    active(|s| {
        if id != s.id {
            return Err("Session changed".into());
        }
        s.receive(result, data)
    })
    .map_err(|_| 409)
}

#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Row {
    prop: bool,
    slot: u8,
    global: i32,
    drawable: i32,
    texture: i32,
    collection: String,
    count: u32,
    textures: u32,
}
impl Session {
    fn receive(&mut self, result: bool, mut data: Value) -> Reply {
        let job = self.pending.as_mut().ok_or("No pending job")?;
        if !result {
            if job.sent
                || data["action"] != job.data["action"]
                || data["photo"] != job.data["photo"]
            {
                return Err("Not authorized for this job".into());
            }
            job.sent = true;
            return Ok(job.data.clone());
        }
        if !job.sent || data["id"] != job.data["id"] {
            return Err("Unexpected result".into());
        }
        let state = data["status"].as_str().ok_or("status")?.to_owned();
        if !matches!(
            state.as_str(),
            "ok" | "unsupported_ped"
                | "wrong_gender"
                | "invalid_variation"
                | "mismatch"
                | "native_error"
                | "model_changed"
                | "timeout"
        ) {
            return Err("Invalid status".into());
        }
        let rows: Vec<Row> = if data["rows"].is_null() {
            vec![]
        } else {
            serde_json::from_value(data["rows"].take()).map_err(|_| "Invalid rows")?
        };
        if rows.len() > 32
            || rows
                .iter()
                .any(|r| !valid_name(&r.collection) || r.slot > 12)
        {
            return Err("Invalid slot data".into());
        }
        let image = if job.data["photo"] == true {
            data["image"]
                .as_str()
                .and_then(|i| i.strip_prefix("data:image/png;base64,"))
                .filter(|b| {
                    STANDARD.decode(b).is_ok_and(|bytes| {
                        bytes.starts_with(b"\x89PNG\r\n\x1a\n")
                            && bytes.len() >= 24
                            && [16, 20].iter().all(|&i| {
                                (1..=8192).contains(&u32::from_be_bytes(
                                    bytes[i..i + 4].try_into().unwrap(),
                                ))
                            })
                    })
                })
                .map(str::to_owned)
        } else {
            None
        };
        let gender = match data["gender"].as_str() {
            Some("male") => "male",
            Some("female") => "female",
            _ => "unknown",
        };
        if state == "ok" {
            if gender == "unknown" {
                return Err("Missing gender".into());
            }
            let mut seen = std::collections::HashSet::new();
            for r in &rows {
                let absent = r.prop && r.global == -1 && r.drawable == -1 && r.texture == -1;
                if !seen.insert((r.prop, r.slot))
                    || (!absent
                        && (r.global < 0
                            || r.drawable < 0
                            || r.texture < 0
                            || r.texture as u32 >= r.textures))
                {
                    return Err("Invalid or duplicate variation".into());
                }
            }
            if job.data["action"] == "inspect" {
                if seen.len() != 17
                    || !(0..12).all(|s| seen.contains(&(false, s)))
                    || ![0, 1, 2, 6, 7].iter().all(|s| seen.contains(&(true, *s)))
                {
                    return Err("Missing slot".into());
                }
            } else {
                let parts = job.data["parts"].as_array().ok_or("Missing parts")?;
                if job.data["gender"] != gender
                    || parts.is_empty()
                    || rows.len() != parts.len()
                    || !parts.iter().zip(&rows).all(|(p, r)| {
                        p["slot"] == r.slot
                            && p["prop"] == r.prop
                            && p["collection"] == r.collection
                            && p["drawable"] == r.drawable
                            && p["texture"] == r.texture
                            && (r.drawable as u32) < r.count
                    })
                {
                    return Err("Unexpected test result".into());
                }
            }
        }
        self.report = Some(
            json!({"id":data["id"],"status":state,"gender":gender,"rows":rows,"requested":job.data,"failedPart":data["failedPart"].as_u64()}),
        );
        self.image = image;
        self.pending = None;
        Ok(json!({"accepted":true}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_shot_action_photo_and_result_correlation() {
        let mut s = Session {
            token: uuid(),
            id: uuid(),
            image: None,
            report: None,
            pending: Some(Job {
                created: Instant::now(),
                sent: false,
                data: json!({"action":"apply","photo":false,"id":"job","gender":"female","parts":[{"slot":6,"prop":false,"collection":"test","drawable":2,"texture":1}]}),
            }),
        };
        let auth = json!({"action":"apply","photo":false});
        assert!(s
            .receive(false, json!({"action":"inspect","photo":false}))
            .is_err());
        assert!(s
            .receive(false, json!({"action":"apply","photo":true}))
            .is_err());
        assert!(s.receive(true, json!({"id":"job","status":"ok"})).is_err());
        assert!(s.receive(false, auth.clone()).is_ok());
        assert!(s.receive(false, auth).is_err());
        assert!(s
            .receive(true, json!({"id":"other","status":"ok"}))
            .is_err());
        assert!(s
            .receive(
                true,
                json!({"id":"job","status":"ok","rows":[{"command":"quit"}]})
            )
            .is_err());
        assert!(s
            .receive(true, json!({"id":"job","status":"ok","image":"invalid"}))
            .is_err());
        let mut result = json!({"id":"job","status":"ok","gender":"female","rows":[{"slot":6,"prop":false,"global":77,"drawable":2,"collection":"test","texture":1,"count":3,"textures":2}]});
        result["rows"][0]["slot"] = json!(7);
        assert!(s.receive(true, result.clone()).is_err());
        result["rows"][0]["slot"] = json!(6);
        assert!(s.receive(true, result).is_ok());
        assert!(s.image.is_none());
        assert!(s.receive(true, json!({"id":"job","status":"ok"})).is_err());
    }
}
