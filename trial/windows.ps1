$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Runtime.WindowsRuntime, System.Windows.Forms, System.Drawing
Add-Type -Namespace Win -Name Key -MemberDefinition '[DllImport("user32.dll")] public static extern void keybd_event(byte k, byte s, uint f, UIntPtr x);'
function Shot($f) { $b = [System.Windows.Forms.SystemInformation]::VirtualScreen; $i = New-Object System.Drawing.Bitmap $b.Width, $b.Height; $g = [System.Drawing.Graphics]::FromImage($i); $g.CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $b.Size); $i.Save("$PWD\shot-$f.png") }
function Tap([byte[]]$k) { foreach ($x in $k) { [Win.Key]::keybd_event($x, 0, 0, [UIntPtr]::Zero) }; foreach ($x in $k) { [Win.Key]::keybd_event($x, 0, 2, [UIntPtr]::Zero) } }
$as = ([System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object { $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1' })[0]
function Await($op, $type) { $t = $as.MakeGenericMethod($type).Invoke($null, @($op)); if (!$t.Wait(15000)) { throw 'took too long' }; $t.Result }
$M = [Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager, Windows.Media.Control, ContentType = WindowsRuntime]
$Props = [Windows.Media.Control.GlobalSystemMediaTransportControlsSessionMediaProperties, Windows.Media.Control, ContentType = WindowsRuntime]
$Ref = [Windows.Storage.Streams.IRandomAccessStreamReference, Windows.Storage.Streams, ContentType = WindowsRuntime]
$St = [Windows.Storage.Streams.IRandomAccessStreamWithContentType, Windows.Storage.Streams, ContentType = WindowsRuntime]
$read = [System.IO.WindowsRuntimeStreamExtensions].GetMethods() | Where-Object { $_.Name -eq 'AsStreamForRead' -and $_.GetParameters().Count -eq 1 } | Select-Object -First 1
$env:NYCKEL_CONFIG_DIR = "$PWD\conf"; $env:NYCKEL_CACHE_DIR = "$PWD\cache"; $env:NYCKEL_SILENT = '1'; $env:GALLIUM_DRIVER = 'llvmpipe'
$server = Start-Process python -ArgumentList 'trial\server.py', "$PWD\conf" -PassThru -NoNewWindow -RedirectStandardOutput server.log -RedirectStandardError server.err
foreach ($i in 1..30) { if (Select-String -Quiet ready server.log -ErrorAction SilentlyContinue) { break }; Start-Sleep 1 }
# As the installer leaves it: with an entry in the Start menu.
$l = (New-Object -ComObject WScript.Shell).CreateShortcut("$env:APPDATA\Microsoft\Windows\Start Menu\Programs\Nyckel.lnk"); $l.TargetPath = "$PWD\target\release\nyckel.exe"; $l.Save()
$app = Start-Process target\release\nyckel.exe -PassThru -RedirectStandardError app.err; Start-Sleep 12
"window: $((Get-Process -Id $app.Id).MainWindowTitle)"; Get-StartApps | Where-Object Name -eq Nyckel | Format-List
$bad = @(); function Check($ok, $what) { if ($ok) { "  ok   $what" } else { "  BAD  $what"; $script:bad += $what } }
$all = Await ($M::RequestAsync()) $M; "sessions: $(@($all.GetSessions() | ForEach-Object { $_.SourceAppUserModelId }) -join ', ')"
$s = @($all.GetSessions())[0]; if (!$s) { Shot nothing; Get-Content app.err; throw 'Windows shows nothing' }
function Look($when) {
  $p = Await ($s.TryGetMediaPropertiesAsync()) $Props; $b = $s.GetPlaybackInfo(); $c = $b.Controls; $t = $s.GetTimelineProperties(); $r = @{ title = $p.Title; status = "$($b.PlaybackStatus)"; next = $c.IsNextEnabled; prev = $c.IsPreviousEnabled; at = $t.Position.TotalSeconds; end = $t.EndTime.TotalSeconds; shuffle = $b.IsShuffleActive; repeat = "$($b.AutoRepeatMode)"; cover = '' }
  if ($p.Thumbnail) { try {
    $o = Await ($Ref.GetMethod('OpenReadAsync').Invoke($p.Thumbnail, $null)) $St; $i = New-Object System.Drawing.Bitmap ([System.IO.Stream]$read.Invoke($null, @($o))); $x = $i.GetPixel($i.Width / 2, $i.Height / 2)
    $r.cover = "$($i.Width)x$($i.Height) $(if ($x.R -gt 150) { 'red' } elseif ($x.B -gt 150) { 'blue' } else { "$x" })"
  } catch { $r.cover = "unreadable: $_" } }
  Write-Host "$when`: '$($p.Title)' by '$($p.Artist)' on '$($p.AlbumTitle)' no. $($p.TrackNumber), $($r.status), $([math]::Round($r.at, 1)) of $($r.end) s, cover '$($r.cover)', next $($r.next), previous $($r.prev), shuffle $($r.shuffle), repeat $($r.repeat)"; $r
}
function Press($op) { [void](Await $op ([bool])); Start-Sleep 3 }
$a = Look 'at the start'; Check ($a.title -eq "F$([char]0xF6)rsta l$([char]0xE5)ten" -and $a.status -eq 'Paused' -and $a.end -eq 90) 'the song, paused'; Check ($a.cover -like '*red') 'its cover'; Check ($a.next) 'next can be pressed'
Press ($s.TryPlayAsync()); $a = Look 'play'; Check ($a.status -eq 'Playing') 'play plays'; Shot playing
Press ($s.TryChangePlaybackPositionAsync(600000000)); $a = Look 'to 60 s'; Check ($a.at -ge 59.5 -and $a.at -lt 75) 'the seek bar seeks'; Start-Sleep 6; $b = Look '6 s later'; Check ($b.at -gt $a.at + 2) 'the time moves on'
Press ($s.TryPauseAsync()); $a = Look 'pause'; Check ($a.status -eq 'Paused') 'pause pauses'
Press ($s.TrySkipNextAsync()); $a = Look 'next'; Check ($a.title -eq 'Second song') 'next is the next song'; Check ($a.cover -eq '') 'no cover left over from the last one'; Check ($a.at -lt 10) 'and starts at the front'
Press ($s.TrySkipNextAsync()); Start-Sleep 2; $a = Look 'next'; Check ($a.title -eq 'Third song') 'and the next'; Check ($a.cover -like '*blue') 'a WebP cover'; Check (!$a.next -and $a.prev) 'nothing after the last one'
Press ($s.TryChangeShuffleActiveAsync($true)); Press ($s.TryChangeAutoRepeatModeAsync([Windows.Media.MediaPlaybackAutoRepeatMode, Windows.Media, ContentType = WindowsRuntime]::Track)); $a = Look 'shuffle and repeat'; Check ($a.shuffle -and $a.repeat -eq 'Track') 'shuffle and repeat'
$was = $a.status; Tap 0xB3; Start-Sleep 3; $a = Look 'the play key on a keyboard'; Check ($a.status -ne $was) 'the play key'
Tap 0xAF; Start-Sleep 1; Shot volume; Start-Sleep 4; Tap 0x5B, 0x41; Start-Sleep 4; Shot quick; Tap 0x1B; Start-Sleep 1; Tap 0x5B, 0x4C; Start-Sleep 5; try { Shot lock } catch { "no picture of the lock screen: $_" }
# The portable one has no entry in the Start menu.
Stop-Process $app; Remove-Item "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\Nyckel.lnk"; [void](New-Item portable -ItemType Directory); Copy-Item target\release\nyckel.exe portable\Nyckel.exe; Start-Sleep 20
$app = Start-Process portable\Nyckel.exe -PassThru; Start-Sleep 12; "portable: $(@($all.GetSessions() | ForEach-Object { $_.SourceAppUserModelId }) -join ', ')"; Get-StartApps | Where-Object Name -eq Nyckel | Format-List; Tap 0x5B, 0x41; Start-Sleep 4; Shot portable; Tap 0x1B
"-- server"; Get-Content server.log; "-- app"; Get-Content app.err; Stop-Process $app, $server -ErrorAction SilentlyContinue
if ($bad) { throw "not right: $($bad -join '; ')" }; 'all good'
