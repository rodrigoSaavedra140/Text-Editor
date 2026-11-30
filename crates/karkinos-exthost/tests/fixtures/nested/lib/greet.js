const { upper } = require('../util/strings');
module.exports = (name) => 'hello ' + upper(name) + ' from ' + require('path').basename(__filename);
