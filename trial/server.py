"""A pretend music server with three songs: a PNG cover, no cover, a WebP cover. Prints what it is asked for."""
import base64, http.server, io, socketserver, json, os, struct, hashlib, sys, math, zlib
PORT = 4555
def png(w, h, c):
    raw = b''.join(b'\0' + bytes(c) * w for _ in range(h)); chunk = lambda k, d: struct.pack('>I', len(d)) + k + d + struct.pack('>I', zlib.crc32(k + d))
    return b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>IIBBBBB', w, h, 8, 2, 0, 0, 0)) + chunk(b'IDAT', zlib.compress(raw)) + chunk(b'IEND', b'')
def wav(secs, hz):
    n = 22050 * secs; d = b''.join(struct.pack('<h', int(6000 * math.sin(2 * math.pi * hz * i / 22050))) for i in range(n))
    return b'RIFF' + struct.pack('<I', 36 + len(d)) + b'WAVEfmt ' + struct.pack('<IHHIIHH', 16, 1, 1, 22050, 44100, 2, 16) + b'data' + struct.pack('<I', len(d)) + d
COVERS = {'red': png(300, 300, (200, 30, 40)), 'webp': base64.b64decode(open(os.path.join(os.path.dirname(__file__), 'cover.webp.txt')).read())}
SOUND = wav(90, 220)
SONGS = [dict(id=f's{i}', title=t, artist=a, artistId='r1', album=b, albumId=f'a{i}', coverArt=c, duration=90, track=i, suffix='wav') for i, (t, a, b, c) in enumerate([('Första låten', 'Nyckel & Co', 'With a cover', 'red'), ('Second song', 'Nyckel & Co', 'Without a cover', ''), ('Third song', 'Nyckel & Co', 'With a WebP cover', 'webp')], 1)]
class H(http.server.BaseHTTPRequestHandler):
    protocol_version = 'HTTP/1.1'
    def log_message(self, *a): pass
    def do_GET(self):
        from urllib.parse import urlparse, parse_qs
        u = urlparse(self.path); q = parse_qs(u.query); m = u.path.rsplit('/', 1)[-1].replace('.view', ''); i = q.get('id', [''])[0]
        if m in ('stream', 'download', 'getCoverArt', 'scrobble'): print(m, i, q.get('size', [''])[0], flush=True)
        if m in ('stream', 'download'): return self.send(SOUND, 'audio/wav')
        if m == 'getCoverArt': return self.send(COVERS[i], 'image/webp' if i == 'webp' else 'image/png') if i in COVERS else self.send(b'', 'text/plain', 404)
        if m == 'page.html': return self.send(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'page.html'), 'rb').read(), 'text/html')
        r = {'status': 'ok', 'version': '1.16.1', 'type': 'pretend', 'openSubsonic': True}
        if m == 'getSong': r['song'] = next(s for s in SONGS if s['id'] == i)
        self.send(json.dumps({'subsonic-response': r}).encode(), 'application/json')
    do_POST = do_GET
    def send(self, b, kind, code=200):
        a, z = 0, len(b)
        if (r := self.headers.get('Range')) and code == 200: x, y = r.split('=')[1].split('-'); a = int(x); z = min(int(y) + 1 if y else z, z); code = 206
        self.send_response(code); self.send_header('Content-Type', kind); self.send_header('Accept-Ranges', 'bytes'); self.send_header('Content-Length', str(z - a))
        if code == 206: self.send_header('Content-Range', f'bytes {a}-{z - 1}/{len(b)}')
        self.end_headers()
        try: self.wfile.write(b[a:z])
        except OSError: pass
home = sys.argv[1]; os.makedirs(home, exist_ok=True); base = f'http://127.0.0.1:{PORT}'; key = hashlib.md5(f'{base}|trial'.encode()).digest()[:6].hex()
json.dump({'servers': [{'kind': 'subsonic', 'base': base, 'user': 'trial', 'token': 'x', 'salt': 'y', 'uid': '', 'direct': False}], 'active': 0}, open(f'{home}/config.json', 'w'))
json.dump({'songs': SONGS, 'at': 0, 'pos': 0.0}, open(f'{home}/queue-{key}.json', 'w'))
class Server(socketserver.ThreadingTCPServer): allow_reuse_address = daemon_threads = True # http.server's own looks up the machine's name first
x = Server(('127.0.0.1', PORT), H); print('ready', flush=True); x.serve_forever()
