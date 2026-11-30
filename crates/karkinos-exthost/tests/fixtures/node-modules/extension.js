const pad = require('left-pad');
const { twice } = require('./src/feature');

exports.activate = () => console.log(pad('7', 3, '0') + ' ' + twice(4));
