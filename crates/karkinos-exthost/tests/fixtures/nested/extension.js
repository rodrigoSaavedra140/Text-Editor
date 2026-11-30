const greet = require('./lib/greet');
const config = require('./lib/config/');

exports.activate = function (context) {
  console.log(
    greet('nested') + ' ' + config.mode + ' ' +
    typeof context.subscriptions.push + ' ' + (context.extensionPath === __dirname)
  );
};
