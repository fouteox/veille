//! What the Laravel package does: sends the entries on the socket, and counts those it could not send.
use serde_json::{Value, json};
use std::{
    fs::File,
    io::{self, Write},
    os::unix::net::UnixStream,
    path::PathBuf,
    sync::LazyLock,
    time::{SystemTime, UNIX_EPOCH},
};
use veille_protocol::testing::unhex;

/// The queries of one entry.
pub const QUERIES: u32 = 3;

static PROTOCOL: LazyLock<Value> =
    LazyLock::new(|| serde_json::from_str(include_str!("../../../../protocol/v1.json")).unwrap());

/// The message pack of a shared vector, without its length.
pub fn vector(group: &str, name: &str) -> Vec<u8> {
    let bytes = unhex(PROTOCOL[group][name].as_str().unwrap()).unwrap();
    let length = if group == "stream_vectors" { 2 } else { 0 };
    bytes[length..].to_vec()
}

/// A shared vector with other values, after its length.
fn frame(vector_name: &str, values: &Value) -> Vec<u8> {
    let mut fields: Vec<Value> =
        rmp_serde::from_slice(&vector("stream_vectors", vector_name)).unwrap();
    let names = PROTOCOL["arrays"][fields[1].to_string()]
        .as_array()
        .unwrap();
    for (name, value) in values.as_object().unwrap() {
        let index = names.iter().position(|known| known == name).unwrap();
        fields[index] = value.clone();
    }
    let body = rmp_serde::to_vec(&fields).unwrap();
    [&u16::try_from(body.len()).unwrap().to_be_bytes()[..], &body].concat()
}

/// The entry of a shared vector, now and with this name, followed by its queries.
fn entry(vector_name: &str, label: &str) -> Vec<u8> {
    entry_with(vector_name, label, &json!({}))
}

fn entry_with(vector_name: &str, label: &str, others: &Value) -> Vec<u8> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    let id = u64::try_from(now.as_nanos()).unwrap();
    let common = |values: Value| {
        let mut all = json!({"trace_id": id, "entry_id": id,
            "start_us": id / 1000});
        let values = values.as_object().unwrap().clone();
        all.as_object_mut().unwrap().extend(values);
        all
    };
    let key = label
        .bytes()
        .fold(7, |key, byte| key * 31 % 1_000_003 + u64::from(byte));
    let mut request = common(
        json!({"label": label, "key": key, "flags": PROTOCOL["bits"]["kept"],
            "query_count": QUERIES, "query_us": 6}),
    );
    request
        .as_object_mut()
        .unwrap()
        .extend(others.as_object().unwrap().clone());
    let query = others
        .get("start_us")
        .map_or(json!({}), |start| json!({"start_us": start}));
    let query = frame("query_first", &common(query));
    [frame(vector_name, &request), query.repeat(QUERIES as usize)].concat()
}

/// Says which application sends the frames that follow.
fn name(application: &str) -> Vec<u8> {
    frame("application", &json!({"application": application}))
}

pub struct Agent {
    pub socket: PathBuf,
}

impl Agent {
    /// Sends one entry on its own connection, as a PHP process does. Counts it as lost if nobody listens.
    pub fn send(&self, route: &str) -> bool {
        let sent = self.write(&entry("entry", route));
        if sent.is_err() {
            self.lose(1 + QUERIES).unwrap();
        }
        sent.is_ok()
    }

    /// A route whose entry has other values too.
    pub fn send_with(&self, route: &str, values: &Value) {
        self.write(&entry_with("entry", route, values)).unwrap();
    }

    /// A route whose entry has other values too, with a line of the log.
    pub fn send_logged(&self, route: &str, values: &Value, line: &Value) {
        let frames = [entry_with("entry", route, values), frame("log", line)];
        self.write(&frames.concat()).unwrap();
    }

    /// A line of the log, outside of any entry.
    pub fn log(&self, line: &Value) {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        let mut values = json!({"start_us": u64::try_from(now.as_micros()).unwrap()});
        let others = line.as_object().unwrap().clone();
        values.as_object_mut().unwrap().extend(others);
        self.write(&frame("line", &values)).unwrap();
    }

    /// The same, from an application that says its name.
    pub fn send_from(&self, application: &str, route: &str) {
        self.write(&[name(application), entry("entry", route)].concat())
            .unwrap();
    }

    pub fn fail_job(&self, name: &str) {
        self.write(&entry("job", name)).unwrap();
    }

    pub fn fail_job_from(&self, application: &str, job: &str) {
        self.write(&[name(application), entry("job", job)].concat())
            .unwrap();
    }

    pub fn write(&self, bytes: &[u8]) -> io::Result<()> {
        UnixStream::connect(&self.socket)?.write_all(bytes)
    }

    pub fn lose(&self, events: u32) -> io::Result<()> {
        let mut path = self.socket.clone();
        path.as_mut_os_string().push(".lost");
        let mut file = File::options().append(true).open(path)?;
        file.lock_shared()?;
        file.write_all(&events.to_be_bytes())
    }
}
