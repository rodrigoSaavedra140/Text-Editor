// `@acme/math` se busca subiendo desde `src/` hasta el `node_modules` raíz.
const math = require('@acme/math');
exports.twice = (n) => math.mul(n, 2);
