@echo off
setlocal
cd /d "%~dp0"
where node >nul 2>nul && where ffmpeg >nul 2>nul && goto run
echo This needs two free programs, Node.js and FFmpeg. Windows can install them for you.
echo Press a key to install what is missing, or close this window.
pause >nul
where node >nul 2>nul || winget install -e --id OpenJS.NodeJS.LTS
where ffmpeg >nul 2>nul || winget install -e --id Gyan.FFmpeg
for /f "delims=" %%p in ('powershell -NoProfile -Command "[Environment]::GetEnvironmentVariable('Path','Machine') + ';' + [Environment]::GetEnvironmentVariable('Path','User')"') do set "PATH=%%p;%PATH%"
:run
node start.mjs
echo.
pause
