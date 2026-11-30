// La prueba genera `generated.js` (un módulo grande) en una copia temporal.
const generated = require('./generated');
exports.activate = () => console.log('sum ' + generated.sum());
