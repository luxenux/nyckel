# The ad

The 74-second ad is a page drawn frame by frame in a browser, with a soundtrack made in Python.

- `film.js` holds the scenes, `engine.js` the drawing, `score.py` the music, and `render.mjs` turns them into a video.
- To make it, start `render-windows.cmd` on Windows or `render.sh` on Linux and Mac. They need Node.js 20.11, FFmpeg and Chrome or a relative, and use the graphics card.
- The recordings of the app, the covers and the finished soundtrack are too big for the repository. They are in `nyckel-ad-source.zip` on the [first release](https://github.com/luxenux/nyckel/releases/tag/v0.2.0). Unpack it into this folder. It is from the first, 58-second ad: the five recordings for the search and the year in music (`search-d`, `year1-d` to `year4-d`) aren't in it yet, and `python3 score.py` makes the new soundtrack.
