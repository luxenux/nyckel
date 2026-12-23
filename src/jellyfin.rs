//! The Jellyfin side of `Api`. Sticks to calls that exist from 10.9 through 12, and to the sign-in
//! header that Jellyfin 12 still accepts. Artists and genres are read off the albums, because the
//! calls that used to list them are being retired.
use crate::{api::*, find::fold, lyrics::{self, Lyrics}};
use serde_json::{Value, json};
use std::sync::Arc;

const TICKS: f64 = 10_000_000.0;
const ALBUM: &str = "fields=Genres,DateCreated,ChildCount,CumulativeRunTimeTicks,ProviderIds";
const SONG: &str = "fields=Genres,MediaSources";

pub fn identity(a: &Api) -> String {
    let t = if a.server.token.is_empty() { String::new() } else { format!(", Token=\"{}\"", a.server.token) };
    format!("MediaBrowser Client=\"Nyckel\", Device=\"Desktop\", DeviceId=\"{}\", Version=\"{}\"{t}", a.device, env!("CARGO_PKG_VERSION"))
}
fn call(a: &Api, method: &str, path: &str, body: Option<Value>) -> R<Value> {
    let post = method == "POST"; let b = body.map(|b| b.to_string()).or(post.then(String::new)); let head: &[(&str, &str)] = if post { &[("Content-Type", "application/json")] } else { &[] };
    let b = a.send(method, &format!("{}{path}", a.server.base), head, b)?.body_mut().with_config().limit(256 << 20).read_to_vec().map_err(friendly)?;
    if b.is_empty() { return Ok(Value::Null) } serde_json::from_slice(&b).map_err(|_| "That address answered, but not like a Jellyfin server.".into())
}
fn get(a: &Api, path: &str) -> R<Value> { call(a, "GET", path, None) }
fn items(a: &Api, args: &str) -> R<Value> { get(a, &format!("/Items?userId={}&recursive=true&enableTotalRecordCount=false&{args}", a.server.uid)) }
fn songs_of(v: R<Value>) -> R<Vec<Arc<Song>>> { Ok(list(&v?, "Items").filter(|v| v["Type"].as_str().is_none_or(|t| t == "Audio")).map(song).collect()) }

pub fn sign_in(a: &mut Api, pass: &str) -> R<()> {
    let v = call(a, "POST", "/Users/AuthenticateByName", Some(json!({ "Username": a.server.user, "Pw": pass }))).map_err(|e| if e.starts_with("Your sign-in") { "Wrong username or password.".into() } else { e })?;
    a.server.token = s(&v, "AccessToken"); a.server.uid = s(&v["User"], "Id"); let name = s(&v["User"], "Name"); if !name.is_empty() { a.server.user = name }
    if a.server.token.is_empty() || a.server.uid.is_empty() { return Err("The server didn't accept the sign-in.".into()) } Ok(())
}

fn first(v: &Value, k: &str) -> (String, String) { list(v, k).next().map(|x| (s(x, "Id"), s(x, "Name"))).unwrap_or_default() }
fn ticks(v: &Value) -> f64 { v.as_f64().unwrap_or(0.0) / TICKS }
fn album(v: &Value) -> Arc<Album> {
    let (aid, an) = { let x = first(v, "AlbumArtists"); if x.0.is_empty() { first(v, "ArtistItems") } else { x } }; let id = s(v, "Id"); let secs = ticks(&v["CumulativeRunTimeTicks"]).max(ticks(&v["RunTimeTicks"]));
    Arc::new(Album { mbid: s(&v["ProviderIds"], "MusicBrainzAlbum"), name: s(v, "Name"), artist: if an.is_empty() { s(v, "AlbumArtist") } else { an }, artist_id: aid, cover: if v["ImageTags"]["Primary"].is_string() { id.clone() } else { String::new() }, year: n(v, "ProductionYear"), songs: n(v, "ChildCount").max(n(v, "SongCount")), secs: secs as u32, created: s(v, "DateCreated"), genres: list(v, "Genres").filter_map(|g| g.as_str().map(str::to_owned)).collect(), starred: v["UserData"]["IsFavorite"] == true, rating: 0, id })
}
fn song(v: &Value) -> Arc<Song> {
    let id = s(v, "Id"); let aid = s(v, "AlbumId"); let artist = list(v, "Artists").filter_map(Value::as_str).collect::<Vec<_>>().join(", "); let by = { let x = first(v, "ArtistItems"); if x.0.is_empty() { first(v, "AlbumArtists") } else { x } }; let g = |k: &str| v[k].as_f64().unwrap_or(0.0) as f32;
    let kind = Some(s(v, "Container")).filter(|c| !c.is_empty()).or_else(|| list(v, "MediaSources").next().map(|m| s(m, "Container"))).unwrap_or_default();
    Arc::new(Song { title: s(v, "Name"), artist: if artist.is_empty() { s(v, "AlbumArtist") } else { artist }, artist_id: by.0, album: s(v, "Album"), cover: if v["AlbumPrimaryImageTag"].is_string() && !aid.is_empty() { aid.clone() } else if v["ImageTags"]["Primary"].is_string() { id.clone() } else { String::new() }, album_id: aid, secs: ticks(&v["RunTimeTicks"]) as f32, track: n(v, "IndexNumber"), starred: v["UserData"]["IsFavorite"] == true, suffix: kind.split(',').next().unwrap_or("").to_owned(), gain: g("NormalizationGain"), album_gain: if v["AlbumNormalizationGain"].is_number() { g("AlbumNormalizationGain") } else { g("NormalizationGain") }, genre: list(v, "Genres").next().and_then(Value::as_str).unwrap_or("").to_owned(), entry: s(v, "PlaylistItemId"), id, ..Default::default() })
}

pub fn all_albums(a: &Api) -> R<Vec<Arc<Album>>> { let mut out = vec![]; loop { let v = items(a, &format!("includeItemTypes=MusicAlbum&{ALBUM}&sortBy=SortName&startIndex={}&limit=500", out.len()))?; let page: Vec<_> = list(&v, "Items").map(album).collect(); let k = page.len(); out.extend(page); if k < 500 { return Ok(out) } } }
pub fn album_ids(a: &Api, kind: &str, k: u32) -> R<Vec<String>> {
    if kind == "newest" { return Ok(list(&items(a, &format!("includeItemTypes=MusicAlbum&sortBy=DateCreated&sortOrder=Descending&limit={k}"))?, "Items").map(|v| s(v, "Id")).collect()) }
    // Plays are recorded on songs, so walk back through those and keep each album once.
    let v = items(a, &format!("includeItemTypes=Audio&filters=IsPlayed&sortBy=DatePlayed&sortOrder=Descending&limit={}", k * 8))?; let mut out: Vec<String> = vec![]; for x in list(&v, "Items") { let i = s(x, "AlbumId"); if !i.is_empty() && !out.contains(&i) { out.push(i) } } out.truncate(k as usize); Ok(out)
}
pub fn album_songs(a: &Api, id: &str) -> R<Vec<Arc<Song>>> { songs_of(items(a, &format!("parentId={}&includeItemTypes=Audio&{SONG}&sortBy=ParentIndexNumber,IndexNumber,SortName", enc(id)))) }
/// By `Name`: a song's `SortName` starts with its track number.
pub fn songs(a: &Api, at: usize, k: usize) -> R<Vec<Arc<Song>>> { songs_of(items(a, &format!("includeItemTypes=Audio&{SONG}&sortBy=Name,Album&startIndex={at}&limit={k}"))) }
/// Songs this account has played.
pub fn counts(a: &Api) -> R<Vec<Count>> {
    collect_counts(|at, k| Ok(list(&items(a, &format!("includeItemTypes=Audio&filters=IsPlayed&enableUserData=true&fields=Genres,MediaSources,DateCreated&sortBy=DatePlayed,SortName&sortOrder=Descending&startIndex={at}&limit={k}"))?, "Items").map(|v| {
        let (song, by) = (song(v), first(v, "ArtistItems").1); Count { by: if by.is_empty() { song.artist.clone() } else { by }, song, year: n(v, "ProductionYear"), plays: n(&v["UserData"], "PlayCount"), last: s(&v["UserData"], "LastPlayedDate"), added: s(v, "DateCreated") }
    }).collect()))
}
pub fn random(a: &Api, k: u32) -> R<Vec<Arc<Song>>> { songs_of(items(a, &format!("includeItemTypes=Audio&{SONG}&sortBy=Random&limit={k}"))) }
pub fn starred(a: &Api) -> R<Vec<Arc<Song>>> { songs_of(items(a, &format!("includeItemTypes=Audio&{SONG}&filters=IsFavorite&sortBy=Name,Album"))) }
fn genre_filter(a: &Api, name: &str) -> String {
    let v = get(a, &format!("/Genres?userId={}&includeItemTypes=Audio,MusicAlbum", a.server.uid)).unwrap_or_default(); let id = list(&v, "Items").find(|g| s(g, "Name").eq_ignore_ascii_case(name)).map(|g| s(g, "Id"));
    id.map_or_else(|| format!("genres={}", enc(name)), |i| format!("genreIds={}", enc(&i)))
}
pub fn genre_songs(a: &Api, name: &str, k: u32) -> R<Vec<Arc<Song>>> {
    let filter = genre_filter(a, name);
    songs_of(items(a, &format!("includeItemTypes=Audio&{SONG}&{filter}&sortBy=Random&limit={k}")))
}
pub fn all_genre_songs(a: &Api, name: &str) -> R<Vec<Arc<Song>>> {
    let filter = genre_filter(a, name);
    crate::api::collect_songs(|offset, count| {
        songs_of(items(a, &format!("includeItemTypes=Audio&{SONG}&{filter}&sortBy=Name,Album&startIndex={offset}&limit={count}")))
    })
}
pub fn similar(a: &Api, id: &str) -> R<Vec<Arc<Song>>> { songs_of(get(a, &format!("/Items/{}/InstantMix?userId={}&limit=50&{SONG}", enc(id), a.server.uid))) }
pub fn search(a: &Api, q: &str, from: usize, k: usize) -> R<Found> {
    let ask = |kind: &str, f: &str| items(a, &format!("includeItemTypes={kind}&searchTerm={}&startIndex={from}&limit={k}&{f}", enc(q)));
    let artists: Vec<Artist> = ask("MusicArtist", "fields=ChildCount").map(|v| list(&v, "Items").map(artist).collect()).unwrap_or_default();
    let albums: Vec<_> = list(&ask("MusicAlbum", ALBUM)?, "Items").map(album).collect(); let mut songs = songs_of(ask("Audio", SONG))?;
    let more = [songs.len() >= k, albums.len() >= k, artists.len() >= k];
    // Jellyfin only looks at titles, so the songs of an artist asked for by name have to be added.
    if from == 0 && let Some(x) = artists.iter().find(|x| fold(&x.name) == fold(q)) {
        let by = songs_of(items(a, &format!("includeItemTypes=Audio&artistIds={}&limit={k}&{SONG}", enc(&x.id)))).unwrap_or_default();
        songs.extend(by.into_iter().filter(|s| !songs.iter().any(|t| t.id == s.id)).collect::<Vec<_>>())
    }
    Ok(Found { artists, albums, songs, more })
}
fn artist(v: &Value) -> Artist { let id = s(v, "Id"); Artist { name: s(v, "Name"), albums: n(v, "AlbumCount"), cover: if v["ImageTags"]["Primary"].is_string() { id.clone() } else { String::new() }, id } }
pub fn visit(a: &Api, id: &str) -> R<Visitor> {
    let by = |kind: &str, f: &str| items(a, &format!("includeItemTypes={kind}&artistIds={}&limit=200&{f}", enc(id)));
    let name = s(&get(a, &format!("/Items/{}?userId={}", enc(id), a.server.uid))?, "Name");
    Ok((name, list(&by("MusicAlbum", ALBUM)?, "Items").map(album).collect(), songs_of(by("Audio", SONG))?))
}
pub fn star(a: &Api, id: &str, on: bool) -> R<()> { call(a, if on { "POST" } else { "DELETE" }, &format!("/UserFavoriteItems/{}?userId={}", enc(id), a.server.uid), None).map(drop) }

pub fn playlists(a: &Api) -> R<Vec<Playlist>> { Ok(list(&items(a, "includeItemTypes=Playlist&fields=ChildCount,CanDelete&sortBy=SortName")?, "Items").filter(|v| v["MediaType"].as_str().is_none_or(|m| m != "Video")).map(|v| Playlist { id: s(v, "Id"), name: s(v, "Name"), songs: n(v, "ChildCount"), locked: v["CanDelete"] == false }).collect()) }
pub fn playlist_songs(a: &Api, id: &str) -> R<Vec<Arc<Song>>> { songs_of(get(a, &format!("/Playlists/{}/Items?userId={}&{SONG}", enc(id), a.server.uid))) }
pub fn new_playlist(a: &Api, name: &str, ids: &[String]) -> R<()> { call(a, "POST", "/Playlists", Some(json!({ "Name": name, "Ids": ids, "UserId": a.server.uid, "MediaType": "Audio" }))).map(drop) }
pub fn rename_playlist(a: &Api, id: &str, name: &str) -> R<()> { call(a, "POST", &format!("/Playlists/{}", enc(id)), Some(json!({ "Name": name }))).map(drop) }
pub fn delete_playlist(a: &Api, id: &str) -> R<()> { call(a, "DELETE", &format!("/Items/{}", enc(id)), None).map(drop) }
pub fn add_to_playlist(a: &Api, id: &str, ids: &[String]) -> R<()> { for c in ids.chunks(100) { call(a, "POST", &format!("/Playlists/{}/Items?userId={}&ids={}", enc(id), a.server.uid, c.join(",")), None)?; } Ok(()) }
pub fn drop_from_playlist(a: &Api, id: &str, x: &Song) -> R<()> { call(a, "DELETE", &format!("/Playlists/{}/Items?entryIds={}", enc(id), enc(&x.entry)), None).map(drop) }
pub fn move_in_playlist(a: &Api, id: &str, x: &Song, to: usize) -> R<()> { call(a, "POST", &format!("/Playlists/{}/Items/{}/Move/{to}", enc(id), enc(&x.entry)), None).map(drop) }

pub fn report(a: &Api, what: &str, id: &str, at: f32, paused: bool) -> R<()> {
    let mut b = json!({ "ItemId": id, "PositionTicks": (at.max(0.0) as f64 * TICKS) as i64 }); if what != "/Stopped" { b["IsPaused"] = paused.into(); b["CanSeek"] = true.into(); b["PlayMethod"] = "DirectPlay".into() }
    call(a, "POST", &format!("/Sessions/Playing{what}"), Some(b)).map(drop)
}
pub fn lyrics(a: &Api, id: &str) -> R<Lyrics> { Ok(lyrics::jellyfin(&get(a, &format!("/Audio/{}/Lyrics", enc(id))).unwrap_or_default())) }
pub fn cover(a: &Api, id: &str, size: u32) -> String { format!("{}/Items/{}/Images/Primary?fillWidth={size}&fillHeight={size}&quality=90", a.server.base, enc(id)) }
pub fn stream(a: &Api, id: &str, rate: Option<u32>) -> String {
    match rate { None => format!("{}/Audio/{}/stream?static=true", a.server.base, enc(id)), Some(k) => format!("{}/Audio/{}/universal?userId={}&deviceId={}&container=mp3&transcodingContainer=mp3&transcodingProtocol=http&audioCodec=mp3&maxStreamingBitrate={}", a.server.base, enc(id), a.server.uid, a.device, k * 1000) }
}
