//! Getting a song from the server, and telling a "no" from a "not yet". A server that is just downloading a song,
//! replacing its file or reading through its folders answers with an error too, and only what it says tells which it is.
use crate::{api::*, find::fold};
use serde_json::Value;
use std::{io::{self, Read}, time::{Duration, Instant}};
use ureq::{Body, http::Response};

/// What stands in the way of a song.
#[derive(Debug, PartialEq)]
enum No {
    /// The server doesn't want to, and why.
    Refused(String),
    /// It doesn't know the song by this number, or no longer.
    Unknown,
    /// It can't right now. What it said about that, if it was more than "error".
    Later(String),
    /// It couldn't be asked at all.
    Lost(String),
}

/// How long a song that isn't there gets: when nothing is going on at the server, and when it is reading through its folders.
const SHORT: Duration = Duration::from_secs(12);
const LONG: Duration = Duration::from_secs(90);
/// How often a download is asked for. Each time the server can take minutes to answer.
const TRIES: u32 = 3;

/// A value out of an XML answer, for servers that send one no matter what they are asked for.
fn xml(t: &str, name: &str) -> Option<String> { let t = &t[t.find("<error")?..]; let t = &t[t.find(&format!(" {name}=\""))? + name.len() + 3..]; Some(t[..t.find('"')?].to_owned()) }
/// Something a server said, short and plain enough to show.
fn plain(s: &str) -> String {
    let s: String = s.trim().chars().map(|c| if c.is_whitespace() { ' ' } else { c }).filter(|c| !c.is_control()).collect(); let s = s.strip_prefix("Failed to stream: ").unwrap_or(&s).trim();
    if s.to_ascii_lowercase().starts_with("internal server error") { return String::new() } if s.chars().count() > 110 { s.chars().take(108).collect::<String>().trim_end().to_owned() + "…" } else { s.to_owned() }
}
fn no(code: u16, body: &[u8]) -> No {
    let v: Value = serde_json::from_slice(body).unwrap_or_default(); let e = &v["subsonic-response"]["error"]; let text = if v.is_null() { String::from_utf8_lossy(body) } else { "".into() };
    let said = plain(&[&e["message"], &v["error"], &v["error"]["message"], &v["message"]].into_iter().find_map(|x| x.as_str().map(str::to_owned)).or_else(|| xml(&text, "message")).unwrap_or_default());
    match (e["code"].as_i64().or_else(|| xml(&text, "code")?.parse().ok()), code) {
        (Some(40..=44), _) | (None, 401 | 407) => No::Refused("Your sign-in no longer works there. Sign out in Settings, then sign in again.".into()),
        (Some(50), _) | (None, 403) => No::Refused("Your account isn't allowed to play it.".into()),
        (Some(20 | 30 | 60), _) => No::Refused(said),
        (Some(70), _) | (None, 404 | 410) => No::Unknown,
        _ => No::Later(said),
    }
}
/// Whether an answer is words where there should be music.
fn words(r: &Response<Body>) -> bool { r.status().as_u16() >= 400 || r.headers().get("content-type").and_then(|v| v.to_str().ok()).is_some_and(|k| ["json", "xml", "text/"].iter().any(|w| k.contains(w))) }
fn read(mut r: Response<Body>) -> No { let code = r.status().as_u16(); no(code, &r.body_mut().with_config().limit(1 << 20).read_to_vec().unwrap_or_default()) }

impl Api {
    fn once(&self, url: &str, far: bool) -> Result<Response<Body>, No> {
        let r = match self.ask(url, far) { Ok(r) => r, Err(ureq::Error::Timeout(_)) if far => return Err(No::Later(String::new())), Err(e) => return Err(No::Lost(friendly(e))) };
        if words(&r) { Err(read(r)) } else { Ok(r) }
    }
    /// The library's own copy of a song under another number. A file that was replaced, moved or only just downloaded gets a new one.
    fn again(&self, x: &Song) -> Option<Song> {
        let like = |y: &Song| y.id != x.id && !outside(&y.id) && fold(&y.title) == fold(&x.title) && fold(&y.artist) == fold(&x.artist) && (y.secs - x.secs).abs() <= 3.0;
        self.search(&x.title, 0, 30).ok()?.songs.iter().find(|y| like(y)).map(|y| (**y).clone())
    }
    /// Opens a song, and says how many kilobits a second it was converted to, if it was. `late` is told when the song
    /// isn't ready yet, and `stop` whether anyone still wants it.
    pub fn bring(&self, song: &Song, mp3: bool, late: &dyn Fn(), stop: &dyn Fn() -> bool) -> R<(Response<Body>, Option<u32>)> { self.bring_in(song, mp3, late, stop, (SHORT, LONG, Duration::from_secs(1))) }
    fn bring_in(&self, song: &Song, mp3: bool, late: &dyn Fn(), stop: &dyn Fn() -> bool, (short, long, beat): (Duration, Duration, Duration)) -> R<(Response<Body>, Option<u32>)> {
        let far = self.downloads_on_demand(song); let title = &song.title; let began = Instant::now(); let mut x = song.clone(); let mut n = 0;
        loop {
            let (url, rate) = self.stream(&x, mp3); let why = match self.once(&url, far) { Ok(r) => return Ok((r, rate)), Err(No::Lost(e)) => return Err(e), Err(No::Refused(s)) => return Err(format!("Your server won't let me play \"{title}\". {s}").trim_end().to_owned()), Err(e) => e };
            n += 1; late(); if stop() { return Err(String::new()) }
            // Asked the first time, and then now and again, since it may have been added in the meantime.
            if n % 3 == 1 && let Some(y) = self.again(&x) { x = y; if n < 8 { continue } }
            let busy = self.scanning();
            // A download that failed for a reason won't work for long. Without one, the song may be there already and the library not know yet.
            let over = match &why { No::Later(s) if far && !s.is_empty() => n >= TRIES, _ => (!far || n >= TRIES) && began.elapsed() >= if busy { long } else { short } }; if over {
                let say = |a: String, s: String| if s.is_empty() { a } else { format!("{a} It said: {s}") };
                return Err(match why {
                    No::Later(s) if far && (!busy || !s.is_empty()) => if s.is_empty() { format!("Your server couldn't get \"{title}\" just now. Give it another try in a moment.") } else { say(format!("Your server couldn't get \"{title}\"."), s) },
                    _ if busy => format!("Your server is still reading its music folder. \"{title}\" should play as soon as that's done."),
                    No::Later(s) => say(format!("Your server can't open \"{title}\" right now."), s),
                    _ => format!("I can't find \"{title}\" on your server any more."),
                })
            }
            let until = Instant::now() + beat * n.min(3) * if far { 3 } else { 1 }; while Instant::now() < until { if stop() { return Err(String::new()) } std::thread::sleep(beat / 10) }
        }
    }
    /// Has the server add a song to its library, without playing it.
    pub fn keep(&self, song: &Song) -> R<()> {
        // Some versions stop downloading when nobody listens to the end.
        let (mut r, _) = self.bring(song, false, &|| (), &|| false)?; let n = io::copy(&mut r.body_mut().with_config().limit(BIGGEST).reader().take(BIGGEST), &mut io::sink()).map_err(|_| format!("The connection dropped while I was getting \"{}\".", song.title))?;
        if n == 0 { return Err(format!("Your server couldn't get \"{}\".", song.title)) } Ok(())
    }
    /// Why a file can't be saved on this computer, if the answer isn't one.
    pub fn no_file(r: Response<Body>, title: &str) -> R<Response<Body>> {
        if !words(&r) { return Ok(r) } Err(match read(r) { No::Refused(_) => "Your server doesn't allow downloads.".into(), No::Unknown => format!("I can't find \"{title}\" on your server any more."), No::Later(s) | No::Lost(s) => format!("Your server couldn't send \"{title}\". {s}").trim_end().to_owned() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Server;
    use std::{io::{BufRead, BufReader, Write}, net::TcpListener, sync::{Arc, Mutex, atomic::{AtomicUsize, Ordering::Relaxed}}};

    const JSON: &str = "application/json";
    fn failed(code: u32, m: &str) -> (u16, &'static str, String) { (200, JSON, format!(r#"{{"subsonic-response":{{"status":"failed","error":{{"code":{code},"message":"{m}"}}}}}}"#)) }
    fn music() -> (u16, &'static str, String) { (200, "audio/mpeg", "music".into()) }
    /// A server that answers as it is told: by what is asked for, and how often it was asked for that.
    fn server(f: impl Fn(&str, usize) -> (u16, &'static str, String) + Send + 'static) -> (Api, Arc<Mutex<Vec<String>>>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap(); let base = format!("http://{}", l.local_addr().unwrap()); let log = Arc::new(Mutex::new(vec![])); let seen = log.clone();
        std::thread::spawn(move || for s in l.incoming() {
            let mut s = s.unwrap(); let mut r = BufReader::new(s.try_clone().unwrap()); let mut first = String::new(); r.read_line(&mut first).unwrap(); loop { let mut h = String::new(); r.read_line(&mut h).unwrap(); if h.trim().is_empty() { break } }
            let path = first.split(' ').nth(1).unwrap(); let what = path.trim_start_matches("/rest/").split('?').next().unwrap(); let id = path.split("&id=").nth(1).map_or("", |x| x.split('&').next().unwrap()); let ask = if id.is_empty() { what.to_owned() } else { format!("{what} {id}") };
            let n = { let mut v = seen.lock().unwrap(); v.push(ask.clone()); v.iter().filter(|x| **x == ask).count() }; let (code, kind, body) = f(&ask, n); let _ = write!(s, "HTTP/1.1 {code} X\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        });
        (Api::new(Server { base, user: "u".into(), ..Default::default() }, String::new(), Default::default()), log)
    }
    fn song(id: &str) -> Song { Song { id: id.into(), title: "みなごろし - Minagoroshi".into(), artist: "Ado".into(), secs: 126.0, suffix: "mp3".into(), ..Default::default() } }
    const QUICK: (Duration, Duration, Duration) = (Duration::from_millis(150), Duration::from_secs(5), Duration::from_millis(10));
    fn play(a: &Api, id: &str) -> (Result<String, String>, usize) { let n = AtomicUsize::new(0); let r = a.bring_in(&song(id), false, &|| { n.fetch_add(1, Relaxed); }, &|| false, QUICK).map(|mut r| r.0.body_mut().read_to_string().unwrap()); (r, n.into_inner()) }
    fn scan(on: bool) -> (u16, &'static str, String) { (200, JSON, format!(r#"{{"subsonic-response":{{"status":"ok","scanStatus":{{"scanning":{on}}}}}}}"#)) }
    fn found(id: &str, artist: &str) -> (u16, &'static str, String) { (200, JSON, format!(r#"{{"subsonic-response":{{"status":"ok","searchResult3":{{"song":[{{"id":"{id}","title":"みなごろし - Minagoroshi","artist":"{artist}","duration":127}}]}}}}}}"#)) }

    #[test]
    fn only_a_refusal_is_called_one() {
        let of = |c: u16, b: &str| no(c, b.as_bytes()); let sub = |c: u32, m: &str| failed(c, m).2;
        assert!(matches!(of(200, &sub(40, "Wrong username or password")), No::Refused(_)) && matches!(of(200, &sub(50, "no")), No::Refused(_)) && matches!(of(401, ""), No::Refused(_)) && matches!(of(403, "{}"), No::Refused(_)));
        // What Navidrome says about a song it no longer knows, and about one whose file is being replaced.
        assert_eq!(of(200, &sub(70, "data not found")), No::Unknown); assert_eq!(of(200, &sub(0, "Internal Server Error")), No::Later(String::new()));
        // Octo-Fiesta, Jellyfin, something in between, and a server that only speaks XML.
        assert_eq!(of(500, r#"{"error":"Failed to stream: No source has it"}"#), No::Later("No source has it".into())); assert_eq!(of(404, ""), No::Unknown); assert_eq!(of(502, "<html>Bad gateway</html>"), No::Later(String::new()));
        assert_eq!(of(200, r#"<subsonic-response status="failed"><error code="70" message="gone"/></subsonic-response>"#), No::Unknown); assert_eq!(of(200, r#"<subsonic-response status="failed"><error code="0" message="busy"/></subsonic-response>"#), No::Later("busy".into())); assert_eq!(of(200, "<error"), No::Later(String::new()));
        let long = plain(&format!("a\n\u{7}{}", "é".repeat(500))); assert!(long.chars().count() <= 110 && long.starts_with("a é"));
    }
    #[test]
    fn a_song_that_isnt_ready_is_waited_for() {
        let (a, _) = server(|q, n| match q { "stream 1" if n < 4 => failed(0, "Internal Server Error"), "stream 1" => music(), "getScanStatus" => scan(true), _ => found("1", "Ado") }); let (r, late) = play(&a, "1"); assert_eq!((r.unwrap().as_str(), late), ("music", 3));
        // One that is there at once isn't late, and nothing else is asked.
        let (a, log) = server(|_, _| music()); let (r, late) = play(&a, "1"); assert_eq!((r.unwrap().as_str(), late, log.lock().unwrap().len()), ("music", 0, 1));
        // A download the server gave up on gets another go.
        let (a, _) = server(|q, n| match q { "stream ext-yt-song-9" if n < 3 => (500, JSON, r#"{"error":"Failed to stream: busy"}"#.into()), "stream ext-yt-song-9" => music(), "getScanStatus" => scan(false), _ => found("ext-yt-song-9", "Ado") }); assert_eq!(play(&a, "ext-yt-song-9").0.unwrap(), "music"); a.keep(&song("ext-yt-song-9")).unwrap();
        // And one that is downloaded, but that the library is only just reading in, gets as long as that takes.
        let (a, _) = server(|q, n| match q { "stream ext-yt-song-8" if n < 6 => failed(0, "Internal Server Error"), "stream ext-yt-song-8" => music(), "getScanStatus" => scan(true), _ => found("ext-yt-song-8", "Ado") }); assert_eq!(play(&a, "ext-yt-song-8").0.unwrap(), "music");
    }
    #[test]
    fn a_song_with_a_new_number_is_found() {
        let (a, log) = server(|q, _| match q { "stream old" => failed(70, "data not found"), "stream new" => music(), _ => found("new", "Ado") }); assert_eq!(play(&a, "old").0.unwrap(), "music"); assert_eq!(*log.lock().unwrap(), ["stream old", "search3", "stream new"]);
        // Somebody else's song of the same name is not it.
        let (a, _) = server(|q, _| match q { "stream old" => failed(70, "data not found"), "getScanStatus" => scan(false), _ => found("new", "Somebody") }); assert_eq!(play(&a, "old").0.unwrap_err(), "I can't find \"みなごろし - Minagoroshi\" on your server any more.");
    }
    #[test]
    fn it_says_what_is_wrong() {
        let (a, log) = server(|_, _| failed(50, "not authorized")); assert_eq!(play(&a, "1").0.unwrap_err(), "Your server won't let me play \"みなごろし - Minagoroshi\". Your account isn't allowed to play it."); assert_eq!(log.lock().unwrap().len(), 1);
        let (a, log) = server(|q, _| match q { "getScanStatus" => scan(false), "search3" => found("x", "Somebody"), _ => (500, JSON, r#"{"error":"Failed to stream: No source has it"}"#.into()) }); assert_eq!(play(&a, "ext-yt-song-9").0.unwrap_err(), "Your server couldn't get \"みなごろし - Minagoroshi\". It said: No source has it"); assert_eq!(log.lock().unwrap().iter().filter(|x| x.starts_with("stream")).count(), 3);
        let (a, _) = server(|q, _| match q { "getScanStatus" => scan(false), "search3" => found("x", "Somebody"), _ => failed(0, "Internal Server Error") }); assert_eq!(play(&a, "1").0.unwrap_err(), "Your server can't open \"みなごろし - Minagoroshi\" right now.");
    }
}
