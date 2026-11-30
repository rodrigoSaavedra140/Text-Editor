const pkg = require('./package.json');
const settings = require('./data/settings');

exports.activate = () =>
  console.log(pkg.name + ' ' + settings.tabSize + ' ' + (require('./data/settings.json') === settings));
