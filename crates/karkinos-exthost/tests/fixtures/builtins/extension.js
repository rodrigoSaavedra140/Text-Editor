const path = require('path');
const { EventEmitter } = require('events');
const util = require('util');
const vscode = require('vscode');

exports.activate = async () => {
  console.log(path.join('/a/b', '../c', 'd.js') + ' ' + path.extname('x.tar.gz') + ' ' + path.posix.dirname('/a/b/c'));

  const events = new EventEmitter();
  const seen = [];
  events.on('tick', (n) => seen.push(n));
  events.once('tick', (n) => seen.push('once' + n));
  events.emit('tick', 1);
  events.emit('tick', 2);
  console.log(seen.join(',') + ' ' + events.listenerCount('tick'));

  function Base() {}
  Base.prototype.hi = () => 'hi';
  function Child() {}
  util.inherits(Child, Base);
  const late = util.promisify((x, cb) => cb(null, x * 3));
  console.log(util.format('%s=%d %j', 'n', 5, { k: 1 }) + ' ' + new Child().hi() + ' ' + (await late(2)));

  try {
    vscode.window.showInformationMessage('x');
  } catch (e) {
    console.log(e.message);
  }
};
