// Makes the whole ad on this computer: finds a browser and the way of drawing that works with its graphics card, then renders.
// node start.mjs        CHROME=path picks the browser, ANGLE=d3d11|vulkan|metal|gl the way of drawing, WORKERS=2 how many run at once
import { spawn, spawnSync } from 'node:child_process'; import fs from 'node:fs'; import path from 'node:path';
const here = import.meta.dirname, work = path.join(here, 'work'), env = process.env, win = process.platform === 'win32', mac = process.platform === 'darwin';
const stop = m => { console.error('\n' + m); process.exit(1) };
if (!import.meta.dirname) stop('This needs Node.js 20.11 or newer. You have ' + process.version + '.');
if (spawnSync('ffmpeg', ['-version']).status !== 0) stop('FFmpeg is missing. Install it and start this again.');
const roots = [env.PROGRAMFILES, env['PROGRAMFILES(X86)'], env.LOCALAPPDATA].filter(Boolean), onPath = n => (env.PATH ?? '').split(path.delimiter).map(d => path.join(d, n));
const places = win ? ['Google\\Chrome\\Application\\chrome.exe', 'Chromium\\Application\\chrome.exe', 'BraveSoftware\\Brave-Browser\\Application\\brave.exe', 'Microsoft\\Edge\\Application\\msedge.exe'].flatMap(p => roots.map(r => path.join(r, p)))
  : mac ? ['Google Chrome', 'Chromium', 'Brave Browser', 'Microsoft Edge'].map(n => `/Applications/${n}.app/Contents/MacOS/${n}`) : ['google-chrome-stable', 'google-chrome', 'chromium', 'chromium-browser', 'brave', 'brave-browser', 'microsoft-edge-stable'].flatMap(onPath);
const chrome = env.CHROME ?? places.find(p => fs.existsSync(p)); if (!chrome) stop('No Chrome, Chromium, Brave or Edge found. Install one, or set CHROME to its path.');
fs.mkdirSync(work, { recursive: true }); console.log('Browser: ' + chrome);
const node = (args, more, quiet) => new Promise(ok => { const t0 = Date.now(), p = spawn(process.execPath, [path.join(here, 'render.mjs'), ...args], { cwd: here, env: { ...env, CHROME: chrome, AD_WORK: work, ...more }, stdio: quiet ? 'ignore' : 'inherit' }); p.on('exit', c => ok(c === 0 ? (Date.now() - t0) / 1000 : 0)) });
console.log('Unpacking the recordings. This takes a minute.'); if (!await node(['prep'], {})) stop('Unpacking the recordings failed.');
if (env.SOFT) console.log('Drawing without a graphics card, because SOFT is set.'); else {
  // One picture with little work and one with a lot: the difference is the graphics card's own time.
  console.log('Trying your graphics card.'); let best = null;
  for (const angle of env.ANGLE ? [env.ANGLE] : win ? ['d3d11', 'vulkan', 'gl'] : mac ? ['metal', 'gl'] : ['vulkan', 'gl', 'gl-egl']) {
    const out = path.join(work, 'try', angle), a = await node(['still', out, '46.4'], { ANGLE: angle, SUBS: '1', LIMIT: '90' }, true), b = a && await node(['still', out, '46.4'], { ANGLE: angle, SUBS: '17', LIMIT: '90' }, true), f = path.join(out, '46.40.png');
    const good = a && b && fs.existsSync(f) && fs.statSync(f).size > 300000, each = Math.max(.001, (b - a) / 16); console.log(`  ${angle}: ` + (good ? `works, ${(each * 1000).toFixed(0)} ms a pass` : "doesn't work here")); if (good && (!best || each < best.each)) best = { angle, each };
  }
  if (!best) stop("None of the ways to draw worked. Send me what's written above."); env.ANGLE = best.angle; if (best.each > .25) console.log('This is slow, as if it ran without the graphics card. It will still finish, but it can take hours.');
}
const big = path.join(here, 'nyckel-ad-1080p.mp4'), small = path.join(here, 'nyckel-ad.mp4'); console.log('Rendering 74 seconds of film. You can keep using the computer. If you close this, start it again and it goes on from there.');
const took = await node(['video', big, env.WORKERS ?? '2'], { SUBS: env.SUBS ?? '16', CRF: '16' }); if (!took || !fs.existsSync(big)) stop("The rendering stopped early. Start it again to go on from there. If that doesn't help, send me what's written above.");
// Two passes for a file that GitHub's editor takes: under 10 MB.
const log = path.join(work, 'two'), ff = a => spawnSync('ffmpeg', ['-y', '-v', 'error', '-i', big, '-vf', 'fps=30,scale=1280:720:flags=lanczos', '-c:v', 'libx264', '-preset', 'slow', '-b:v', '880k', '-pix_fmt', 'yuv420p', '-passlogfile', log, ...a], { stdio: 'inherit' }).status;
if (ff(['-pass', '1', '-an', '-f', 'null', win ? 'NUL' : '/dev/null']) || ff(['-pass', '2', '-c:a', 'aac', '-b:a', '128k', '-movflags', '+faststart', small])) stop('The large film is done, but making the small one failed.');
for (const f of [big, small]) console.log(`\nDone: ${f} (${(fs.statSync(f).size / 1e6).toFixed(1)} MB)`);
