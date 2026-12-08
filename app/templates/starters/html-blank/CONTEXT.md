# __HOST__: A blank HTML/CSS/JavaScript app

A minimal web app using only standard HTML, CSS, and JavaScript. No build tools, no dependencies.

## What it is

- Plain HTML/CSS/JavaScript served by Node.js's built-in http module
- No npm dependencies - runs anywhere Node.js is available
- Static file serving with basic MIME types and caching

## How to use

1. Edit `static/index.html` to change the page content
2. Save the file - the app reloads automatically
3. Open the app in your browser at `http://127.0.0.1:PORT`

## How it works

- **run.sh**: Starts a simple HTTP server on `127.0.0.1:PORT`
- **log.js**: Logs requests and errors to `.cove/run/app.log`
- **static/**: Contains static files (HTML, CSS, JS, images)

## Adding files

Add new files to `static/`:
- `.html` files are served as pages
- `.css` files are served with `text/css`
- `.js` files are served with `text/javascript`
- Images and other assets work too

## Building

No build step needed - just save files and they're served immediately.
