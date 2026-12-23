//! Runs every server call against a real server. Skipped unless asked for, because it signs in, plays
//! and edits (and then restores) things:
//! `NYCKEL_LIVE="http://host:port[/jellyfin] user password" cargo test --release live -- --ignored --nocapture`
use crate::api::*;
use std::{collections::HashSet, io::Read, sync::{Arc, atomic::{AtomicU32, Ordering::Relaxed}}};

#[test]
#[ignore]
fn live() {
    let v = std::env::var("NYCKEL_LIVE").expect("set NYCKEL_LIVE to: address user password"); let mut v = v.split(' '); let (base, user, pass) = (v.next().unwrap(), v.next().unwrap(), v.next().unwrap());
    let kbps = Arc::new(AtomicU32::new(0)); let e = Api::login(base, user, "not-the-password", "live".into(), kbps.clone()).err(); assert_eq!(e.as_deref(), Some(crate::api::WRONG));
    let e = Api::login("http://127.0.0.1:9", user, pass, "live".into(), kbps.clone()).err(); assert!(e.is_some_and(|e| e.contains("connect")), "a dead address says so");
    let a = Api::login(base, user, pass, "live".into(), kbps.clone()).unwrap(); println!("signed in, {:?}", a.server.kind); let jf = a.server.kind == Kind::Jellyfin; assert!(!a.server.token.contains(pass) && a.server.token != pass);

    let albums = a.all_albums().unwrap(); assert!(!albums.is_empty()); let ids: HashSet<_> = albums.iter().map(|x| x.id.clone()).collect(); assert_eq!(ids.len(), albums.len(), "no album twice");
    for x in &albums { assert!(!x.name.is_empty() && !x.artist.is_empty() && !x.artist_id.is_empty() && x.songs > 0 && x.secs > 0 && !x.created.is_empty(), "{x:?}") }
    println!("{} albums, {} with year, {} with genre, {} with cover", albums.len(), albums.iter().filter(|x| x.year > 0).count(), albums.iter().filter(|x| !x.genres.is_empty()).count(), albums.iter().filter(|x| !x.cover.is_empty()).count());
    for k in ["newest", "recent"] { let l = a.album_ids(k, 8).unwrap(); println!("{k}: {}", l.len()); assert!(l.len() <= 8 && l.iter().all(|i| ids.contains(i))) }
    let al = albums.iter().find(|x| x.name == "Slow Light").unwrap_or(&albums[0]); let songs = a.album_songs(&al.id).unwrap(); assert_eq!(songs.len() as u32, al.songs); assert!(songs.windows(2).all(|w| w[0].track <= w[1].track), "in order");
    for x in &songs { assert!(!x.title.is_empty() && !x.artist.is_empty() && x.album_id == al.id && x.album == al.name && x.secs > 1.0 && !x.suffix.is_empty() && !x.cover.is_empty(), "{x:?}") }
    println!("levels: {:?}", songs.iter().map(|x| (x.gain, x.album_gain)).collect::<Vec<_>>());

    let mut seen = HashSet::new(); let mut at = 0; let mut titles: Vec<String> = vec![]; loop { let p = a.songs(at, 40).unwrap(); if p.is_empty() { break } at += p.len(); for x in &p { assert!(seen.insert(x.id.clone()), "song twice while paging: {}", x.title); titles.push(x.title.to_lowercase()) } } println!("{at} songs in pages of 40"); if jf { assert!(titles.is_sorted(), "songs in title order") } assert_eq!(at as u32, albums.iter().map(|x| x.songs).sum::<u32>());
    if let Some(l) = a.artists().unwrap() { assert!(!l.is_empty()); println!("{} artists", l.len()) } if let Some(l) = a.genres().unwrap() { assert!(!l.is_empty()); println!("{} genres", l.len()) }
    let g = albums.iter().flat_map(|x| x.genres.clone()).next().unwrap(); let gs = a.genre_songs(&g, 20).unwrap(); println!("genre {g}: {} songs", gs.len()); assert!(!gs.is_empty());
    let genre_albums: HashSet<_> = albums.iter().filter(|x| x.genres.contains(&g)).map(|x| x.id.clone()).collect(); assert!(gs.iter().all(|x| genre_albums.contains(&x.album_id)), "only that genre");
    let r = a.random(10).unwrap(); assert_eq!(r.len(), 10); println!("similar: {}", a.similar(&songs[0]).unwrap().len());
    let f = a.search("light", 0, 30).unwrap(); println!("search: {} artists, {} albums, {} songs", f.artists.len(), f.albums.len(), f.songs.len()); assert!(f.albums.iter().any(|x| x.id == al.id) && !f.songs.is_empty()); let f = a.search(&al.artist, 0, 6).unwrap(); let x = f.artists.iter().find(|x| x.name == al.artist).unwrap(); let (who, by, _) = a.visit(&x.id).unwrap(); assert!(who == al.artist && by.iter().any(|x| x.id == al.id)); assert!(a.search("zzqx & =?#", 0, 6).unwrap().songs.is_empty()); let ids = |from: usize| a.search("the", from, 5).unwrap().songs.iter().map(|x| x.id.clone()).collect::<HashSet<_>>(); assert!(ids(0).len() == 5 && ids(0).is_disjoint(&ids(5)), "pages of results");

    let x = &songs[1]; let loved = |id: &str| a.starred().unwrap().iter().any(|y| y.id == id); let was = loved(&x.id); a.star(What::Song, &x.id, !was).unwrap(); assert_eq!(loved(&x.id), !was); assert_eq!(a.album_songs(&al.id).unwrap()[1].starred, !was); a.star(What::Song, &x.id, was).unwrap(); assert_eq!(loved(&x.id), was);
    let was = al.starred; a.star(What::Album, &al.id, !was).unwrap(); assert_eq!(a.all_albums().unwrap().iter().find(|y| y.id == al.id).unwrap().starred, !was); a.star(What::Album, &al.id, was).unwrap(); if jf { let had: Vec<bool> = songs.iter().map(|x| loved(&x.id)).collect(); for x in &songs { a.star(What::Song, &x.id, true).unwrap() } let l: Vec<String> = a.starred().unwrap().iter().map(|x| x.title.to_lowercase()).collect(); assert!(l.len() >= songs.len() && l.is_sorted(), "favourites in title order"); for (x, had) in songs.iter().zip(had) { if !had { a.star(What::Song, &x.id, false).unwrap() } } } println!("favourites ok");
    if !jf { let was = x.rating; a.rate(&x.id, 4).unwrap(); assert_eq!(a.album_songs(&al.id).unwrap()[1].rating, 4); a.rate(&x.id, was).unwrap(); println!("ratings ok") }

    let name = format!("Live test {}", random_hex(3)); let id_of = |i: usize| songs[i].id.clone(); a.new_playlist(&name, &[id_of(0), id_of(1), id_of(2)]).unwrap(); let find = |n: &str| a.playlists().unwrap().into_iter().find(|p| p.name == n);
    let p = find(&name).expect("playlist was made"); assert!(!p.locked); let titles = || a.playlist_songs(&p.id).unwrap().iter().map(|x| x.id.clone()).collect::<Vec<_>>(); assert_eq!(titles(), [id_of(0), id_of(1), id_of(2)]);
    a.add_to_playlist(&p.id, &[id_of(3), id_of(4)]).unwrap(); assert_eq!(titles(), [0, 1, 2, 3, 4].map(id_of)); let mut l = a.playlist_songs(&p.id).unwrap(); let m = l.remove(0); l.insert(3, m); a.move_in_playlist(&p.id, &l, 3).unwrap(); assert_eq!(titles(), [1, 2, 3, 0, 4].map(id_of), "moved down");
    let mut l = a.playlist_songs(&p.id).unwrap(); let m = l.remove(4); l.insert(1, m); a.move_in_playlist(&p.id, &l, 1).unwrap(); assert_eq!(titles(), [1, 4, 2, 3, 0].map(id_of), "moved up"); let l = a.playlist_songs(&p.id).unwrap(); a.drop_from_playlist(&p.id, 2, &l[2]).unwrap(); assert_eq!(titles(), [1, 4, 3, 0].map(id_of), "removed one");
    let new = format!("{name} & more, ångström"); a.rename_playlist(&p.id, &new).unwrap(); assert!(find(&new).is_some_and(|q| q.id == p.id) && find(&name).is_none()); assert_eq!(titles().len(), 4, "renaming keeps the songs"); let many: Vec<String> = seen.iter().cloned().cycle().take(600).collect(); a.add_to_playlist(&p.id, &many).unwrap(); println!("after adding 600 at once: {}", titles().len()); assert!(titles().len() >= 4 + seen.len().min(600) - 4); a.delete_playlist(&p.id).unwrap(); assert!(find(&new).is_none()); println!("playlists ok");

    let l = a.lyrics(&x.id).unwrap(); println!("lyrics for {}: {} lines, timed {}, by word {}", x.title, l.lines.len(), l.synced, l.rich()); assert!(a.lyrics(&albums.iter().find(|y| y.name == "Kilometre Zero").map(|y| a.album_songs(&y.id).unwrap()[0].id.clone()).unwrap_or(songs[2].id.clone())).unwrap().lines.is_empty());
    let c = a.cover(&al.cover, 300).unwrap(); let img = image::load_from_memory(&c).unwrap(); println!("cover: {}x{}, {} bytes", img.width(), img.height(), c.len()); assert!(img.width() >= 250);
    let fetch = |u: &str| { let mut b = vec![]; a.open(u).unwrap().body_mut().with_config().limit(64 << 20).reader().read_to_end(&mut b).unwrap(); b }; let (u, _) = a.stream(x, false); assert!(!jf || !u.contains(&a.server.token), "the sign-in is not in the address"); let whole = fetch(&u); kbps.store(96, Relaxed); let (u, _) = a.stream(x, false); let small = fetch(&u); kbps.store(0, Relaxed);
    println!("original {} bytes, at 96 kbit/s {} bytes for {:.0} s", whole.len(), small.len(), x.secs); assert!(whole.len() > 20_000 && small.len() > 20_000); let rate = small.len() as f32 * 8.0 / x.secs / 1000.0; assert!(rate < 140.0, "asked for 96, got {rate}");
    let part = a.send("GET", &a.stream(x, false).0, &[("Range", "bytes=1000-1999")], None).unwrap(); println!("asking for part of a file: {}", part.status()); 
    a.playing(&x.id).unwrap(); a.progress(&x.id, 30.0, false).unwrap(); a.progress(&x.id, 31.0, true).unwrap(); a.played(&x.id).unwrap(); a.stopped(&x.id, x.secs * 0.9).unwrap(); let r = a.album_ids("recent", 5).unwrap(); println!("most recent album is right: {}", r.first() == Some(&al.id)); assert_eq!(r.first(), Some(&al.id));
    let dir = std::env::temp_dir().join(format!("nyckel-live-{}", random_hex(4))); let f = a.download(x, &dir).unwrap(); let f2 = a.download(x, &dir).unwrap(); println!("saved {:?} then {:?}", f.file_name().unwrap(), f2.file_name().unwrap()); assert!(std::fs::metadata(&f).unwrap().len() as usize == whole.len()); std::fs::remove_dir_all(&dir).unwrap();
    println!("ALL OK");
}

/// Asks LRCLIB about a few well-known songs. Prints counts only.
#[test]
#[ignore]
fn online_lyrics() {
    let mut words = 0;
    for (artist, title, album, secs) in [("Rick Astley", "Never Gonna Give You Up", "Whenever You Need Somebody", 213.0), ("a-ha", "Take on Me", "Hunting High and Low", 225.0), ("Queen", "Bohemian Rhapsody", "A Night at the Opera", 354.0), ("Ado", "Angelseek", "Nightmare", 229.0), ("Nobody at all", "zzqx no such song", "none", 100.0)] {
        let a = Api::new(Default::default(), "live".into(), Default::default()); let l = a.lyrics_online(&Song { id: random_hex(6), title: title.into(), artist: artist.into(), album: album.into(), secs, ..Default::default() }, &Default::default()).unwrap_or_default();
        println!("{title}: {} lines, timed {}, by word {}", l.lines.len(), l.synced, l.rich()); words += l.rich() as u32; let last = l.lines.iter().filter(|x| !x.rest).map(|x| x.at).fold(0.0, f32::max); if secs == 229.0 { assert!(l.synced && last > 180.0, "one entry for this album runs through the whole song in 98 s, and this ends at {last}") } if secs == 100.0 { assert!(l.lines.is_empty()) } else { assert!(l.lines.len() > 10 && l.online) }
    }
    println!("{words} by word");
}
