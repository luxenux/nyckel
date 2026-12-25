// What the Mac shows as playing, read the way its own Control Centre does. With a number, presses that button first.
ObjC.import('Foundation'); $.NSBundle.bundleWithPath('/System/Library/PrivateFrameworks/MediaRemote.framework/').load;
function run(a) {
  if (a[0] === 'to') { ObjC.bindFunction('MRMediaRemoteSetElapsedTime', ['void', ['double']]); $.MRMediaRemoteSetElapsedTime(Number(a[1])); delay(3) }
  else if (a[0]) { ObjC.bindFunction('MRMediaRemoteSendCommand', ['bool', ['int', 'id']]); $.MRMediaRemoteSendCommand(Number(a[0]), $()); delay(3) }
  const r = $.NSClassFromString('MRNowPlayingRequest'), out = {}; const path = r.localNowPlayingPlayerPath; if (path && path.client) out.app = ObjC.unwrap(path.client.displayName) + ' ' + ObjC.unwrap(path.client.bundleIdentifier);
  out.playing = r.localIsPlaying; const item = r.localNowPlayingItem; if (!item || !item.nowPlayingInfo) return JSON.stringify(out); const d = item.nowPlayingInfo, keys = ObjC.deepUnwrap(d.allKeys);
  for (const k of keys) { const v = d.objectForKey(k), n = k.replace('kMRMediaRemoteNowPlayingInfo', ''); out[n] = v.isKindOfClass($.NSData) ? 'data ' + v.length : ObjC.unwrap(v.description) }
  return JSON.stringify(out)
}
