// Simple logger for HTML apps that writes to .cove/run/app.log
const fs = require('node:fs');
const path = require('node:path');
const { createWriteStream } = require('node:fs');

const LOG_FILE = path.join(__dirname, '../../.cove/run/app.log');
const now = () => new Date().toISOString().replace('T', ' ').substring(0, 19);

function log_fn(level, message, ...args) {
  const line = `[${now()}] ${level.padEnd(10)} [app] ${message}\n`;
  try {
    fs.appendFileSync(LOG_FILE, line);
  } catch (err) {
    console.error('Log write failed:', err.message);
  }
}

function request_fn(req, res) {
  const method = req.method || 'UNKNOWN';
  const url = req.url || '/';
  log_fn('INFO', `${method} ${url}`);
  
  res.on('finish', () => {
    const status = res.statusCode || '000';
    log_fn('INFO', `${method} ${url} ${status}`);
  });
}

module.exports = { log_fn, request_fn };
