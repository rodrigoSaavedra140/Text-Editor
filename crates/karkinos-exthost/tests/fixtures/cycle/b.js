// `a` está a medio cargar: Node entrega sus exports parciales.
const a = require('./a');
exports.name = 'b';
exports.sawA = JSON.stringify({ name: a.name, done: a.done === true });
