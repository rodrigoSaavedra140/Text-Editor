exports.name = 'a';
const b = require('./b');
exports.report = () => 'a sees ' + b.name + '; b saw ' + b.sawA;
exports.done = true;
